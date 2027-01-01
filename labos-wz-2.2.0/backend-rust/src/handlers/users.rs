use crate::auth::AuthUser;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_empty, ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const ASSIGNABLE_ROLES: &[&str] = &["LAB_MANAGER", "MATERIAL", "COMMON", "INVENTORY_VIEWER"];

#[derive(Deserialize)]
pub struct PasswordChangeBody {
    #[serde(rename = "oldPassword")]
    pub old_password: Option<String>,
    #[serde(rename = "newPassword")]
    pub new_password: Option<String>,
}

fn valid_password(pw: &str) -> bool {
    let char_len = pw.chars().count();
    !pw.trim().is_empty() && char_len >= 5 && char_len <= 64 && pw.len() <= 72
}

fn user_view(id: i64, username: &str, nick: &str, status: &str, roles: &[String]) -> Value {
    json!({
        "id": id,
        "username": username,
        "display_name": nick,
        "role": roles.join(","),
        "roles": roles,
        "active": status == "0",
        "status": status,
    })
}

pub async fn list_users(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    let urows = conn
        .query_c(
            "SELECT user_id, user_name, COALESCE(nick_name, user_name), status \
             FROM sys_user WHERE del_flag = '0' ORDER BY user_id",
            &[],
        )
        .await?;
    let rrows = conn
        .query_c(
            "SELECT ur.user_id, r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
             WHERE r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
            &[],
        )
        .await?;
    drop(conn);

    let mut by_uid: HashMap<i64, Vec<String>> = HashMap::new();
    for rr in rrows {
        by_uid.entry(rr.get(0)).or_default().push(rr.get(1));
    }
    let list: Vec<Value> = urows
        .into_iter()
        .map(|u| {
            let uid: i64 = u.get(0);
            let roles = by_uid.get(&uid).cloned().unwrap_or_default();
            user_view(
                uid,
                &u.get::<_, String>(1),
                &u.get::<_, String>(2),
                &u.get::<_, String>(3),
                &roles,
            )
        })
        .collect();
    Ok(ajax_ok(Value::Array(list)))
}

pub async fn add_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    save_user(state, auth, None, body).await
}

pub async fn update_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    save_user(state, auth, Some(id), body).await
}

async fn save_user(
    state: AppState,
    auth: AuthUser,
    target_id: Option<i64>,
    body: Value,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if let Some(id) = target_id {
        if id == 1 || id == auth.user_id() {
            return Err(AppError::forbidden("不允许在此修改系统管理员或当前账号"));
        }
    }

    let username = body
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if username.chars().count() < 2
        || username.chars().count() > 30
        || username.chars().any(|c| c.is_control())
    {
        return Err(AppError::bad("登录账号须为2至30字符"));
    }

    let pw = body.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let need_hash = target_id.is_none() || !pw.is_empty();
    if need_hash && !valid_password(&pw) {
        return Err(AppError::bad("密码须为5至64字符且UTF-8不超过72字节"));
    }

    // Pre-compute bcrypt hash OUTSIDE DB transaction, locks, and Tokio worker threads
    let precomputed_hash: Option<String> = if need_hash {
        let pw_clone = pw.clone();
        let h = tokio::task::spawn_blocking(move || bcrypt::hash(&pw_clone, 10))
            .await
            .map_err(AppError::internal)?
            .map_err(AppError::internal)?;
        Some(h)
    } else {
        None
    };

    let actor_uid = auth.user_id();
    let actor_dept = auth.dept_id().unwrap_or(100);
    let actor_name = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    tx.query_c(
        "SELECT pg_advisory_xact_lock(hashtextextended(lower($1), 29))",
        &[&username],
    )
    .await?;

    let found = tx
        .query_opt_c(
            "SELECT user_id, user_name, COALESCE(nick_name, user_name), status \
             FROM sys_user WHERE lower(user_name) = lower($1) AND del_flag = '0' FOR UPDATE",
            &[&username],
        )
        .await?;

    if let Some(id) = target_id {
        match &found {
            Some(r) if r.get::<_, i64>(0) == id && r.get::<_, String>(1) == username => {}
            _ => return Err(AppError::bad("账号不存在或不允许改名")),
        }
    } else if found.is_some() {
        return Err(AppError::bad("登录账号已存在"));
    }

    let default_nick = found
        .as_ref()
        .map(|r| r.get::<_, String>(2))
        .unwrap_or_else(|| username.clone());
    let nick = body
        .get("display_name")
        .and_then(|v| v.as_str())
        .unwrap_or(&default_nick)
        .trim()
        .to_string();
    if nick.is_empty() || nick.chars().count() > 30 {
        return Err(AppError::bad("人员姓名须为1至30字符"));
    }

    let status = if let Some(active) = body.get("active").and_then(|v| v.as_bool()) {
        if active { "0".to_string() } else { "1".to_string() }
    } else {
        found
            .as_ref()
            .map(|r| r.get::<_, String>(3))
            .unwrap_or_else(|| "0".to_string())
    };

    let mut role_ids = Vec::new();
    let has_roles = body.get("roles").map(|v| !v.is_null()).unwrap_or(false);
    let has_role = body.get("role").map(|v| !v.is_null()).unwrap_or(false);
    if target_id.is_none() || has_roles || has_role {
        let mut keys: Vec<String> = if let Some(Value::Array(arr)) = body.get("roles") {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_ascii_uppercase()))
                .collect()
        } else if let Some(Value::String(s)) = body.get("role") {
            s.split(|c: char| matches!(c, ',' | '，' | '、' | ';' | '；') || c.is_whitespace())
                .filter(|x| !x.is_empty())
                .map(|x| x.to_ascii_uppercase())
                .collect()
        } else {
            vec!["COMMON".to_string()]
        };

        let mut seen = HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        if keys.is_empty() {
            return Err(AppError::bad("请至少选择一个业务角色"));
        }
        for k in &keys {
            if !ASSIGNABLE_ROLES.contains(&k.as_str()) {
                return Err(AppError::bad("请选择有效的业务角色"));
            }
            let rid: i64 = tx
                .query_opt_c(
                    "SELECT role_id FROM sys_role WHERE upper(role_key) = $1 AND del_flag = '0' AND status = '0'",
                    &[k],
                )
                .await?
                .map(|r| r.get(0))
                .ok_or_else(|| AppError::bad("角色不存在或已停用"))?;
            role_ids.push(rid);
        }
    }

    let uid = if let Some(id) = target_id {
        tx.execute_c(
            "UPDATE sys_user SET nick_name = $1, status = $2, update_by = $3, update_time = now() WHERE user_id = $4",
            &[&nick, &status, &actor_name, &id],
        )
        .await?;
        if let Some(ref hash) = precomputed_hash {
            tx.execute_c(
                "UPDATE sys_user SET password = $1, pwd_update_date = now() WHERE user_id = $2",
                &[hash, &id],
            )
            .await?;
        }
        id
    } else {
        let hash = precomputed_hash.as_deref().unwrap_or("");
        tx.query_one_c(
            "INSERT INTO sys_user(dept_id, user_name, nick_name, password, status, pwd_update_date, create_by, create_time) \
             VALUES ($1, $2, $3, $4, $5, now(), $6, now()) RETURNING user_id",
            &[&actor_dept, &username, &nick, &hash, &status, &actor_name],
        )
        .await?
        .get(0)
    };

    if !role_ids.is_empty() {
        if target_id.is_some() {
            tx.execute_c("DELETE FROM sys_user_role WHERE user_id = $1", &[&uid])
                .await?;
        }
        for rid in &role_ids {
            tx.execute_c(
                "INSERT INTO sys_user_role(user_id, role_id) VALUES ($1, $2)",
                &[&uid, rid],
            )
            .await?;
        }
    }

    let role_keys: Vec<String> = tx
        .query_c(
            "SELECT r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
             WHERE ur.user_id = $1 AND r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
            &[&uid],
        )
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();

    let detail = format!(
        "{}；状态={}{}",
        username,
        if status == "0" { "启用" } else { "停用" },
        if !role_keys.is_empty() {
            format!("；角色={}", role_keys.join("、"))
        } else {
            String::new()
        }
    );
    let action = if target_id.is_none() { "CREATE" } else { "UPDATE" };
    tx.execute_c(
        "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
         VALUES ($1, 'users', $2, $3, $4, $5)",
        &[&action, &uid.to_string(), &actor_uid, &actor_name, &detail],
    )
    .await?;

    tx.commit().await?;
    drop(conn);

    state.read_cache.invalidate_user_perms(uid);
    if target_id.is_some() && (!pw.is_empty() || status != "0" || !role_ids.is_empty()) {
        state.cache.revoke_user_sessions(&[uid]);
    }
    Ok(ajax_ok(user_view(uid, &username, &nick, &status, &role_keys)))
}

pub async fn delete_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if id == 1 || id == auth.user_id() {
        return Err(AppError::forbidden("不允许删除系统管理员或当前账号"));
    }
    let actor_uid = auth.user_id();
    let actor_name = auth.username().to_string();
    let conn = state.db.get().await?;
    let affected = conn
        .execute_c(
            "UPDATE sys_user SET del_flag = '2', status = '1', update_by = $1, update_time = now() \
             WHERE user_id = $2 AND del_flag = '0'",
            &[&actor_name, &id],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("账号不存在"));
    }
    let _ = audit_event(
        &conn,
        "DELETE",
        "users",
        &id.to_string(),
        actor_uid,
        &actor_name,
        &format!("删除账号 #{id}"),
    )
    .await;
    drop(conn);
    state.read_cache.invalidate_user_perms(id);
    state.cache.revoke_user_sessions(&[id]);
    Ok(ajax_ok(json!({ "deleted": true })))
}

pub async fn change_own_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<PasswordChangeBody>,
) -> Result<Json<Value>, AppError> {
    let old_pw = body.old_password.unwrap_or_default();
    let new_pw = body.new_password.unwrap_or_default();
    if old_pw.is_empty() || !valid_password(&new_pw) {
        return Err(AppError::bad("新密码须为5至64字符且UTF-8不超过72字节"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    // Fetch hash and immediately release DB connection before bcrypt work
    let current_hash: String = {
        let conn = state.db.get().await?;
        conn.query_one_c("SELECT password FROM sys_user WHERE user_id = $1", &[&uid])
            .await?
            .get(0)
    };

    let new_hash = tokio::task::spawn_blocking(move || -> Result<String, AppError> {
        if !bcrypt::verify(&old_pw, &current_hash).unwrap_or(false) {
            return Err(AppError::bad("原密码不正确"));
        }
        bcrypt::hash(&new_pw, 10).map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)??;

    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE sys_user SET password = $1, pwd_update_date = now(), update_by = $2, update_time = now() WHERE user_id = $3",
        &[&new_hash, &uname, &uid],
    )
    .await?;
    let _ = audit_event(&conn, "UPDATE", "users", &uid.to_string(), uid, &uname, "本人修改登录密码").await;
    drop(conn);
    state.cache.revoke_user_sessions(&[uid]);
    Ok(ajax_empty())
}

pub async fn export_users(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT user_id, user_name, COALESCE(nick_name, user_name), status FROM sys_user WHERE del_flag = '0' ORDER BY user_id",
            &[],
        )
        .await?;
    let rrows = conn
        .query_c(
            "SELECT ur.user_id, r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
             WHERE r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
            &[],
        )
        .await?;
    drop(conn);

    let mut by_uid: HashMap<i64, Vec<String>> = HashMap::new();
    for rr in rrows {
        by_uid.entry(rr.get(0)).or_default().push(rr.get(1));
    }
    let csv_cell = |raw: &str| -> String {
        let neutralized = if raw.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            format!("'{raw}")
        } else {
            raw.to_string()
        };
        if neutralized.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", neutralized.replace('"', "\"\""))
        } else {
            neutralized
        }
    };
    let mut out = String::from("\u{FEFF}登录账号,人员姓名,角色,状态\r\n");
    for r in rows {
        let uid: i64 = r.get(0);
        let uname: String = r.get(1);
        let nick: String = r.get(2);
        let st: String = r.get(3);
        let roles = by_uid.get(&uid).map(|v| v.join("、")).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{},{}\r\n",
            csv_cell(&uname),
            csv_cell(&nick),
            csv_cell(&roles),
            if st == "0" { "启用" } else { "停用" }
        ));
    }
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv;charset=UTF-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-users.csv\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        out,
    ))
}

pub async fn reset_user_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(target_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if target_id == 1 || target_id == auth.user_id() {
        return Err(AppError::forbidden("不允许在此重置系统管理员或当前账号密码"));
    }
    let new_pw = body
        .get("password")
        .or_else(|| body.get("newPassword"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !valid_password(&new_pw) {
        return Err(AppError::bad("新密码须为5至64字符且UTF-8不超过72字节"));
    }
    let hash = tokio::task::spawn_blocking(move || bcrypt::hash(&new_pw, 10))
        .await
        .map_err(AppError::internal)?
        .map_err(AppError::internal)?;
    let actor_uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let updated = conn
        .execute_c(
            "UPDATE sys_user SET password = $1, pwd_update_date = now(), update_by = $2, update_time = now() WHERE user_id = $3 AND del_flag = '0'",
            &[&hash, &uname, &target_id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::not_found("用户不存在"));
    }
    let _ = audit_event(
        &conn,
        "UPDATE",
        "users",
        &target_id.to_string(),
        actor_uid,
        &uname,
        &format!("重置账号 #{target_id} 登录密码"),
    )
    .await;
    drop(conn);
    state.cache.revoke_user_sessions(&[target_id]);
    Ok(ajax_empty())
}
