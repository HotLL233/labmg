use crate::auth::{issue_session, AuthUser};
use crate::config::AppConfig;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{extract::State, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Debug)]
pub struct EffectiveSsoConfig {
    pub enabled: bool,
    pub secret: String,
    pub base_url: String,
    pub source: &'static str,
    pub updated_by: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoLoginBody {
    pub ticket: Option<String>,
    #[serde(default)]
    pub remember_session: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoConfigInput {
    #[serde(default)]
    pub enabled: bool,
    pub labflow_base_url: Option<String>,
    pub sso_secret: Option<String>,
    #[serde(default)]
    pub clear_secret: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoTestInput {
    pub labflow_base_url: Option<String>,
    pub sso_secret: Option<String>,
}

pub async fn resolve_sso_config<C: PgCached + Sync>(app_cfg: &AppConfig, conn: &C) -> EffectiveSsoConfig {
    if let Ok(Some(row)) = conn
        .query_opt_c(
            "SELECT enabled, labflow_base_url, sso_secret, updated_by, updated_at \
             FROM lab_sso_config WHERE id = 1",
            &[],
        )
        .await
    {
        let enabled: bool = row.get(0);
        let raw_url: String = row.get(1);
        let secret: String = row.get::<_, String>(2).trim().to_string();
        let updated_by: String = row.get(3);
        let updated_dt: Option<DateTime<Utc>> = row.get(4);
        let base_url = raw_url.trim().trim_end_matches('/').to_string();
        return EffectiveSsoConfig {
            enabled,
            secret,
            base_url: if base_url.is_empty() {
                "http://127.0.0.1:8000".into()
            } else {
                base_url
            },
            source: "database",
            updated_by,
            updated_at: updated_dt.map(|dt| dt.to_rfc3339()).unwrap_or_default(),
        };
    }

    let env_enabled = app_cfg.labflow_sso_secret.len() >= 16;
    EffectiveSsoConfig {
        enabled: env_enabled,
        secret: app_cfg.labflow_sso_secret.clone(),
        base_url: app_cfg.labflow_base_url.clone(),
        source: if env_enabled { "environment" } else { "unconfigured" },
        updated_by: String::new(),
        updated_at: String::new(),
    }
}

pub async fn resolve_sso_config_cached(state: &AppState) -> Arc<EffectiveSsoConfig> {
    if let Some(cfg) = state.read_cache.get_sso_config() {
        return cfg;
    }
    let cfg = match state.db.get().await {
        Ok(conn) => resolve_sso_config(&state.config, &conn).await,
        Err(_) => {
            let env_enabled = state.config.labflow_sso_secret.len() >= 16;
            return Arc::new(EffectiveSsoConfig {
                enabled: env_enabled,
                secret: state.config.labflow_sso_secret.clone(),
                base_url: state.config.labflow_base_url.clone(),
                source: if env_enabled { "environment" } else { "unconfigured" },
                updated_by: String::new(),
                updated_at: String::new(),
            });
        }
    };
    state.read_cache.put_sso_config(cfg)
}

fn mask_secret(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        return "••••".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••••••{tail}")
}

fn to_config_view(cfg: &EffectiveSsoConfig) -> Value {
    json!({
        "enabled": cfg.enabled,
        "labflowBaseUrl": cfg.base_url,
        "secretConfigured": cfg.secret.len() >= 16,
        "secretMasked": mask_secret(&cfg.secret),
        "source": cfg.source,
        "ssoEntryPath": "/wz/sso",
        "verifyPath": "/api/internal/auth/verify",
        "updatedBy": cfg.updated_by,
        "updatedAt": cfg.updated_at,
    })
}

fn validate_base_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        return Err(AppError::bad("LabFlow 内网地址不能为空"));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AppError::bad("LabFlow 内网地址须以 http:// 或 https:// 开头"));
    }
    let rest = trimmed.split_once("://").map(|x| x.1).unwrap_or("");
    let host_part = rest.split('/').next().unwrap_or("");
    if host_part.is_empty() || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::bad("LabFlow 内网地址格式无效"));
    }
    Ok(trimmed)
}

pub async fn sso_login(
    State(state): State<AppState>,
    Json(body): Json<SsoLoginBody>,
) -> Result<Json<Value>, AppError> {
    let ticket = body.ticket.unwrap_or_default().trim().to_string();
    let cfg = resolve_sso_config_cached(&state).await;
    if !cfg.enabled || cfg.secret.len() < 16 {
        return Err(AppError::custom(503, "未启用 LabFlow SSO 接入或未配置共享密钥"));
    }
    if ticket.is_empty() || ticket.len() > 4096 {
        return Err(AppError::bad("SSO 票据缺失或格式无效"));
    }

    let parts: Vec<&str> = ticket.split('.').collect();
    if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
        return Err(AppError::unauthorized("SSO 票据格式无效"));
    }
    let (payload_b64, sig_b64) = (parts[0], parts[1]);

    // Constant-time HMAC-SHA256 verification
    let mut mac = HmacSha256::new_from_slice(cfg.secret.as_bytes()).map_err(AppError::internal)?;
    mac.update(payload_b64.as_bytes());
    let expected_sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    let sig_match = expected_sig.len() == sig_b64.len()
        && expected_sig
            .as_bytes()
            .iter()
            .zip(sig_b64.as_bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if !sig_match {
        return Err(AppError::unauthorized("SSO 票据签名无效"));
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| AppError::unauthorized("SSO 票据载荷无效"))?;
    let payload: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| AppError::unauthorized("SSO 票据载荷无效"))?;

    if payload.get("iss").and_then(|v| v.as_str()) != Some("labflow")
        || payload.get("aud").and_then(|v| v.as_str()) != Some("labos-wz")
    {
        return Err(AppError::unauthorized("SSO 票据签发方或受众不匹配"));
    }

    let uid = payload.get("uid").and_then(|v| v.as_i64()).unwrap_or(-1);
    let username = payload
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let employee_no = payload
        .get("employee_no")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let exp = payload.get("exp").and_then(|v| v.as_i64()).unwrap_or(-1);
    let jti = payload
        .get("jti")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if uid < 1 || username.is_empty() || jti.is_empty() || jti.len() > 128 {
        return Err(AppError::unauthorized("SSO 票据身份字段无效"));
    }
    let now = Utc::now().timestamp();
    if exp < now || exp - now > 3600 {
        return Err(AppError::unauthorized("SSO 票据已过期或有效期异常，请从 LabFlow 重新进入"));
    }

    let ttl_secs = (exp - now + 5).clamp(5, 3605) as u64;
    if !state.cache.reserve_jti(&jti, Duration::from_secs(ttl_secs)) {
        return Err(AppError::unauthorized("SSO 票据已使用或已失效，请从 LabFlow 重新进入"));
    }

    let token = bind_or_create_and_issue(
        &state,
        uid,
        &username,
        &employee_no,
        body.remember_session,
        "SSO",
    )
    .await?;
    Ok(Json(json!({
        "code": 200,
        "msg": "操作成功",
        "token": token
    })))
}

pub async fn verify_and_login_via_labflow(
    state: &AppState,
    cfg: &EffectiveSsoConfig,
    username: &str,
    password: &str,
    remember_session: bool,
) -> Result<Option<String>, AppError> {
    let url = format!("{}/api/internal/auth/verify", cfg.base_url);
    let resp = match state
        .http
        .post(&url)
        .header("X-LabFlow-Internal-Auth", &cfg.secret)
        .json(&json!({ "username": username, "password": password }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!("LabFlow /api/internal/auth/verify failed for {}: {}", username, err);
            return Ok(None);
        }
    };

    let status = resp.status().as_u16();
    if status == 403 {
        let uname = username.to_string();
        let db = state.db.clone();
        tokio::spawn(async move {
            if let Ok(conn) = db.get().await {
                let _ = conn
                    .execute_c(
                        "INSERT INTO sys_logininfor(user_name, ipaddr, login_location, status, msg, login_time) \
                         VALUES ($1, '127.0.0.1', '内网IP', '1', 'LabFlow 账号无物资管理访问权限', now())",
                        &[&uname],
                    )
                    .await;
            }
        });
        return Err(AppError::forbidden("该 LabFlow 账号未开通物资管理访问权限或为公共账号"));
    }
    if status != 200 {
        return Ok(None);
    }

    let json: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if json.get("code").and_then(|v| v.as_i64()) != Some(0) {
        return Ok(None);
    }
    let Some(data) = json.get("data") else {
        return Ok(None);
    };
    let uid = data.get("uid").and_then(|v| v.as_i64()).unwrap_or(-1);
    let verified_name = data
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let employee_no = data
        .get("employee_no")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if uid < 1 || verified_name.is_empty() {
        return Ok(None);
    }

    let token = bind_or_create_and_issue(
        state,
        uid,
        &verified_name,
        &employee_no,
        remember_session,
        "PASSWORD",
    )
    .await?;
    Ok(Some(token))
}

async fn bind_or_create_and_issue(
    state: &AppState,
    uid: i64,
    username: &str,
    employee_no: &str,
    remember_session: bool,
    source: &str,
) -> Result<String, AppError> {
    if username.chars().count() < 2
        || username.chars().count() > 30
        || username.chars().any(|c| c.is_control())
    {
        return Err(AppError::bad("LabFlow 用户名长度须为 2 至 30 个字符"));
    }
    let safe_emp: String = employee_no.chars().take(64).collect();

    // Fast read-only probe so bcrypt::hash only runs outside transactions when user genuinely needs creation
    let likely_exists = {
        let conn = state.db.get().await?;
        conn.query_opt_c(
            "SELECT 1 FROM sys_user WHERE (labflow_user_id = $1 OR lower(user_name) = lower($2)) AND del_flag = '0' LIMIT 1",
            &[&uid, &username],
        )
        .await?
        .is_some()
    };

    let mut precomputed_hash: Option<String> = if !likely_exists {
        let random_pw = format!("{}!Aa1", Uuid::new_v4());
        let h = tokio::task::spawn_blocking(move || bcrypt::hash(random_pw, 10))
            .await
            .map_err(AppError::internal)?
            .map_err(AppError::internal)?;
        Some(h)
    } else {
        None
    };

    let mut created_new_uid: Option<i64> = None;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;

    tx.query_c(
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 74209))",
        &[&uid.to_string()],
    )
    .await?;
    tx.query_c(
        "SELECT pg_advisory_xact_lock(hashtextextended(lower($1), 37))",
        &[&username],
    )
    .await?;

    let mut existing = tx
        .query_opt_c(
            "SELECT user_id, user_name, status, labflow_user_id, COALESCE(employee_no, '') \
             FROM sys_user WHERE labflow_user_id = $1 AND del_flag = '0' FOR UPDATE",
            &[&uid],
        )
        .await?;

    if existing.is_none() {
        if let Some(row) = tx
            .query_opt_c(
                "SELECT user_id, user_name, status, labflow_user_id, COALESCE(employee_no, '') \
                 FROM sys_user WHERE lower(user_name) = lower($1) AND del_flag = '0' FOR UPDATE",
                &[&username],
            )
            .await?
        {
            let bound_uid: Option<i64> = row.get(3);
            if let Some(b) = bound_uid {
                if b != uid {
                    return Err(AppError::conflict("本地账号已绑定其他 LabFlow 身份，请联系物资管理员核对"));
                }
            }
            existing = Some(row);
        }
    }

    let (user_id, effective_username) = if let Some(row) = existing {
        let user_id: i64 = row.get(0);
        let eff_name: String = row.get(1);
        let status: String = row.get(2);
        let bound_uid: Option<i64> = row.get(3);
        let old_emp: String = row.get(4);
        if status != "0" {
            return Err(AppError::forbidden("账号已被停用，请联系物资管理员"));
        }
        if bound_uid.is_none() {
            if user_id == 1 || eff_name.eq_ignore_ascii_case("admin") {
                return Err(AppError::forbidden("禁止通过 SSO 自动绑定本地管理员账号，请使用本地密码登录"));
            }
            let is_local_admin: bool = tx
                .query_one_c(
                    "SELECT EXISTS(SELECT 1 FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
                     WHERE ur.user_id = $1 AND r.role_key = 'admin' AND r.del_flag = '0')",
                    &[&user_id],
                )
                .await?
                .get(0);
            if is_local_admin {
                return Err(AppError::forbidden("禁止通过 SSO 自动绑定本地管理员账号，请使用本地密码登录"));
            }
        }
        if bound_uid.is_none() || (!safe_emp.is_empty() && safe_emp != old_emp) {
            tx.execute_c(
                "UPDATE sys_user SET labflow_user_id = $1, employee_no = coalesce(nullif($2, ''), employee_no), \
                 update_by = 'labflow-sso', update_time = now() WHERE user_id = $3",
                &[&uid, &safe_emp, &user_id],
            )
            .await?;
        }
        (user_id, eff_name)
    } else {
        let dept_id: i64 = tx
            .query_opt_c(
                "SELECT dept_id FROM sys_dept WHERE del_flag = '0' AND status = '0' ORDER BY dept_id LIMIT 1",
                &[],
            )
            .await?
            .map(|r| r.get(0))
            .unwrap_or(100);
        let role_id: i64 = tx
            .query_opt_c(
                "SELECT role_id FROM sys_role WHERE role_key = 'INVENTORY_VIEWER' AND del_flag = '0' AND status = '0' LIMIT 1",
                &[],
            )
            .await?
            .map(|r| r.get(0))
            .ok_or_else(|| AppError::internal("系统缺少默认只读角色 INVENTORY_VIEWER"))?;

        // Race fallback: if the row disappeared between fast probe and tx, compute hash off-thread after rollback
        let hash = if let Some(h) = precomputed_hash.take() {
            h
        } else {
            let random_pw = format!("{}!Aa1", Uuid::new_v4());
            tokio::task::spawn_blocking(move || bcrypt::hash(random_pw, 10))
                .await
                .map_err(AppError::internal)?
                .map_err(AppError::internal)?
        };
        let emp_param: Option<&str> = if safe_emp.is_empty() { None } else { Some(&safe_emp) };
        let new_uid: i64 = tx
            .query_one_c(
                "INSERT INTO sys_user(dept_id, user_name, nick_name, password, status, pwd_update_date, labflow_user_id, employee_no, create_by, create_time) \
                 VALUES ($1, $2, $2, $3, '0', now(), $4, $5, 'labflow-sso', now()) RETURNING user_id",
                &[&dept_id, &username, &hash, &uid, &emp_param],
            )
            .await?
            .get(0);
        tx.execute_c(
            "INSERT INTO sys_user_role(user_id, role_id) VALUES ($1, $2)",
            &[&new_uid, &role_id],
        )
        .await?;
        let detail = format!("LabFlow {source} 首次登录自动建档（uid={uid}，默认角色=INVENTORY_VIEWER）");
        tx.execute_c(
            "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
             VALUES ('CREATE', 'users', $1, $2, $3, $4)",
            &[&new_uid.to_string(), &new_uid, &username, &detail],
        )
        .await?;
        created_new_uid = Some(new_uid);
        (new_uid, username.to_string())
    };

    // Merge login_ip/login_date update + login log into the same transaction
    let _ = tx
        .execute_c(
            "UPDATE sys_user SET login_ip = '127.0.0.1', login_date = now() WHERE user_id = $1",
            &[&user_id],
        )
        .await;
    let login_msg = format!("登录成功 (LabFlow {source})");
    let _ = tx
        .execute_c(
            "INSERT INTO sys_logininfor(user_name, ipaddr, login_location, status, msg, login_time) \
             VALUES ($1, '127.0.0.1', '内网IP', '0', $2, now())",
            &[&effective_username, &login_msg],
        )
        .await;

    tx.commit().await?;

    if let Some(nuid) = created_new_uid {
        state.read_cache.invalidate_user_perms(nuid);
    }
    state.cache.clear_pwd_error(username);
    state.cache.clear_pwd_error(&effective_username);

    issue_session(state, &conn, user_id, remember_session).await
}

pub async fn get_sso_config(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let cfg = resolve_sso_config_cached(&state).await;
    Ok(ajax_ok(to_config_view(&cfg)))
}

pub async fn update_sso_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<SsoConfigInput>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let normalized_url = validate_base_url(body.labflow_base_url.as_deref().unwrap_or(""))?;
    let op_name = auth.username().to_string();
    let op_uid = auth.user_id();
    let new_secret = body.sso_secret.unwrap_or_default().trim().to_string();
    let enabled = body.enabled;
    let clear_secret = body.clear_secret;

    let conn = state.db.get().await?;
    let current = resolve_sso_config(&state.config, &conn).await;
    let (final_secret, secret_changed) = if clear_secret {
        (String::new(), !current.secret.is_empty())
    } else if !new_secret.is_empty() {
        let len = new_secret.chars().count();
        if len < 16 || len > 256 || new_secret.chars().any(|c| c.is_control()) {
            return Err(AppError::bad("共享密钥长度须为 16 至 256 个字符，且不能包含控制字符"));
        }
        let changed = new_secret != current.secret;
        (new_secret, changed)
    } else {
        (current.secret.clone(), false)
    };

    if enabled && final_secret.len() < 16 {
        return Err(AppError::bad("启用 LabFlow SSO 接入前，请先配置至少 16 位的共享密钥"));
    }

    conn.execute_c(
        "INSERT INTO lab_sso_config (id, enabled, labflow_base_url, sso_secret, updated_by, updated_at) \
         VALUES (1, $1, $2, $3, $4, now()) \
         ON CONFLICT (id) DO UPDATE SET enabled = EXCLUDED.enabled, labflow_base_url = EXCLUDED.labflow_base_url, \
         sso_secret = EXCLUDED.sso_secret, updated_by = EXCLUDED.updated_by, updated_at = now()",
        &[&enabled, &normalized_url, &final_secret, &op_name],
    )
    .await?;

    let detail = format!(
        "更新 LabFlow SSO 接入配置（enabled={}, baseUrl={}{}）",
        enabled,
        normalized_url,
        if secret_changed { ", 已更新共享密钥" } else { "" }
    );
    let _ = audit_event(&conn, "UPDATE", "sso_config", "1", op_uid, &op_name, &detail).await;
    let updated = resolve_sso_config(&state.config, &conn).await;
    drop(conn);
    state.read_cache.invalidate_sso_config();
    state.read_cache.put_sso_config(updated.clone());

    Ok(ajax_ok(to_config_view(&updated)))
}

pub async fn test_sso_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<SsoTestInput>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let current = resolve_sso_config_cached(&state).await;
    let target_url = match body.labflow_base_url.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => validate_base_url(s)?,
        _ => current.base_url.clone(),
    };
    let secret = match body.sso_secret.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ if target_url == current.base_url => current.secret.clone(),
        _ => return Err(AppError::bad("修改 LabFlow 地址测试连通性时，请显式填写共享密钥")),
    };
    if secret.len() < 16 {
        return Err(AppError::bad("请先填写或保存至少 16 位的共享密钥后再测试连通性"));
    }

    let endpoint = format!("{target_url}/api/internal/auth/verify");
    let res = state
        .http
        .post(&endpoint)
        .header("X-LabFlow-Internal-Auth", &secret)
        .json(&json!({}))
        .send()
        .await;

    let payload = match res {
        Ok(r) => {
            let status = r.status().as_u16();
            if status == 403 {
                json!({
                    "baseUrl": target_url,
                    "reachable": true,
                    "httpStatus": status,
                    "secretAccepted": false,
                    "message": "已连通 LabFlow 地址，但内部认证请求头被拒绝（HTTP 403），请核对双方共享密钥是否一致"
                })
            } else if matches!(status, 200 | 400 | 401 | 422) {
                json!({
                    "baseUrl": target_url,
                    "reachable": true,
                    "httpStatus": status,
                    "secretAccepted": true,
                    "message": format!("连通正常，LabFlow 内部认证接口已响应（HTTP {status}）")
                })
            } else {
                json!({
                    "baseUrl": target_url,
                    "reachable": true,
                    "httpStatus": status,
                    "secretAccepted": false,
                    "message": format!("已连通目标主机，但接口返回异常状态码 HTTP {status}，请确认地址是否为 LabFlow 后端根地址")
                })
            }
        }
        Err(err) => json!({
            "baseUrl": target_url,
            "reachable": false,
            "secretAccepted": false,
            "message": format!("无法连接到 {target_url}：{err}")
        }),
    };

    Ok(ajax_ok(payload))
}
