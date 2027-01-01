use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

pub async fn list_openings(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;
    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn.query_one("SELECT count(*) FROM lab_opening", &[])?.get(0);
            let rows = conn.query(
                "SELECT o.id, o.no, o.title, o.kind, o.status, o.version, o.created_by, u.nick_name, o.created_at::text, o.posted_at::text, \
                        to_char(o.event_date, 'YYYY-MM-DD'), o.description, \
                        (SELECT count(*) FROM lab_opening_item oi WHERE oi.opening_id = o.id)::bigint \
                 FROM lab_opening o JOIN sys_user u ON u.user_id = o.created_by ORDER BY o.id DESC LIMIT $1 OFFSET $2",
                &[&size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "no": r.get::<_, String>(1),
                        "title": r.get::<_, String>(2),
                        "kind": r.get::<_, String>(3),
                        "status": r.get::<_, String>(4),
                        "version": r.get::<_, i32>(5),
                        "createdBy": r.get::<_, i64>(6),
                        "creatorName": r.get::<_, String>(7),
                        "createdAt": r.get::<_, String>(8),
                        "postedAt": r.get::<_, Option<String>>(9),
                        "date": r.get::<_, String>(10),
                        "description": r.get::<_, String>(11),
                        "itemCount": r.get::<_, i64>(12),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn list_counts(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:stock:adjust") && auth.has_permi("materials:amount:read")) {
        return Err(AppError::forbidden("没有库存盘点权限"));
    }
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;
    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn.query_one("SELECT count(*) FROM lab_inventory_count", &[])?.get(0);
            let rows = conn.query(
                "SELECT c.id, c.title, c.status, c.version, c.created_by, u.nick_name, c.created_at::text, c.closed_at::text \
                 FROM lab_inventory_count c JOIN sys_user u ON u.user_id = c.created_by ORDER BY c.id DESC LIMIT $1 OFFSET $2",
                &[&size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let cid: i64 = r.get(0);
                    json!({
                        "id": cid,
                        "no": format!("CNT-{cid:06}"),
                        "title": r.get::<_, String>(1),
                        "status": r.get::<_, String>(2),
                        "version": r.get::<_, i32>(3),
                        "createdBy": r.get::<_, i64>(4),
                        "creatorName": r.get::<_, String>(5),
                        "createdAt": r.get::<_, String>(6),
                        "submittedAt": r.get::<_, Option<String>>(7),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn watch_warnings(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;

    let res = state
        .db
        .run(move |conn| {
            // Keep 1.1.15 DISTINCT ON(warning_key) latest action fix
            let sql = "WITH latest_action AS ( \
                    SELECT DISTINCT ON (warning_key) warning_key, action, reminder_on \
                    FROM lab_material_watch_action ORDER BY warning_key, id DESC \
                ) \
                SELECT m.id, m.code, m.name, m.specification, m.unit, s.id, s.warehouse, s.batch, s.expiry_date::text, \
                s.qty_m, t.min_stock_m, t.expiry_warning_days, \
                (t.min_stock_m IS NOT NULL AND s.qty_m < t.min_stock_m) AS low_stock, \
                (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days) AS near_expiry, \
                la.action, la.reminder_on::text \
                FROM lab_stock s \
                JOIN lab_material m ON m.id = s.material_id \
                JOIN lab_material_threshold t ON t.material_id = m.id \
                LEFT JOIN latest_action la ON la.warning_key = ('stock:' || s.id::text) \
                WHERE m.active AND s.qty_m > 0 \
                AND ((t.min_stock_m IS NOT NULL AND s.qty_m < t.min_stock_m) \
                  OR (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days)) \
                AND COALESCE(la.action, '') <> 'ignore' \
                ORDER BY s.expiry_date ASC NULLS LAST, s.id DESC LIMIT $1 OFFSET $2";
            let rows = conn.query(sql, &[&size, &offset])?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let sid: i64 = r.get(5);
                    let low: bool = r.get(12);
                    let near: bool = r.get(13);
                    json!({
                        "id": format!("stock:{sid}"),
                        "kind": if low { "low" } else if near { "expiry" } else { "idle" },
                        "catalogId": r.get::<_, i64>(0),
                        "code": r.get::<_, String>(1),
                        "name": r.get::<_, String>(2),
                        "spec": r.get::<_, String>(3),
                        "unit": r.get::<_, String>(4),
                        "stockId": sid,
                        "warehouse": r.get::<_, String>(6),
                        "batch": r.get::<_, String>(7),
                        "expiryDate": r.get::<_, Option<String>>(8),
                        "qtyM": r.get::<_, i64>(9),
                        "minStockM": r.get::<_, Option<i64>>(10),
                        "expiryWarningDays": r.get::<_, Option<i32>>(11),
                        "lowStock": low,
                        "expiryWarning": near,
                        "action": r.get::<_, Option<String>>(14),
                        "reminderOn": r.get::<_, Option<String>>(15),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": items.len(), "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn notifications_inbox(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT to_char(n.month, 'YYYY-MM'), n.item_count, n.items, n.robot_state, n.created_at::text, (r.month IS NOT NULL) AS is_read \
                 FROM lab_material_watch_notice n \
                 LEFT JOIN lab_material_watch_read r ON r.month = n.month AND r.user_id = $1 \
                 ORDER BY n.month DESC LIMIT 24",
                &[&uid],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let cnt: i32 = r.get(1);
                    let notice_items: Value = r.get(2);
                    let robot_state: String = r.get(3);
                    let created_at: String = r.get(4);
                    let is_read: bool = r.get(5);
                    json!({
                        "month": r.get::<_, String>(0),
                        "summary": format!("本月预警 {cnt} 项"),
                        "total": cnt,
                        "itemCount": cnt,
                        "items": notice_items,
                        "robotState": robot_state,
                        "createdAt": created_at,
                        "updatedAt": created_at,
                        "read": is_read,
                    })
                })
                .collect();
            Ok(Value::Array(items))
        })
        .await?;
    Ok(Json(res))
}

pub async fn mark_notification_read(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(month): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let uid = auth.user_id();
    state
        .db
        .run(move |conn| {
            conn.execute(
                "INSERT INTO lab_material_watch_read(month, user_id) VALUES($1, $2) ON CONFLICT DO NOTHING",
                &[&month, &uid],
            )?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn quick_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:adjust", "materials:basic"])?;
    let catalog_id = body.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择物资"))?;
    let region_id = body.get("regionId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择归属区域"))?;
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").trim().to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("期初快速建库").trim().to_string();
    let qty_m = body
        .get("qtyM")
        .and_then(|v| v.as_i64())
        .or_else(|| {
            body.get("quantity").and_then(|v| match v {
                Value::Number(n) => n.as_f64().map(|f| (f * 1000.0).round() as i64),
                Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 1000.0).round() as i64),
                _ => None,
            })
        })
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad("入库数量必须大于 0"))?;
    let amount_cents = body.get("amountCents").and_then(|v| v.as_i64()).unwrap_or(0);
    let uid = auth.user_id();

    let stock_id = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let existing = tx.query_opt(
                "SELECT id FROM lab_stock WHERE material_id = $1 AND region_id = $2 AND warehouse = $3 \
                 AND batch = $4 AND expiry_date IS NULL AND COALESCE(manufacturer, '') = $5 FOR UPDATE",
                &[&catalog_id, &region_id, &warehouse, &batch, &manufacturer],
            )?;
            let sid: i64 = if let Some(r) = existing {
                let id: i64 = r.get(0);
                tx.execute(
                    "UPDATE lab_stock SET qty_m = qty_m + $1, amount_cents = amount_cents + $2, version = version + 1 WHERE id = $3",
                    &[&qty_m, &amount_cents, &id],
                )?;
                id
            } else {
                tx.query_one(
                    "INSERT INTO lab_stock(material_id, region_id, warehouse, batch, manufacturer, location, qty_m, amount_cents, note) \
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id",
                    &[&catalog_id, &region_id, &warehouse, &batch, &manufacturer, &location, &qty_m, &amount_cents, &note],
                )?
                .get(0)
            };
            let src = format!("opening:quick:{sid}:{}", chrono::Utc::now().timestamp_millis());
            tx.execute(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id, location_snapshot) \
                 VALUES($1, $2, $3, $4, $5, $6)",
                &[&sid, &qty_m, &amount_cents, &src, &uid, &location],
            )?;
            tx.commit()?;
            Ok(sid)
        })
        .await?;
    Ok(ajax_ok(json!({ "stockId": stock_id })))
}

pub async fn watch_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(stock_id): Path<i64>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 100)?;
    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn.query_one("SELECT count(*) FROM lab_movement WHERE stock_id = $1", &[&stock_id])?.get(0);
            let offset = (page - 1) * size;
            let rows = conn.query(
                "SELECT id, qty_m, source, COALESCE(location_snapshot, ''), to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD') \
                 FROM lab_movement WHERE stock_id = $1 ORDER BY id DESC LIMIT $2 OFFSET $3",
                &[&stock_id, &size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let source: String = r.get(2);
                    let kind = source.split(':').next().unwrap_or("movement").to_string();
                    let ref_id = source.split(':').nth(1).and_then(|s| s.parse::<i64>().ok());
                    json!({
                        "id": r.get::<_, i64>(0),
                        "qtyM": r.get::<_, i64>(1),
                        "event": kind,
                        "info": r.get::<_, String>(3),
                        "date": r.get::<_, String>(4),
                        "issueId": if kind == "issue" { ref_id } else { None },
                        "requestId": if kind == "receipt" { ref_id } else { None },
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

fn load_watch_settings_json(conn: &mut postgres::Client) -> Result<Value, AppError> {
    let row = conn.query_opt(
        "SELECT idle_days, near_days, push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, version \
         FROM lab_material_watch_settings WHERE id = 1",
        &[],
    )?;
    let rules = conn.query(
        "SELECT kind, target_id, idle_days FROM lab_material_watch_rule ORDER BY kind, target_id",
        &[],
    )?;
    let rule_items: Vec<Value> = rules
        .into_iter()
        .map(|r| json!({ "kind": r.get::<_, String>(0), "targetId": r.get::<_, i64>(1), "idleDays": r.get::<_, i32>(2) }))
        .collect();
    if let Some(r) = row {
        Ok(json!({
            "idleDays": r.get::<_, Option<i32>>(0),
            "nearDays": r.get::<_, i32>(1),
            "pushEnabled": r.get::<_, bool>(2),
            "pushDay": r.get::<_, i32>(3),
            "pushTime": r.get::<_, String>(4),
            "robotEnabled": r.get::<_, bool>(5),
            "version": r.get::<_, i32>(6),
            "rules": rule_items
        }))
    } else {
        Ok(json!({ "idleDays": null, "nearDays": 7, "pushEnabled": false, "pushDay": 1, "pushTime": "09:00", "robotEnabled": false, "version": 1, "rules": rule_items }))
    }
}

/// PUT /api/lab/materials/watch/settings
pub async fn save_watch_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:write", "materials:catalog:write", "materials:adjust"])?;
    let idle_days = body.get("idleDays").and_then(|v| v.as_i64()).map(|n| n as i32).filter(|d| (1..=3650).contains(d));
    let near_days = body.get("nearDays").and_then(|v| v.as_i64()).unwrap_or(7).clamp(0, 90) as i32;
    let push_enabled = body.get("pushEnabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let push_day = body.get("pushDay").and_then(|v| v.as_i64()).unwrap_or(1).clamp(1, 31) as i32;
    let push_time = body.get("pushTime").and_then(|v| v.as_str()).unwrap_or("09:00").trim().to_string();

    let res = state
        .db
        .run(move |conn| {
            conn.execute(
                "INSERT INTO lab_material_watch_settings(id, idle_days, near_days, push_enabled, push_day, push_time, version) \
                 VALUES(1, $1, $2, $3, $4, COALESCE(NULLIF($5, ''), '09:00')::time, 1) \
                 ON CONFLICT (id) DO UPDATE SET idle_days = EXCLUDED.idle_days, near_days = EXCLUDED.near_days, \
                 push_enabled = EXCLUDED.push_enabled, push_day = EXCLUDED.push_day, push_time = EXCLUDED.push_time, \
                 version = lab_material_watch_settings.version + 1",
                &[&idle_days, &near_days, &push_enabled, &push_day, &push_time],
            )?;
            load_watch_settings_json(conn)
        })
        .await?;
    Ok(Json(res))
}

/// PUT /api/lab/materials/watch/rules/:kind/:target
pub async fn save_watch_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, target_id)): Path<(String, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:write", "materials:catalog:write", "materials:adjust"])?;
    if !matches!(kind.as_str(), "catalog" | "category") || target_id <= 0 {
        return Err(AppError::bad("预警规则目标无效"));
    }
    let idle_days = body.get("idleDays").and_then(|v| v.as_i64()).map(|n| n as i32);
    let res = state
        .db
        .run(move |conn| {
            if let Some(days) = idle_days {
                if !(1..=3650).contains(&days) {
                    return Err(AppError::bad("提醒天数须在 1 到 3650 之间"));
                }
                conn.execute(
                    "INSERT INTO lab_material_watch_rule(kind, target_id, idle_days) VALUES($1, $2, $3) \
                     ON CONFLICT (kind, target_id) DO UPDATE SET idle_days = EXCLUDED.idle_days",
                    &[&kind, &target_id, &days],
                )?;
            } else {
                conn.execute(
                    "DELETE FROM lab_material_watch_rule WHERE kind = $1 AND target_id = $2",
                    &[&kind, &target_id],
                )?;
            }
            load_watch_settings_json(conn)
        })
        .await?;
    Ok(Json(res))
}

fn parse_watch_stock_id(key: &str) -> Result<i64, AppError> {
    let tail = key.rsplit(':').next().unwrap_or(key).trim();
    tail.parse::<i64>().ok().filter(|v| *v > 0).ok_or_else(|| AppError::bad("预警标识无效"))
}

/// GET /api/lab/materials/watch/:key
pub async fn get_watch_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let stock_id = parse_watch_stock_id(&key)?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT s.id, m.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                     s.warehouse, COALESCE(s.batch, ''), s.qty_m, s.expiry_date::text \
                     FROM lab_stock s JOIN lab_material m ON m.id = s.material_id WHERE s.id = $1",
                    &[&stock_id],
                )?
                .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
            let actions = conn.query(
                "SELECT id, action, to_char(reminder_on, 'YYYY-MM-DD'), note, created_at::text \
                 FROM lab_material_watch_action WHERE stock_id = $1 ORDER BY id DESC LIMIT 20",
                &[&stock_id],
            )?;
            let hist: Vec<Value> = actions
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "action": r.get::<_, String>(1),
                        "reminderOn": r.get::<_, Option<String>>(2),
                        "note": r.get::<_, String>(3),
                        "createdAt": r.get::<_, String>(4),
                    })
                })
                .collect();
            Ok(json!({
                "id": key,
                "stockId": row.get::<_, i64>(0),
                "catalogId": row.get::<_, i64>(1),
                "code": row.get::<_, String>(2),
                "name": row.get::<_, String>(3),
                "spec": row.get::<_, String>(4),
                "unit": row.get::<_, String>(5),
                "warehouse": row.get::<_, String>(6),
                "batch": row.get::<_, String>(7),
                "qtyM": row.get::<_, i64>(8),
                "expiryDate": row.get::<_, Option<String>>(9),
                "actions": hist,
            }))
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/watch/:key/actions
pub async fn watch_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(key): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:write", "materials:adjust", "materials:basic"])?;
    let stock_id = parse_watch_stock_id(&key)?;
    let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !matches!(action.as_str(), "defer" | "usable" | "review" | "hold") {
        return Err(AppError::bad("不支持的预警处理动作"));
    }
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let reminder_on = body.get("reminderOn").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if action == "defer" && reminder_on.is_none() {
        return Err(AppError::bad("延期提醒须选择下次提醒日期"));
    }
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let new_id: i64 = conn
                .query_one(
                    "INSERT INTO lab_material_watch_action(warning_key, stock_id, action, original_due, reminder_on, note, actor_id) \
                     VALUES($1, $2, $3, CURRENT_DATE, NULLIF($4::text, '')::date, $5, $6) RETURNING id",
                    &[&key, &stock_id, &action, &reminder_on, &note, &uid],
                )?
                .get(0);
            Ok(json!({ "ok": true, "id": new_id }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/notifications/channel
pub async fn get_notification_channel(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_opt(
                "SELECT robot_enabled, (COALESCE(robot_token, '') <> ''), version FROM lab_material_watch_settings WHERE id = 1",
                &[],
            )?;
            if let Some(r) = row {
                Ok(json!({
                    "robotEnabled": r.get::<_, bool>(0),
                    "robotConfigured": r.get::<_, bool>(1),
                    "version": r.get::<_, i32>(2),
                }))
            } else {
                Ok(json!({ "robotEnabled": false, "robotConfigured": false, "version": 1 }))
            }
        })
        .await?;
    Ok(Json(res))
}

/// PUT /api/lab/notifications/channel
pub async fn save_notification_channel(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !auth.is_admin() {
        return Err(AppError::forbidden("仅管理员可配置钉钉通知渠道"));
    }
    let clear = body.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
    let enabled = !clear && body.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let webhook = body.get("webhook").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let secret = body.get("secret").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

    let res = state
        .db
        .run(move |conn| {
            if clear {
                conn.execute(
                    "UPDATE lab_material_watch_settings SET robot_enabled = false, robot_token = NULL, robot_secret = NULL, version = version + 1 WHERE id = 1",
                    &[],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO lab_material_watch_settings(id, robot_enabled, robot_token, robot_secret, version) \
                     VALUES(1, $1, NULLIF($2, ''), NULLIF($3, ''), 1) \
                     ON CONFLICT (id) DO UPDATE SET robot_enabled = EXCLUDED.robot_enabled, \
                     robot_token = COALESCE(NULLIF($2, ''), lab_material_watch_settings.robot_token), \
                     robot_secret = COALESCE(NULLIF($3, ''), lab_material_watch_settings.robot_secret), \
                     version = lab_material_watch_settings.version + 1",
                    &[&enabled, &webhook, &secret],
                )?;
            }
            let row = conn.query_one(
                "SELECT robot_enabled, (COALESCE(robot_token, '') <> ''), version FROM lab_material_watch_settings WHERE id = 1",
                &[],
            )?;
            Ok(json!({
                "robotEnabled": row.get::<_, bool>(0),
                "robotConfigured": row.get::<_, bool>(1),
                "version": row.get::<_, i32>(2),
            }))
        })
        .await?;
    Ok(Json(res))
}

async fn send_dingtalk_message(
    token_or_url: &str,
    secret: &str,
    title: &str,
    markdown_text: &str,
) -> Result<(), AppError> {
    let mut url = if token_or_url.starts_with("http://") || token_or_url.starts_with("https://") {
        token_or_url.to_string()
    } else {
        format!("https://oapi.dingtalk.com/robot/send?access_token={token_or_url}")
    };
    if !secret.is_empty() {
        use base64::Engine;
        use hmac::{Hmac, Mac};
        use sha2::Sha256;
        let ts = chrono::Utc::now().timestamp_millis();
        let to_sign = format!("{ts}\n{secret}");
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| AppError::bad("签名密钥无效"))?;
        mac.update(to_sign.as_bytes());
        let b64 = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
        let encoded: String = b64
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        let sep = if url.contains('?') { '&' } else { '?' };
        url = format!("{url}{sep}timestamp={ts}&sign={encoded}");
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| AppError::internal(format!("HTTP 客户端初始化失败: {e}")))?;
    let payload = json!({
        "msgtype": "markdown",
        "markdown": { "title": title, "text": markdown_text }
    });
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| AppError::bad(format!("钉钉请求失败: {e}")))?;
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if body.get("errcode").and_then(|v| v.as_i64()).unwrap_or(-1) != 0 {
        let msg = body.get("errmsg").and_then(|v| v.as_str()).unwrap_or("未知错误");
        return Err(AppError::bad(format!("钉钉返回错误: {msg}")));
    }
    Ok(())
}

/// POST /api/lab/notifications/channel/test
pub async fn test_notification_channel(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    if !auth.is_admin() {
        return Err(AppError::forbidden("仅管理员可测试钉钉通知渠道"));
    }
    let cfg = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT robot_enabled, COALESCE(robot_token, ''), COALESCE(robot_secret, '') FROM lab_material_watch_settings WHERE id = 1",
                    &[],
                )?
                .ok_or_else(|| AppError::bad("尚未配置钉钉机器人"))?;
            Ok((
                row.get::<_, bool>(0),
                row.get::<_, String>(1),
                row.get::<_, String>(2),
            ))
        })
        .await?;
    let (enabled, token_or_url, secret) = cfg;
    if !enabled || token_or_url.trim().is_empty() {
        return Err(AppError::bad("请先启用并填写钉钉机器人 Webhook 地址"));
    }
    send_dingtalk_message(
        &token_or_url,
        &secret,
        "LabOS 物资管理测试消息",
        "### LabOS 物资管理\n> 钉钉通知渠道测试消息：连接正常。",
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn run_watch_push_cycle(pool: &crate::db::DbPool, force: bool) -> Result<Option<(i32, String)>, AppError> {
    let plan = pool
        .run(move |conn| {
            let cfg = conn.query_opt(
                "SELECT push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, COALESCE(robot_token, ''), COALESCE(robot_secret, '')
                 FROM lab_material_watch_settings WHERE id = 1",
                &[],
            )?;
            let Some(cfg) = cfg else { return Ok(None); };
            let push_enabled: bool = cfg.get(0);
            let push_day: i32 = cfg.get(1);
            let push_time: String = cfg.get(2);
            let robot_enabled: bool = cfg.get(3);
            let robot_token: String = cfg.get(4);
            let robot_secret: String = cfg.get(5);

            if !force && !push_enabled {
                return Ok(None);
            }
            let now = chrono::Local::now();
            if !force {
                use chrono::Datelike;
                let today_day = now.day() as i32;
                let hhmm = now.format("%H:%M").to_string();
                if today_day < push_day || (today_day == push_day && hhmm < push_time) {
                    return Ok(None);
                }
                let already: bool = conn
                    .query_one(
                        "SELECT EXISTS(SELECT 1 FROM lab_material_watch_notice WHERE month = date_trunc('month', CURRENT_DATE)::date)",
                        &[],
                    )?
                    .get(0);
                if already {
                    return Ok(None);
                }
            }

            let rows = conn.query(
                "WITH latest_action AS (
                    SELECT DISTINCT ON (warning_key) warning_key, action, reminder_on
                    FROM lab_material_watch_action ORDER BY warning_key, id DESC
                 )
                 SELECT m.name, COALESCE(m.specification, ''), s.warehouse, COALESCE(s.batch, ''),
                        s.qty_m, COALESCE(s.expiry_date::text, ''),
                        (s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE) AS expired
                 FROM lab_stock s
                 JOIN lab_material m ON m.id = s.material_id
                 LEFT JOIN lab_material_threshold t ON t.material_id = m.id
                 LEFT JOIN latest_action la ON la.warning_key = ('stock:' || s.id::text)
                 WHERE m.active AND s.qty_m > 0
                   AND ((t.min_stock_m IS NOT NULL AND s.qty_m < t.min_stock_m)
                     OR (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days)
                     OR (la.action = 'defer' AND la.reminder_on <= CURRENT_DATE))
                   AND COALESCE(la.action, '') <> 'usable'
                   AND NOT (la.action = 'defer' AND la.reminder_on > CURRENT_DATE)
                 ORDER BY expired DESC, s.expiry_date ASC NULLS LAST LIMIT 50",
                &[],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "name": r.get::<_, String>(0),
                        "spec": r.get::<_, String>(1),
                        "warehouse": r.get::<_, String>(2),
                        "batch": r.get::<_, String>(3),
                        "qtyM": r.get::<_, i64>(4),
                        "expiryDate": r.get::<_, String>(5),
                        "expired": r.get::<_, bool>(6),
                    })
                })
                .collect();
            let count = items.len() as i32;
            let initial_state = if robot_enabled && !robot_token.trim().is_empty() && count > 0 {
                "sending"
            } else {
                "off"
            };
            let items_json = Value::Array(items.clone());
            conn.execute(
                "INSERT INTO lab_material_watch_notice(month, item_count, items, robot_state)
                 VALUES(date_trunc('month', CURRENT_DATE)::date, $1, $2, $3)
                 ON CONFLICT (month) DO UPDATE SET item_count = EXCLUDED.item_count, items = EXCLUDED.items, robot_state = EXCLUDED.robot_state, created_at = now()",
                &[&count, &items_json, &initial_state],
            )?;
            let month_str = chrono::Local::now().format("%Y-%m").to_string();
            let summary_list: Vec<String> = items.iter().take(5).map(|it| {
                format!("{} {}", it["name"].as_str().unwrap_or(""), it["spec"].as_str().unwrap_or(""))
            }).collect();
            let dedupe = if force {
                format!("watch_warning:{}:{}", month_str, chrono::Utc::now().timestamp())
            } else {
                format!("watch_warning:{month_str}")
            };
            let payload = json!({
                "month": month_str,
                "total": count,
                "summary": if summary_list.is_empty() { "无".to_string() } else { summary_list.join("；") },
                "targetUrl": "/materials/tools?watch=1"
            });
            let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
                conn,
                "watch_warning",
                "lab_watch_notice",
                &month_str,
                &dedupe,
                &payload,
            );
            Ok(Some((count, initial_state.to_string(), robot_enabled, robot_token, robot_secret, items)))
        })
        .await?;

    let Some((count, initial_state, robot_enabled, robot_token, robot_secret, items)) = plan else {
        return Ok(None);
    };
    let mut final_state = initial_state;
    if robot_enabled && !robot_token.trim().is_empty() && count > 0 {
        let mut lines = vec![format!("### LabOS 物资库存预警（本月共 {count} 项）")];
        for it in items.iter().take(15) {
            let nm = it["name"].as_str().unwrap_or("");
            let sp = it["spec"].as_str().unwrap_or("");
            let exp = it["expiryDate"].as_str().unwrap_or("");
            let tag = if it["expired"].as_bool().unwrap_or(false) { "【已过期】" } else if !exp.is_empty() { "【近效期】" } else { "【预警】" };
            lines.push(format!("- {tag} {nm} {sp}（效期：{exp}）"));
        }
        let res = send_dingtalk_message(&robot_token, &robot_secret, "LabOS 物资库存预警", &lines.join("\n")).await;
        final_state = if res.is_ok() { "sent".to_string() } else { "failed".to_string() };
        let st_clone = final_state.clone();
        let _ = pool
            .run(move |conn| {
                conn.execute(
                    "UPDATE lab_material_watch_notice SET robot_state = $1 WHERE month = date_trunc('month', CURRENT_DATE)::date",
                    &[&st_clone],
                )?;
                Ok(())
            })
            .await;
    }
    Ok(Some((count, final_state)))
}

/// POST /api/lab/notifications/push-now
pub async fn push_watch_now(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    if !auth.is_admin() {
        return Err(AppError::forbidden("仅管理员可手动触发预警推送"));
    }
    let res = run_watch_push_cycle(&state.db, true).await?;
    let _ = crate::handlers::notifications_center::process_pending(&state.db, 20).await;
    match res {
        Some((count, robot_state)) => Ok(ajax_ok(json!({ "ok": true, "itemCount": count, "robotState": robot_state }))),
        None => Ok(ajax_ok(json!({ "ok": true, "itemCount": 0, "robotState": "off" }))),
    }
}
