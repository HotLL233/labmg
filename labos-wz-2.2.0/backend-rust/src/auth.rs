use crate::cache::{now_epoch_secs, CachedSession};
use crate::db::PgCached;
use crate::error::AppError;
use crate::state::AppState;
use axum::{
    async_trait,
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use jsonwebtoken::{decode, encode, Header};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    login_user_key: String,
    exp: usize,
}

#[derive(Clone, Debug)]
pub struct AuthUser(pub Arc<CachedSession>);

impl AuthUser {
    pub fn user_id(&self) -> i64 {
        self.0.user_id
    }

    pub fn dept_id(&self) -> Option<i64> {
        self.0.dept_id
    }

    pub fn username(&self) -> &str {
        &self.0.username
    }

    pub fn is_admin(&self) -> bool {
        self.0.user_id == 1 || self.0.roles.contains("admin")
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.is_admin() || self.0.roles.contains(role)
    }

    pub fn has_permi(&self, perm: &str) -> bool {
        if self.is_admin() || self.0.permissions.contains("*:*:*") {
            return true;
        }
        self.0.permissions.contains(perm)
    }

    pub fn has_any_permi(&self, perms: &[&str]) -> bool {
        if self.is_admin() || self.0.permissions.contains("*:*:*") {
            return true;
        }
        perms.iter().any(|p| self.0.permissions.contains(*p))
    }

    pub fn require_admin(&self) -> Result<(), AppError> {
        if self.is_admin() {
            Ok(())
        } else {
            Err(AppError::forbidden("没有权限，仅系统管理员可操作"))
        }
    }

    pub fn require_any_permi(&self, perms: &[&str]) -> Result<(), AppError> {
        if self.has_any_permi(perms) {
            Ok(())
        } else {
            Err(AppError::forbidden("没有操作权限"))
        }
    }
}

#[async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let header_val = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let token = header_val
            .strip_prefix("Bearer ")
            .unwrap_or(header_val)
            .trim();
        if token.is_empty() {
            return Err(AppError::unauthorized("未登录或会话已过期"));
        }

        let decoded = decode::<Claims>(token, &state.jwt_decoding_key, &state.jwt_validation)
            .map_err(|_| AppError::unauthorized("登录状态已失效，请重新登录"))?;

        let mut session = state
            .cache
            .get_session(&decoded.claims.login_user_key)
            .ok_or_else(|| AppError::unauthorized("登录已过期，请重新登录"))?;

        let rp = load_roles_and_perms_cached(state, session.user_id).await?;
        if rp.0 != session.roles || rp.1 != session.permissions {
            let updated = Arc::new(session.with_roles_perms(rp.0.clone(), rp.1.clone()));
            state.cache.put_session_arc(Arc::clone(&updated));
            session = updated;
        }

        Ok(AuthUser(session))
    }
}

pub async fn load_roles_and_perms_db<C: PgCached + Sync>(
    conn: &C,
    user_id: i64,
) -> Result<(HashSet<String>, HashSet<String>), tokio_postgres::Error> {
    let role_rows = conn
        .query_c(
            "SELECT r.role_id, r.role_key, r.status \
             FROM sys_user_role ur JOIN sys_role r ON r.role_id = ur.role_id \
             WHERE ur.user_id = $1 AND r.del_flag = '0'",
            &[&user_id],
        )
        .await?;

    let mut roles = HashSet::new();
    let mut perms = HashSet::new();
    let mut is_admin = user_id == 1;
    let mut active_non_admin_role_ids = Vec::new();
    let mut has_business_role = false;

    for row in &role_rows {
        let role_id: i64 = row.get(0);
        let role_key: String = row.get(1);
        let status: String = row.get(2);
        if status == "0" {
            roles.insert(role_key.clone());
            if role_key == "admin" {
                is_admin = true;
            } else {
                active_non_admin_role_ids.push(role_id);
            }
            if matches!(role_key.as_str(), "common" | "MATERIAL" | "LAB_MANAGER") {
                has_business_role = true;
            }
        }
    }

    if is_admin {
        roles.insert("admin".into());
        perms.insert("*:*:*".into());
    } else if !active_non_admin_role_ids.is_empty() {
        let perm_rows = conn
            .query_c(
                "SELECT DISTINCT m.perms \
                 FROM sys_role_menu rm JOIN sys_menu m ON m.menu_id = rm.menu_id \
                 WHERE rm.role_id = ANY($1) AND m.status = '0' AND COALESCE(m.perms, '') <> ''",
                &[&active_non_admin_role_ids],
            )
            .await?;
        for prow in perm_rows {
            let p: String = prow.get(0);
            for part in p.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    perms.insert(trimmed.to_string());
                }
            }
        }
    }

    if is_admin || has_business_role {
        perms.insert("materials:basic".into());
    }

    Ok((roles, perms))
}

pub async fn load_roles_and_perms_cached(
    state: &AppState,
    user_id: i64,
) -> Result<Arc<(HashSet<String>, HashSet<String>)>, AppError> {
    if let Some(hit) = state.read_cache.get_role_perms(user_id) {
        return Ok(hit);
    }
    let conn = state.db.get().await?;
    let (roles, perms) = load_roles_and_perms_db(&conn, user_id).await?;
    drop(conn);
    Ok(state.read_cache.put_role_perms(user_id, roles, perms))
}

pub async fn issue_session<C: PgCached + Sync>(
    state: &AppState,
    conn: &C,
    user_id: i64,
    remember_session: bool,
) -> Result<String, AppError> {
    let row = conn
        .query_opt_c(
            "SELECT user_id, dept_id, user_name, COALESCE(nick_name, user_name), COALESCE(email, ''), status \
             FROM sys_user WHERE user_id = $1 AND del_flag = '0'",
            &[&user_id],
        )
        .await?
        .ok_or_else(|| AppError::unauthorized("用户不存在"))?;

    let status: String = row.get(5);
    if status != "0" {
        return Err(AppError::forbidden("账号已被停用，请联系管理员"));
    }

    let dept_id: Option<i64> = row.get(1);
    let username: String = row.get(2);
    let nick_name: String = row.get(3);
    let email: String = row.get(4);
    let (roles, permissions) = match state.read_cache.get_role_perms(user_id) {
        Some(arc) => (arc.0.clone(), arc.1.clone()),
        None => {
            let (r, p) = load_roles_and_perms_db(conn, user_id).await?;
            state.read_cache.put_role_perms(user_id, r.clone(), p.clone());
            (r, p)
        }
    };

    let token_id = Uuid::new_v4().to_string();
    let ttl_secs: u64 = if remember_session {
        7 * 24 * 3600
    } else {
        (state.config.token_expire_minutes as u64) * 60
    };
    let now = now_epoch_secs();
    let session = CachedSession::new(
        token_id.clone(),
        user_id,
        dept_id,
        username,
        nick_name,
        email,
        roles,
        permissions,
        if remember_session {
            Some(now + 7 * 24 * 3600)
        } else {
            None
        },
        now + ttl_secs,
    );
    state.cache.put_session(session);

    let exp = (chrono::Utc::now().timestamp() + 7 * 24 * 3600) as usize;
    let claims = Claims {
        login_user_key: token_id,
        exp,
    };
    let jwt = encode(&Header::default(), &claims, &state.jwt_encoding_key)
        .map_err(AppError::internal)?;

    Ok(jwt)
}

pub fn extract_token_id(state: &AppState, parts_auth: &str) -> Option<String> {
    let token = parts_auth.strip_prefix("Bearer ").unwrap_or(parts_auth).trim();
    if token.is_empty() {
        return None;
    }
    decode::<Claims>(token, &state.jwt_decoding_key, &state.jwt_validation_no_exp)
        .ok()
        .map(|d| d.claims.login_user_key)
}
