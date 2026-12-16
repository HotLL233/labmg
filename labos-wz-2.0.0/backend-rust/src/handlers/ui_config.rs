use crate::auth::AuthUser;
use crate::error::{ajax_empty, ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};

fn table_for(panel: &str) -> Result<&'static str, AppError> {
    match panel {
        "nav" => Ok("lab_ui_nav"),
        "dashboard" => Ok("lab_dashboard"),
        _ => Err(AppError::not_found("配置面板不存在")),
    }
}

pub async fn list_nav(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    list_panel(State(state), auth, Path("nav".into())).await
}

pub async fn list_dashboard(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    list_panel(State(state), auth, Path("dashboard".into())).await
}

pub async fn list_panel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(panel): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&[
        "materials:basic",
        "materials:read",
        "materials:stock:view",
        "records:read",
        "dashboard:read",
        "permissions:read",
        "audit:read",
        "trash:read",
        "backup:read",
        "backup:restore",
        "export:read",
    ])?;
    let table = table_for(&panel)?;
    let items: Vec<Value> = state
        .db
        .run(move |conn| {
            let sql = if panel == "nav" {
                format!("SELECT key, label, COALESCE(icon, ''), COALESCE(description, ''), target, sort_order, visible FROM {table} ORDER BY sort_order, key")
            } else {
                format!("SELECT key, label, ''::text AS icon, COALESCE(description, ''), target, COALESCE(kind, ''), sort_order, visible FROM {table} ORDER BY sort_order, key")
            };
            let rows = conn.query(&sql, &[])?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    let mut obj = json!({
                        "key": r.get::<_, String>(0),
                        "label": r.get::<_, String>(1),
                        "icon": r.get::<_, String>(2),
                        "description": r.get::<_, String>(3),
                        "target": r.get::<_, String>(4),
                    });
                    if panel == "nav" {
                        obj["sort_order"] = json!(r.get::<_, i32>(5));
                        obj["visible"] = json!(r.get::<_, i32>(6));
                    } else {
                        obj["kind"] = json!(r.get::<_, String>(5));
                        obj["sort_order"] = json!(r.get::<_, i32>(6));
                        obj["visible"] = json!(r.get::<_, i32>(7));
                    }
                    obj
                })
                .collect())
        })
        .await?;
    Ok(ajax_ok(Value::Array(items)))
}

pub async fn save_nav_or_dashboard(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((panel, key)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let table = table_for(&panel)?;
    let label = body
        .get("label")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("名称不能为空"))?
        .to_string();
    let desc = body.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let icon = body.get("icon").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let target = body.get("target").and_then(|v| v.as_str()).unwrap_or("materials").to_string();
    let sort_order = body.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(999) as i32;
    let visible = match body.get("visible") {
        Some(Value::Bool(b)) => if *b { 1i32 } else { 0i32 },
        Some(Value::Number(n)) => if n.as_i64() == Some(1) { 1i32 } else { 0i32 },
        _ => 1i32,
    };

    let result = state
        .db
        .run(move |conn| {
            if panel == "nav" {
                conn.execute(
                    &format!(
                        "INSERT INTO {table}(key, label, icon, description, target, sort_order, visible) \
                         VALUES($1, $2, $3, $4, $5, $6, $7) \
                         ON CONFLICT (key) DO UPDATE SET label=$2, icon=$3, description=$4, target=$5, sort_order=$6, visible=$7"
                    ),
                    &[&key, &label, &icon, &desc, &target, &sort_order, &visible],
                )?;
                Ok(json!({
                    "key": key, "label": label, "icon": icon, "description": desc,
                    "target": target, "sort_order": sort_order, "visible": visible
                }))
            } else {
                let affected = conn.execute(
                    &format!(
                        "UPDATE {table} SET label=$1, description=$2, sort_order=$3, visible=$4 WHERE key=$5"
                    ),
                    &[&label, &desc, &sort_order, &visible, &key],
                )?;
                if affected == 0 {
                    return Err(AppError::not_found("配置项不存在"));
                }
                let r = conn.query_one(
                    &format!("SELECT key, label, COALESCE(description,''), target, COALESCE(kind,''), sort_order, visible FROM {table} WHERE key=$1"),
                    &[&key],
                )?;
                Ok(json!({
                    "key": r.get::<_, String>(0), "label": r.get::<_, String>(1), "icon": "",
                    "description": r.get::<_, String>(2), "target": r.get::<_, String>(3), "kind": r.get::<_, String>(4),
                    "sort_order": r.get::<_, i32>(5), "visible": r.get::<_, i32>(6)
                }))
            }
        })
        .await?;
    Ok(ajax_ok(result))
}

pub async fn add_nav(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let key = body
        .get("key")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'))
        .ok_or_else(|| AppError::bad("菜单标识无效"))?;
    save_nav_or_dashboard(State(state), auth, Path(("nav".into(), key)), Json(body)).await
}

pub async fn delete_nav(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if matches!(key.as_str(), "dashboard" | "permissions" | "people" | "trash" | "datahub") {
        return Err(AppError::bad("系统保留导航不可删除"));
    }
    state
        .db
        .run(move |conn| {
            conn.execute("DELETE FROM lab_ui_nav WHERE key = $1", &[&key])?;
            Ok(())
        })
        .await?;
    Ok(ajax_empty())
}

pub async fn reset_panel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(panel): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let table = table_for(&panel)?;
    let p_clone = panel.clone();
    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.execute(&format!("DELETE FROM {table}"), &[])?;
            tx.execute(&format!("INSERT INTO {table} SELECT * FROM {table}_defaults"), &[])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    list_panel(State(state), auth, Path(p_clone)).await
}
