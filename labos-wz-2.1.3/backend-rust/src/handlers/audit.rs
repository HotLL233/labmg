use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    pub entity: Option<String>,
    pub entity_id: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

pub async fn list_events(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let entity = q.entity.unwrap_or_default();
    let entity_id = q.entity_id.unwrap_or_default();

    let result = state
        .db
        .run(move |conn| {
            let total: i64 = conn
                .query_one(
                    "SELECT count(*) FROM lab_audit_event \
                     WHERE ($1 = '' OR entity = $1) AND ($2 = '' OR entity_id = $2)",
                    &[&entity, &entity_id],
                )?
                .get(0);

            let rows = conn.query(
                "SELECT id, action, entity, entity_id, user_id, display_name, detail, created_at \
                 FROM lab_audit_event \
                 WHERE ($1 = '' OR entity = $1) AND ($2 = '' OR entity_id = $2) \
                 ORDER BY created_at DESC, id DESC LIMIT $3 OFFSET $4",
                &[&entity, &entity_id, &page_size, &offset],
            )?;

            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let dt: DateTime<Utc> = r.get(7);
                    json!({
                        "id": r.get::<_, i64>(0),
                        "action": r.get::<_, String>(1),
                        "entity": r.get::<_, String>(2),
                        "entity_id": r.get::<_, String>(3),
                        "user_id": r.get::<_, i64>(4),
                        "display_name": r.get::<_, String>(5),
                        "detail": r.get::<_, String>(6),
                        "created_at": dt.to_rfc3339(),
                    })
                })
                .collect();

            Ok(json!({
                "items": items,
                "total": total,
                "page": page,
                "pageSize": page_size,
            }))
        })
        .await?;

    Ok(ajax_ok(result))
}

pub async fn list_operations(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let result = state
        .db
        .run(move |conn| {
            let total: i64 = conn.query_one("SELECT count(*) FROM lab_audit_event", &[])?.get(0);
            let rows = conn.query(
                "SELECT e.id, e.created_at, COALESCE(u.user_name, e.display_name, ''), e.action, e.entity, e.entity_id, e.detail \
                 FROM lab_audit_event e LEFT JOIN sys_user u ON u.user_id = e.user_id \
                 ORDER BY e.created_at DESC, e.id DESC LIMIT $1 OFFSET $2",
                &[&page_size, &offset],
            )?;
            let items: Vec<Value> = rows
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
                    json!({
                        "id": r.get::<_, i64>(0),
                        "created_at": dt.format("%Y-%m-%d %H:%M:%S").to_string(),
                        "username": r.get::<_, String>(2),
                        "title": title,
                        "method": method,
                        "path": format!("/{entity}/{entity_id}"),
                        "status": 0
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": page_size }))
        })
        .await?;
    Ok(ajax_ok(result))
}

pub async fn list_logins(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["audit:read"])?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let offset = (page - 1) * page_size;
    let result = state
        .db
        .run(move |conn| {
            let total: i64 = conn.query_one("SELECT count(*) FROM sys_logininfor", &[])?.get(0);
            let rows = conn.query(
                "SELECT info_id, COALESCE(user_name, ''), COALESCE(ipaddr, ''), COALESCE(status, '0'), COALESCE(msg, ''), COALESCE(login_time::text, '') \
                 FROM sys_logininfor ORDER BY info_id DESC LIMIT $1 OFFSET $2",
                &[&page_size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "user_name": r.get::<_, String>(1),
                        "ipaddr": r.get::<_, String>(2),
                        "status": r.get::<_, String>(3),
                        "msg": r.get::<_, String>(4),
                        "login_time": r.get::<_, String>(5),
                    })
                })
                .collect();
            Ok(json!({
                "items": items,
                "total": total,
                "page": page,
                "pageSize": page_size,
            }))
        })
        .await?;
    Ok(ajax_ok(result))
}
