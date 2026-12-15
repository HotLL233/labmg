use crate::auth::AuthUser;
use crate::db::audit_event;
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

fn fetch_user_roles(conn: &mut postgres::Client, user_id: i64) -> Result<Vec<String>, postgres::Error> {
    let rows = conn.query(
        "SELECT r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
         WHERE ur.user_id = $1 AND r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
        &[&user_id],
    )?;
    Ok(rows.into_iter().map(|r| r.get(0)).collect())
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
    let list: Vec<Value> = state
        .db
        .run(move |conn| {
            let urows = conn.query(
                "SELECT user_id, user_name, COALESCE(nick_name, user_name), status \
                 FROM sys_user WHERE del_flag = '0' ORDER BY user_id",
                &[],
            )?;
            let rrows = conn.query(
                "SELECT ur.user_id, r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
                 WHERE r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
                &[],
            )?;
            let mut by_uid: HashMap<i64, Vec<String>> = HashMap::new();
            for rr in rrows {
                by_uid.entry(rr.get(0)).or_default().push(rr.get(1));
            }
            Ok(urows
                .into_iter()
                .map(|u| {
                    let uid: i64 = u.get(0);
                    let roles = by_uid.get(&uid).cloned().unwrap_or_default();
                    user_view(uid, &u.get::<_, String>(1), &u.get::<_, String>(2), &u.get::<_, String>(3), &roles)
                })
                .collect())
        })
        .await?;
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
    if (target_id.is_none() || !pw.is_empty()) && !valid_password(&pw) {
        return Err(AppError::bad("密码须为5至64字符且UTF-8不超过72字节"));
    }

    let actor_uid = auth.user_id();
    let actor_dept = auth.dept_id().unwrap_or(100);
    let actor_name = auth.username().to_string();
    let st_cache = state.cache.clone();

    let result = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.query(
                "SELECT pg_advisory_xact_lock(hashtextextended(lower($1), 29))",
                &[&username],
            )?;

            let found = tx.query_opt(
                "SELECT user_id, user_name, COALESCE(nick_name, user_name), status \
                 FROM sys_user WHERE lower(user_name) = lower($1) AND del_flag = '0' FOR UPDATE",
                &[&username],
            )?;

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
            if target_id.is_none() || body.get("roles").is_some() || body.get("role").is_some() {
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
                        .query_opt(
                            "SELECT role_id FROM sys_role WHERE upper(role_key) = $1 AND del_flag = '0' AND status = '0'",
                            &[k],
                        )?
                        .map(|r| r.get(0))
                        .ok_or_else(|| AppError::bad("角色不存在或已停用"))?;
                    role_ids.push(rid);
                }
            }

            let uid = if let Some(id) = target_id {
                tx.execute(
                    "UPDATE sys_user SET nick_name = $1, status = $2, update_by = $3, update_time = now() WHERE user_id = $4",
                    &[&nick, &status, &actor_name, &id],
                )?;
                if !pw.is_empty() {
                    let hash = bcrypt::hash(&pw, 10).map_err(AppError::internal)?;
                    tx.execute(
                        "UPDATE sys_user SET password = $1, pwd_update_date = now() WHERE user_id = $2",
                        &[&hash, &id],
                    )?;
                }
                id
            } else {
                let hash = bcrypt::hash(&pw, 10).map_err(AppError::internal)?;
                tx.query_one(
                    "INSERT INTO sys_user(dept_id, user_name, nick_name, password, status, pwd_update_date, create_by, create_time) \
                     VALUES ($1, $2, $3, $4, $5, now(), $6, now()) RETURNING user_id",
                    &[&actor_dept, &username, &nick, &hash, &status, &actor_name],
                )?
                .get(0)
            };

            if !role_ids.is_empty() {
                if target_id.is_some() {
                    tx.execute("DELETE FROM sys_user_role WHERE user_id = $1", &[&uid])?;
                }
                for rid in &role_ids {
                    tx.execute(
                        "INSERT INTO sys_user_role(user_id, role_id) VALUES ($1, $2)",
                        &[&uid, rid],
                    )?;
                }
            }

            let role_keys: Vec<String> = tx
                .query(
                    "SELECT r.role_key FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
                     WHERE ur.user_id = $1 AND r.del_flag = '0' ORDER BY r.role_sort, r.role_id",
                    &[&uid],
                )?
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
            tx.execute(
                "INSERT INTO lab_audit_event(action, entity, entity_id, user_id, display_name, detail) \
                 VALUES ($1, 'users', $2, $3, $4, $5)",
                &[&action, &uid.to_string(), &actor_uid, &actor_name, &detail],
            )?;

            tx.commit()?;
            if target_id.is_some() && (!pw.is_empty() || status != "0" || !role_ids.is_empty()) {
                st_cache.revoke_user_sessions(&[uid]);
            }
            Ok(user_view(uid, &username, &nick, &status, &role_keys))
        })
        .await?;

    Ok(ajax_ok(result))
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
    state
        .db
        .run(move |conn| {
            let affected = conn.execute(
                "UPDATE sys_user SET del_flag = '2', status = '1', update_by = $1, update_time = now() \
                 WHERE user_id = $2 AND del_flag = '0'",
                &[&actor_name, &id],
            )?;
            if affected == 0 {
                return Err(AppError::not_found("账号不存在"));
            }
            let _ = audit_event(
                conn,
                "DELETE",
                "users",
                &id.to_string(),
                actor_uid,
                &actor_name,
                &format!("删除账号 #{id}"),
            );
            Ok(())
        })
        .await?;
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
    state
        .db
        .run(move |conn| {
            let current_hash: String = conn
                .query_one("SELECT password FROM sys_user WHERE user_id = $1", &[&uid])?
                .get(0);
            if !bcrypt::verify(&old_pw, &current_hash).unwrap_or(false) {
                return Err(AppError::bad("原密码不正确"));
            }
            let new_hash = bcrypt::hash(&new_pw, 10).map_err(AppError::internal)?;
            conn.execute(
                "UPDATE sys_user SET password = $1, pwd_update_date = now(), update_by = $2, update_time = now() WHERE user_id = $3",
                &[&new_hash, &uname, &uid],
            )?;
            Ok(())
        })
        .await?;
    Ok(ajax_empty())
}

pub async fn export_users(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    auth.require_admin()?;
    let csv = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT user_id, user_name, COALESCE(nick_name, user_name), status FROM sys_user WHERE del_flag = '0' ORDER BY user_id",
                &[],
            )?;
            let mut out = String::from("\u{FEFF}登录账号,人员姓名,角色,状态\r\n");
            for r in rows {
                let uid: i64 = r.get(0);
                let uname: String = r.get(1);
                let nick: String = r.get(2);
                let st: String = r.get(3);
                let roles = fetch_user_roles(conn, uid)?;
                out.push_str(&format!(
                    "{},{},{},{}\r\n",
                    uname,
                    nick,
                    roles.join("、"),
                    if st == "0" { "启用" } else { "停用" }
                ));
            }
            Ok(out)
        })
        .await?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv;charset=UTF-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-users.csv\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        csv,
    ))
}

pub async fn reset_user_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(target_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let new_pw = body
        .get("password")
        .or_else(|| body.get("newPassword"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !valid_password(new_pw) {
        return Err(AppError::bad("新密码须为5至64字符且UTF-8不超过72字节"));
    }
    let hash = bcrypt::hash(new_pw, 10).map_err(AppError::internal)?;
    let uname = auth.username().to_string();
    state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                "UPDATE sys_user SET password = $1, pwd_update_date = now(), update_by = $2, update_time = now() WHERE user_id = $3 AND del_flag = '0'",
                &[&hash, &uname, &target_id],
            )?;
            if updated == 0 {
                return Err(AppError::not_found("用户不存在"));
            }
            Ok(())
        })
        .await?;
    Ok(ajax_empty())
}
