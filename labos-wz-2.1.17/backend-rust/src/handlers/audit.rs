use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok_typed, AjaxOk, AppError};
use crate::state::AppState;
use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    pub entity: Option<String>,
    pub entity_id: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedOut<T: Serialize> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Serialize)]
pub struct AuditEventItem {
    pub id: i64,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub user_id: i64,
    pub display_name: String,
    pub detail: String,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct OperationItem {
    pub id: i64,
    pub created_at: String,
    pub username: String,
    pub title: String,
    pub method: &'static str,
    pub path: String,
    pub status: i32,
}

#[derive(Serialize)]
pub struct LoginLogItem {
    pub id: i64,
    pub user_name: String,
    pub ipaddr: String,
    pub status: String,
    pub msg: String,
    pub login_time: String,
}

pub async fn list_events(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<AjaxOk<PagedOut<AuditEventItem>>>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let entity = q.entity.unwrap_or_default();
    let entity_id = q.entity_id.unwrap_or_default();

    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c(
            "SELECT count(*) FROM lab_audit_event \
             WHERE ($1 = '' OR entity = $1) AND ($2 = '' OR entity_id = $2)",
            &[&entity, &entity_id],
        )
        .await?
        .get(0);

    let rows = conn
        .query_c(
            "SELECT id, action, entity, entity_id, user_id, display_name, detail, created_at \
             FROM lab_audit_event \
             WHERE ($1 = '' OR entity = $1) AND ($2 = '' OR entity_id = $2) \
             ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4",
            &[&entity, &entity_id, &page_size, &offset],
        )
        .await?;

    let items = rows
        .into_iter()
        .map(|r| {
            let dt: DateTime<Utc> = r.get(7);
            AuditEventItem {
                id: r.get(0),
                action: r.get(1),
                entity: r.get(2),
                entity_id: r.get(3),
                user_id: r.get(4),
                display_name: r.get(5),
                detail: r.get(6),
                created_at: dt.to_rfc3339(),
            }
        })
        .collect();

    Ok(ajax_ok_typed(PagedOut {
        items,
        total,
        page,
        page_size,
    }))
}

pub async fn list_operations(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<AjaxOk<PagedOut<OperationItem>>>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;

    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c("SELECT count(*) FROM lab_audit_event", &[])
        .await?
        .get(0);
    let rows = conn
        .query_c(
            "SELECT e.id, e.created_at, COALESCE(u.user_name, e.display_name, ''), e.action, e.entity, e.entity_id, e.detail \
             FROM lab_audit_event e LEFT JOIN sys_user u ON u.user_id = e.user_id \
             ORDER BY e.created_at DESC, e.id DESC LIMIT $1 OFFSET $2",
            &[&page_size, &offset],
        )
        .await?;
    let items = rows
        .into_iter()
        .map(|r| {
            let dt: DateTime<Utc> = r.get(1);
            let action: String = r.get(3);
            let entity: String = r.get(4);
            let entity_id: String = r.get(5);
            let detail: String = r.get(6);
            let title = if detail.is_empty() { format!("{action} {entity}") } else { detail };
            let method = match action.as_str() {
                "DELETE" | "PURGE" => "DELETE",
                "UPDATE" => "PUT",
                _ => "POST",
            };
            OperationItem {
                id: r.get(0),
                created_at: dt.format("%Y-%m-%d %H:%M:%S").to_string(),
                username: r.get(2),
                title,
                method,
                path: format!("/{entity}/{entity_id}"),
                status: 0,
            }
        })
        .collect();
    Ok(ajax_ok_typed(PagedOut {
        items,
        total,
        page,
        page_size,
    }))
}

pub async fn list_logins(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<AjaxOk<PagedOut<LoginLogItem>>>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;

    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c("SELECT count(*) FROM sys_logininfor", &[])
        .await?
        .get(0);
    let rows = conn
        .query_c(
            "SELECT info_id, COALESCE(user_name, ''), COALESCE(ipaddr, ''), COALESCE(status, '0'), COALESCE(msg, ''), COALESCE(login_time::text, '') \
             FROM sys_logininfor ORDER BY info_id DESC LIMIT $1 OFFSET $2",
            &[&page_size, &offset],
        )
        .await?;
    let items = rows
        .into_iter()
        .map(|r| LoginLogItem {
            id: r.get(0),
            user_name: r.get(1),
            ipaddr: r.get(2),
            status: r.get(3),
            msg: r.get(4),
            login_time: r.get(5),
        })
        .collect();
    Ok(ajax_ok_typed(PagedOut {
        items,
        total,
        page,
        page_size,
    }))
}
