use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::require_positive_id;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

fn parse_qty_m(body: &Value) -> Result<i64, AppError> {
    body.get("qtyM")
        .and_then(|v| v.as_i64())
        .or_else(|| {
            body.get("quantity").and_then(|v| match v {
                Value::Number(n) => n.as_f64().map(|f| (f * 1000.0).round() as i64),
                Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 1000.0).round() as i64),
                _ => None,
            })
        })
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad("数量必须大于 0"))
}

fn parse_amount_cents(body: &Value) -> i64 {
    if body.get("amountPending").and_then(|v| v.as_bool()).unwrap_or(false) {
        return 0;
    }
    body.get("amountCents")
        .and_then(|v| v.as_i64())
        .or_else(|| {
            body.get("amount").and_then(|v| match v {
                Value::Number(n) => n.as_f64().map(|f| (f * 100.0).round() as i64),
                Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 100.0).round() as i64),
                _ => None,
            })
        })
        .unwrap_or(0)
        .max(0)
}

/// POST /api/lab/materials/openings/:id/items
pub async fn add_opening_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(opening_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:adjust", "materials:write"])?;
    let catalog_id_opt = body.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let mat_name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mat_spec = body.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mat_unit = body.get("unit").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let cat_name = body.get("categoryName").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let tracking_mode = match body.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("").trim() {
        "unit" => "unit".to_string(),
        _ => "quantity".to_string(),
    };
    let cas_number = body.get("casNumber").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let purity = body.get("purity").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let storage_conditions = body.get("storageConditions").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let sds_url = body.get("sdsUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let catalog_remark = body.get("catalogRemark").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

    if catalog_id_opt.is_none() && (mat_name.is_empty() || mat_unit.is_empty()) {
        return Err(AppError::bad("请选择物资或填写物资名称与单位"));
    }

    let region_id_opt = body.get("regionId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let region_name = body.get("regionName").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").trim().to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let expiry_date = body.get("expiryDate").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let qty_m = parse_qty_m(&body)?;
    let amount_cents = parse_amount_cents(&body);
    let zero_reason = body.get("zeroAmountReason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可添加期初明细"));
            }

            let region_id: i64 = if let Some(rid) = region_id_opt {
                rid
            } else if !region_name.is_empty() {
                if let Some(r) = tx.query_opt(
                    "SELECT id FROM lab_material_region WHERE lower(name) = lower($1) LIMIT 1",
                    &[&region_name],
                )? {
                    r.get(0)
                } else {
                    tx.query_one(
                        "INSERT INTO lab_material_region(name, active, created_by) VALUES($1, true, $2) RETURNING id",
                        &[&region_name, &uid],
                    )?
                    .get(0)
                }
            } else if let Some(r) = tx.query_opt(
                "SELECT id FROM lab_material_region WHERE active ORDER BY (name = '默认区域') DESC, id LIMIT 1",
                &[],
            )? {
                r.get(0)
            } else {
                tx.query_one(
                    "INSERT INTO lab_material_region(name, active, created_by) VALUES('默认区域', true, $1) RETURNING id",
                    &[&uid],
                )?
                .get(0)
            };

            let catalog_id: i64 = if let Some(cid) = catalog_id_opt {
                cid
            } else if let Some(m) = tx.query_opt(
                "SELECT id FROM lab_material WHERE lower(name) = lower($1) AND lower(specification) = lower($2) AND lower(unit) = lower($3) LIMIT 1",
                &[&mat_name, &mat_spec, &mat_unit],
            )? {
                m.get(0)
            } else {
                let cat_id: Option<i64> = if !cat_name.is_empty() {
                    if let Some(c) = tx.query_opt(
                        "SELECT id FROM lab_material_category WHERE lower(name) = lower($1) LIMIT 1",
                        &[&cat_name],
                    )? {
                        Some(c.get(0))
                    } else {
                        let lt = if cat_name.contains("办公") || cat_name.contains("劳保") {
                            "office"
                        } else {
                            "reagent_consumable"
                        };
                        Some(
                            tx.query_one(
                                "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) VALUES($1, 'general', $2, true, $3) RETURNING id",
                                &[&cat_name, &lt, &uid],
                            )?
                            .get(0),
                        )
                    }
                } else {
                    tx.query_opt("SELECT id FROM lab_material_category WHERE active ORDER BY id LIMIT 1", &[])?
                        .map(|r| r.get(0))
                };
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                let code = crate::handlers::materials::next_number(&mut tx, "catalog", &today)?;
                tx.query_one(
                    "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, cas_number, purity, storage_conditions, sds_url, remark, active, created_by)
                     VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true, $12) RETURNING id",
                    &[&code, &mat_name, &mat_spec, &mat_unit, &cat_id, &tracking_mode, &cas_number, &purity, &storage_conditions, &sds_url, &catalog_remark, &uid],
                )?
                .get(0)
            };

            let item_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_opening_item(opening_id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, zero_amount_reason, location, note)
                     VALUES($1, $2, $3, $4, $5, NULLIF($6::text, '')::date, $7, $8, $9, $10, $11, $12) RETURNING id",
                    &[&opening_id, &catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &qty_m, &amount_cents, &zero_reason, &location, &note],
                )?
                .get(0);
            tx.execute("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id])?;
            tx.commit()?;
            Ok(json!({ "ok": true, "id": item_id }))
        })
        .await?;
    Ok(Json(res))
}

/// PUT /api/lab/materials/openings/:id/items/:item
pub async fn update_opening_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((opening_id, item_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:adjust", "materials:write"])?;
    let qty_m = parse_qty_m(&body)?;
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").trim().to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let amount_cents = parse_amount_cents(&body);

    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可修改期初明细"));
            }
            let updated = tx.execute(
                "UPDATE lab_opening_item SET warehouse = $1, batch = $2, location = $3, manufacturer = $4, note = $5, qty_m = $6, amount_cents = $7, version = version + 1
                 WHERE id = $8 AND opening_id = $9",
                &[&warehouse, &batch, &location, &manufacturer, &note, &qty_m, &amount_cents, &item_id, &opening_id],
            )?;
            if updated == 0 {
                return Err(AppError::not_found("期初明细不存在"));
            }
            tx.execute("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/lab/materials/openings/:id/items/:item
pub async fn delete_opening_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((opening_id, item_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:adjust", "materials:write"])?;
    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可删除期初明细"));
            }
            tx.execute("DELETE FROM lab_opening_item WHERE id = $1 AND opening_id = $2", &[&item_id, &opening_id])?;
            tx.execute("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/lab/materials/openings/:id/post
pub async fn post_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(opening_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:adjust", "materials:write"])?;
    let uid = auth.user_id();
    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("期初单已过账"));
            }
            let items = tx.query(
                "SELECT id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, location, note
                 FROM lab_opening_item WHERE opening_id = $1 FOR UPDATE",
                &[&opening_id],
            )?;
            if items.is_empty() {
                return Err(AppError::bad("请先添加期初明细再过账"));
            }
            for it in items {
                let item_id: i64 = it.get(0);
                let catalog_id: i64 = it.get(1);
                let region_id: i64 = it.get(2);
                let warehouse: String = it.get(3);
                let batch: String = it.get(4);
                let expiry_date: Option<chrono::NaiveDate> = it.get(5);
                let manufacturer: String = it.get(6);
                let qty_m: i64 = it.get(7);
                let amount_cents: i64 = it.get(8);
                let location: String = it.get(9);
                let note: String = it.get(10);

                let existing = tx.query_opt(
                    "SELECT id FROM lab_stock WHERE material_id = $1 AND region_id = $2 AND warehouse = $3 AND batch = $4
                     AND expiry_date IS NOT DISTINCT FROM $5 AND COALESCE(manufacturer, '') = $6 FOR UPDATE",
                    &[&catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer],
                )?;
                let stock_id: i64 = if let Some(s) = existing {
                    let sid: i64 = s.get(0);
                    tx.execute(
                        "UPDATE lab_stock SET qty_m = qty_m + $1, amount_cents = amount_cents + $2, version = version + 1 WHERE id = $3",
                        &[&qty_m, &amount_cents, &sid],
                    )?;
                    sid
                } else {
                    tx.query_one(
                        "INSERT INTO lab_stock(material_id, region_id, warehouse, batch, expiry_date, manufacturer, location, qty_m, amount_cents, note)
                         VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
                        &[&catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &location, &qty_m, &amount_cents, &note],
                    )?
                    .get(0)
                };
                let mv_id: i64 = tx
                    .query_one(
                        "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id)
                         VALUES($1, $2, $3, $4, $5, $6) RETURNING id",
                        &[&stock_id, &qty_m, &amount_cents, &format!("opening:{opening_id}:{item_id}"), &location, &uid],
                    )?
                    .get(0);
                tx.execute(
                    "UPDATE lab_opening_item SET movement_id = $1 WHERE id = $2",
                    &[&mv_id, &item_id],
                )?;
            }
            tx.execute(
                "UPDATE lab_opening SET status = 'posted', posted_by = $1, posted_at = now(), version = version + 1 WHERE id = $2",
                &[&uid, &opening_id],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/lab/materials/stock/opening/close
pub async fn close_opening_state(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !auth.is_admin() {
        return Err(AppError::forbidden("仅管理员可关闭期初"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("关闭期初").trim().to_string();
    let uid = auth.user_id();
    state
        .db
        .run(move |conn| {
            conn.execute(
                "UPDATE lab_opening_state SET closed = true, closed_by = $1, closed_at = now(), reason = $2 WHERE id = 1",
                &[&uid, &reason],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true, "closed": true })))
}

/// POST /api/lab/materials/stock/opening/reopen
pub async fn reopen_opening_state(
    State(_state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    if !auth.is_admin() {
        return Err(AppError::forbidden("仅管理员可操作"));
    }
    Err(AppError::bad("期初关闭后不可重开"))
}

/// PUT /api/lab/materials/catalog/:id/tracking-mode
pub async fn update_tracking_mode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let mode = body.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !matches!(mode.as_str(), "quantity" | "unit") {
        return Err(AppError::bad("管理方式仅支持 quantity 或 unit"));
    }
    state
        .db
        .run(move |conn| {
            conn.execute(
                "UPDATE lab_material SET tracking_mode = $1, version = version + 1 WHERE id = $2",
                &[&mode, &id],
            )?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/materials/stock/location/history
pub async fn stock_location_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let stock_id = q.get("stockId").and_then(|s| s.parse::<i64>().ok());
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT m.id, m.stock_id, m.location_snapshot, to_char(m.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, '')
                 FROM lab_movement m
                 LEFT JOIN sys_user u ON u.user_id = m.actor_id
                 WHERE ($1::bigint IS NULL OR m.stock_id = $1) AND COALESCE(m.location_snapshot, '') <> ''
                 ORDER BY m.id DESC LIMIT 50",
                &[&stock_id],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "stockId": r.get::<_, i64>(1),
                        "location": r.get::<_, String>(2),
                        "createdAt": r.get::<_, String>(3),
                        "actorName": r.get::<_, String>(4),
                    })
                })
                .collect();
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/stock/adjustments
pub async fn create_stock_adjustment(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let stock_id = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择库存批次"))?;
    let direction = body.get("direction").and_then(|v| v.as_str()).unwrap_or("decrease").trim().to_string();
    if !matches!(direction.as_str(), "increase" | "decrease") {
        return Err(AppError::bad("调整方向仅支持 increase 或 decrease"));
    }
    let qty_m = parse_qty_m(&body)?;
    let amount_cents = body.get("amountCents").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("库存调整").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let srow = tx
                .query_opt("SELECT qty_m, amount_cents, COALESCE(location, '') FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id])?
                .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
            let cur_qty: i64 = srow.get(0);
            let loc: String = srow.get(2);
            let signed_qty = if direction == "increase" { qty_m } else {
                if cur_qty < qty_m {
                    return Err(AppError::bad("扣减数量超过当前可用库存"));
                }
                -qty_m
            };
            let signed_amt = if direction == "increase" { amount_cents } else { -amount_cents };
            tx.execute(
                "UPDATE lab_stock SET qty_m = qty_m + $1, amount_cents = GREATEST(0, amount_cents + $2), version = version + 1 WHERE id = $3",
                &[&signed_qty, &signed_amt, &stock_id],
            )?;
            let mv_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id)
                     VALUES($1, $2, $3, 'adjustment', $4, $5) RETURNING id",
                    &[&stock_id, &signed_qty, &signed_amt, &loc, &uid],
                )?
                .get(0);
            let adj_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_stock_adjustment(stock_id, kind, direction, qty_m, amount_cents, reason, event_date, note, actor_id, movement_id)
                     VALUES($1, 'adjustment', $2, $3, $4, $5, CURRENT_DATE, $6, $7, $8) RETURNING id",
                    &[&stock_id, &direction, &qty_m, &amount_cents, &reason, &note, &uid, &mv_id],
                )?
                .get(0);
            tx.commit()?;
            Ok(json!({ "ok": true, "id": adj_id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/catalog/:id/barcodes
pub async fn add_catalog_barcode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let material_id = require_positive_id(&id_raw, "catalogId")?;
    let code = body.get("code").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("条码不能为空"))?.to_string();
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_material_barcode(code, material_id, created_by) VALUES($1, $2, $3) RETURNING id",
                    &[&code, &material_id, &uid],
                )?
                .get(0);
            Ok(json!({ "ok": true, "id": id, "code": code }))
        })
        .await?;
    Ok(Json(res))
}

/// DELETE /api/lab/materials/barcodes/:id
pub async fn delete_barcode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let id = require_positive_id(&id_raw, "barcodeId")?;
    state
        .db
        .run(move |conn| {
            conn.execute("DELETE FROM lab_material_barcode WHERE id = $1", &[&id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/lab/materials/scan/labels/:kind/:code
pub async fn get_scan_label(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, code)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT m.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, '')
                     FROM lab_material m
                     WHERE m.code = $1 OR EXISTS(SELECT 1 FROM lab_material_barcode b WHERE b.material_id = m.id AND b.code = $1)
                     LIMIT 1",
                    &[&code],
                )?
                .ok_or_else(|| AppError::not_found("未找到对应条码物资"))?;
            Ok(json!({
                "kind": kind,
                "code": code,
                "catalogId": row.get::<_, i64>(0),
                "materialCode": row.get::<_, String>(1),
                "name": row.get::<_, String>(2),
                "spec": row.get::<_, String>(3),
                "unit": row.get::<_, String>(4),
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/guest-borrows/:id/approve & reject
pub async fn guest_borrow_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, action)): Path<(i64, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue", "materials:write"])?;
    if !matches!(action.as_str(), "approve" | "reject") {
        return Err(AppError::bad("不支持的访客借用动作"));
    }
    let next_status = if action == "approve" { "issued" } else { "rejected" };
    let uid = auth.user_id();
    state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                "UPDATE lab_guest_borrow SET status = $1, processed_by = $2, processed_at = now(), version = version + 1
                 WHERE id = $3 AND status = 'pending'",
                &[&next_status, &uid, &id],
            )?;
            if updated == 0 {
                return Err(AppError::bad("仅待办理状态的借用单可操作"));
            }
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/public-borrow/items/:kind/:code
pub async fn public_borrow_item(
    State(state): State<AppState>,
    Path((kind, code)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    let res = state
        .db
        .run(move |conn| {
            if kind == "unit" {
                if let Some(row) = conn.query_opt(
                    "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                            s.warehouse, CASE WHEN u.state = 'in_stock' THEN 1000::bigint ELSE 0::bigint END, \
                            u.code, s.region_id, s.batch, COALESCE(s.expiry_date::text, ''), s.manufacturer, \
                            m.tracking_mode, u.public_borrow_enabled \
                     FROM lab_stock_unit u \
                     JOIN lab_stock s ON s.id = u.stock_id \
                     JOIN lab_material m ON m.id = s.material_id \
                     WHERE u.public_borrow_id::text = $1 AND u.public_scan_enabled AND u.state <> 'reversed' AND m.active",
                    &[&code],
                )? {
                    let qty_m: i64 = row.get(7);
                    return Ok(json!({
                        "kind": "unit",
                        "code": code,
                        "stockId": row.get::<_, i64>(0),
                        "catalogId": row.get::<_, i64>(1),
                        "materialCode": row.get::<_, String>(2),
                        "name": row.get::<_, String>(3),
                        "spec": row.get::<_, String>(4),
                        "unit": row.get::<_, String>(5),
                        "warehouse": row.get::<_, String>(6),
                        "qtyM": qty_m,
                        "availableQtyM": qty_m,
                        "available": qty_m > 0,
                        "unitCode": row.get::<_, String>(8),
                        "regionId": row.get::<_, Option<i64>>(9),
                        "batch": row.get::<_, String>(10),
                        "expiryDate": row.get::<_, String>(11),
                        "manufacturer": row.get::<_, String>(12),
                        "trackingMode": row.get::<_, String>(13),
                        "guestBorrowEnabled": row.get::<_, bool>(14),
                    }));
                }
            } else if let Some(row) = conn.query_opt(
                "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                        s.warehouse, s.qty_m, s.region_id, s.batch, COALESCE(s.expiry_date::text, ''), \
                        s.manufacturer, m.tracking_mode, s.public_borrow_enabled \
                 FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 WHERE s.public_borrow_id::text = $1 AND s.public_scan_enabled AND m.active",
                &[&code],
            )? {
                let qty_m: i64 = row.get(7);
                return Ok(json!({
                    "kind": kind,
                    "code": code,
                    "stockId": row.get::<_, i64>(0),
                    "catalogId": row.get::<_, i64>(1),
                    "materialCode": row.get::<_, String>(2),
                    "name": row.get::<_, String>(3),
                    "spec": row.get::<_, String>(4),
                    "unit": row.get::<_, String>(5),
                    "warehouse": row.get::<_, String>(6),
                    "qtyM": qty_m,
                    "availableQtyM": qty_m,
                    "available": qty_m > 0,
                    "unitCode": "",
                    "regionId": row.get::<_, Option<i64>>(8),
                    "batch": row.get::<_, String>(9),
                    "expiryDate": row.get::<_, String>(10),
                    "manufacturer": row.get::<_, String>(11),
                    "trackingMode": row.get::<_, String>(12),
                    "guestBorrowEnabled": row.get::<_, bool>(13),
                }));
            }

            let row = conn
                .query_opt(
                    "SELECT s.id, m.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), s.warehouse, s.qty_m
                     FROM lab_stock s
                     JOIN lab_material m ON m.id = s.material_id
                     WHERE (m.code = $1 OR EXISTS(SELECT 1 FROM lab_material_barcode b WHERE b.material_id = m.id AND b.code = $1))
                       AND s.qty_m > 0
                     ORDER BY s.id DESC LIMIT 1",
                    &[&code],
                )?
                .ok_or_else(|| AppError::not_found("未找到可借用的在库物资"))?;
            let qty_m: i64 = row.get(7);
            Ok(json!({
                "kind": kind,
                "code": code,
                "stockId": row.get::<_, i64>(0),
                "catalogId": row.get::<_, i64>(1),
                "materialCode": row.get::<_, String>(2),
                "name": row.get::<_, String>(3),
                "spec": row.get::<_, String>(4),
                "unit": row.get::<_, String>(5),
                "warehouse": row.get::<_, String>(6),
                "qtyM": qty_m,
                "availableQtyM": qty_m,
                "available": qty_m > 0,
                "guestBorrowEnabled": true,
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/guest-borrows/labels/prepare
pub async fn prepare_guest_label(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:issue") && (auth.is_admin() || auth.has_role("MATERIAL"))) {
        return Err(AppError::forbidden("没有启用手机扫码标签权限"));
    }
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let id = body.get("id").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("物品编号无效"))?;
    let allow_guest = body.get("allowGuest").and_then(|v| v.as_bool()).unwrap_or(false);
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let code: String = match kind.as_str() {
                "stock" => {
                    tx.query_opt(
                        "SELECT s.id FROM lab_stock s JOIN lab_material m ON m.id = s.material_id \
                         WHERE s.id = $1 AND m.active AND m.tracking_mode = 'quantity' FOR UPDATE",
                        &[&id],
                    )?
                    .ok_or_else(|| AppError::bad("数量型库存不存在或已停用，请为逐件工具选择单件标签"))?;
                    tx.query_one(
                        "UPDATE lab_stock SET public_scan_enabled = true, public_borrow_enabled = (public_borrow_enabled OR $1) \
                         WHERE id = $2 RETURNING public_borrow_id::text",
                        &[&allow_guest, &id],
                    )?
                    .get(0)
                }
                "unit" => {
                    tx.query_opt(
                        "SELECT u.id FROM lab_stock_unit u JOIN lab_stock s ON s.id = u.stock_id JOIN lab_material m ON m.id = s.material_id \
                         WHERE u.id = $1 AND u.state IN ('in_stock', 'issued') AND m.active AND m.tracking_mode = 'unit' FOR UPDATE",
                        &[&id],
                    )?
                    .ok_or_else(|| AppError::bad("工具单件不存在、已作废或物资已停用"))?;
                    tx.query_one(
                        "UPDATE lab_stock_unit SET public_scan_enabled = true, public_borrow_enabled = (public_borrow_enabled OR $1) \
                         WHERE id = $2 RETURNING public_borrow_id::text",
                        &[&allow_guest, &id],
                    )?
                    .get(0)
                }
                _ => return Err(AppError::bad("扫码标签类型无效")),
            };
            let _ = crate::db::audit_event(&mut tx, "ENABLE", "guest_borrow_label", &format!("{kind}:{id}"), uid, &uname, "启用手机扫码标签");
            tx.commit()?;
            Ok(json!({ "kind": kind, "code": code }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/guest-borrows/labels/revoke
pub async fn revoke_guest_label(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:issue") && (auth.is_admin() || auth.has_role("MATERIAL"))) {
        return Err(AppError::forbidden("没有停用手机扫码标签权限"));
    }
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let id = body.get("id").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("物品编号无效"))?;
    let table = match kind.as_str() {
        "stock" => "lab_stock",
        "unit" => "lab_stock_unit",
        _ => return Err(AppError::bad("扫码标签类型无效")),
    };
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let updated = tx.execute(
                &format!("UPDATE {table} SET public_borrow_enabled = false, public_scan_enabled = false, public_borrow_id = gen_random_uuid() WHERE id = $1"),
                &[&id],
            )?;
            if updated == 0 {
                return Err(AppError::not_found("物品不存在"));
            }
            let _ = crate::db::audit_event(&mut tx, "REVOKE", "guest_borrow_label", &format!("{kind}:{id}"), uid, &uname, "停用并轮换手机扫码标签");
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "revoked": true })))
}

/// POST /api/lab/public-borrow/claim
pub async fn public_borrow_claim(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    use sha2::{Digest, Sha256};
    let raw_claim = body
        .get("claim")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64)
        .ok_or_else(|| AppError::bad("借用凭证无效，请重新扫码"))?
        .to_ascii_lowercase();
    let hashed = format!("{:x}", Sha256::digest(raw_claim.as_bytes()));

    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT g.status, g.return_requested_m, g.expected_return_date::text, g.rejection_reason, \
                            m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), g.issue_id, COALESCE(i.qty_m, 0) \
                     FROM lab_guest_borrow g \
                     JOIN lab_stock s ON s.id = g.stock_id \
                     JOIN lab_material m ON m.id = s.material_id \
                     LEFT JOIN lab_issue i ON i.id = g.issue_id \
                     WHERE g.claim_hash = $1 OR g.claim_hash = $2 \
                     LIMIT 1",
                    &[&hashed, &raw_claim],
                )?
                .ok_or_else(|| AppError::not_found("凭证无效或记录不存在"))?;
            let issue_id: Option<i64> = row.get(7);
            let issued_qty_m: i64 = row.get(8);
            let borrowed_qty_m = if issue_id.is_some() { issued_qty_m } else { 0 };
            Ok(json!({
                "status": row.get::<_, String>(0),
                "returnRequestedM": row.get::<_, Option<i64>>(1),
                "expectedReturnDate": row.get::<_, String>(2),
                "reason": row.get::<_, String>(3),
                "name": row.get::<_, String>(4),
                "spec": row.get::<_, String>(5),
                "unit": row.get::<_, String>(6),
                "borrowedQtyM": borrowed_qty_m,
                "damagedQtyM": 0,
                "lostQtyM": 0,
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/public-borrow/items/:kind/:code/requests
pub async fn public_borrow_request(
    State(state): State<AppState>,
    Path((kind, code)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    use sha2::{Digest, Sha256};
    let borrower = body.get("borrowerName").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("请填写借用人姓名"))?.to_string();
    let contact = body.get("contact").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("请填写联系方式"))?.to_string();
    let purpose = body.get("purpose").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("请填写借用用途"))?.to_string();
    let qty_m = parse_qty_m(&body)?;
    let expected = body.get("expectedReturnDate").and_then(|v| v.as_str()).unwrap_or("2099-12-31").trim().to_string();
    let claim_opt = body.get("claim").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase());

    let res = state
        .db
        .run(move |conn| {
            let (stock_id, unit_id): (i64, Option<i64>) = if kind == "unit" {
                let row = conn
                    .query_opt(
                        "SELECT u.stock_id, u.id FROM lab_stock_unit u JOIN lab_stock s ON s.id = u.stock_id \
                         WHERE u.public_borrow_id::text = $1 AND u.public_scan_enabled AND u.public_borrow_enabled AND u.state = 'in_stock'",
                        &[&code],
                    )?
                    .ok_or_else(|| AppError::bad("该单件未开放无账号领用或已借出"))?;
                if qty_m != 1000 {
                    return Err(AppError::bad("单件工具每次只能申请一件"));
                }
                (row.get(0), Some(row.get(1)))
            } else if let Some(row) = conn.query_opt(
                "SELECT s.id FROM lab_stock s WHERE s.public_borrow_id::text = $1 AND s.public_scan_enabled AND s.public_borrow_enabled AND s.qty_m >= $2",
                &[&code, &qty_m],
            )? {
                (row.get(0), None)
            } else {
                let sid: i64 = conn
                    .query_opt(
                        "SELECT s.id FROM lab_stock s JOIN lab_material m ON m.id = s.material_id
                         WHERE (m.code = $1 OR EXISTS(SELECT 1 FROM lab_material_barcode b WHERE b.material_id = m.id AND b.code = $1))
                           AND s.qty_m >= $2
                         ORDER BY s.id DESC LIMIT 1",
                        &[&code, &qty_m],
                    )?
                    .ok_or_else(|| AppError::bad("库存不足或物资不存在"))?
                    .get(0);
                (sid, None)
            };

            let ts = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
            let claim_hash = match &claim_opt {
                Some(c) => format!("{:x}", Sha256::digest(c.as_bytes())),
                None => format!("{:x}", Sha256::digest(format!("claim:{stock_id}:{borrower}:{ts}").as_bytes())),
            };
            let payload_hash = format!("{:x}", Sha256::digest(format!("payload:{stock_id}:{qty_m}:{purpose}").as_bytes()));
            if let Some(existing) = conn.query_opt(
                "SELECT payload_hash, status FROM lab_guest_borrow WHERE claim_hash = $1",
                &[&claim_hash],
            )? {
                let old_payload: String = existing.get(0);
                let old_status: String = existing.get(1);
                if old_payload != payload_hash {
                    return Err(AppError::conflict("同一借用凭证不能用于不同内容"));
                }
                return Ok(json!({ "accepted": true, "ok": true, "status": old_status, "claimToken": claim_hash }));
            }
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_guest_borrow(claim_hash, payload_hash, stock_id, unit_id, borrower_name, contact, purpose, quantity_m, expected_return_date, status)
                     VALUES($1, $2, $3, $4, $5, $6, $7, $8, NULLIF($9::text, '')::date, 'pending') RETURNING id",
                    &[&claim_hash, &payload_hash, &stock_id, &unit_id, &borrower, &contact, &purpose, &qty_m, &expected],
                )?
                .get(0);
            Ok(json!({ "accepted": true, "ok": true, "id": id, "status": "pending", "claimToken": claim_hash }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/public-borrow/return
pub async fn public_borrow_return(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    use sha2::{Digest, Sha256};
    if let Some(raw_claim) = body.get("claim").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string) {
        let hashed = format!("{:x}", Sha256::digest(raw_claim.to_ascii_lowercase().as_bytes()));
        let qty_m = parse_qty_m(&body)?;
        let res = state
            .db
            .run(move |conn| {
                let row = conn
                    .query_opt(
                        "SELECT id, status, unit_id, quantity_m FROM lab_guest_borrow WHERE claim_hash = $1 OR claim_hash = $2 FOR UPDATE",
                        &[&hashed, &raw_claim],
                    )?
                    .ok_or_else(|| AppError::not_found("凭证无效或记录不存在"))?;
                let id: i64 = row.get(0);
                let status: String = row.get(1);
                let unit_id: Option<i64> = row.get(2);
                let borrowed_m: i64 = row.get(3);
                if status != "issued" {
                    return Err(AppError::conflict("该借用当前不能申请归还"));
                }
                if unit_id.is_some() && qty_m != 1000 {
                    return Err(AppError::bad("单件工具归还数量必须为一件"));
                }
                if qty_m > borrowed_m {
                    return Err(AppError::conflict("申请归还数量超过尚未归还数量"));
                }
                conn.execute(
                    "UPDATE lab_guest_borrow SET return_requested_m = $1, return_requested_at = now(), version = version + 1 WHERE id = $2",
                    &[&qty_m, &id],
                )?;
                Ok(json!({ "requested": true, "quantityM": qty_m }))
            })
            .await?;
        return Ok(ajax_ok(res));
    }

    let id = body.get("id").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("借用单编号无效"))?;
    state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                "UPDATE lab_guest_borrow SET status = 'returned', returned_at = now(), version = version + 1 WHERE id = $1 AND status = 'issued'",
                &[&id],
            )?;
            if updated == 0 {
                return Err(AppError::bad("仅已借出状态可归还"));
            }
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// PATCH /api/lab/materials/categories/:id/profile
pub async fn patch_category_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let name = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if let Some(n) = name {
        state
            .db
            .run(move |conn| {
                conn.execute("UPDATE lab_material_category SET name = $1 WHERE id = $2", &[&n, &id])?;
                Ok(())
            })
            .await?;
    }
    Ok(ajax_ok(json!({ "ok": true })))
}

/// PATCH / DELETE /api/lab/materials/storage-places/:id
pub async fn patch_storage_place(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location", "materials:location", "materials:write"])?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::bad("存放位置名称不能为空且不超过60字符"));
    }
    let has_parent = body.get("parentId").is_some();
    let parent_id = body.get("parentId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    if parent_id == Some(id) {
        return Err(AppError::bad("上级库位不能是自身"));
    }
    let layers = body
        .get("layers")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok())))
        .filter(|n| *n > 0);
    if let Some(n) = layers {
        if n > 20 {
            return Err(AppError::bad("单次最多自动生成 20 层"));
        }
    }
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    state
        .db
        .run(move |conn| {
            let affected = if has_parent {
                conn.execute(
                    "UPDATE lab_storage_place SET name = $1, parent_id = $2, version = version + 1 WHERE id = $3",
                    &[&name, &parent_id, &id],
                )?
            } else {
                conn.execute(
                    "UPDATE lab_storage_place SET name = $1, version = version + 1 WHERE id = $2",
                    &[&name, &id],
                )?
            };
            if affected == 0 {
                return Err(AppError::not_found("库位不存在"));
            }
            if let Some(n) = layers {
                for i in 1..=n {
                    let layer_name = format!("第{i}层");
                    conn.execute(
                        "INSERT INTO lab_storage_place(name, parent_id, active, created_by)
                         VALUES($1, $2, true, $3) ON CONFLICT DO NOTHING",
                        &[&layer_name, &id, &actor],
                    )?;
                }
            }
            let _ = crate::db::audit_event(conn, "UPDATE", "storage_places", &id.to_string(), actor, &actor_name, &name);
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn delete_storage_place(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location", "materials:location", "materials:write"])?;
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    state
        .db
        .run(move |conn| {
            let affected = conn.execute(
                "UPDATE lab_storage_place SET active = false, version = version + 1 WHERE id = $1",
                &[&id],
            )?;
            if affected == 0 {
                return Err(AppError::not_found("库位不存在"));
            }
            let _ = crate::db::audit_event(conn, "DELETE", "storage_places", &id.to_string(), actor, &actor_name, "停用库位");
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/materials/stock/:scope/:id/opening
pub async fn get_stock_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let table = match scope.as_str() {
        "batches" => "lab_stock",
        "units" => "lab_stock_unit",
        _ => return Err(AppError::not_found("无效的开封对象类型")),
    };
    let id = require_positive_id(&id_raw, "id")?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    &format!("SELECT id, version, opened_date::text, opened_expiry FROM {table} WHERE id = $1"),
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("记录不存在"))?;
            Ok(json!({
                "id": row.get::<_, i64>(0),
                "version": row.get::<_, i32>(1),
                "openedDate": row.get::<_, Option<String>>(2),
                "openedExpiry": row.get::<_, Option<String>>(3),
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// PUT /api/lab/materials/stock/:scope/:id/opening
pub async fn update_stock_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:opening:write")) {
        return Err(AppError::forbidden("没有维护开封资料的权限"));
    }
    let table = match scope.as_str() {
        "batches" => "lab_stock",
        "units" => "lab_stock_unit",
        _ => return Err(AppError::not_found("无效的开封对象类型")),
    };
    let id = require_positive_id(&id_raw, "id")?;
    let version = body.get("version").and_then(|v| v.as_i64()).ok_or_else(|| AppError::bad("缺少版本号"))? as i32;
    let opened_date_raw = body.get("openedDate").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let opened_expiry = body.get("openedExpiry").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let opened_date = match opened_date_raw {
        Some(ref s) => Some(chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| AppError::bad("开封日期格式无效"))?),
        None => None,
    };
    if opened_date.is_none() && opened_expiry.is_some() {
        return Err(AppError::bad("登记开封后效期须先登记开封日期"));
    }

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let current: i32 = tx
                .query_opt(&format!("SELECT version FROM {table} WHERE id = $1 FOR UPDATE"), &[&id])?
                .ok_or_else(|| AppError::not_found("记录不存在"))?
                .get(0);
            if current != version {
                return Err(AppError::conflict("版本已变化，请重新读取"));
            }
            tx.execute(
                &format!("UPDATE {table} SET opened_date = $1, opened_expiry = $2, version = version + 1 WHERE id = $3"),
                &[&opened_date, &opened_expiry, &id],
            )?;
            let row = tx.query_one(
                &format!("SELECT id, version, opened_date::text, opened_expiry FROM {table} WHERE id = $1"),
                &[&id],
            )?;
            tx.commit()?;
            Ok(json!({
                "id": row.get::<_, i64>(0),
                "version": row.get::<_, i32>(1),
                "openedDate": row.get::<_, Option<String>>(2),
                "openedExpiry": row.get::<_, Option<String>>(3),
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}
