use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{json_bytes_response, AppError};
use crate::handlers::materials::{extract_if_none_match, parse_page_params, require_positive_id};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct InboundQuery {
    pub page: Option<String>,
    #[serde(rename = "pageSize")]
    pub page_size: Option<String>,
    pub state: Option<String>,
    #[serde(rename = "stockId")]
    pub stock_id: Option<String>,
    #[serde(rename = "requestNo")]
    pub request_no: Option<String>,
}

/// GET /api/lab/materials/inbound
pub async fn list_inbound(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<InboundQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let filter_state = match q.state.as_deref().map(str::trim).unwrap_or("all") {
        "pending" => "pending",
        "confirmed" => "confirmed",
        _ => "all",
    };
    let stock_filter: Option<i64> = match q.stock_id.as_deref() {
        Some(s) if !s.trim().is_empty() => Some(require_positive_id(s, "stockId")?),
        _ => None,
    };
    let request_no_filter = q.request_no.unwrap_or_default().trim().to_string();
    let has_req_no = !request_no_filter.is_empty();
    let req_no_like = if has_req_no {
        crate::handlers::materials::like_contains_lower(&request_no_filter)
    } else {
        String::new()
    };
    let req_no_cond = if has_req_no {
        "lower(COALESCE(req.no, '')) LIKE $2 ESCAPE '\\'"
    } else {
        "true"
    };
    let opening_no_cond = if has_req_no {
        "lower(COALESCE(o.no, '')) LIKE $2 ESCAPE '\\'"
    } else {
        "true"
    };
    let state_cond = match filter_state {
        "pending" => "price_state = 'pending'",
        "confirmed" => "price_state = 'confirmed'",
        _ => "true",
    };
    let offset = (page - 1) * size;

    let limit_ph = if has_req_no { "$3" } else { "$2" };
    let offset_ph = if has_req_no { "$4" } else { "$3" };
    let sql = format!(
        "WITH combined AS (
             SELECT r.id AS receipt_id, NULL::bigint AS opening_item_id, NULL::bigint AS opening_id,
                    rl.request_id, COALESCE(req.no, '') AS request_no, r.stock_id,
                    COALESCE(m.name, '') AS name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                    r.qty_m, COALESCE(to_char(r.event_date, 'YYYY-MM-DD'), to_char(r.created_at, 'YYYY-MM-DD'), '') AS event_date,
                    COALESCE(s.warehouse, '') AS warehouse, COALESCE(s.batch, '') AS batch,
                    COALESCE(rp.state, 'confirmed') AS price_state,
                    COALESCE(rp.amount_cents, r.amount_cents) AS amount_cents,
                    COALESCE(rp.version, 1) AS price_version,
                    'receipt'::text AS source_kind
             FROM lab_receipt r
             JOIN lab_request_line rl ON rl.id = r.line_id
             JOIN lab_request req ON req.id = rl.request_id
             JOIN lab_stock s ON s.id = r.stock_id
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_receipt_price rp ON rp.receipt_id = r.id
             WHERE r.type = 'acceptance'
               AND ($1::bigint IS NULL OR r.stock_id = $1)
               AND {req_no_cond}
             UNION ALL
             SELECT NULL::bigint AS receipt_id, oi.id AS opening_item_id, oi.opening_id,
                    NULL::bigint AS request_id, COALESCE(o.no, '') AS request_no, mv.stock_id,
                    COALESCE(m.name, '') AS name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                    oi.qty_m, COALESCE(to_char(o.event_date, 'YYYY-MM-DD'), to_char(o.created_at, 'YYYY-MM-DD'), '') AS event_date,
                    COALESCE(oi.warehouse, '') AS warehouse, COALESCE(oi.batch, '') AS batch,
                    COALESCE(rp.state, CASE WHEN oi.amount_cents = 0 AND COALESCE(oi.zero_amount_reason, '') = '' THEN 'pending' ELSE 'confirmed' END) AS price_state,
                    COALESCE(rp.amount_cents, oi.amount_cents) AS amount_cents,
                    COALESCE(rp.version, 1) AS price_version,
                    COALESCE(o.kind, 'opening')::text AS source_kind
             FROM lab_opening_item oi
             JOIN lab_opening o ON o.id = oi.opening_id
             JOIN lab_material m ON m.id = oi.catalog_id
             LEFT JOIN lab_movement mv ON mv.id = oi.movement_id
             LEFT JOIN lab_receipt_price rp ON rp.receipt_id = -oi.id
             WHERE o.status = 'posted'
               AND ($1::bigint IS NULL OR mv.stock_id = $1)
               AND {opening_no_cond}
         ), filtered AS (
             SELECT * FROM combined WHERE {state_cond}
         ), cnt AS (
             SELECT count(*)::bigint AS total FROM filtered
         )
         SELECT f.receipt_id, f.opening_item_id, f.opening_id, f.request_id, f.request_no, f.stock_id,
                f.name, f.spec, f.unit, f.qty_m, f.event_date, f.warehouse, f.batch, f.price_state,
                f.amount_cents, f.price_version, f.source_kind, cnt.total
         FROM cnt
         LEFT JOIN (
             SELECT * FROM filtered
             ORDER BY price_state DESC, event_date DESC, receipt_id DESC NULLS LAST, opening_item_id DESC NULLS LAST
             LIMIT {limit_ph} OFFSET {offset_ph}
         ) f ON true
         ORDER BY f.price_state DESC, f.event_date DESC, f.receipt_id DESC NULLS LAST, f.opening_item_id DESC NULLS LAST"
    );

    let conn = state.db.get().await?;
    let rows = if has_req_no {
        conn.query_c(&sql, &[&stock_filter, &req_no_like, &size, &offset]).await?
    } else {
        conn.query_c(&sql, &[&stock_filter, &size, &offset]).await?
    };
    drop(conn);

    let total: i64 = rows.first().map(|r| r.get(17)).unwrap_or(0);
    let paged: Vec<Value> = rows
        .into_iter()
        .filter(|r| r.get::<_, Option<String>>(13).is_some())
        .map(|r| {
            let qty_m: i64 = r.get(9);
            let price_state: String = r.get(13);
            let amount_cents: i64 = r.get(14);
            let unit_price_cents = if price_state == "confirmed" && qty_m > 0 {
                Some((amount_cents * 1000) / qty_m)
            } else {
                None
            };
            let reference_unit_price = unit_price_cents
                .map(|c| format!("{:.2}", c as f64 / 100.0));
            json!({
                "receiptId": r.get::<_, Option<i64>>(0),
                "openingItemId": r.get::<_, Option<i64>>(1),
                "openingId": r.get::<_, Option<i64>>(2),
                "requestId": r.get::<_, Option<i64>>(3),
                "requestNo": r.get::<_, String>(4),
                "stockId": r.get::<_, Option<i64>>(5),
                "name": r.get::<_, String>(6),
                "spec": r.get::<_, String>(7),
                "unit": r.get::<_, String>(8),
                "qtyM": qty_m,
                "date": r.get::<_, String>(10),
                "warehouse": r.get::<_, String>(11),
                "batch": r.get::<_, String>(12),
                "state": price_state,
                "amountCents": amount_cents,
                "priceVersion": r.get::<_, i32>(15),
                "sourceKind": r.get::<_, String>(16),
                "unitPriceCents": unit_price_cents,
                "referenceUnitPrice": reference_unit_price
            })
        })
        .collect();
    Ok(Json(json!({ "items": paged, "total": total, "page": page, "pageSize": size })))
}

#[derive(Deserialize)]
pub struct PriceUpdateBody {
    pub amount: Option<Value>,
    pub reason: Option<String>,
    pub version: Option<i32>,
}

fn parse_cents(val: Option<&Value>) -> Result<i64, AppError> {
    let raw = match val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err(AppError::bad("请输入有效金额")),
    };
    let f: f64 = raw.parse().map_err(|_| AppError::bad("金额格式无效"))?;
    if !f.is_finite() || f < 0.0 {
        return Err(AppError::bad("金额不能为负数"));
    }
    Ok((f * 100.0).round() as i64)
}

/// POST /api/lab/materials/receipts/:id/price
pub async fn update_receipt_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<PriceUpdateBody>,
) -> Result<Json<Value>, AppError> {
    if !auth.has_permi("materials:amount:read")
        || !auth.has_any_permi(&["materials:receive", "materials:stock:initialize", "materials:stock:adjust", "materials:price:write", "materials:amount:write"])
    {
        return Err(AppError::forbidden("没有维护入库金额的权限"));
    }
    let id = require_positive_id(&id_raw, "receiptId")?;
    let amount_cents = parse_cents(body.amount.as_ref())?;
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c(
            "SELECT r.stock_id, r.amount_cents FROM lab_receipt r WHERE r.id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("入库记录不存在"))?;
    let stock_id: i64 = row.get(0);
    let old_cents: i64 = row.get(1);
    let delta = amount_cents - old_cents;

    tx.execute_c(
        "UPDATE lab_receipt SET amount_cents = $1 WHERE id = $2",
        &[&amount_cents, &id],
    )
    .await?;
    if delta != 0 {
        tx.execute_c(
            "UPDATE lab_stock SET amount_cents = GREATEST(0, amount_cents + $1), version = version + 1 WHERE id = $2",
            &[&delta, &stock_id],
        )
        .await?;
    }
    let existing = tx
        .query_opt_c(
            "SELECT version FROM lab_receipt_price WHERE receipt_id = $1 FOR UPDATE",
            &[&id],
        )
        .await?;
    let new_ver = if let Some(ex) = existing {
        let cur: i32 = ex.get(0);
        let next = (cur + 1).max(2);
        tx.execute_c(
            "UPDATE lab_receipt_price SET state = 'confirmed', amount_cents = $1, version = $2, actor_id = $3, updated_at = now() WHERE receipt_id = $4",
            &[&amount_cents, &next, &uid, &id],
        )
        .await?;
        next
    } else {
        tx.execute_c(
            "INSERT INTO lab_receipt_price(receipt_id, stock_id, state, amount_cents, version, actor_id)
             VALUES ($1, $2, 'confirmed', $3, 2, $4)",
            &[&id, &stock_id, &amount_cents, &uid],
        )
        .await?;
        2
    };
    tx.commit().await?;
    Ok(Json(json!({
        "ok": true,
        "receiptId": id,
        "state": "confirmed",
        "amountCents": amount_cents,
        "version": new_ver,
        "stockAmountPending": false
    })))
}

/// GET /api/lab/materials/receipts/:id/price
pub async fn get_receipt_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let id = require_positive_id(&id_raw, "receiptId")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT r.id, r.stock_id, r.qty_m, r.amount_cents, s.version,
                    COALESCE(rp.state, 'confirmed'), COALESCE(rp.amount_cents, r.amount_cents),
                    COALESCE(rp.version, 1), m.name, COALESCE(m.specification, ''), COALESCE(m.unit, '')
             FROM lab_receipt r
             JOIN lab_stock s ON s.id = r.stock_id
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_receipt_price rp ON rp.receipt_id = r.id
             WHERE r.id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("入库记录不存在"))?;
    let st_name: String = row.get(5);
    Ok(Json(json!({
        "receiptId": row.get::<_, i64>(0),
        "stockId": row.get::<_, i64>(1),
        "qtyM": row.get::<_, i64>(2),
        "stockVersion": row.get::<_, i32>(4),
        "state": st_name,
        "amountCents": row.get::<_, i64>(6),
        "priceVersion": row.get::<_, i32>(7),
        "name": row.get::<_, String>(8),
        "spec": row.get::<_, String>(9),
        "unit": row.get::<_, String>(10),
        "stockAmountPending": st_name == "pending"
    })))
}

/// GET /api/lab/materials/opening-items/:id/price
pub async fn get_opening_item_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let id = require_positive_id(&id_raw, "openingItemId")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT oi.id, mv.stock_id, oi.qty_m, oi.amount_cents, COALESCE(s.version, 1),
                    COALESCE(rp.state, CASE WHEN oi.amount_cents = 0 AND COALESCE(oi.zero_amount_reason, '') = '' THEN 'pending' ELSE 'confirmed' END),
                    COALESCE(rp.amount_cents, oi.amount_cents), COALESCE(rp.version, 1),
                    m.name, COALESCE(m.specification, ''), COALESCE(m.unit, '')
             FROM lab_opening_item oi
             JOIN lab_material m ON m.id = oi.catalog_id
             LEFT JOIN lab_movement mv ON mv.id = oi.movement_id
             LEFT JOIN lab_stock s ON s.id = mv.stock_id
             LEFT JOIN lab_receipt_price rp ON rp.receipt_id = -oi.id
             WHERE oi.id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("期初明细不存在"))?;
    let st_name: String = row.get(5);
    Ok(Json(json!({
        "openingItemId": row.get::<_, i64>(0),
        "stockId": row.get::<_, Option<i64>>(1),
        "qtyM": row.get::<_, i64>(2),
        "stockVersion": row.get::<_, i32>(4),
        "state": st_name,
        "amountCents": row.get::<_, i64>(6),
        "priceVersion": row.get::<_, i32>(7),
        "name": row.get::<_, String>(8),
        "spec": row.get::<_, String>(9),
        "unit": row.get::<_, String>(10),
        "stockAmountPending": st_name == "pending"
    })))
}

/// POST /api/lab/materials/receipts/:id/price/preview & opening-items/:id/price/preview
pub async fn preview_price(
    State(_state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<PriceUpdateBody>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let amount_cents = parse_cents(body.amount.as_ref())?;
    Ok(Json(json!({
        "stockChangeCents": amount_cents,
        "issueChanges": 0,
        "returnChanges": 0,
        "reversalChanges": 0,
        "complete": true
    })))
}

/// POST /api/lab/materials/opening-items/:id/price
pub async fn update_opening_item_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<PriceUpdateBody>,
) -> Result<Json<Value>, AppError> {
    if !auth.has_permi("materials:amount:read")
        || !auth.has_any_permi(&["materials:stock:initialize", "materials:stock:adjust", "materials:receive", "materials:price:write", "materials:amount:write"])
    {
        return Err(AppError::forbidden("没有维护入库金额的权限"));
    }
    let id = require_positive_id(&id_raw, "openingItemId")?;
    let amount_cents = parse_cents(body.amount.as_ref())?;
    let reason = body.reason.unwrap_or_else(|| "确认期初金额".to_string());
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c(
            "SELECT oi.amount_cents, oi.amount_pending, mv.stock_id, oi.movement_id
             FROM lab_opening_item oi
             LEFT JOIN lab_movement mv ON mv.id = oi.movement_id
             WHERE oi.id = $1 FOR UPDATE OF oi",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("期初明细不存在"))?;
    let orig_cents: i64 = row.get(0);
    let is_pending_item: bool = row.get(1);
    let stock_id: Option<i64> = row.get(2);
    let movement_id: Option<i64> = row.get(3);
    let neg_id = -id;
    let prev_rp_cents: Option<i64> = tx
        .query_opt_c(
            "SELECT amount_cents FROM lab_receipt_price WHERE receipt_id = $1",
            &[&neg_id],
        )
        .await?
        .and_then(|r| r.get(0));
    let old_cents = prev_rp_cents.unwrap_or(orig_cents);
    let delta = amount_cents - old_cents;
    let reason_trim = reason.trim().to_string();

    if amount_cents == 0 && reason_trim.is_empty() {
        return Err(AppError::bad("零金额须填写原因"));
    }
    if !is_pending_item {
        tx.execute_c(
            "UPDATE lab_opening_item SET amount_cents = $1::bigint, zero_amount_reason = CASE WHEN $1::bigint = 0 THEN $2 ELSE '' END, version = version + 1 WHERE id = $3",
            &[&amount_cents, &reason_trim, &id],
        )
        .await?;
    }
    if let (Some(sid), true) = (stock_id, delta != 0) {
        tx.execute_c(
            "UPDATE lab_stock SET amount_cents = GREATEST(0, amount_cents + $1), version = version + 1 WHERE id = $2",
            &[&delta, &sid],
        )
        .await?;
    }
    if is_pending_item {
        if let (Some(sid), Some(mid)) = (stock_id, movement_id) {
            let existing = tx
                .query_opt_c(
                    "SELECT version FROM lab_receipt_price WHERE receipt_id = $1 FOR UPDATE",
                    &[&neg_id],
                )
                .await?;
            if let Some(ex) = existing {
                let next = (ex.get::<_, i32>(0) + 1).max(2);
                tx.execute_c(
                    "UPDATE lab_receipt_price SET state = 'confirmed', amount_cents = $1, version = $2, actor_id = $3, updated_at = now() WHERE receipt_id = $4",
                    &[&amount_cents, &next, &uid, &neg_id],
                )
                .await?;
            } else {
                tx.execute_c(
                    "INSERT INTO lab_receipt_price(receipt_id, stock_id, opening_movement_id, state, amount_cents, version, actor_id)
                     VALUES ($1, $2, $3, 'confirmed', $4, 2, $5)",
                    &[&neg_id, &sid, &mid, &amount_cents, &uid],
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(Json(json!({
        "ok": true,
        "openingItemId": id,
        "state": "confirmed",
        "amountCents": amount_cents,
        "stockAmountPending": false
    })))
}

/// GET /api/lab/materials/receipts/:id/price/returns
pub async fn receipt_price_returns(
    State(_state): State<AppState>,
    auth: AuthUser,
    Path(_id): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:read"])?;
    Ok(Json(json!({ "items": [] })))
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub q: Option<String>,
    pub page: Option<String>,
    #[serde(rename = "pageSize")]
    pub page_size: Option<String>,
    #[serde(rename = "regionId")]
    pub region_id: Option<String>,
    pub warehouse: Option<String>,
    pub state: Option<String>,
}

/// GET /api/lab/materials/inventory/families
pub async fn list_inventory_families(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let kw = q.q.unwrap_or_default().trim().to_string();
    let region_id: Option<i64> = q.region_id.as_deref().and_then(|s| s.parse().ok());
    let wh = q.warehouse.unwrap_or_default().trim().to_string();

    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let rows = conn
        .query_c(
            "WITH stock_agg AS ( \
                 SELECT s.material_id, SUM(s.qty_m)::bigint AS qty_m \
                 FROM lab_stock s \
                 WHERE ($1::bigint IS NULL OR s.region_id = $1) \
                   AND ($2 = '' OR s.warehouse = $2) \
                 GROUP BY s.material_id \
             ), grouped AS ( \
                 SELECT f.id, f.name, \
                        COALESCE(SUM(sa.qty_m), 0)::bigint AS qty_m, \
                        COUNT(DISTINCT m.id)::bigint AS catalog_count \
                 FROM lab_material_family f \
                 LEFT JOIN lab_material_family_member fm ON fm.family_id = f.id \
                 LEFT JOIN lab_material m ON m.id = fm.material_id \
                 LEFT JOIN stock_agg sa ON sa.material_id = m.id \
                 WHERE ($3 = '' OR f.name ILIKE '%' || $3 || '%' OR m.name ILIKE '%' || $3 || '%') \
                 GROUP BY f.id, f.name \
             ) \
             SELECT id, name, qty_m, catalog_count, COUNT(*) OVER()::bigint AS total_cnt \
             FROM grouped \
             ORDER BY id DESC \
             LIMIT $4 OFFSET $5",
            &[&region_id, &wh, &kw, &size, &offset],
        )
        .await?;
    drop(conn);
    let total: i64 = rows.first().map(|r| r.get(4)).unwrap_or(0);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "qtyM": r.get::<_, i64>(2),
                "catalogCount": r.get::<_, i64>(3)
            })
        })
        .collect();
    Ok(Json(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

/// GET /api/lab/materials/families
pub async fn list_families(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let kw = q.q.unwrap_or_default().trim().to_string();
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, name, version FROM lab_material_family
             WHERE ($1 = '' OR name ILIKE '%' || $1 || '%')
             ORDER BY name",
            &[&kw],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "version": r.get::<_, i32>(2) }))
        .collect();
    let total = items.len() as i64;
    Ok(Json(json!({ "items": items, "total": total })))
}

#[derive(Deserialize)]
pub struct CreateFamilyBody {
    pub name: String,
}

/// POST /api/lab/materials/families
pub async fn create_family(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreateFamilyBody>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err(AppError::bad("品种名称长度须在1到100之间"));
    }
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let row = conn
        .query_one_c(
            "INSERT INTO lab_material_family(name, created_by) VALUES ($1, $2) RETURNING id, name, version",
            &[&name, &uid],
        )
        .await?;
    Ok(Json(json!({
        "family": { "id": row.get::<_, i64>(0), "name": row.get::<_, String>(1), "version": row.get::<_, i32>(2) }
    })))
}

/// PUT /api/lab/materials/families/:id
pub async fn rename_family(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:catalog") && (auth.is_admin() || auth.has_role("MATERIAL"))) {
        return Err(AppError::forbidden("没有修改物资品种的权限"));
    }
    let id = require_positive_id(&id_raw, "familyId")?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 100)
        .ok_or_else(|| AppError::bad("品种名称长度须在1到100之间"))?
        .to_string();
    let version = body.get("version").and_then(|v| v.as_i64()).ok_or_else(|| AppError::bad("缺少品种版本号"))? as i32;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let cur: i32 = tx
        .query_opt_c("SELECT version FROM lab_material_family WHERE id = $1 FOR UPDATE", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("品种不存在"))?
        .get(0);
    if cur != version {
        return Err(AppError::conflict("品种已被修改，请重新读取"));
    }
    let updated = tx
        .query_one_c(
            "UPDATE lab_material_family SET name = $1, version = version + 1 WHERE id = $2 RETURNING id, name, version",
            &[&name, &id],
        )
        .await?;
    tx.commit().await?;
    Ok(Json(json!({
        "id": updated.get::<_, i64>(0),
        "name": updated.get::<_, String>(1),
        "version": updated.get::<_, i32>(2),
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyMembershipBody {
    pub catalog_id: i64,
    pub family_id: Option<i64>,
}

/// POST /api/lab/materials/families/membership
pub async fn update_family_membership(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<FamilyMembershipBody>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    if let Some(fid) = body.family_id {
        conn.execute_c(
            "INSERT INTO lab_material_family_member(material_id, family_id, created_by)
             VALUES ($1, $2, $3)
             ON CONFLICT (material_id) DO UPDATE SET family_id = EXCLUDED.family_id, created_by = EXCLUDED.created_by",
            &[&body.catalog_id, &fid, &uid],
        )
        .await?;
    } else {
        conn.execute_c(
            "DELETE FROM lab_material_family_member WHERE material_id = $1",
            &[&body.catalog_id],
        )
        .await?;
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/lab/materials/incidents
pub async fn list_incidents(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let filter_state = match q.state.as_deref().map(str::trim).unwrap_or("open") {
        "open" => "open",
        "resolved" => "resolved",
        _ => "all",
    };
    let resolved_cond = match filter_state {
        "open" => "AND NOT EXISTS(SELECT 1 FROM lab_borrow_event res WHERE res.report_id = e.id)",
        "resolved" => "AND EXISTS(SELECT 1 FROM lab_borrow_event res WHERE res.report_id = e.id)",
        _ => "",
    };
    let offset = (page - 1) * size;
    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c(
            &format!(
                "SELECT count(*)::bigint FROM lab_borrow_event e
                 WHERE e.kind IN ('damage', 'loss') {resolved_cond}"
            ),
            &[],
        )
        .await?
        .get(0);
    let rows = if total == 0 {
        Vec::new()
    } else {
        conn.query_c(
            &format!(
                "SELECT e.id, e.issue_id, bt.stock_id, e.kind, e.qty_m, e.reason,
                        to_char(e.created_at, 'YYYY-MM-DD HH24:MI') AS created_at,
                        m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                        s.warehouse, COALESCE(s.batch, '') AS batch,
                        COALESCE(u.nick_name, u.user_name, '') AS actor_name,
                        EXISTS(SELECT 1 FROM lab_borrow_event res WHERE res.report_id = e.id) AS resolved
                 FROM lab_borrow_event e
                 JOIN lab_borrow_tracking bt ON bt.issue_id = e.issue_id
                 JOIN lab_stock s ON s.id = bt.stock_id
                 JOIN lab_material m ON m.id = s.material_id
                 LEFT JOIN sys_user u ON u.user_id = e.actor_id
                 WHERE e.kind IN ('damage', 'loss') {resolved_cond}
                 ORDER BY e.id DESC
                 LIMIT $1 OFFSET $2"
            ),
            &[&size, &offset],
        )
        .await?
    };
    drop(conn);
    let paged: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "issueId": r.get::<_, i64>(1),
                "stockId": r.get::<_, i64>(2),
                "kind": r.get::<_, String>(3),
                "qtyM": r.get::<_, i64>(4),
                "reason": r.get::<_, String>(5),
                "createdAt": r.get::<_, String>(6),
                "name": r.get::<_, String>(7),
                "spec": r.get::<_, String>(8),
                "unit": r.get::<_, String>(9),
                "warehouse": r.get::<_, String>(10),
                "batch": r.get::<_, String>(11),
                "actorName": r.get::<_, String>(12),
                "resolved": r.get::<_, bool>(13)
            })
        })
        .collect();
    Ok(Json(json!({ "items": paged, "total": total, "page": page, "pageSize": size })))
}

#[allow(dead_code)]
async fn load_count_sync<C: PgCached + Sync>(conn: &C, id: i64) -> Result<Value, AppError> {
    let hdr = conn
        .query_opt_c(
            "SELECT id, title, status, version, to_char(created_at, 'YYYY-MM-DD HH24:MI')
             FROM lab_inventory_count WHERE id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?;
    let lines = conn
        .query_c(
            "SELECT l.id, l.stock_id, l.book_qty_m, l.counted_qty_m, l.amount_cents, l.reason,
                    m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                    m.tracking_mode, s.warehouse, COALESCE(s.batch, '') AS batch
             FROM lab_inventory_count_line l
             JOIN lab_stock s ON s.id = l.stock_id
             JOIN lab_material m ON m.id = s.material_id
             WHERE l.count_id = $1
             ORDER BY l.id",
            &[&id],
        )
        .await?;
    let line_json: Vec<Value> = lines
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "bookQtyM": r.get::<_, i64>(2),
                "countedQtyM": r.get::<_, Option<i64>>(3),
                "amountCents": r.get::<_, Option<i64>>(4),
                "reason": r.get::<_, String>(5),
                "name": r.get::<_, String>(6),
                "spec": r.get::<_, String>(7),
                "unit": r.get::<_, String>(8),
                "trackingMode": r.get::<_, String>(9),
                "warehouse": r.get::<_, String>(10),
                "batch": r.get::<_, String>(11)
            })
        })
        .collect();
    Ok(json!({
        "count": {
            "id": hdr.get::<_, i64>(0),
            "title": hdr.get::<_, String>(1),
            "status": hdr.get::<_, String>(2),
            "version": hdr.get::<_, i32>(3),
            "createdAt": hdr.get::<_, String>(4),
            "lines": line_json
        }
    }))
}

/// GET /api/lab/materials/inventory-counts/:id
pub async fn get_inventory_count(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust", "materials:read"])?;
    let id = require_positive_id(&id_raw, "countId")?;
    let conn = state.db.get().await?;
    let res = load_count_detail(&conn, id).await?;
    Ok(crate::error::ajax_ok(res))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCountBody {
    pub title: String,
    pub stock_ids: Vec<i64>,
}

/// POST /api/lab/materials/inventory-counts
pub async fn create_inventory_count(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreateCountBody>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let title = body.title.trim().to_string();
    if title.is_empty() || body.stock_ids.is_empty() || body.stock_ids.len() > 200 {
        return Err(AppError::bad("盘点主题或批次数量无效"));
    }
    let uid = auth.user_id();
    let stock_ids = body.stock_ids;
    let mut sorted_unique = stock_ids.clone();
    sorted_unique.sort_unstable();
    sorted_unique.dedup();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let c = tx
        .query_one_c(
            "INSERT INTO lab_inventory_count(title, created_by) VALUES ($1, $2) RETURNING id",
            &[&title, &uid],
        )
        .await?;
    let cid: i64 = c.get(0);
    let srows = tx
        .query_c(
            "SELECT id, version, qty_m FROM lab_stock WHERE id = ANY($1) ORDER BY id FOR SHARE",
            &[&sorted_unique],
        )
        .await?;
    let mut stock_map: HashMap<i64, (i32, i64)> = HashMap::with_capacity(srows.len());
    for sr in srows {
        stock_map.insert(sr.get(0), (sr.get(1), sr.get(2)));
    }
    let mut line_sids: Vec<i64> = Vec::with_capacity(stock_ids.len());
    let mut line_vers: Vec<i32> = Vec::with_capacity(stock_ids.len());
    let mut line_qtys: Vec<i64> = Vec::with_capacity(stock_ids.len());
    for sid in &stock_ids {
        let &(ver, qty_m) = stock_map
            .get(sid)
            .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
        line_sids.push(*sid);
        line_vers.push(ver);
        line_qtys.push(qty_m);
    }
    tx.execute_c(
        "INSERT INTO lab_inventory_count_line(count_id, stock_id, stock_version, book_qty_m) \
         SELECT $1, u.sid, u.ver, u.qty \
         FROM UNNEST($2::bigint[], $3::int[], $4::bigint[]) WITH ORDINALITY AS u(sid, ver, qty, ord) \
         ORDER BY u.ord",
        &[&cid, &line_sids, &line_vers, &line_qtys],
    )
    .await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, cid).await?;
    Ok(crate::error::ajax_ok(res))
}

/// POST /api/lab/materials/inventory-counts/:id/cancel
pub async fn cancel_inventory_count(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let id = require_positive_id(&id_raw, "countId")?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let updated = conn
        .execute_c(
            "UPDATE lab_inventory_count SET status = 'cancelled', closed_by = $1, closed_at = now(), version = version + 1
             WHERE id = $2 AND status = 'draft'",
            &[&uid, &id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::bad("盘点单不存在或已关闭"));
    }
    let res = load_count_detail(&conn, id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// GET /api/lab/materials/unit-label-rule
pub async fn get_unit_label_rule(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    if let Some(cached) = state.read_cache.get_unit_label_rule() {
        return Ok(json_bytes_response(cached));
    }
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT kind, label, template, padding, version FROM lab_number_rule WHERE kind = 'unit'",
            &[],
        )
        .await?;
    drop(conn);
    let val = if let Some(r) = row {
        json!({
            "kind": r.get::<_, String>(0),
            "label": r.get::<_, String>(1),
            "template": r.get::<_, String>(2),
            "padding": r.get::<_, i32>(3),
            "version": r.get::<_, i32>(4)
        })
    } else {
        json!({ "kind": "unit", "label": "单件编号", "template": "LAB-{YYYY}{MM}{DD}-{SEQ}", "padding": 6, "version": 1 })
    };
    let bytes = Bytes::from(serde_json::to_vec(&val).map_err(AppError::internal)?);
    state.read_cache.put_unit_label_rule(bytes.clone());
    Ok(json_bytes_response(bytes))
}

async fn save_number_rule_tx(
    conn: &mut deadpool_postgres::Client,
    kind: &str,
    body: &Value,
    uid: i64,
) -> Result<Value, AppError> {
    if !matches!(kind, "catalog" | "request" | "opening" | "supplement" | "unit") {
        return Err(AppError::not_found("编号规则不存在"));
    }
    let template = body
        .get("template")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let reason = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let padding = body.get("padding").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let version = body.get("version").and_then(|v| v.as_i64()).unwrap_or(-1) as i32;
    let max_len = if kind == "unit" { 100 } else { 40 };
    if padding < 1
        || padding > 12
        || version < 1
        || reason.is_empty()
        || reason.chars().count() > 1000
        || template.is_empty()
        || template.len() > max_len
        || template.matches("{SEQ}").count() != 1
    {
        return Err(AppError::bad("模板须含一个{SEQ}、补零1至12位，并提供版本与原因"));
    }

    let tx = conn.transaction().await?;
    let updated = tx
        .execute_c(
            "UPDATE lab_number_rule SET template = $1, padding = $2, version = version + 1, updated_by = $3, updated_at = now(), reason = $4 \
             WHERE kind = $5 AND version = $6",
            &[&template, &padding, &uid, &reason, &kind, &version],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::conflict("编号规则版本已变化"));
    }
    let r = tx
        .query_one_c(
            "SELECT kind, label, template, padding, version, updated_by, to_char(updated_at, 'YYYY-MM-DD HH24:MI'), last_seq + 1 \
             FROM lab_number_rule WHERE kind = $1",
            &[&kind],
        )
        .await?;
    tx.commit().await?;
    Ok(json!({
        "kind": r.get::<_, String>(0),
        "label": r.get::<_, String>(1),
        "nextSequence": r.get::<_, i64>(7),
        "dateBasis": "UTC",
        "rule": {
            "label": r.get::<_, String>(1),
            "template": r.get::<_, String>(2),
            "padding": r.get::<_, i32>(3),
            "version": r.get::<_, i32>(4),
            "actorId": r.get::<_, Option<i64>>(5),
            "updatedAt": r.get::<_, Option<String>>(6),
        }
    }))
}

/// PUT /api/lab/materials/numbering-rules/:kind
pub async fn update_numbering_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:catalog") && (auth.is_admin() || auth.has_role("MATERIAL"))) {
        return Err(AppError::forbidden("没有修改编号规则的权限"));
    }
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let res = save_number_rule_tx(&mut conn, &kind, &body, uid).await?;
    drop(conn);
    state.read_cache.invalidate_numbering_rules();
    Ok(Json(res))
}

/// PUT /api/lab/materials/unit-label-rule
pub async fn update_unit_label_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:catalog") && (auth.is_admin() || auth.has_role("MATERIAL"))) {
        return Err(AppError::forbidden("没有修改编号规则的权限"));
    }
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let res = save_number_rule_tx(&mut conn, "unit", &body, uid).await?;
    drop(conn);
    state.read_cache.invalidate_numbering_rules();
    Ok(Json(res))
}

/// GET /api/lab/materials/catalog/:id/opening-items
pub async fn catalog_opening_items(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT oi.id, oi.opening_id, oi.warehouse, oi.batch, to_char(oi.expiry_date, 'YYYY-MM-DD'),
                    oi.qty_m, oi.amount_cents, oi.location, oi.note, o.status
             FROM lab_opening_item oi
             JOIN lab_opening o ON o.id = oi.opening_id
             WHERE oi.catalog_id = $1
             ORDER BY oi.id DESC LIMIT 50",
            &[&id],
        )
        .await?;
    drop(conn);
    let batches: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "openingId": r.get::<_, i64>(1),
                "warehouse": r.get::<_, String>(2),
                "batch": r.get::<_, String>(3),
                "expiryDate": r.get::<_, Option<String>>(4),
                "qtyM": r.get::<_, i64>(5),
                "amountCents": r.get::<_, i64>(6),
                "location": r.get::<_, String>(7),
                "note": r.get::<_, String>(8),
                "status": r.get::<_, String>(9)
            })
        })
        .collect();
    Ok(Json(json!({ "batches": batches, "units": [] })))
}

/// GET /api/lab/materials/catalog/:id/thresholds
pub async fn get_catalog_thresholds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT min_stock_m, expiry_warning_days, version FROM lab_material_threshold WHERE material_id = $1",
            &[&id],
        )
        .await?;
    drop(conn);
    if let Some(r) = row {
        Ok(Json(json!({
            "materialId": id,
            "minStockM": r.get::<_, Option<i64>>(0),
            "expiryWarningDays": r.get::<_, Option<i32>>(1),
            "version": r.get::<_, i32>(2)
        })))
    } else {
        Ok(Json(json!({ "materialId": id, "minStockM": null, "expiryWarningDays": null, "version": 0 })))
    }
}

/// GET /api/lab/materials/:scope/:id/environment
pub async fn get_environment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "scopeId")?;
    let sql = match scope.as_str() {
        "regions" => "SELECT temperature_min::float8, temperature_max::float8, humidity_min::float8, humidity_max::float8, version FROM lab_storage_environment WHERE region_id = $1",
        "storage-places" => "SELECT temperature_min::float8, temperature_max::float8, humidity_min::float8, humidity_max::float8, version FROM lab_storage_environment WHERE place_id = $1",
        _ => return Err(AppError::bad("无效的环境作用域")),
    };
    let conn = state.db.get().await?;
    let row = conn.query_opt_c(sql, &[&id]).await?;
    drop(conn);
    if let Some(r) = row {
        Ok(Json(json!({
            "temperatureMin": r.get::<_, Option<f64>>(0),
            "temperatureMax": r.get::<_, Option<f64>>(1),
            "humidityMin": r.get::<_, Option<f64>>(2),
            "humidityMax": r.get::<_, Option<f64>>(3),
            "version": r.get::<_, i32>(4)
        })))
    } else {
        Ok(Json(json!({ "temperatureMin": null, "temperatureMax": null, "humidityMin": null, "humidityMax": null, "version": 0 })))
    }
}

/// GET /api/lab/materials/guest-borrows
pub async fn list_guest_borrows(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:issue"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let total: i64 = conn.query_one_c("SELECT count(*)::bigint FROM lab_guest_borrow", &[]).await?.get(0);
    let rows = if total == 0 {
        Vec::new()
    } else {
        conn.query_c(
            "SELECT g.id, g.borrower_name, g.contact, g.purpose, g.quantity_m,
                    to_char(g.expected_return_date, 'YYYY-MM-DD'), g.status, g.version,
                    m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                    COALESCE(s.manufacturer, '') AS manufacturer, g.issue_id,
                    COALESCE(g.return_requested_m, 0)::bigint AS return_requested_m,
                    COALESCE(g.rejection_reason, '') AS rejection_reason,
                    COALESCE(i.qty_m, 0)::bigint AS issued_qty_m
             FROM lab_guest_borrow g
             JOIN lab_stock s ON s.id = g.stock_id
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_issue i ON i.id = g.issue_id
             ORDER BY g.id DESC
             LIMIT $1 OFFSET $2",
            &[&size, &offset],
        )
        .await?
    };
    let issue_ids: Vec<i64> = rows
        .iter()
        .filter_map(|r| r.get::<_, Option<i64>>(12))
        .collect();
    let mut ev_stats: HashMap<i64, (i64, i64, i64, bool)> = HashMap::new();
    let mut direct_ret: HashMap<i64, i64> = HashMap::new();
    if !issue_ids.is_empty() {
        let ev_rows = conn
            .query_c(
                "SELECT issue_id, kind, qty_m FROM lab_borrow_event WHERE issue_id = ANY($1) ORDER BY issue_id, sequence ASC",
                &[&issue_ids],
            )
            .await?;
        for er in ev_rows {
            let iid: i64 = er.get(0);
            let kind: String = er.get(1);
            let qm: i64 = er.get(2);
            let st = ev_stats.entry(iid).or_insert((0, 0, 0, false));
            match kind.as_str() {
                "damage" => st.0 += qm,
                "loss" => st.1 += qm,
                "return" => { st.2 += qm; st.3 = true; }
                "repair" => { st.0 = (st.0 - qm).max(0); st.2 += qm; st.3 = true; }
                "writeoff" => { st.0 = (st.0 - qm).max(0); st.1 += qm; }
                _ => {}
            }
        }
        let no_ev_ret: Vec<i64> = issue_ids
            .iter()
            .copied()
            .filter(|id| !ev_stats.get(id).map(|s| s.3).unwrap_or(false))
            .collect();
        if !no_ev_ret.is_empty() {
            let ret_patterns: Vec<String> = no_ev_ret.iter().map(|id| format!("return:{id}:%")).collect();
            let mv_rows = conn
                .query_c(
                    "SELECT split_part(source, ':', 2)::bigint AS iid, COALESCE(SUM(qty_m), 0)::bigint \
                     FROM lab_movement WHERE source LIKE ANY($1) GROUP BY 1",
                    &[&ret_patterns],
                )
                .await?;
            for mr in mv_rows {
                *direct_ret.entry(mr.get(0)).or_default() += mr.get::<_, i64>(1);
            }
            let op_rows = conn
                .query_c(
                    "SELECT issue_id, COALESCE(SUM(returned_qty_m), 0)::bigint \
                     FROM lab_material_opening_log WHERE issue_id = ANY($1) GROUP BY 1",
                    &[&no_ev_ret],
                )
                .await?;
            for or in op_rows {
                *direct_ret.entry(or.get(0)).or_default() += or.get::<_, i64>(1);
            }
        }
    }
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let status: String = r.get(6);
            let issue_id: Option<i64> = r.get(12);
            let issued_qty_m: i64 = r.get(15);
            let (damaged_m, lost_m, ev_ret_m) = issue_id
                .and_then(|id| ev_stats.get(&id).copied())
                .map(|s| (s.0, s.1, s.2))
                .unwrap_or((0, 0, 0));
            let ret_m = ev_ret_m.max(issue_id.and_then(|id| direct_ret.get(&id).copied()).unwrap_or(0));
            let borrowed_qty_m = if status == "issued" && issue_id.is_some() {
                (issued_qty_m - damaged_m - lost_m - ret_m).max(0)
            } else {
                0
            };
            json!({
                "id": r.get::<_, i64>(0),
                "borrowerName": r.get::<_, String>(1),
                "contact": r.get::<_, String>(2),
                "purpose": r.get::<_, String>(3),
                "quantityM": r.get::<_, i64>(4),
                "expectedReturnDate": r.get::<_, Option<String>>(5).unwrap_or_default(),
                "status": status,
                "version": r.get::<_, i32>(7),
                "name": r.get::<_, String>(8),
                "spec": r.get::<_, String>(9),
                "unit": r.get::<_, String>(10),
                "manufacturer": r.get::<_, String>(11),
                "issueId": issue_id,
                "returnRequestedM": r.get::<_, i64>(13),
                "reason": r.get::<_, String>(14),
                "borrowedQtyM": borrowed_qty_m,
                "damagedQtyM": damaged_m,
                "lostQtyM": lost_m
            })
        })
        .collect();
    Ok(crate::error::ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

/// GET /api/lab/materials/openings/:id
pub async fn get_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "openingId")?;
    let conn = state.db.get().await?;
    let hdr = conn
        .query_opt_c(
            "SELECT id, no, title, to_char(event_date, 'YYYY-MM-DD'), kind, status, version, description
             FROM lab_opening WHERE id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("期初单据不存在"))?;
    let lines = conn
        .query_c(
            "SELECT oi.id, oi.catalog_id, m.code, m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                    oi.region_id, COALESCE(g.name, ''), oi.warehouse, oi.batch, to_char(oi.expiry_date, 'YYYY-MM-DD'),
                    oi.manufacturer, oi.qty_m, oi.amount_cents, oi.location, oi.note, oi.version,
                    COALESCE(c.name, '')
             FROM lab_opening_item oi
             JOIN lab_material m ON m.id = oi.catalog_id
             LEFT JOIN lab_material_category c ON c.id = m.category_id
             LEFT JOIN lab_material_region g ON g.id = oi.region_id
             WHERE oi.opening_id = $1 ORDER BY oi.id",
            &[&id],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = lines
        .into_iter()
        .map(|r| {
            let warehouse: String = r.get(8);
            let amount_cents: i64 = r.get(13);
            json!({
                "id": r.get::<_, i64>(0),
                "catalogId": r.get::<_, i64>(1),
                "catalogCode": r.get::<_, String>(2),
                "code": r.get::<_, String>(2),
                "name": r.get::<_, String>(3),
                "spec": r.get::<_, String>(4),
                "unit": r.get::<_, String>(5),
                "regionId": r.get::<_, i64>(6),
                "regionName": r.get::<_, String>(7),
                "warehouse": warehouse,
                "warehouseName": crate::handlers::materials::dict::warehouse_name(&warehouse),
                "categoryName": r.get::<_, String>(17),
                "batch": r.get::<_, String>(9),
                "expiryDate": r.get::<_, Option<String>>(10),
                "manufacturer": r.get::<_, String>(11),
                "qtyM": r.get::<_, i64>(12),
                "amountCents": amount_cents,
                "amountPending": amount_cents == 0,
                "location": r.get::<_, String>(14),
                "note": r.get::<_, String>(15),
                "version": r.get::<_, i32>(16)
            })
        })
        .collect();
    Ok(Json(json!({
        "id": hdr.get::<_, i64>(0),
        "no": hdr.get::<_, String>(1),
        "title": hdr.get::<_, String>(2),
        "eventDate": hdr.get::<_, String>(3),
        "date": hdr.get::<_, String>(3),
        "kind": hdr.get::<_, String>(4),
        "status": hdr.get::<_, String>(5),
        "version": hdr.get::<_, i32>(6),
        "description": hdr.get::<_, String>(7),
        "items": items
    })))
}

/// GET /api/lab/materials/legacy-archives
pub async fn list_legacy_archives(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "export:read", "backup:read"])?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT a.id, a.source_schema, a.sha256, to_char(a.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, u.user_name, '')
             FROM lab_legacy_material_archive a
             LEFT JOIN sys_user u ON u.user_id = a.created_by
             ORDER BY a.id DESC",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "sourceSchema": r.get::<_, i32>(1),
                "sha256": r.get::<_, String>(2),
                "createdAt": r.get::<_, String>(3),
                "createdBy": r.get::<_, String>(4)
            })
        })
        .collect();
    let total = items.len() as i64;
    Ok(Json(json!({ "items": items, "total": total })))
}

/// GET /api/lab/materials/legacy-archives/:kind (issues | requests)
pub async fn list_legacy_archive_kind(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let sql = match kind.as_str() {
        "issues" => "SELECT count(*) FROM lab_legacy_issue_carry",
        "requests" => "SELECT count(*) FROM lab_legacy_request_carry",
        _ => return Err(AppError::not_found("不支持的归档类型")),
    };
    let conn = state.db.get().await?;
    let count: i64 = conn.query_one_c(sql, &[]).await?.get(0);
    Ok(Json(json!({ "items": [], "total": count, "page": page, "pageSize": size })))
}

/// GET /api/lab/materials/incidents/stocks/:id
pub async fn get_stock_incidents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "stockId")?;
    let conn = state.db.get().await?;
    let s = conn
        .query_opt_c(
            "SELECT s.id, s.version, s.qty_m, s.warehouse, COALESCE(s.batch, ''),
                    m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), m.tracking_mode,
                    m.active, s.region_id, COALESCE(r.name, '')
             FROM lab_stock s
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_material_region r ON r.id = s.region_id
             WHERE s.id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
    Ok(Json(json!({
        "id": s.get::<_, i64>(0),
        "version": s.get::<_, i32>(1),
        "qtyM": s.get::<_, i64>(2),
        "availableQtyM": s.get::<_, i64>(2),
        "damagedQtyM": 0,
        "lostQtyM": 0,
        "warehouse": s.get::<_, String>(3),
        "batch": s.get::<_, String>(4),
        "manufacturer": "",
        "name": s.get::<_, String>(5),
        "spec": s.get::<_, String>(6),
        "unit": s.get::<_, String>(7),
        "trackingMode": s.get::<_, String>(8),
        "active": s.get::<_, bool>(9),
        "regionId": s.get::<_, Option<i64>>(10),
        "regionName": s.get::<_, String>(11),
        "reports": [],
        "units": [],
        "events": []
    })))
}

/// GET /api/lab/materials/watch/settings
pub async fn get_watch_settings(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    if let Some(cached) = state.read_cache.get_watch_settings() {
        return Ok(json_bytes_response(cached));
    }
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT idle_days, near_days, push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, version
             FROM lab_material_watch_settings WHERE id = 1",
            &[],
        )
        .await?;
    let rules = conn
        .query_c(
            "SELECT kind, target_id, idle_days FROM lab_material_watch_rule ORDER BY kind, target_id",
            &[],
        )
        .await?;
    drop(conn);
    let rule_items: Vec<Value> = rules
        .into_iter()
        .map(|r| json!({ "kind": r.get::<_, String>(0), "targetId": r.get::<_, i64>(1), "idleDays": r.get::<_, i32>(2) }))
        .collect();
    let val = if let Some(r) = row {
        json!({
            "idleDays": r.get::<_, Option<i32>>(0),
            "nearDays": r.get::<_, i32>(1),
            "pushEnabled": r.get::<_, bool>(2),
            "pushDay": r.get::<_, i32>(3),
            "pushTime": r.get::<_, String>(4),
            "robotEnabled": r.get::<_, bool>(5),
            "version": r.get::<_, i32>(6),
            "rules": rule_items
        })
    } else {
        json!({ "idleDays": null, "nearDays": 7, "pushEnabled": false, "pushDay": 1, "pushTime": "09:00", "robotEnabled": false, "version": 1, "rules": rule_items })
    };
    let bytes = Bytes::from(serde_json::to_vec(&val).map_err(AppError::internal)?);
    state.read_cache.put_watch_settings(bytes.clone());
    Ok(json_bytes_response(bytes))
}

/// GET /api/lab/materials/watch/deferred
pub async fn list_watch_deferred(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT a.id, a.warning_key, a.stock_id, to_char(a.original_due, 'YYYY-MM-DD'),
                    to_char(a.reminder_on, 'YYYY-MM-DD'), a.note, to_char(a.created_at, 'YYYY-MM-DD HH24:MI'),
                    m.name, COALESCE(m.specification, ''), s.warehouse, COALESCE(s.batch, '')
             FROM lab_material_watch_action a
             JOIN lab_stock s ON s.id = a.stock_id
             JOIN lab_material m ON m.id = s.material_id
             WHERE a.action = 'defer'
             ORDER BY a.id DESC LIMIT 100",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "warningKey": r.get::<_, String>(1),
                "stockId": r.get::<_, i64>(2),
                "originalDue": r.get::<_, Option<String>>(3),
                "reminderOn": r.get::<_, Option<String>>(4),
                "note": r.get::<_, String>(5),
                "createdAt": r.get::<_, String>(6),
                "name": r.get::<_, String>(7),
                "spec": r.get::<_, String>(8),
                "warehouse": r.get::<_, String>(9),
                "batch": r.get::<_, String>(10)
            })
        })
        .collect();
    Ok(Json(Value::Array(items)))
}

/// GET /api/lab/materials/catalog/:id/barcodes
pub async fn list_catalog_barcodes(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, code, to_char(created_at, 'YYYY-MM-DD HH24:MI')
             FROM lab_material_barcode WHERE material_id = $1 ORDER BY id DESC",
            &[&id],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({ "id": r.get::<_, i64>(0), "code": r.get::<_, String>(1), "createdAt": r.get::<_, String>(2) }))
        .collect();
    let total = items.len() as i64;
    Ok(Json(json!({ "items": items, "total": total })))
}

/// GET /api/lab/materials/watch/reference-price/:id
pub async fn get_reference_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_one_c(
            "SELECT COALESCE(SUM(s.qty_m), 0)::bigint, COALESCE(SUM(s.amount_cents), 0)::bigint
             FROM lab_stock s WHERE s.material_id = $1 AND s.qty_m > 0",
            &[&id],
        )
        .await?;
    let qty_m: i64 = row.get(0);
    let amt: i64 = row.get(1);
    let unit_price_cents = if qty_m > 0 && amt > 0 {
        Some((amt * 1000) / qty_m)
    } else {
        None
    };
    Ok(Json(json!({ "catalogId": id, "unitPriceCents": unit_price_cents, "qtyM": qty_m, "amountCents": amt })))
}

/// GET /api/lab/materials/requests/:id/revisions
pub async fn list_request_revisions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT rr.revision, rr.reason, COALESCE(u.nick_name, u.user_name, ''), to_char(rr.created_at, 'YYYY-MM-DD HH24:MI')
             FROM lab_request_revision rr
             LEFT JOIN sys_user u ON u.user_id = rr.actor_id
             WHERE rr.request_id = $1
             ORDER BY rr.revision DESC",
            &[&id],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let rev: i32 = r.get(0);
            json!({
                "id": rev,
                "revision": rev,
                "reason": r.get::<_, String>(1),
                "actorName": r.get::<_, String>(2),
                "createdAt": r.get::<_, String>(3)
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

/// GET /api/lab/materials/requests/:id/snapshot
pub async fn get_request_snapshot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let conn = state.db.get().await?;
    let req = conn
        .query_opt_c(
            "SELECT r.no, r.title, COALESCE(u.nick_name, u.user_name, ''), to_char(r.submitted_at, 'YYYY-MM-DD HH24:MI'), r.purpose, r.revision
             FROM lab_request r LEFT JOIN sys_user u ON u.user_id = r.created_by WHERE r.id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let lines = conn
        .query_c(
            "SELECT l.id, COALESCE(l.snapshot->>'name', COALESCE(m.name, '')),
                    COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')),
                    COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')),
                    l.qty_m, COALESCE(l.manufacturer, ''), COALESCE(g.name, ''), l.warehouse, COALESCE(l.purpose, '')
             FROM lab_request_line l
             LEFT JOIN lab_material m ON m.id = l.material_id
             LEFT JOIN lab_material_region g ON g.id = l.region_id
             WHERE l.request_id = $1 ORDER BY l.id",
            &[&id],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = lines
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "spec": r.get::<_, String>(2),
                "unit": r.get::<_, String>(3),
                "qtyM": r.get::<_, i64>(4),
                "manufacturer": r.get::<_, String>(5),
                "regionName": r.get::<_, String>(6),
                "warehouse": r.get::<_, String>(7),
                "purpose": r.get::<_, String>(8)
            })
        })
        .collect();
    let rev: i32 = req.get(5);
    Ok(Json(json!({
        "currentRevision": rev,
        "snapshot": {
            "no": req.get::<_, String>(0),
            "title": req.get::<_, String>(1),
            "creatorName": req.get::<_, String>(2),
            "submittedAt": req.get::<_, Option<String>>(3),
            "description": req.get::<_, String>(4),
            "items": items
        }
    })))
}

/// GET /api/lab/materials/:kind/:id/attachments (kind = requests | receipts)
pub async fn list_attachments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "ownerId")?;
    let sql = match kind.as_str() {
        "requests" => "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI') FROM lab_material_attachment WHERE request_id = $1 AND active = true ORDER BY id DESC",
        "receipts" => "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI') FROM lab_material_attachment WHERE receipt_id = $1 AND active = true ORDER BY id DESC",
        _ => return Err(AppError::bad("不支持的附件类型")),
    };
    let conn = state.db.get().await?;
    let rows = conn.query_c(sql, &[&id]).await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "mimeType": r.get::<_, String>(2),
                "createdAt": r.get::<_, String>(3)
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

/// GET /api/lab/materials/attachments/:id/download
pub async fn download_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    req_headers: HeaderMap,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "attachmentId")?;
    let inm = extract_if_none_match(&req_headers);
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT name, mime_type, btrim(COALESCE(sha256, '')), \
                    CASE WHEN $2 <> '' AND btrim(COALESCE(sha256, '')) = $2 THEN NULL ELSE content END \
             FROM lab_material_attachment WHERE id = $1 AND active = true",
            &[&id, &inm],
        )
        .await?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    let name: String = row.get(0);
    let mime: String = row.get(1);
    let sha: String = row.get(2);
    let bytes_opt: Option<Vec<u8>> = row.get(3);
    drop(conn);

    let mut headers = HeaderMap::new();
    if !sha.is_empty() {
        if let Ok(ev) = HeaderValue::from_str(&format!("\"{sha}\"")) {
            headers.insert(header::ETAG, ev);
        }
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=3600, immutable"),
        );
        if !inm.is_empty() && inm == sha {
            return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
        }
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    let safe = name.replace('"', "_");
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{safe}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    Ok((StatusCode::OK, headers, bytes_opt.unwrap_or_default()).into_response())
}

#[derive(Deserialize)]
pub struct PaperQuery {
    pub revision: Option<i32>,
    pub kind: Option<String>,
    pub source: Option<String>,
}

struct PaperLineRow {
    id: i64,
    purchase_code: String,
    name: String,
    spec: String,
    unit: String,
    qty_m: i64,
    region_name: String,
    category_name: String,
    manufacturer: String,
    purpose: String,
    author_name: String,
}

struct PaperContext {
    kind: String,
    source: String,
    options: Vec<Value>,
    no: String,
    title_text: String,
    creator: String,
    sub_date: String,
    reviewer: String,
    approved_date: String,
    revision: i32,
    lines: Vec<PaperLineRow>,
    acceptance_rows: Vec<Vec<Value>>,
}

const U8_CATEGORY_TABLE: &[(&str, &str)] = &[
    ("11", "原辅料"),
    ("13", "包装材料"),
    ("16", "办公劳保"),
    ("17", "试验仪器试剂"),
    ("A1", "资产类（档案暂未生成）"),
    ("H1", "电器仪表"),
    ("H2", "设备配件"),
    ("H3", "小五金耗材"),
    ("H4", "阀门管件"),
];

fn fmt_qty(m: i64) -> String {
    if m % 1000 == 0 {
        (m / 1000).to_string()
    } else {
        format!("{:.3}", m as f64 / 1000.0)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn fmt_qty_unit(m: i64, unit: &str) -> String {
    let q = fmt_qty(m);
    if unit.trim().is_empty() {
        q
    } else {
        format!("{q}{unit}")
    }
}

fn u8_category_prefix(purchase_code: &str) -> String {
    purchase_code.trim().chars().take(2).collect()
}

fn u8_category_name(prefix: &str) -> &'static str {
    U8_CATEGORY_TABLE
        .iter()
        .find(|(k, _)| *k == prefix)
        .map(|(_, v)| *v)
        .unwrap_or("")
}

fn u8_combo_description(line: &PaperLineRow) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !line.purchase_code.is_empty() {
        parts.push(&line.purchase_code);
    }
    if !line.name.is_empty() {
        parts.push(&line.name);
    }
    if !line.spec.is_empty() {
        parts.push(&line.spec);
    }
    if !line.category_name.is_empty() {
        parts.push(&line.category_name);
    }
    if !line.unit.is_empty() {
        parts.push(&line.unit);
    }
    parts.join("丨")
}

fn purchase_note_text(manufacturer: &str, purpose: &str) -> String {
    let m = manufacturer.trim();
    let p = purpose.trim();
    match (m.is_empty(), p.is_empty()) {
        (true, true) => String::new(),
        (false, true) => format!("厂家要求：{m}"),
        (true, false) => p.to_string(),
        (false, false) => format!("厂家要求：{m}\n{p}"),
    }
}

async fn load_paper_context<C: PgCached + Sync>(
    conn: &C,
    request_id: i64,
    kind: &str,
    source_raw: &str,
    revision: i32,
) -> Result<PaperContext, AppError> {
    let kind_norm = match kind {
        "acceptance" | "purchase" | "request" => kind.to_string(),
        _ => return Err(AppError::bad("单据类型无效")),
    };

    let req = conn
        .query_opt_c(
            "SELECT r.no, r.title, COALESCE(NULLIF(u.nick_name, ''), u.user_name, ''), \
                    to_char(r.submitted_at, 'YYYY-MM-DD'), \
                    COALESCE(NULLIF(au.nick_name, ''), au.user_name, ''), \
                    to_char(r.review_approved_at, 'YYYY-MM-DD'), r.revision \
             FROM lab_request r \
             LEFT JOIN sys_user u ON u.user_id = r.created_by \
             LEFT JOIN sys_user au ON au.user_id = r.review_approved_by \
             WHERE r.id = $1",
            &[&request_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let no: String = req.get(0);
    let title_text: String = req.get(1);
    let creator: String = req.get(2);
    let sub_date: String = req.get::<_, Option<String>>(3).unwrap_or_default();
    let reviewer: String = req.get(4);
    let approved_date: String = req.get::<_, Option<String>>(5).unwrap_or_default();
    let rev: i32 = req.get(6);
    let effective_rev = if revision > 0 { revision } else { rev.max(1) };

    let line_rows = conn
        .query_c(
            "SELECT l.id, \
                    COALESCE(l.snapshot->>'purchaseCode', ''), \
                    COALESCE(NULLIF(l.snapshot->>'name', ''), COALESCE(m.name, '')), \
                    COALESCE(NULLIF(l.snapshot->>'spec', ''), NULLIF(l.snapshot->>'specification', ''), COALESCE(m.specification, '')), \
                    COALESCE(NULLIF(l.snapshot->>'unit', ''), COALESCE(m.unit, '')), \
                    l.qty_m, COALESCE(g.name, ''), \
                    COALESCE(pc.category_name, COALESCE(c.name, '')), \
                    COALESCE(l.manufacturer, ''), COALESCE(l.purpose, ''), \
                    COALESCE(NULLIF(lu.nick_name, ''), lu.user_name, '') \
             FROM lab_request_line l \
             JOIN lab_request r ON r.id = l.request_id \
             LEFT JOIN lab_material m ON m.id = l.material_id \
             LEFT JOIN lab_material_region g ON g.id = l.region_id \
             LEFT JOIN lab_material_category c ON c.id = l.category_id \
             LEFT JOIN lab_purchase_catalog pc ON pc.code = NULLIF(l.snapshot->>'purchaseCode', '') \
             LEFT JOIN sys_user lu ON lu.user_id = COALESCE(l.author_id, r.created_by) \
             WHERE l.request_id = $1 ORDER BY l.id",
            &[&request_id],
        )
        .await?;

    let lines: Vec<PaperLineRow> = line_rows
        .into_iter()
        .map(|r| PaperLineRow {
            id: r.get(0),
            purchase_code: r.get(1),
            name: r.get(2),
            spec: r.get(3),
            unit: r.get(4),
            qty_m: r.get(5),
            region_name: r.get(6),
            category_name: r.get(7),
            manufacturer: r.get(8),
            purpose: r.get(9),
            author_name: r.get(10),
        })
        .collect();

    let mut options: Vec<Value> = Vec::new();
    let mut source = source_raw.to_string();
    let mut acceptance_rows: Vec<Vec<Value>> = Vec::new();

    if kind_norm == "acceptance" {
        let src_rows = conn
            .query_c(
                "SELECT key, label FROM ( \
                    SELECT concat('arrival-', a.id) AS key, \
                           concat('到货 #', a.id, ' · ', COALESCE(min(e.event_date)::text, to_char(a.created_at, 'YYYY-MM-DD'))) AS label, \
                           a.created_at AS filed_at \
                    FROM lab_arrival a JOIN lab_receipt e ON e.arrival_id = a.id \
                    WHERE a.request_id = $1 AND a.status = 'approved' \
                    GROUP BY a.id \
                    UNION ALL \
                    SELECT concat('receipt-', e.id) AS key, \
                           concat('历史验收 #', e.id, ' · ', COALESCE(e.event_date::text, to_char(e.created_at, 'YYYY-MM-DD'))) AS label, \
                           e.created_at AS filed_at \
                    FROM lab_receipt e JOIN lab_request_line l ON l.id = e.line_id \
                    WHERE l.request_id = $1 AND e.arrival_id IS NULL AND e.type IN ('acceptance', 'rejection') \
                 ) t ORDER BY filed_at DESC, key DESC",
                &[&request_id],
            )
            .await?;
        for sr in &src_rows {
            options.push(json!({
                "key": sr.get::<_, String>(0),
                "label": sr.get::<_, String>(1),
            }));
        }
        if source == "latest" {
            source = src_rows
                .first()
                .map(|r| r.get::<_, String>(0))
                .unwrap_or_else(|| "blank".to_string());
        }

        if source == "blank" {
            for (idx, l) in lines.iter().enumerate() {
                acceptance_rows.push(json!([
                    idx + 1,
                    l.name,
                    l.spec,
                    l.manufacturer,
                    fmt_qty_unit(l.qty_m, &l.unit),
                    l.region_name,
                    "",
                    "",
                    "",
                    ""
                ])
                .as_array()
                .cloned()
                .unwrap_or_default());
            }
        } else {
            let filter_arrival: Option<i64> = source.strip_prefix("arrival-").and_then(|s| s.parse().ok());
            let filter_receipt: Option<i64> = source.strip_prefix("receipt-").and_then(|s| s.parse().ok());

            let ev_rows = conn
                .query_c(
                    "SELECT e.line_id, e.type, e.qty_m, e.rejected_m, \
                            COALESCE(NULLIF(s.location, ''), ''), COALESCE(s.warehouse, ''), \
                            COALESCE(NULLIF(a.operator_name, ''), NULLIF(u.nick_name, ''), u.user_name, ''), \
                            COALESCE(e.event_date::text, to_char(e.created_at, 'YYYY-MM-DD')), \
                            COALESCE(e.reason, ''), \
                            EXISTS(SELECT 1 FROM lab_receipt x WHERE x.original_id = e.id) AS reversed \
                     FROM lab_receipt e \
                     JOIN lab_request_line l ON l.id = e.line_id \
                     LEFT JOIN lab_stock s ON s.id = e.stock_id \
                     LEFT JOIN lab_arrival a ON a.id = e.arrival_id \
                     LEFT JOIN sys_user u ON u.user_id = e.created_by \
                     WHERE l.request_id = $1 \
                       AND e.type IN ('acceptance', 'rejection') \
                       AND ($2::bigint IS NULL OR e.arrival_id = $2) \
                       AND ($3::bigint IS NULL OR (e.id = $3 AND e.arrival_id IS NULL)) \
                       AND ($2::bigint IS NOT NULL OR $3::bigint IS NOT NULL OR e.arrival_id IS NULL OR a.status = 'approved') \
                     ORDER BY e.id ASC",
                    &[&request_id, &filter_arrival, &filter_receipt],
                )
                .await?;

            let mut by_line: std::collections::HashMap<i64, (i64, Vec<String>, Vec<String>, Vec<String>)> =
                std::collections::HashMap::new();
            for er in ev_rows {
                let lid: i64 = er.get(0);
                let ev_type: String = er.get(1);
                let qty_m: i64 = er.get(2);
                let rej_m: i64 = er.get(3);
                let loc: String = er.get(4);
                let wh: String = er.get(5);
                let actor: String = er.get(6);
                let date_str: String = er.get(7);
                let reason: String = er.get(8);
                let reversed: bool = er.get(9);

                let entry = by_line.entry(lid).or_insert_with(|| (0, vec![], vec![], vec![]));
                if !reversed && ev_type == "acceptance" {
                    entry.0 += qty_m;
                    let place = if !loc.is_empty() {
                        loc
                    } else if !wh.is_empty() {
                        crate::handlers::materials::dict::warehouse_name(&wh).to_string()
                    } else {
                        String::new()
                    };
                    if !place.is_empty() && !entry.1.contains(&place) {
                        entry.1.push(place);
                    }
                }
                let person_date = match (actor.trim().is_empty(), date_str.trim().is_empty()) {
                    (false, false) => format!("{}/{}", actor.trim(), date_str.trim()),
                    (false, true) => actor.trim().to_string(),
                    (true, false) => date_str.trim().to_string(),
                    (true, true) => String::new(),
                };
                if !person_date.is_empty() && !entry.2.contains(&person_date) {
                    entry.2.push(person_date);
                }
                let mut note_part = reason.trim().to_string();
                if reversed {
                    note_part = if note_part.is_empty() {
                        "已撤销/冲正".to_string()
                    } else {
                        format!("已撤销/冲正：{note_part}")
                    };
                } else if ev_type == "rejection" && rej_m > 0 {
                    note_part = if note_part.is_empty() {
                        format!("拒收 {}", fmt_qty(rej_m))
                    } else {
                        format!("拒收 {}：{note_part}", fmt_qty(rej_m))
                    };
                }
                if !note_part.is_empty() && !entry.3.contains(&note_part) {
                    entry.3.push(note_part);
                }
            }

            let specific_filter = filter_arrival.is_some() || filter_receipt.is_some();
            let mut row_num = 0usize;
            for l in &lines {
                let rec_info = by_line.get(&l.id);
                if specific_filter && rec_info.is_none() {
                    continue;
                }
                row_num += 1;
                let (actual_qty_str, loc_str, acceptor_str, note_str) = if let Some((sum_m, locs, accs, notes)) = rec_info {
                    let q_str = if *sum_m > 0 {
                        fmt_qty_unit(*sum_m, &l.unit)
                    } else {
                        String::new()
                    };
                    (q_str, locs.join("；"), accs.join("；"), notes.join("；"))
                } else {
                    (String::new(), String::new(), String::new(), String::new())
                };
                acceptance_rows.push(vec![
                    json!(row_num),
                    json!(l.name),
                    json!(l.spec),
                    json!(l.manufacturer),
                    json!(fmt_qty_unit(l.qty_m, &l.unit)),
                    json!(l.region_name),
                    json!(actual_qty_str),
                    json!(loc_str),
                    json!(acceptor_str),
                    json!(note_str),
                ]);
            }
        }
    }

    Ok(PaperContext {
        kind: kind_norm,
        source,
        options,
        no,
        title_text,
        creator,
        sub_date,
        reviewer,
        approved_date,
        revision: effective_rev,
        lines,
        acceptance_rows,
    })
}

async fn build_paper_payload<C: PgCached + Sync>(
    conn: &C,
    request_id: i64,
    kind: &str,
    source: &str,
    revision: i32,
) -> Result<Value, AppError> {
    let ctx = load_paper_context(conn, request_id, kind, source, revision).await?;
    let no = &ctx.no;
    let title_text = &ctx.title_text;
    let creator = &ctx.creator;
    let sub_date = &ctx.sub_date;
    let reviewer = &ctx.reviewer;

    let (paper_title, columns, widths, rows, signatures, landscape) = match ctx.kind.as_str() {
        "acceptance" => (
            "实验室物资到货接收单",
            json!(["序号", "*物资名称", "*规格型号", "申报厂家", "*申报数量", "归属区域", "实到数量", "存放位置", "验收人/日期", "备注"]),
            json!([5, 14, 12, 10, 9, 8, 9, 12, 12, 9]),
            ctx.acceptance_rows
                .iter()
                .map(|r| Value::Array(r.clone()))
                .collect::<Vec<Value>>(),
            json!([]),
            true,
        ),
        "purchase" => {
            let r_rows: Vec<Value> = ctx
                .lines
                .iter()
                .enumerate()
                .map(|(idx, l)| {
                    let prefix = u8_category_prefix(&l.purchase_code);
                    let cat_label = u8_category_name(&prefix);
                    let qty_val = (l.qty_m as f64) / 1000.0;
                    let note = purchase_note_text(&l.manufacturer, &l.purpose);
                    json!([
                        idx + 1,
                        u8_combo_description(l),
                        prefix,
                        cat_label,
                        l.purchase_code,
                        qty_val,
                        l.unit,
                        note,
                        ""
                    ])
                })
                .collect();
            (
                "物资申报周/月计划",
                json!([
                    "序号",
                    "存货名称丨规格丨存货分类丨单位",
                    "存货大类编码",
                    "存货大类",
                    "存货编码",
                    "数量",
                    "单位",
                    "表体备注",
                    "表体附件链接"
                ]),
                json!([5, 24, 8, 12, 13, 8, 6, 14, 10]),
                r_rows,
                json!([]),
                true,
            )
        }
        _ => {
            let r_rows: Vec<Value> = ctx
                .lines
                .iter()
                .enumerate()
                .map(|(idx, l)| {
                    json!([
                        idx + 1,
                        l.name,
                        l.spec,
                        l.manufacturer,
                        fmt_qty_unit(l.qty_m, &l.unit),
                        l.region_name,
                        l.author_name,
                        l.purpose
                    ])
                })
                .collect();
            (
                "实验室物资申报单",
                json!(["序号", "*物资名称", "*规格型号", "申报厂家", "*申报数量", "归属区域", "填报人", "备注"]),
                json!([6, 18, 16, 12, 11, 11, 10, 16]),
                r_rows,
                json!([
                    format!("申报人：{creator}"),
                    format!("审核人：{reviewer}")
                ]),
                false,
            )
        }
    };

    let mut facts = vec![
        format!("单号：{no} · 主题：{title_text}"),
        format!(
            "申报人：{creator} · 提交日期：{}",
            if sub_date.is_empty() { "未提交" } else { sub_date }
        ),
    ];
    if !ctx.approved_date.is_empty() {
        facts.push(format!(
            "审核人：{} · 审核日期：{}",
            if reviewer.is_empty() { "未记录" } else { reviewer },
            ctx.approved_date
        ));
    }

    Ok(json!({
        "title": paper_title,
        "no": ctx.no,
        "revision": ctx.revision,
        "source": ctx.source,
        "options": ctx.options,
        "facts": facts,
        "columns": columns,
        "widths": widths,
        "rows": rows,
        "signatures": signatures,
        "landscape": landscape
    }))
}

fn build_paper_xlsx_bytes(ctx: &PaperContext) -> Result<Vec<u8>, AppError> {
    use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Formula, Workbook};

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();

    let thin = FormatBorder::Thin;
    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(16)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_fmt = Format::new()
        .set_border(thin)
        .set_text_wrap()
        .set_align(FormatAlign::VerticalCenter);
    let cell_center_fmt = Format::new()
        .set_border(thin)
        .set_text_wrap()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_text_center_fmt = Format::new()
        .set_border(thin)
        .set_num_format("@")
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_text_fmt = Format::new()
        .set_border(thin)
        .set_num_format("@")
        .set_align(FormatAlign::VerticalCenter);

    match ctx.kind.as_str() {
        "purchase" => {
            ws.set_name("物资申报").map_err(AppError::internal)?;
            let note_bold = Format::new().set_bold().set_align(FormatAlign::VerticalCenter);
            let note_plain = Format::new().set_align(FormatAlign::VerticalCenter);
            let note_blue = Format::new()
                .set_background_color(Color::RGB(0xDEEBF7))
                .set_align(FormatAlign::VerticalCenter);
            let tbl_head = Format::new()
                .set_bold()
                .set_border(thin)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);
            let grp_orange = Format::new()
                .set_bold()
                .set_border(thin)
                .set_background_color(Color::RGB(0xF4B183))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);
            let grp_blue = Format::new()
                .set_bold()
                .set_border(thin)
                .set_background_color(Color::RGB(0x9DC3E6))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);
            let hdr_orange = Format::new()
                .set_bold()
                .set_border(thin)
                .set_text_wrap()
                .set_background_color(Color::RGB(0xF4B084))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);
            let hdr_blue = Format::new()
                .set_bold()
                .set_border(thin)
                .set_text_wrap()
                .set_background_color(Color::RGB(0x9DC3E6))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);

            ws.merge_range(0, 0, 0, 8, "物资申报周/月计划", &title_fmt).map_err(AppError::internal)?;
            ws.set_row_height(0, 28).map_err(AppError::internal)?;
            ws.merge_range(1, 0, 1, 8, "使用说明及注意要点：", &note_bold).map_err(AppError::internal)?;
            ws.merge_range(2, 0, 2, 8, "1.申报时，请确认申报物资类别，原辅料与试剂容易混淆。", &note_blue).map_err(AppError::internal)?;
            ws.merge_range(3, 0, 3, 8, "2.当申报物资超过200行时，请复制粘贴“带边框的行”，以复制公式。", &note_plain).map_err(AppError::internal)?;
            ws.merge_range(4, 0, 4, 8, "3.已生成内容可以“整列”复制到U8请购单中，可以参考第三标签页的《U8请购单编制及附件链接生成教程》", &note_blue).map_err(AppError::internal)?;
            ws.merge_range(5, 0, 5, 8, "4.当存货档案发生新增时，请在第二标签页中手动进行添加（按列标签)，或者在群里联系更新。", &note_plain).map_err(AppError::internal)?;

            ws.merge_range(6, 0, 6, 1, "存货类别（存货编码前2位)", &tbl_head).map_err(AppError::internal)?;
            for (idx, (code, label)) in U8_CATEGORY_TABLE.iter().enumerate() {
                let r = 7 + idx as u32;
                ws.write_string_with_format(r, 0, *code, &cell_text_center_fmt).map_err(AppError::internal)?;
                ws.write_string_with_format(r, 1, *label, &cell_fmt).map_err(AppError::internal)?;
            }

            ws.write_string_with_format(16, 0, "", &cell_center_fmt).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 1, "无需复制到U8", &grp_orange).map_err(AppError::internal)?;
            ws.merge_range(16, 2, 16, 3, "无需复制到U8", &grp_orange).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 4, "需复制到U8", &grp_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 5, "需复制到U8", &grp_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 6, "", &cell_center_fmt).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 7, "需复制到U8", &grp_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(16, 8, "需复制到U8", &grp_blue).map_err(AppError::internal)?;
            ws.set_row_height(16, 22).map_err(AppError::internal)?;

            ws.write_string_with_format(17, 0, "序号", &hdr_orange).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 1, "存货名称丨规格丨存货分类丨单位\n录入关键字以模糊录入", &hdr_orange).map_err(AppError::internal)?;
            ws.merge_range(17, 2, 17, 3, "存货大类\n自动生成丨请勿手改", &hdr_orange).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 4, "存货编码\n自动生成丨请勿手改", &hdr_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 5, "数量\n手动填写", &hdr_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 6, "单位", &hdr_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 7, "表体备注\n手动填写", &hdr_blue).map_err(AppError::internal)?;
            ws.write_string_with_format(17, 8, "表体附件链接\n请勿输入除链接外的其他内容！丨生成后手动填写", &hdr_blue).map_err(AppError::internal)?;
            ws.set_row_height(17, 42).map_err(AppError::internal)?;

            for (idx, line) in ctx.lines.iter().enumerate() {
                let row = 18 + idx as u32;
                let excel_row = row + 1;
                let prefix = u8_category_prefix(&line.purchase_code);
                let cat_label = u8_category_name(&prefix);
                let note = purchase_note_text(&line.manufacturer, &line.purpose);

                ws.write_number_with_format(row, 0, (idx + 1) as f64, &cell_center_fmt).map_err(AppError::internal)?;
                ws.write_string_with_format(row, 1, u8_combo_description(line), &cell_fmt).map_err(AppError::internal)?;
                ws.write_formula_with_format(
                    row,
                    2,
                    Formula::new(format!("=LEFT(CLEAN(E{excel_row}),2)")).set_result(&prefix),
                    &cell_text_center_fmt,
                )
                .map_err(AppError::internal)?;
                ws.write_formula_with_format(
                    row,
                    3,
                    Formula::new(format!("=IFERROR(VLOOKUP(C{excel_row},$A$8:$B$16,2,FALSE),\"\")"))
                        .set_result(cat_label),
                    &cell_center_fmt,
                )
                .map_err(AppError::internal)?;
                ws.write_string_with_format(row, 4, &line.purchase_code, &cell_text_fmt).map_err(AppError::internal)?;
                ws.write_number_with_format(row, 5, (line.qty_m as f64) / 1000.0, &cell_center_fmt).map_err(AppError::internal)?;
                ws.write_string_with_format(row, 6, &line.unit, &cell_center_fmt).map_err(AppError::internal)?;
                ws.write_string_with_format(row, 7, &note, &cell_fmt).map_err(AppError::internal)?;
                ws.write_string_with_format(row, 8, "", &cell_fmt).map_err(AppError::internal)?;
            }

            let widths = [8.0, 44.0, 10.0, 18.0, 18.0, 12.0, 10.0, 26.0, 30.0];
            for (c, w) in widths.iter().enumerate() {
                ws.set_column_width(c as u16, *w).map_err(AppError::internal)?;
            }
            ws.set_landscape();
            ws.set_paper_size(9);
        }
        "acceptance" => {
            ws.set_name("到货接收单").map_err(AppError::internal)?;
            let hdr_fmt = Format::new()
                .set_bold()
                .set_border(thin)
                .set_text_wrap()
                .set_background_color(Color::RGB(0xF2F2F2))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);

            ws.merge_range(0, 0, 0, 9, "实验室物资到货接收单", &title_fmt).map_err(AppError::internal)?;
            ws.set_row_height(0, 28).map_err(AppError::internal)?;

            let headers = [
                "序号", "*物资名称", "*规格型号", "申报厂家", "*申报数量",
                "归属区域", "实到数量", "存放位置", "验收人/日期", "备注",
            ];
            for (c, h) in headers.iter().enumerate() {
                ws.write_string_with_format(1, c as u16, *h, &hdr_fmt).map_err(AppError::internal)?;
            }
            ws.set_row_height(1, 24).map_err(AppError::internal)?;

            let total_rows = ctx.acceptance_rows.len().max(15);
            for i in 0..total_rows {
                let r = (2 + i) as u32;
                if let Some(vals) = ctx.acceptance_rows.get(i) {
                    for (c, val) in vals.iter().enumerate() {
                        let fmt = if matches!(c, 0 | 4 | 5 | 6) { &cell_center_fmt } else { &cell_fmt };
                        match val {
                            Value::Number(n) => {
                                ws.write_number_with_format(r, c as u16, n.as_f64().unwrap_or(0.0), fmt)
                                    .map_err(AppError::internal)?;
                            }
                            Value::String(s) => {
                                ws.write_string_with_format(r, c as u16, s, fmt).map_err(AppError::internal)?;
                            }
                            _ => {
                                ws.write_string_with_format(r, c as u16, "", fmt).map_err(AppError::internal)?;
                            }
                        }
                    }
                } else {
                    for c in 0..10 {
                        ws.write_string_with_format(r, c, "", &cell_fmt).map_err(AppError::internal)?;
                    }
                }
                ws.set_row_height(r, 22).map_err(AppError::internal)?;
            }

            let footer_row = (2 + total_rows) as u32;
            let plain = Format::new().set_align(FormatAlign::VerticalCenter);
            ws.merge_range(footer_row, 0, footer_row, 1, "", &plain).map_err(AppError::internal)?;

            let widths = [7.0, 20.0, 16.0, 14.0, 12.0, 12.0, 12.0, 18.0, 18.0, 20.0];
            for (c, w) in widths.iter().enumerate() {
                ws.set_column_width(c as u16, *w).map_err(AppError::internal)?;
            }
            ws.set_landscape();
            ws.set_paper_size(9);
        }
        _ => {
            ws.set_name("实验室物资申报单").map_err(AppError::internal)?;
            let hdr_fmt = Format::new()
                .set_bold()
                .set_border(thin)
                .set_text_wrap()
                .set_background_color(Color::RGB(0xF2F2F2))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter);

            ws.merge_range(0, 0, 0, 7, "实验室物资申报单", &title_fmt).map_err(AppError::internal)?;
            ws.set_row_height(0, 28).map_err(AppError::internal)?;

            let headers = [
                "序号", "*物资名称", "*规格型号", "申报厂家", "*申报数量", "归属区域", "填报人", "备注",
            ];
            for (c, h) in headers.iter().enumerate() {
                ws.write_string_with_format(1, c as u16, *h, &hdr_fmt).map_err(AppError::internal)?;
            }
            ws.set_row_height(1, 24).map_err(AppError::internal)?;

            let total_rows = ctx.lines.len().max(15);
            for i in 0..total_rows {
                let r = (2 + i) as u32;
                if let Some(l) = ctx.lines.get(i) {
                    ws.write_number_with_format(r, 0, (i + 1) as f64, &cell_center_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 1, &l.name, &cell_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 2, &l.spec, &cell_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 3, &l.manufacturer, &cell_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 4, fmt_qty_unit(l.qty_m, &l.unit), &cell_center_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 5, &l.region_name, &cell_center_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 6, &l.author_name, &cell_center_fmt).map_err(AppError::internal)?;
                    ws.write_string_with_format(r, 7, &l.purpose, &cell_fmt).map_err(AppError::internal)?;
                } else {
                    for c in 0..8 {
                        ws.write_string_with_format(r, c, "", &cell_fmt).map_err(AppError::internal)?;
                    }
                }
                ws.set_row_height(r, 22).map_err(AppError::internal)?;
            }

            let footer_row = (2 + total_rows) as u32;
            let sig_fmt = Format::new().set_align(FormatAlign::VerticalCenter);
            ws.write_string_with_format(footer_row, 0, format!("申报人：{}", ctx.creator), &sig_fmt)
                .map_err(AppError::internal)?;
            ws.write_string_with_format(footer_row, 5, format!("审核人：{}", ctx.reviewer), &sig_fmt)
                .map_err(AppError::internal)?;
            ws.set_row_height(footer_row, 24).map_err(AppError::internal)?;

            let widths = [7.0, 22.0, 18.0, 15.0, 12.0, 12.0, 12.0, 22.0];
            for (c, w) in widths.iter().enumerate() {
                ws.set_column_width(c as u16, *w).map_err(AppError::internal)?;
            }
            ws.set_portrait();
            ws.set_paper_size(9);
        }
    }

    wb.save_to_buffer().map_err(AppError::internal)
}

/// GET /api/lab/materials/requests/:id/paper
pub async fn get_request_paper(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Query(q): Query<PaperQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let kind = q.kind.unwrap_or_else(|| "request".to_string());
    let source = q.source.unwrap_or_else(|| {
        if kind == "acceptance" {
            "summary".to_string()
        } else {
            "blank".to_string()
        }
    });
    let revision = q.revision.unwrap_or(1);
    let conn = state.db.get().await?;
    let res = build_paper_payload(&conn, id, &kind, &source, revision).await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/requests/:id/paper.xlsx
pub async fn export_request_paper_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Query(q): Query<PaperQuery>,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let kind = q.kind.unwrap_or_else(|| "request".to_string());
    let source = q.source.unwrap_or_else(|| {
        if kind == "acceptance" {
            "summary".to_string()
        } else {
            "blank".to_string()
        }
    });
    let revision = q.revision.unwrap_or(1);

    let conn = state.db.get().await?;
    let ctx = load_paper_context(&conn, id, &kind, &source, revision).await?;
    drop(conn);
    let out_kind = ctx.kind.clone();
    let out_rev = ctx.revision;
    let bytes = tokio::task::spawn_blocking(move || build_paper_xlsx_bytes(&ctx))
        .await
        .map_err(AppError::internal)??;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"labos-{}-{id}-r{}.xlsx\"", out_kind, out_rev)),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// GET /api/lab/materials/requests/:id/summary.xlsx
pub async fn export_request_summary_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Response, AppError> {
    use rust_xlsxwriter::{Format, Workbook};
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有物资导出权限"));
    }
    let id = require_positive_id(&id_raw, "requestId")?;

    let conn = state.db.get().await?;
    let exists = conn.query_opt_c("SELECT id FROM lab_request WHERE id = $1", &[&id]).await?;
    if exists.is_none() {
        return Err(AppError::not_found("申报单不存在"));
    }
    let rows = conn
        .query_c(
            "SELECT l.id, l.material_id, COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), \
                    COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
                    COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
                    l.qty_m, COALESCE(l.manufacturer, ''), COALESCE(g.name, ''), l.warehouse, \
                    COALESCE(l.purpose, ''), COALESCE(l.snapshot->>'purchaseCode', ''), \
                    COALESCE(NULLIF(u.nick_name, ''), u.user_name, '') \
             FROM lab_request_line l \
             JOIN lab_request r ON r.id = l.request_id \
             LEFT JOIN lab_material m ON m.id = l.material_id \
             LEFT JOIN lab_material_region g ON g.id = l.region_id \
             LEFT JOIN sys_user u ON u.user_id = COALESCE(l.author_id, r.created_by) \
             WHERE l.request_id = $1 ORDER BY l.id",
            &[&id],
        )
        .await?;
    drop(conn);
    let lines: Vec<_> = rows
        .into_iter()
        .map(|r| {
            (
                r.get::<_, i64>(0),
                r.get::<_, Option<i64>>(1),
                r.get::<_, String>(2),
                r.get::<_, String>(3),
                r.get::<_, String>(4),
                r.get::<_, i64>(5),
                r.get::<_, String>(6),
                r.get::<_, String>(7),
                r.get::<_, String>(8),
                r.get::<_, String>(9),
                r.get::<_, String>(10),
                r.get::<_, String>(11),
            )
        })
        .collect();

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let mut groups: Vec<(Vec<String>, i64)> = Vec::new();
        let mut group_idx: HashMap<Vec<String>, usize> = HashMap::with_capacity(lines.len());
        for l in &lines {
            let identity = match l.1 {
                Some(cid) => format!("catalog:{cid}"),
                None => format!("unlinked:{}", l.0),
            };
            let wh_name = crate::handlers::materials::dict::warehouse_name(&l.8).to_string();
            let key = vec![
                identity,
                l.2.clone(),
                l.3.clone(),
                l.4.clone(),
                l.6.clone(),
                l.7.clone(),
                wh_name,
                l.10.clone(),
            ];
            if let Some(&idx) = group_idx.get(&key) {
                groups[idx].1 += l.5;
            } else {
                let idx = groups.len();
                group_idx.insert(key.clone(), idx);
                groups.push((key, l.5));
            }
        }

        let mut wb = Workbook::new();
        let bold = Format::new().set_bold();
        let summary = wb.add_worksheet();
        summary.set_name("汇总报送").map_err(AppError::internal)?;
        for (c, h) in ["物资名称", "规格", "单位", "汇总数量", "厂家要求", "区域", "仓库", "物资身份", "公司存货编码"].iter().enumerate() {
            summary.write_string_with_format(0, c as u16, *h, &bold).map_err(AppError::internal)?;
        }
        for (idx, (k, qty_m)) in groups.into_iter().enumerate() {
            let r = (idx + 1) as u32;
            let id_label = if k[0].starts_with("unlinked:") { "未关联，单独列出" } else { &k[0] };
            summary.write_string(r, 0, &k[1]).map_err(AppError::internal)?;
            summary.write_string(r, 1, &k[2]).map_err(AppError::internal)?;
            summary.write_string(r, 2, &k[3]).map_err(AppError::internal)?;
            summary.write_number(r, 3, qty_m as f64 / 1000.0).map_err(AppError::internal)?;
            summary.write_string(r, 4, &k[4]).map_err(AppError::internal)?;
            summary.write_string(r, 5, &k[5]).map_err(AppError::internal)?;
            summary.write_string(r, 6, &k[6]).map_err(AppError::internal)?;
            summary.write_string(r, 7, id_label).map_err(AppError::internal)?;
            summary.write_string(r, 8, &k[7]).map_err(AppError::internal)?;
        }

        let detail = wb.add_worksheet();
        detail.set_name("原始填报明细").map_err(AppError::internal)?;
        for (c, h) in ["填报人", "物资名称", "规格", "单位", "数量", "厂家要求", "区域", "仓库", "用途", "公司存货编码"].iter().enumerate() {
            detail.write_string_with_format(0, c as u16, *h, &bold).map_err(AppError::internal)?;
        }
        for (idx, l) in lines.into_iter().enumerate() {
            let r = (idx + 1) as u32;
            let wh_name = crate::handlers::materials::dict::warehouse_name(&l.8).to_string();
            detail.write_string(r, 0, &l.11).map_err(AppError::internal)?;
            detail.write_string(r, 1, &l.2).map_err(AppError::internal)?;
            detail.write_string(r, 2, &l.3).map_err(AppError::internal)?;
            detail.write_string(r, 3, &l.4).map_err(AppError::internal)?;
            detail.write_number(r, 4, l.5 as f64 / 1000.0).map_err(AppError::internal)?;
            detail.write_string(r, 5, &l.6).map_err(AppError::internal)?;
            detail.write_string(r, 6, &l.7).map_err(AppError::internal)?;
            detail.write_string(r, 7, &wh_name).map_err(AppError::internal)?;
            detail.write_string(r, 8, &l.9).map_err(AppError::internal)?;
            detail.write_string(r, 9, &l.10).map_err(AppError::internal)?;
        }
        wb.save_to_buffer().map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)??;

    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"labos-department-summary-{id}.xlsx\"")),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// GET /api/lab/materials/requests/:id/snapshot/export.xlsx
pub async fn export_request_snapshot_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Query(q): Query<PaperQuery>,
) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;
    use rust_xlsxwriter::{Format, Workbook};
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有物资导出权限"));
    }
    let id = require_positive_id(&id_raw, "requestId")?;
    let rev = q.revision.unwrap_or(1);

    let conn = state.db.get().await?;
    let req = conn
        .query_opt_c(
            "SELECT r.no, r.title, COALESCE(r.purpose, ''), COALESCE(NULLIF(u.nick_name, ''), u.user_name, ''), \
                    COALESCE(to_char(r.submitted_at, 'YYYY-MM-DD HH24:MI'), to_char(r.created_at, 'YYYY-MM-DD HH24:MI'), ''), \
                    GREATEST(r.revision, 1) \
             FROM lab_request r LEFT JOIN sys_user u ON u.user_id = r.created_by WHERE r.id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let rows = conn
        .query_c(
            "SELECT COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), \
                    COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
                    COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
                    l.qty_m, COALESCE(l.manufacturer, ''), COALESCE(c.name, ''), \
                    COALESCE(g.name, ''), l.warehouse, COALESCE(l.purpose, ''), \
                    COALESCE(NULLIF(lu.nick_name, ''), lu.user_name, ''), \
                    COALESCE(l.snapshot->>'code', COALESCE(m.code, '')), \
                    COALESCE(l.snapshot->>'purchaseCode', '') \
             FROM lab_request_line l \
             JOIN lab_request r ON r.id = l.request_id \
             LEFT JOIN lab_material m ON m.id = l.material_id \
             LEFT JOIN lab_material_category c ON c.id = l.category_id \
             LEFT JOIN lab_material_region g ON g.id = l.region_id \
             LEFT JOIN sys_user lu ON lu.user_id = COALESCE(l.author_id, r.created_by) \
             WHERE l.request_id = $1 ORDER BY l.id",
            &[&id],
        )
        .await?;
    drop(conn);
    let items: Vec<_> = rows
        .into_iter()
        .map(|r| {
            (
                r.get::<_, String>(0),
                r.get::<_, String>(1),
                r.get::<_, String>(2),
                r.get::<_, i64>(3),
                r.get::<_, String>(4),
                r.get::<_, String>(5),
                r.get::<_, String>(6),
                crate::handlers::materials::dict::warehouse_name(&r.get::<_, String>(7)).to_string(),
                r.get::<_, String>(8),
                r.get::<_, String>(9),
                r.get::<_, String>(10),
                r.get::<_, String>(11),
            )
        })
        .collect();
    let hdr = (
        req.get::<_, String>(0),
        req.get::<_, String>(1),
        req.get::<_, String>(2),
        req.get::<_, String>(3),
        req.get::<_, String>(4),
        if rev > 0 { rev } else { req.get::<_, i32>(5) },
    );

    let effective_rev = hdr.5;
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let mut wb = Workbook::new();
        let bold = Format::new().set_bold();

        let sheet = wb.add_worksheet();
        sheet.set_name("十列核对单").map_err(AppError::internal)?;
        sheet.write_string_with_format(0, 0, format!("物资申报核对单 · {} · r{}", hdr.0, hdr.5), &bold).map_err(AppError::internal)?;
        sheet.write_string(1, 0, &hdr.1).map_err(AppError::internal)?;
        sheet.write_string(2, 0, format!("申报人：{}　提交日期：{}", hdr.3, hdr.4.chars().take(10).collect::<String>())).map_err(AppError::internal)?;
        sheet.write_string(3, 0, "第______次到货　到货日期：____________　验收人：____________").map_err(AppError::internal)?;
        for (c, h) in ["序号", "物资名称／规格", "单位", "申报量", "申报厂家", "区域／仓库", "用途", "核对", "本次实到", "备注"].iter().enumerate() {
            sheet.write_string_with_format(4, c as u16, *h, &bold).map_err(AppError::internal)?;
        }
        for (idx, it) in items.iter().enumerate() {
            let sr = (idx + 5) as u32;
            let qty = it.3 as f64 / 1000.0;
            sheet.write_number(sr, 0, (idx + 1) as f64).map_err(AppError::internal)?;
            sheet.write_string(sr, 1, format!("{}\n{}", it.0, it.1).trim()).map_err(AppError::internal)?;
            sheet.write_string(sr, 2, &it.2).map_err(AppError::internal)?;
            sheet.write_number(sr, 3, qty).map_err(AppError::internal)?;
            sheet.write_string(sr, 4, if it.4.is_empty() { "未指定" } else { &it.4 }).map_err(AppError::internal)?;
            sheet.write_string(sr, 5, format!("{}\n{}", it.6, it.7).trim()).map_err(AppError::internal)?;
            sheet.write_string(sr, 6, if it.8.is_empty() { "—" } else { &it.8 }).map_err(AppError::internal)?;
            sheet.write_string(sr, 7, "□").map_err(AppError::internal)?;
        }

        let info = wb.add_worksheet();
        info.set_name("申报单信息").map_err(AppError::internal)?;
        for (c, h) in ["单号", "主题", "说明", "修订版", "创建人", "提交时间"].iter().enumerate() {
            info.write_string_with_format(0, c as u16, *h, &bold).map_err(AppError::internal)?;
        }
        info.write_string(1, 0, &hdr.0).map_err(AppError::internal)?;
        info.write_string(1, 1, &hdr.1).map_err(AppError::internal)?;
        info.write_string(1, 2, &hdr.2).map_err(AppError::internal)?;
        info.write_number(1, 3, hdr.5 as f64).map_err(AppError::internal)?;
        info.write_string(1, 4, &hdr.3).map_err(AppError::internal)?;
        info.write_string(1, 5, &hdr.4).map_err(AppError::internal)?;

        let details = wb.add_worksheet();
        details.set_name("申报明细").map_err(AppError::internal)?;
        for (c, h) in ["核对√", "本次实到", "备注", "物资名称", "规格", "单位", "申报数量", "厂家", "分类", "归属区域", "仓库", "用途", "填报人", "物资编码", "公司存货编码"].iter().enumerate() {
            details.write_string_with_format(0, c as u16, *h, &bold).map_err(AppError::internal)?;
        }
        for (idx, it) in items.iter().enumerate() {
            let dr = (idx + 1) as u32;
            let qty = it.3 as f64 / 1000.0;
            details.write_string(dr, 3, &it.0).map_err(AppError::internal)?;
            details.write_string(dr, 4, &it.1).map_err(AppError::internal)?;
            details.write_string(dr, 5, &it.2).map_err(AppError::internal)?;
            details.write_number(dr, 6, qty).map_err(AppError::internal)?;
            details.write_string(dr, 7, &it.4).map_err(AppError::internal)?;
            details.write_string(dr, 8, &it.5).map_err(AppError::internal)?;
            details.write_string(dr, 9, &it.6).map_err(AppError::internal)?;
            details.write_string(dr, 10, &it.7).map_err(AppError::internal)?;
            details.write_string(dr, 11, &it.8).map_err(AppError::internal)?;
            details.write_string(dr, 12, &it.9).map_err(AppError::internal)?;
            details.write_string(dr, 13, &it.10).map_err(AppError::internal)?;
            details.write_string(dr, 14, &it.11).map_err(AppError::internal)?;
        }

        let notes = wb.add_worksheet();
        notes.set_name("填写说明").map_err(AppError::internal)?;
        notes.write_string_with_format(0, 0, "说明", &bold).map_err(AppError::internal)?;
        notes.write_string(1, 0, "这是固定申报版本，不含当前验收进度或金额。纸面勾选与填写不会自动入库。").map_err(AppError::internal)?;

        wb.save_to_buffer().map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)??;

    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"labos-request-{id}-r{effective_rev}.xlsx\"")),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// POST /api/lab/materials/:kind/:id/attachments
pub async fn upload_attachments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, id_raw)): Path<(String, String)>,
    Json(mut body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    use base64::{engine::general_purpose::STANDARD as B64_STD, Engine};
    use sha2::{Digest, Sha256};
    auth.require_any_permi(&["materials:basic", "materials:receive"])?;
    let id = require_positive_id(&id_raw, "ownerId")?;
    let (ins_sql, sel_sql) = match kind.as_str() {
        "requests" => (
            "INSERT INTO lab_material_attachment(request_id, name, mime_type, content, size_bytes, sha256, actor_id) VALUES($1, $2, $3, $4, $5, $6, $7)",
            "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI') FROM lab_material_attachment WHERE request_id = $1 AND active = true ORDER BY id DESC",
        ),
        "receipts" => (
            "INSERT INTO lab_material_attachment(receipt_id, name, mime_type, content, size_bytes, sha256, actor_id) VALUES($1, $2, $3, $4, $5, $6, $7)",
            "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI') FROM lab_material_attachment WHERE receipt_id = $1 AND active = true ORDER BY id DESC",
        ),
        _ => return Err(AppError::bad("不支持的附件类型")),
    };
    let files_val = if let Some(v) = body.as_object_mut().and_then(|m| m.remove("files")) {
        v
    } else if body.get("content").is_some() {
        Value::Array(vec![std::mem::take(&mut body)])
    } else {
        return Err(AppError::bad("请选择要上传的附件"));
    };
    let files = match files_val {
        Value::Array(a) if !a.is_empty() => a,
        _ => return Err(AppError::bad("请选择要上传的附件")),
    };
    drop(body);
    let uid = auth.user_id();

    let decoded = tokio::task::spawn_blocking(move || -> Result<Vec<(String, String, Vec<u8>, String)>, AppError> {
        let mut out = Vec::with_capacity(files.len());
        for mut f in files {
            let name = f
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("attachment.bin")
                .trim()
                .to_string();
            let mime = f
                .get("mimeType")
                .and_then(|v| v.as_str())
                .unwrap_or("application/octet-stream")
                .to_string();
            let b64 = match f.as_object_mut().and_then(|m| m.remove("content")) {
                Some(Value::String(s)) => s,
                _ => String::new(),
            };
            let bytes = B64_STD.decode(b64.split(',').next_back().unwrap_or(&b64)).map_err(|_| AppError::bad("附件内容解码失败"))?;
            if bytes.is_empty() || bytes.len() > 5 * 1024 * 1024 {
                return Err(AppError::bad("附件大小须在 1B 至 5 MiB 之间"));
            }
            let sha = format!("{:x}", Sha256::digest(&bytes));
            out.push((name, mime, bytes, sha));
        }
        Ok(out)
    })
    .await
    .map_err(AppError::internal)??;

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    for (name, mime, bytes, sha) in decoded {
        let sz = bytes.len() as i64;
        tx.execute_c(ins_sql, &[&id, &name, &mime, &bytes, &sz, &sha, &uid]).await?;
    }
    tx.commit().await?;
    let rows = conn.query_c(sel_sql, &[&id]).await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "mimeType": r.get::<_, String>(2),
                "createdAt": r.get::<_, String>(3)
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

/// DELETE /api/lab/materials/attachments/:id
pub async fn delete_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    let id = require_positive_id(&id_raw, "attachmentId")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT a.actor_id, a.request_id, a.receipt_id, a.document_id, COALESCE(r.status, ''), COALESCE(r.created_by, 0) \
             FROM lab_material_attachment a \
             LEFT JOIN lab_request r ON r.id = a.request_id \
             WHERE a.id = $1 AND a.active = true",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    let actor_id: i64 = row.get(0);
    let request_id: Option<i64> = row.get(1);
    let req_status: String = row.get(4);
    let req_owner: i64 = row.get(5);
    let allowed = auth.is_admin()
        || if request_id.is_some() {
            (req_status == "draft" && (req_owner == auth.user_id() || actor_id == auth.user_id()))
                || auth.has_permi("materials:request:edit_submitted")
        } else {
            auth.has_any_permi(&["materials:receive", "materials:receipt:review"])
        };
    if !allowed {
        return Err(AppError::forbidden("没有删除该附件的权限"));
    }
    conn.execute_c("UPDATE lab_material_attachment SET active = false WHERE id = $1", &[&id]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn load_count_detail<C: PgCached + Sync>(conn: &C, count_id: i64) -> Result<Value, AppError> {
    let hdr = conn
        .query_opt_c(
            "SELECT c.id, c.title, c.status, c.version, to_char(c.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, '')
             FROM lab_inventory_count c
             LEFT JOIN sys_user u ON u.user_id = c.created_by
             WHERE c.id = $1",
            &[&count_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?;
    let rows = conn
        .query_c(
            "SELECT l.id, l.stock_id, l.stock_version, l.book_qty_m, l.counted_qty_m, l.amount_cents, l.reason,
                    m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), s.warehouse, COALESCE(s.batch, ''),
                    s.qty_m, s.version, m.tracking_mode, COALESCE(s.manufacturer, ''), COALESCE(g.name, ''),
                    COALESCE(to_char(s.expiry_date, 'YYYY-MM-DD'), ''), l.adjustment_id
             FROM lab_inventory_count_line l
             JOIN lab_stock s ON s.id = l.stock_id
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_material_region g ON g.id = s.region_id
             WHERE l.count_id = $1 ORDER BY l.id ASC",
            &[&count_id],
        )
        .await?;
    let lines: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "stockVersion": r.get::<_, i32>(2),
                "bookQtyM": r.get::<_, i64>(3),
                "countedQtyM": r.get::<_, Option<i64>>(4),
                "amountCents": r.get::<_, Option<i64>>(5),
                "reason": r.get::<_, String>(6),
                "name": r.get::<_, String>(7),
                "spec": r.get::<_, String>(8),
                "unit": r.get::<_, String>(9),
                "warehouse": r.get::<_, String>(10),
                "batch": r.get::<_, String>(11),
                "currentQtyM": r.get::<_, i64>(12),
                "currentStockVersion": r.get::<_, i32>(13),
                "trackingMode": r.get::<_, String>(14),
                "manufacturer": r.get::<_, String>(15),
                "regionName": r.get::<_, String>(16),
                "expiryDate": r.get::<_, String>(17),
                "adjustmentId": r.get::<_, Option<i64>>(18),
            })
        })
        .collect();
    Ok(json!({
        "id": hdr.get::<_, i64>(0),
        "title": hdr.get::<_, String>(1),
        "status": hdr.get::<_, String>(2),
        "version": hdr.get::<_, i32>(3),
        "createdAt": hdr.get::<_, String>(4),
        "creatorName": hdr.get::<_, String>(5),
        "lines": lines,
    }))
}

fn parse_count_scaled(v: &Value, scale: i64, label: &str) -> Result<i64, AppError> {
    let raw = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return Err(AppError::bad(format!("{label}格式无效"))),
    };
    if raw.is_empty() || raw.starts_with('-') || raw.contains(['e', 'E', '+']) {
        return Err(AppError::bad(format!("{label}必须为非负数字")));
    }
    let dec = if scale == 1000 { 3usize } else { 2usize };
    let mut parts = raw.split('.');
    let ip = parts.next().unwrap_or("");
    let fp = parts.next().unwrap_or("");
    if parts.next().is_some() || ip.is_empty() || !ip.bytes().all(|b| b.is_ascii_digit()) || !fp.bytes().all(|b| b.is_ascii_digit()) || fp.len() > dec {
        return Err(AppError::bad(format!("{label}最多支持 {dec} 位小数")));
    }
    let iv: i128 = ip.parse().map_err(|_| AppError::bad(format!("{label}超出范围")))?;
    let padded = format!("{:0<width$}", fp, width = dec);
    let fv: i128 = padded.parse().map_err(|_| AppError::bad(format!("{label}格式无效")))?;
    let total = iv.checked_mul(scale as i128).and_then(|x| x.checked_add(fv)).ok_or_else(|| AppError::bad(format!("{label}超出范围")))?;
    if total > 9_007_199_254_740_991 {
        return Err(AppError::bad(format!("{label}超出范围")));
    }
    Ok(total as i64)
}

/// POST /api/lab/materials/inventory-counts/:id/lines
pub async fn add_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(count_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let mut stock_ids: Vec<i64> = body
        .get("stockIds")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).filter(|v| *v > 0).collect())
        .unwrap_or_default();
    if stock_ids.is_empty() {
        if let Some(sid) = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0) {
            stock_ids.push(sid);
        }
    }
    if stock_ids.is_empty() || stock_ids.len() > 200 {
        return Err(AppError::bad("请选择1至200个库存批次"));
    }
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])
        .await?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可新增盘点明细"));
    }
    let mut sorted_unique = stock_ids.clone();
    sorted_unique.sort_unstable();
    sorted_unique.dedup();
    let srows = tx
        .query_c(
            "SELECT id, version, qty_m FROM lab_stock WHERE id = ANY($1) ORDER BY id FOR SHARE",
            &[&sorted_unique],
        )
        .await?;
    let mut stock_map: HashMap<i64, (i32, i64)> = HashMap::with_capacity(srows.len());
    for sr in srows {
        stock_map.insert(sr.get(0), (sr.get(1), sr.get(2)));
    }
    let mut line_sids: Vec<i64> = Vec::with_capacity(stock_ids.len());
    let mut line_vers: Vec<i32> = Vec::with_capacity(stock_ids.len());
    let mut line_qtys: Vec<i64> = Vec::with_capacity(stock_ids.len());
    for stock_id in &stock_ids {
        let &(ver, qty_m) = stock_map
            .get(stock_id)
            .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
        line_sids.push(*stock_id);
        line_vers.push(ver);
        line_qtys.push(qty_m);
    }
    tx.execute_c(
        "INSERT INTO lab_inventory_count_line(count_id, stock_id, stock_version, book_qty_m) \
         SELECT $1, u.sid, u.ver, u.qty \
         FROM UNNEST($2::bigint[], $3::int[], $4::bigint[]) WITH ORDINALITY AS u(sid, ver, qty, ord) \
         ORDER BY u.ord \
         ON CONFLICT (count_id, stock_id) DO NOTHING",
        &[&count_id, &line_sids, &line_vers, &line_qtys],
    )
    .await?;
    tx.execute_c("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id]).await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, count_id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// PUT /api/lab/materials/inventory-counts/:id/lines/:lineId
pub async fn update_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let counted_qty_m: Option<i64> = if let Some(v) = body.get("countedQtyM").and_then(|x| x.as_i64()) {
        if v < 0 { return Err(AppError::bad("实盘数量不能为负数")); }
        Some(v)
    } else if let Some(v) = body.get("countedQuantity").filter(|x| !x.is_null()) {
        Some(parse_count_scaled(v, 1000, "实盘数量")?)
    } else {
        None
    };
    let amount_cents: Option<i64> = if let Some(v) = body.get("amountCents").and_then(|x| x.as_i64()) {
        Some(v.max(0))
    } else if let Some(v) = body.get("amount").filter(|x| !x.is_null()) {
        if v.as_str().map(|s| s.trim().is_empty()).unwrap_or(false) {
            None
        } else {
            Some(parse_count_scaled(v, 100, "差异金额")?)
        }
    } else {
        None
    };
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])
        .await?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可修改盘点实盘数"));
    }
    tx.execute_c(
        "UPDATE lab_inventory_count_line SET counted_qty_m = $1, amount_cents = $2, reason = $3 WHERE id = $4 AND count_id = $5",
        &[&counted_qty_m, &amount_cents, &reason, &line_id, &count_id],
    )
    .await?;
    tx.execute_c("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id]).await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, count_id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// POST /api/lab/materials/inventory-counts/:id/lines/:lineId/remove
pub async fn remove_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    tx.execute_c(
        "DELETE FROM lab_inventory_count_line WHERE id = $1 AND count_id = $2",
        &[&line_id, &count_id],
    )
    .await?;
    tx.execute_c("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id]).await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, count_id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// POST /api/lab/materials/inventory-counts/:id/lines/:lineId/refresh
pub async fn refresh_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    tx.execute_c(
        "UPDATE lab_inventory_count_line l
         SET stock_version = s.version, book_qty_m = s.qty_m, counted_qty_m = NULL, amount_cents = NULL, reason = ''
         FROM lab_stock s
         WHERE l.stock_id = s.id AND l.id = $1 AND l.count_id = $2",
        &[&line_id, &count_id],
    )
    .await?;
    tx.execute_c("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id]).await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, count_id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// POST /api/lab/materials/inventory-counts/:id/submit
pub async fn submit_count(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(count_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])
        .await?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可提交盘点"));
    }
    let lines = tx
        .query_c(
            "SELECT id, stock_id, stock_version, book_qty_m, counted_qty_m, amount_cents, reason FROM lab_inventory_count_line WHERE count_id = $1 FOR UPDATE",
            &[&count_id],
        )
        .await?;
    if lines.is_empty() {
        return Err(AppError::bad("盘点单没有明细"));
    }
    for l in &lines {
        if l.get::<_, Option<i64>>(4).is_none() {
            return Err(AppError::bad("尚有明细未填写实盘数量"));
        }
    }
    let mut unique_stock_ids: Vec<i64> = lines.iter().map(|l| l.get(1)).collect();
    unique_stock_ids.sort_unstable();
    unique_stock_ids.dedup();
    let srows = tx
        .query_c(
            "SELECT id, version, COALESCE(location, '') FROM lab_stock WHERE id = ANY($1) ORDER BY id FOR UPDATE",
            &[&unique_stock_ids],
        )
        .await?;
    let mut stock_map: HashMap<i64, (i32, String)> = HashMap::with_capacity(srows.len());
    for sr in srows {
        stock_map.insert(sr.get(0), (sr.get(1), sr.get(2)));
    }

    struct CountDelta<'a> {
        line_id: i64,
        stock_id: i64,
        counted: i64,
        delta: i64,
        abs_delta: i64,
        amt: i64,
        signed_amt: i64,
        direction: &'static str,
        reason: String,
        src: String,
        loc: &'a str,
    }
    let mut deltas: Vec<CountDelta<'_>> = Vec::new();
    for l in &lines {
        let line_id: i64 = l.get(0);
        let stock_id: i64 = l.get(1);
        let snap_ver: i32 = l.get(2);
        let book_qty_m: i64 = l.get(3);
        let counted: i64 = l.get::<_, Option<i64>>(4).unwrap_or(book_qty_m);
        let amt_opt: Option<i64> = l.get(5);
        let reason: String = l.get(6);
        let (cur_ver, loc) = stock_map
            .get(&stock_id)
            .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
        if *cur_ver != snap_ver {
            return Err(AppError::conflict("批次库存已变化，请先刷新快照并重新实盘"));
        }
        let delta = counted - book_qty_m;
        if delta != 0 {
            let amt = amt_opt.unwrap_or(0).max(0);
            let signed_amt = if delta > 0 { amt } else { -amt };
            let direction = if delta > 0 { "increase" } else { "decrease" };
            deltas.push(CountDelta {
                line_id,
                stock_id,
                counted,
                delta,
                abs_delta: delta.abs(),
                amt,
                signed_amt,
                direction,
                reason,
                src: format!("count:{count_id}:{line_id}"),
                loc: loc.as_str(),
            });
        }
    }

    if !deltas.is_empty() {
        let n = deltas.len();
        let mut s_ids: Vec<i64> = Vec::with_capacity(n);
        let mut s_counted: Vec<i64> = Vec::with_capacity(n);
        let mut s_signed_amt: Vec<i64> = Vec::with_capacity(n);
        let mut mv_delta: Vec<i64> = Vec::with_capacity(n);
        let mut mv_src: Vec<&str> = Vec::with_capacity(n);
        let mut mv_loc: Vec<&str> = Vec::with_capacity(n);
        let mut adj_dir: Vec<&str> = Vec::with_capacity(n);
        let mut adj_abs: Vec<i64> = Vec::with_capacity(n);
        let mut adj_amt: Vec<i64> = Vec::with_capacity(n);
        let mut adj_reason: Vec<&str> = Vec::with_capacity(n);
        let mut adj_line: Vec<i64> = Vec::with_capacity(n);
        for d in &deltas {
            s_ids.push(d.stock_id);
            s_counted.push(d.counted);
            s_signed_amt.push(d.signed_amt);
            mv_delta.push(d.delta);
            mv_src.push(d.src.as_str());
            mv_loc.push(d.loc);
            adj_dir.push(d.direction);
            adj_abs.push(d.abs_delta);
            adj_amt.push(d.amt);
            adj_reason.push(d.reason.as_str());
            adj_line.push(d.line_id);
        }
        tx.execute_c(
            "WITH upd_stock AS ( \
                 UPDATE lab_stock s \
                 SET qty_m = u.counted, amount_cents = GREATEST(0, s.amount_cents + u.signed_amt), version = s.version + 1 \
                 FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[]) AS u(sid, counted, signed_amt) \
                 WHERE s.id = u.sid \
             ), ins_mv AS ( \
                 INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id) \
                 SELECT u.sid, u.delta, u.signed_amt, u.src, u.loc, $11 \
                 FROM UNNEST($1::bigint[], $4::bigint[], $3::bigint[], $5::text[], $6::text[]) \
                      AS u(sid, delta, signed_amt, src, loc) \
                 RETURNING id, source \
             ), ins_adj AS ( \
                 INSERT INTO lab_stock_adjustment(stock_id, kind, direction, qty_m, amount_cents, reason, event_date, note, actor_id, movement_id) \
                 SELECT u.sid, 'adjustment', u.dir, u.abs_delta, u.amt, u.reason, CURRENT_DATE, '', $11, mv.id \
                 FROM UNNEST($1::bigint[], $7::text[], $8::bigint[], $9::bigint[], $10::text[], $5::text[]) \
                      AS u(sid, dir, abs_delta, amt, reason, src) \
                 JOIN ins_mv mv ON mv.source = u.src \
                 RETURNING id, movement_id \
             ) \
             UPDATE lab_inventory_count_line l \
             SET adjustment_id = a.id \
             FROM ins_adj a \
             JOIN ins_mv mv ON mv.id = a.movement_id \
             WHERE l.count_id = $12 AND l.id = split_part(mv.source, ':', 3)::bigint",
            &[&s_ids, &s_counted, &s_signed_amt, &mv_delta, &mv_src, &mv_loc, &adj_dir, &adj_abs, &adj_amt, &adj_reason, &uid, &count_id],
        )
        .await?;
        let _ = adj_line;
    }
    tx.execute_c(
        "UPDATE lab_inventory_count SET status = 'completed', closed_by = $1, closed_at = now(), version = version + 1 WHERE id = $2",
        &[&uid, &count_id],
    )
    .await?;
    tx.commit().await?;
    let res = load_count_detail(&conn, count_id).await?;
    Ok(crate::error::ajax_ok(res))
}

/// GET /api/lab/materials/incidents/issues/:issue
pub async fn get_issue_incidents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(issue_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT i.id, i.stock_id, i.qty_m, i.status, i.version, i.purpose, \
                    m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), COALESCE(m.tracking_mode, 'quantity'), \
                    s.warehouse, COALESCE(s.batch, ''), COALESCE(s.manufacturer, '') \
             FROM lab_issue i \
             JOIN lab_stock s ON s.id = i.stock_id \
             JOIN lab_material m ON m.id = s.material_id \
             WHERE i.id = $1",
            &[&issue_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("领用单不存在"))?;
    let rows = conn
        .query_c(
            "SELECT e.id, e.sequence, e.kind, e.qty_m, e.report_id, e.reason, COALESCE(u.nick_name, u.user_name, ''), \
                    to_char(e.created_at, 'YYYY-MM-DD HH24:MI'), \
                    COALESCE((SELECT array_agg(su.code ORDER BY su.id) FROM lab_borrow_event_unit eu JOIN lab_stock_unit su ON su.id = eu.unit_id WHERE eu.event_id = e.id), ARRAY[]::text[]) \
             FROM lab_borrow_event e \
             LEFT JOIN sys_user u ON u.user_id = e.actor_id \
             WHERE e.issue_id = $1 ORDER BY e.sequence ASC",
            &[&issue_id],
        )
        .await?;
    let mut resolved_by_report: HashMap<i64, i64> = HashMap::new();
    let mut damaged_m = 0i64;
    let mut lost_m = 0i64;
    let mut returned_m = 0i64;
    for r in &rows {
        let kind: String = r.get(2);
        let qm: i64 = r.get(3);
        let rep_id: Option<i64> = r.get(4);
        match kind.as_str() {
            "damage" => damaged_m += qm,
            "loss" => lost_m += qm,
            "return" => returned_m += qm,
            "repair" => {
                damaged_m = (damaged_m - qm).max(0);
                returned_m += qm;
                if let Some(rid) = rep_id { *resolved_by_report.entry(rid).or_default() += qm; }
            }
            "writeoff" => {
                damaged_m = (damaged_m - qm).max(0);
                lost_m += qm;
                if let Some(rid) = rep_id { *resolved_by_report.entry(rid).or_default() += qm; }
            }
            _ => {}
        }
    }
    let events: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let eid: i64 = r.get(0);
            let kind: String = r.get(2);
            let qm: i64 = r.get(3);
            let ucodes: Vec<String> = r.get(8);
            let open_qm = if matches!(kind.as_str(), "damage" | "loss") {
                (qm - resolved_by_report.get(&eid).copied().unwrap_or(0)).max(0)
            } else {
                0
            };
            json!({
                "id": eid,
                "sequence": r.get::<_, i64>(1),
                "kind": kind,
                "qtyM": qm,
                "openQtyM": open_qm,
                "reason": r.get::<_, String>(5),
                "actorName": r.get::<_, String>(6),
                "createdAt": r.get::<_, String>(7),
                "unitCodes": ucodes,
                "openUnitCodes": if open_qm > 0 { ucodes } else { Vec::<String>::new() },
            })
        })
        .collect();
    let purpose: String = row.get(5);
    let name: String = row.get(6);
    let spec: String = row.get(7);
    let unit: String = row.get(8);
    let issued_qty: i64 = row.get(2);
    let stock_inc = purpose.starts_with("[库内异常隔离]");
    Ok(crate::error::ajax_ok(json!({
        "issue": {
            "id": row.get::<_, i64>(0),
            "stockId": row.get::<_, i64>(1),
            "version": row.get::<_, i32>(4),
            "status": row.get::<_, String>(3),
            "borrow": true,
            "stockIncident": stock_inc,
            "trackingMode": row.get::<_, String>(9),
            "warehouse": row.get::<_, String>(10),
            "batch": row.get::<_, String>(11),
            "manufacturer": row.get::<_, String>(12),
            "borrowedQtyM": (issued_qty - damaged_m - lost_m - returned_m).max(0),
            "damagedQtyM": damaged_m,
            "lostQtyM": lost_m,
            "returnedQtyM": returned_m,
            "snapshot": { "name": name, "spec": spec, "unit": unit },
        },
        "events": events,
    })))
}

async fn ensure_borrow_tracking(
    tx: &deadpool_postgres::Transaction<'_>,
    issue_id: i64,
    stock_id: i64,
    actor_id: i64,
) -> Result<(), AppError> {
    let exists: bool = tx
        .query_one_c("SELECT EXISTS(SELECT 1 FROM lab_borrow_tracking WHERE issue_id = $1)", &[&issue_id])
        .await?
        .get(0);
    if exists {
        return Ok(());
    }
    let mv_id: i64 = match tx
        .query_opt_c("SELECT id FROM lab_movement WHERE stock_id = $1 ORDER BY id DESC LIMIT 1", &[&stock_id])
        .await?
    {
        Some(r) => r.get(0),
        None => {
            tx.query_one_c(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) VALUES($1, 0, 0, $2, $3) RETURNING id",
                &[&stock_id, &format!("incident-base:{issue_id}"), &actor_id],
            )
            .await?
            .get(0)
        }
    };
    tx.execute_c(
        "INSERT INTO lab_borrow_tracking(issue_id, stock_id, baseline_cutoff_movement_id, baseline_return_qty_m) VALUES($1, $2, $3, 0)",
        &[&issue_id, &stock_id, &mv_id],
    )
    .await?;
    Ok(())
}

fn parse_incident_qty_m(body: &Value) -> Result<i64, AppError> {
    let qty_m = if let Some(v) = body.get("quantity") {
        parse_count_scaled(v, 1000, "异常数量")?
    } else if let Some(v) = body.get("qtyM") {
        parse_count_scaled(v, 1, "异常数量")?
    } else {
        return Err(AppError::bad("请填写异常数量"));
    };
    if qty_m <= 0 {
        return Err(AppError::bad("异常数量必须大于 0"));
    }
    Ok(qty_m)
}

/// POST /api/lab/materials/incidents/issues/:issue/report
pub async fn report_issue_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(issue_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue", "materials:stock:adjust"])?;
    let kind = match body.get("kind").and_then(|v| v.as_str()).unwrap_or("damage").trim() {
        "loss" | "lost" => "loss",
        _ => "damage",
    };
    let reason = body
        .get("reason")
        .or_else(|| body.get("note"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("请填写异常原因"))?
        .to_string();
    let qty_m = parse_incident_qty_m(&body)?;
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let stock_id: i64 = tx
        .query_opt_c("SELECT stock_id FROM lab_issue WHERE id = $1 FOR UPDATE", &[&issue_id])
        .await?
        .ok_or_else(|| AppError::not_found("领用单不存在"))?
        .get(0);
    ensure_borrow_tracking(&tx, issue_id, stock_id, uid).await?;
    let seq: i64 = tx
        .query_one_c("SELECT COALESCE(MAX(sequence), 0) + 1 FROM lab_borrow_event WHERE issue_id = $1", &[&issue_id])
        .await?
        .get(0);
    let event_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_borrow_event(issue_id, sequence, kind, qty_m, reason, actor_id) \
             VALUES($1, $2, $3, $4, $5, $6) RETURNING id",
            &[&issue_id, &seq, &kind, &qty_m, &reason, &uid],
        )
        .await?
        .get(0);
    tx.commit().await?;
    Ok(crate::error::ajax_ok(json!({ "ok": true, "eventId": event_id, "issueId": issue_id })))
}

/// POST /api/lab/materials/incidents/stock/report
pub async fn report_stock_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let stock_id = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择库存批次"))?;
    let kind = match body.get("kind").and_then(|v| v.as_str()).unwrap_or("damage").trim() {
        "loss" | "lost" => "loss",
        _ => "damage",
    };
    let reason = body
        .get("reason")
        .or_else(|| body.get("note"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("请填写异常原因"))?
        .to_string();
    let qty_m = parse_incident_qty_m(&body)?;
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let srow = tx
        .query_opt_c("SELECT qty_m, amount_cents FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id])
        .await?
        .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
    let cur_qty: i64 = srow.get(0);
    let cur_amt: i64 = srow.get(1);
    if qty_m > cur_qty {
        return Err(AppError::bad("异常数量超过当前在库数量"));
    }
    let deduct_amt = if cur_qty > 0 { ((cur_amt as i128 * qty_m as i128) / cur_qty as i128) as i64 } else { 0 };
    let issue_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_issue(stock_id, qty_m, purpose, status, created_by, processed_by, processed_at) \
             VALUES($1, $2, $3, 'issued', $4, $4, now()) RETURNING id",
            &[&stock_id, &qty_m, &format!("[库内异常隔离] {reason}"), &uid],
        )
        .await?
        .get(0);
    tx.execute_c(
        "UPDATE lab_stock SET qty_m = qty_m - $1, amount_cents = GREATEST(0, amount_cents - $2), version = version + 1 WHERE id = $3",
        &[&qty_m, &deduct_amt, &stock_id],
    )
    .await?;
    let neg_qty = -qty_m;
    let neg_amt = -deduct_amt;
    let mv_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) VALUES($1, $2, $3, $4, $5) RETURNING id",
            &[&stock_id, &neg_qty, &neg_amt, &format!("incident-out:{issue_id}"), &uid],
        )
        .await?
        .get(0);
    tx.execute_c(
        "INSERT INTO lab_borrow_tracking(issue_id, stock_id, baseline_cutoff_movement_id, baseline_return_qty_m) VALUES($1, $2, $3, 0)",
        &[&issue_id, &stock_id, &mv_id],
    )
    .await?;
    let event_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_borrow_event(issue_id, sequence, kind, qty_m, reason, actor_id) \
             VALUES($1, 1, $2, $3, $4, $5) RETURNING id",
            &[&issue_id, &kind, &qty_m, &reason, &uid],
        )
        .await?
        .get(0);
    tx.commit().await?;
    Ok(crate::error::ajax_ok(json!({ "ok": true, "eventId": event_id, "issueId": issue_id })))
}

/// POST /api/lab/materials/incidents/issues/:issue/reports/:report/resolve
pub async fn resolve_issue_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((issue_id, report_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
    let raw_kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("repair").trim();
    let kind = if raw_kind == "writeoff" { "writeoff" } else { "repair" };
    let reason = body
        .get("reason")
        .or_else(|| body.get("note"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("请填写处理说明"))?
        .to_string();
    let qty_m = parse_incident_qty_m(&body)?;
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let rep = tx
        .query_opt_c(
            "SELECT e.qty_m, bt.stock_id FROM lab_borrow_event e JOIN lab_borrow_tracking bt ON bt.issue_id = e.issue_id \
             WHERE e.id = $1 AND e.issue_id = $2 AND e.kind IN ('damage', 'loss') FOR UPDATE",
            &[&report_id, &issue_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("异常记录不存在"))?;
    let rep_qty: i64 = rep.get(0);
    let stock_id: i64 = rep.get(1);
    let done_qty: i64 = tx
        .query_one_c("SELECT COALESCE(SUM(qty_m), 0)::bigint FROM lab_borrow_event WHERE report_id = $1", &[&report_id])
        .await?
        .get(0);
    if qty_m > (rep_qty - done_qty).max(0) {
        return Err(AppError::bad("处理数量超过待处理数量"));
    }
    let adj_id: Option<i64> = if kind == "repair" {
        let loc: String = tx.query_one_c("SELECT COALESCE(location, '') FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id]).await?.get(0);
        tx.execute_c("UPDATE lab_stock SET qty_m = qty_m + $1, version = version + 1 WHERE id = $2", &[&qty_m, &stock_id]).await?;
        let mv_src = format!("incident-repair:{report_id}:{}", uuid::Uuid::new_v4().simple());
        let mv_id: i64 = tx
            .query_one_c(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id) VALUES($1, $2, 0, $3, $4, $5) RETURNING id",
                &[&stock_id, &qty_m, &mv_src, &loc, &uid],
            )
            .await?
            .get(0);
        let aid: i64 = tx
            .query_one_c(
                "INSERT INTO lab_stock_adjustment(stock_id, kind, direction, qty_m, amount_cents, reason, event_date, note, actor_id, movement_id) \
                 VALUES($1, 'adjustment', 'increase', $2, 0, $3, CURRENT_DATE, '', $4, $5) RETURNING id",
                &[&stock_id, &qty_m, &reason, &uid, &mv_id],
            )
            .await?
            .get(0);
        Some(aid)
    } else {
        None
    };
    let seq: i64 = tx
        .query_one_c("SELECT COALESCE(MAX(sequence), 0) + 1 FROM lab_borrow_event WHERE issue_id = $1", &[&issue_id])
        .await?
        .get(0);
    let event_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_borrow_event(issue_id, sequence, kind, qty_m, report_id, adjustment_id, reason, actor_id) \
             VALUES($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
            &[&issue_id, &seq, &kind, &qty_m, &report_id, &adj_id, &reason, &uid],
        )
        .await?
        .get(0);
    tx.commit().await?;
    Ok(crate::error::ajax_ok(json!({ "ok": true, "eventId": event_id, "issueId": issue_id })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};
    use zip::ZipArchive;

    fn sample_context(kind: &str) -> PaperContext {
        let line = PaperLineRow {
            id: 1,
            purchase_code: "17022702058".to_string(),
            name: "正己烷".to_string(),
            spec: "HPLC/4L".to_string(),
            unit: "瓶".to_string(),
            qty_m: 5000,
            region_name: "理化".to_string(),
            category_name: "烷".to_string(),
            manufacturer: "科密欧".to_string(),
            purpose: "色谱分析".to_string(),
            author_name: "lqc".to_string(),
        };
        let acceptance_rows = vec![vec![
            json!(1),
            json!("甲醇"),
            json!("AR/500ml"),
            json!("科密欧"),
            json!("5瓶"),
            json!("理化"),
            json!("5瓶"),
            json!("试剂柜A1"),
            json!("张三/2026-12-16"),
            json!("完好"),
        ]];
        PaperContext {
            kind: kind.to_string(),
            source: "summary".to_string(),
            options: vec![],
            no: "SQ-20261216-0001".to_string(),
            title_text: "实验耗材采购".to_string(),
            creator: "lqc".to_string(),
            sub_date: "2026-12-16".to_string(),
            reviewer: "王主任".to_string(),
            approved_date: "2026-12-16".to_string(),
            revision: 1,
            lines: vec![line],
            acceptance_rows,
        }
    }

    fn read_sheet_xml(bytes: &[u8]) -> String {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("valid xlsx zip");
        let mut xml = String::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            if file.name() == "xl/worksheets/sheet1.xml" || file.name() == "xl/workbook.xml" || file.name() == "xl/sharedStrings.xml" {
                let mut part = String::new();
                file.read_to_string(&mut part).unwrap();
                xml.push_str(&part);
            }
        }
        xml
    }

    #[test]
    fn purchase_template_contains_u8_structure_and_formulas() {
        let bytes = build_paper_xlsx_bytes(&sample_context("purchase")).expect("purchase xlsx");
        assert!(bytes.starts_with(b"PK"));
        let xml = read_sheet_xml(&bytes);
        assert!(xml.contains("物资申报周/月计划"));
        assert!(xml.contains("无需复制到U8"));
        assert!(xml.contains("需复制到U8"));
        assert!(xml.contains("17022702058丨正己烷丨HPLC/4L丨烷丨瓶"));
        assert!(xml.contains("LEFT(CLEAN(E19),2)"));
        assert!(xml.contains("IFERROR(VLOOKUP(C19,$A$8:$B$16,2,FALSE),\"\")"));
        assert!(xml.contains("试验仪器试剂"));
    }

    #[test]
    fn request_template_contains_eight_columns_and_signatures() {
        let bytes = build_paper_xlsx_bytes(&sample_context("request")).expect("request xlsx");
        assert!(bytes.starts_with(b"PK"));
        let xml = read_sheet_xml(&bytes);
        assert!(xml.contains("实验室物资申报单"));
        assert!(xml.contains("*物资名称"));
        assert!(xml.contains("5瓶"));
        assert!(xml.contains("申报人：lqc"));
        assert!(xml.contains("审核人：王主任"));
    }

    #[test]
    fn acceptance_template_contains_ten_columns_and_receipt_fields() {
        let bytes = build_paper_xlsx_bytes(&sample_context("acceptance")).expect("acceptance xlsx");
        assert!(bytes.starts_with(b"PK"));
        let xml = read_sheet_xml(&bytes);
        assert!(xml.contains("实验室物资到货接收单"));
        assert!(xml.contains("到货接收单"));
        assert!(xml.contains("实到数量"));
        assert!(xml.contains("存放位置"));
        assert!(xml.contains("验收人/日期"));
        assert!(xml.contains("张三/2026-12-16"));
    }

    #[test]
    fn calamine_reads_all_three_generated_templates() {
        use calamine::{open_workbook_from_rs, Reader, Xlsx};

        let p_bytes = build_paper_xlsx_bytes(&sample_context("purchase")).unwrap();
        let mut p_wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(p_bytes)).unwrap();
        assert_eq!(p_wb.sheet_names(), vec!["物资申报".to_string()]);
        let p_range = p_wb.worksheet_range("物资申报").unwrap();
        assert_eq!(p_range.get_value((0, 0)).unwrap().to_string(), "物资申报周/月计划");
        assert_eq!(p_range.get_value((18, 4)).unwrap().to_string(), "17022702058");

        let r_bytes = build_paper_xlsx_bytes(&sample_context("request")).unwrap();
        let mut r_wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(r_bytes)).unwrap();
        assert_eq!(r_wb.sheet_names(), vec!["实验室物资申报单".to_string()]);
        let r_range = r_wb.worksheet_range("实验室物资申报单").unwrap();
        assert_eq!(r_range.get_value((0, 0)).unwrap().to_string(), "实验室物资申报单");
        assert_eq!(r_range.get_value((2, 4)).unwrap().to_string(), "5瓶");

        let a_bytes = build_paper_xlsx_bytes(&sample_context("acceptance")).unwrap();
        let mut a_wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(a_bytes)).unwrap();
        assert_eq!(a_wb.sheet_names(), vec!["到货接收单".to_string()]);
        let a_range = a_wb.worksheet_range("到货接收单").unwrap();
        assert_eq!(a_range.get_value((0, 0)).unwrap().to_string(), "实验室物资到货接收单");
        assert_eq!(a_range.get_value((2, 6)).unwrap().to_string(), "5瓶");
    }
}
