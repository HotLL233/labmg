use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::handlers::materials::{parse_page_params, require_positive_id};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct InboundQuery {
    pub page: Option<String>,
    #[serde(rename = "pageSize")]
    pub page_size: Option<String>,
    pub state: Option<String>,
    #[serde(rename = "stockId")]
    pub stock_id: Option<String>,
}

/// GET /api/lab/materials/inbound
pub async fn list_inbound(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<InboundQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let filter_state = q.state.unwrap_or_else(|| "all".to_string());
    let stock_filter: Option<i64> = match q.stock_id.as_deref() {
        Some(s) if !s.trim().is_empty() => Some(require_positive_id(s, "stockId")?),
        _ => None,
    };

    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT r.id AS receipt_id, NULL::bigint AS opening_item_id, NULL::bigint AS opening_id,
                        rl.request_id, COALESCE(req.no, '') AS request_no, r.stock_id,
                        COALESCE(m.name, ''), COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                        r.qty_m, COALESCE(to_char(r.event_date, 'YYYY-MM-DD'), to_char(r.created_at, 'YYYY-MM-DD'), '') AS event_date,
                        COALESCE(s.warehouse, ''), COALESCE(s.batch, '') AS batch,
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
                 UNION ALL
                 SELECT NULL::bigint AS receipt_id, oi.id AS opening_item_id, oi.opening_id,
                        NULL::bigint AS request_id, COALESCE(o.no, '') AS request_no, mv.stock_id,
                        COALESCE(m.name, ''), COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                        oi.qty_m, COALESCE(to_char(o.event_date, 'YYYY-MM-DD'), to_char(o.created_at, 'YYYY-MM-DD'), '') AS event_date,
                        COALESCE(oi.warehouse, ''), COALESCE(oi.batch, '') AS batch,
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
                 ORDER BY 14 DESC, 11 DESC, 1 DESC NULLS LAST, 2 DESC NULLS LAST",
                &[&stock_filter],
            )?;

            let mut items: Vec<Value> = rows
                .into_iter()
                .filter(|r| {
                    let st: String = r.get(13);
                    match filter_state.trim() {
                        "pending" => st == "pending",
                        "confirmed" => st == "confirmed",
                        _ => true,
                    }
                })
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

            let total = items.len() as i64;
            let start = ((page - 1) * size) as usize;
            let paged = if start >= items.len() {
                Vec::new()
            } else {
                let end = (start + size as usize).min(items.len());
                items.drain(start..end).collect()
            };
            Ok(json!({ "items": paged, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(Json(res))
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
    auth.require_any_permi(&["materials:price:write", "materials:amount:write", "materials:write"])?;
    let id = require_positive_id(&id_raw, "receiptId")?;
    let amount_cents = parse_cents(body.amount.as_ref())?;
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let row = tx
                .query_opt(
                    "SELECT r.stock_id, r.amount_cents FROM lab_receipt r WHERE r.id = $1 FOR UPDATE",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("入库记录不存在"))?;
            let stock_id: i64 = row.get(0);
            let old_cents: i64 = row.get(1);
            let delta = amount_cents - old_cents;

            tx.execute(
                "UPDATE lab_receipt SET amount_cents = $1 WHERE id = $2",
                &[&amount_cents, &id],
            )?;
            if delta != 0 {
                tx.execute(
                    "UPDATE lab_stock SET amount_cents = GREATEST(0, amount_cents + $1), version = version + 1 WHERE id = $2",
                    &[&delta, &stock_id],
                )?;
            }
            let existing = tx.query_opt(
                "SELECT version FROM lab_receipt_price WHERE receipt_id = $1 FOR UPDATE",
                &[&id],
            )?;
            let new_ver = if let Some(ex) = existing {
                let cur: i32 = ex.get(0);
                let next = (cur + 1).max(2);
                tx.execute(
                    "UPDATE lab_receipt_price SET state = 'confirmed', amount_cents = $1, version = $2, actor_id = $3, updated_at = now() WHERE receipt_id = $4",
                    &[&amount_cents, &next, &uid, &id],
                )?;
                next
            } else {
                tx.execute(
                    "INSERT INTO lab_receipt_price(receipt_id, stock_id, state, amount_cents, version, actor_id)
                     VALUES ($1, $2, 'confirmed', $3, 2, $4)",
                    &[&id, &stock_id, &amount_cents, &uid],
                )?;
                2
            };
            tx.commit()?;
            Ok(json!({
                "ok": true,
                "receiptId": id,
                "state": "confirmed",
                "amountCents": amount_cents,
                "version": new_ver,
                "stockAmountPending": false
            }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/receipts/:id/price
pub async fn get_receipt_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let id = require_positive_id(&id_raw, "receiptId")?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT r.id, r.stock_id, r.qty_m, r.amount_cents, s.version,
                            COALESCE(rp.state, 'confirmed'), COALESCE(rp.amount_cents, r.amount_cents),
                            COALESCE(rp.version, 1), m.name, COALESCE(m.specification, ''), COALESCE(m.unit, '')
                     FROM lab_receipt r
                     JOIN lab_stock s ON s.id = r.stock_id
                     JOIN lab_material m ON m.id = s.material_id
                     LEFT JOIN lab_receipt_price rp ON rp.receipt_id = r.id
                     WHERE r.id = $1",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("入库记录不存在"))?;
            Ok(json!({
                "receiptId": row.get::<_, i64>(0),
                "stockId": row.get::<_, i64>(1),
                "qtyM": row.get::<_, i64>(2),
                "stockVersion": row.get::<_, i32>(4),
                "state": row.get::<_, String>(5),
                "amountCents": row.get::<_, i64>(6),
                "priceVersion": row.get::<_, i32>(7),
                "name": row.get::<_, String>(8),
                "spec": row.get::<_, String>(9),
                "unit": row.get::<_, String>(10),
                "stockAmountPending": false
            }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/opening-items/:id/price
pub async fn get_opening_item_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:price:read", "materials:amount:read", "materials:read"])?;
    let id = require_positive_id(&id_raw, "openingItemId")?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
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
                )?
                .ok_or_else(|| AppError::not_found("期初明细不存在"))?;
            Ok(json!({
                "openingItemId": row.get::<_, i64>(0),
                "stockId": row.get::<_, Option<i64>>(1),
                "qtyM": row.get::<_, i64>(2),
                "stockVersion": row.get::<_, i32>(4),
                "state": row.get::<_, String>(5),
                "amountCents": row.get::<_, i64>(6),
                "priceVersion": row.get::<_, i32>(7),
                "name": row.get::<_, String>(8),
                "spec": row.get::<_, String>(9),
                "unit": row.get::<_, String>(10),
                "stockAmountPending": false
            }))
        })
        .await?;
    Ok(Json(res))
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
    auth.require_any_permi(&["materials:price:write", "materials:amount:write", "materials:write"])?;
    let id = require_positive_id(&id_raw, "openingItemId")?;
    let amount_cents = parse_cents(body.amount.as_ref())?;
    let reason = body.reason.unwrap_or_else(|| "确认期初金额".to_string());
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let row = tx
                .query_opt(
                    "SELECT oi.amount_cents, mv.stock_id, oi.movement_id
                     FROM lab_opening_item oi
                     LEFT JOIN lab_movement mv ON mv.id = oi.movement_id
                     WHERE oi.id = $1 FOR UPDATE OF oi",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("期初明细不存在"))?;
            let old_cents: i64 = row.get(0);
            let stock_id: Option<i64> = row.get(1);
            let movement_id: Option<i64> = row.get(2);
            let delta = amount_cents - old_cents;
            let reason_trim = reason.trim().to_string();

            tx.execute(
                "UPDATE lab_opening_item SET amount_cents = $1, zero_amount_reason = CASE WHEN $1 = 0 THEN $2 ELSE zero_amount_reason END, version = version + 1 WHERE id = $3",
                &[&amount_cents, &reason_trim, &id],
            )?;
            if let (Some(sid), true) = (stock_id, delta != 0) {
                tx.execute(
                    "UPDATE lab_stock SET amount_cents = GREATEST(0, amount_cents + $1), version = version + 1 WHERE id = $2",
                    &[&delta, &sid],
                )?;
            }
            if let (Some(sid), Some(mid)) = (stock_id, movement_id) {
                let neg_id = -id;
                let existing = tx.query_opt(
                    "SELECT version FROM lab_receipt_price WHERE receipt_id = $1 FOR UPDATE",
                    &[&neg_id],
                )?;
                if let Some(ex) = existing {
                    let next = (ex.get::<_, i32>(0) + 1).max(2);
                    tx.execute(
                        "UPDATE lab_receipt_price SET state = 'confirmed', amount_cents = $1, version = $2, actor_id = $3, updated_at = now() WHERE receipt_id = $4",
                        &[&amount_cents, &next, &uid, &neg_id],
                    )?;
                } else {
                    tx.execute(
                        "INSERT INTO lab_receipt_price(receipt_id, stock_id, opening_movement_id, state, amount_cents, version, actor_id)
                         VALUES ($1, $2, $3, 'confirmed', $4, 2, $5)",
                        &[&neg_id, &sid, &mid, &amount_cents, &uid],
                    )?;
                }
            }
            tx.commit()?;
            Ok(json!({
                "ok": true,
                "openingItemId": id,
                "state": "confirmed",
                "amountCents": amount_cents,
                "stockAmountPending": false
            }))
        })
        .await?;
    Ok(Json(res))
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

    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT f.id, f.name, COALESCE(SUM(s.qty_m), 0)::bigint AS qty_m,
                        COUNT(DISTINCT m.id)::bigint AS catalog_count
                 FROM lab_material_family f
                 LEFT JOIN lab_material_family_member fm ON fm.family_id = f.id
                 LEFT JOIN lab_material m ON m.id = fm.material_id
                 LEFT JOIN lab_stock s ON s.material_id = m.id
                   AND ($2::bigint IS NULL OR s.region_id = $2)
                   AND ($3 = '' OR s.warehouse = $3)
                 WHERE ($1 = '' OR f.name ILIKE '%' || $1 || '%' OR m.name ILIKE '%' || $1 || '%')
                 GROUP BY f.id, f.name
                 ORDER BY f.id DESC",
                &[&kw, &region_id, &wh],
            )?;
            let total = rows.len() as i64;
            let start = ((page - 1) * size) as usize;
            let items: Vec<Value> = rows
                .into_iter()
                .skip(start)
                .take(size as usize)
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "name": r.get::<_, String>(1),
                        "qtyM": r.get::<_, i64>(2),
                        "catalogCount": r.get::<_, i64>(3)
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/families
pub async fn list_families(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let kw = q.q.unwrap_or_default().trim().to_string();
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT id, name, version FROM lab_material_family
                 WHERE ($1 = '' OR name ILIKE '%' || $1 || '%')
                 ORDER BY name",
                &[&kw],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "version": r.get::<_, i32>(2) }))
                .collect();
            let total = items.len() as i64;
            Ok(json!({ "items": items, "total": total }))
        })
        .await?;
    Ok(Json(res))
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
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let name = body.name.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err(AppError::bad("品种名称长度须在1到100之间"));
    }
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_one(
                "INSERT INTO lab_material_family(name, created_by) VALUES ($1, $2) RETURNING id, name, version",
                &[&name, &uid],
            )?;
            Ok(json!({
                "family": { "id": row.get::<_, i64>(0), "name": row.get::<_, String>(1), "version": row.get::<_, i32>(2) }
            }))
        })
        .await?;
    Ok(Json(res))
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
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let uid = auth.user_id();
    state
        .db
        .run(move |conn| {
            if let Some(fid) = body.family_id {
                conn.execute(
                    "INSERT INTO lab_material_family_member(material_id, family_id, created_by)
                     VALUES ($1, $2, $3)
                     ON CONFLICT (material_id) DO UPDATE SET family_id = EXCLUDED.family_id, created_by = EXCLUDED.created_by",
                    &[&body.catalog_id, &fid, &uid],
                )?;
            } else {
                conn.execute(
                    "DELETE FROM lab_material_family_member WHERE material_id = $1",
                    &[&body.catalog_id],
                )?;
            }
            Ok(())
        })
        .await?;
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
    let filter_state = q.state.unwrap_or_else(|| "open".to_string());

    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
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
                 WHERE e.kind IN ('damage', 'loss')
                 ORDER BY e.id DESC",
                &[],
            )?;
            let mut items: Vec<Value> = rows
                .into_iter()
                .filter(|r| {
                    let resolved: bool = r.get(13);
                    match filter_state.trim() {
                        "open" => !resolved,
                        "resolved" => resolved,
                        _ => true,
                    }
                })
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
            let total = items.len() as i64;
            let start = ((page - 1) * size) as usize;
            let paged = if start >= items.len() {
                Vec::new()
            } else {
                let end = (start + size as usize).min(items.len());
                items.drain(start..end).collect()
            };
            Ok(json!({ "items": paged, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(Json(res))
}

fn load_count_sync(conn: &mut postgres::Client, id: i64) -> Result<Value, AppError> {
    let hdr = conn
        .query_opt(
            "SELECT id, title, status, version, to_char(created_at, 'YYYY-MM-DD HH24:MI')
             FROM lab_inventory_count WHERE id = $1",
            &[&id],
        )?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?;
    let lines = conn.query(
        "SELECT l.id, l.stock_id, l.book_qty_m, l.counted_qty_m, l.amount_cents, l.reason,
                m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                m.tracking_mode, s.warehouse, COALESCE(s.batch, '') AS batch
         FROM lab_inventory_count_line l
         JOIN lab_stock s ON s.id = l.stock_id
         JOIN lab_material m ON m.id = s.material_id
         WHERE l.count_id = $1
         ORDER BY l.id",
        &[&id],
    )?;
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
    let res = state.db.run(move |conn| load_count_sync(conn, id)).await?;
    Ok(Json(res))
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
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let c = tx.query_one(
                "INSERT INTO lab_inventory_count(title, created_by) VALUES ($1, $2) RETURNING id",
                &[&title, &uid],
            )?;
            let cid: i64 = c.get(0);
            for sid in &stock_ids {
                let s = tx
                    .query_opt("SELECT version, qty_m FROM lab_stock WHERE id = $1 FOR SHARE", &[sid])?
                    .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
                tx.execute(
                    "INSERT INTO lab_inventory_count_line(count_id, stock_id, stock_version, book_qty_m)
                     VALUES ($1, $2, $3, $4)",
                    &[&cid, sid, &s.get::<_, i32>(0), &s.get::<_, i64>(1)],
                )?;
            }
            tx.commit()?;
            load_count_sync(conn, cid)
        })
        .await?;
    Ok(Json(res))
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
    state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                "UPDATE lab_inventory_count SET status = 'cancelled', closed_by = $1, closed_at = now(), version = version + 1
                 WHERE id = $2 AND status = 'draft'",
                &[&uid, &id],
            )?;
            if updated == 0 {
                return Err(AppError::bad("盘点单不存在或已关闭"));
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/lab/materials/unit-label-rule
pub async fn get_unit_label_rule(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_opt(
                "SELECT kind, label, template, padding, version FROM lab_number_rule WHERE kind = 'unit'",
                &[],
            )?;
            if let Some(r) = row {
                Ok(json!({
                    "kind": r.get::<_, String>(0),
                    "label": r.get::<_, String>(1),
                    "template": r.get::<_, String>(2),
                    "padding": r.get::<_, i32>(3),
                    "version": r.get::<_, i32>(4)
                }))
            } else {
                Ok(json!({ "kind": "unit", "label": "单件编号", "template": "LAB-{YYYY}{MM}{DD}-{SEQ}", "padding": 6, "version": 1 }))
            }
        })
        .await?;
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
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT oi.id, oi.opening_id, oi.warehouse, oi.batch, to_char(oi.expiry_date, 'YYYY-MM-DD'),
                        oi.qty_m, oi.amount_cents, oi.location, oi.note, o.status
                 FROM lab_opening_item oi
                 JOIN lab_opening o ON o.id = oi.opening_id
                 WHERE oi.catalog_id = $1
                 ORDER BY oi.id DESC LIMIT 50",
                &[&id],
            )?;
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
            Ok(json!({ "batches": batches, "units": [] }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/catalog/:id/thresholds
pub async fn get_catalog_thresholds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_opt(
                "SELECT min_stock_m, expiry_warning_days, version FROM lab_material_threshold WHERE material_id = $1",
                &[&id],
            )?;
            if let Some(r) = row {
                Ok(json!({
                    "materialId": id,
                    "minStockM": r.get::<_, Option<i64>>(0),
                    "expiryWarningDays": r.get::<_, Option<i32>>(1),
                    "version": r.get::<_, i32>(2)
                }))
            } else {
                Ok(json!({ "materialId": id, "minStockM": null, "expiryWarningDays": null, "version": 0 }))
            }
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/:scope/:id/environment
pub async fn get_environment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "scopeId")?;
    let col = match scope.as_str() {
        "regions" => "region_id",
        "storage-places" => "place_id",
        _ => return Err(AppError::bad("无效的环境作用域")),
    };
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_opt(
                &format!(
                    "SELECT temperature_min::float8, temperature_max::float8, humidity_min::float8, humidity_max::float8, version
                     FROM lab_storage_environment WHERE {col} = $1"
                ),
                &[&id],
            )?;
            if let Some(r) = row {
                Ok(json!({
                    "temperatureMin": r.get::<_, Option<f64>>(0),
                    "temperatureMax": r.get::<_, Option<f64>>(1),
                    "humidityMin": r.get::<_, Option<f64>>(2),
                    "humidityMax": r.get::<_, Option<f64>>(3),
                    "version": r.get::<_, i32>(4)
                }))
            } else {
                Ok(json!({ "temperatureMin": null, "temperatureMax": null, "humidityMin": null, "humidityMax": null, "version": 0 }))
            }
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/guest-borrows
pub async fn list_guest_borrows(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:issue:write"])?;
    let (page, size) = parse_page_params(q.page.as_deref(), q.page_size.as_deref(), 20, 200)?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT g.id, g.borrower_name, g.contact, g.purpose, g.quantity_m,
                        to_char(g.expected_return_date, 'YYYY-MM-DD'), g.status, g.version,
                        m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit
                 FROM lab_guest_borrow g
                 JOIN lab_stock s ON s.id = g.stock_id
                 JOIN lab_material m ON m.id = s.material_id
                 ORDER BY g.id DESC",
                &[],
            )?;
            let total = rows.len() as i64;
            let start = ((page - 1) * size) as usize;
            let items: Vec<Value> = rows
                .into_iter()
                .skip(start)
                .take(size as usize)
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "borrowerName": r.get::<_, String>(1),
                        "contact": r.get::<_, String>(2),
                        "purpose": r.get::<_, String>(3),
                        "quantityM": r.get::<_, i64>(4),
                        "expectedReturnDate": r.get::<_, String>(5),
                        "status": r.get::<_, String>(6),
                        "version": r.get::<_, i32>(7),
                        "name": r.get::<_, String>(8),
                        "spec": r.get::<_, String>(9),
                        "unit": r.get::<_, String>(10)
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/openings/:id
pub async fn get_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "openingId")?;
    let res = state
        .db
        .run(move |conn| {
            let hdr = conn
                .query_opt(
                    "SELECT id, no, title, to_char(event_date, 'YYYY-MM-DD'), kind, status, version
                     FROM lab_opening WHERE id = $1",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("期初单据不存在"))?;
            let lines = conn.query(
                "SELECT oi.id, oi.catalog_id, m.name, COALESCE(m.specification, '') AS spec, COALESCE(m.unit, '') AS unit,
                        oi.warehouse, oi.batch, to_char(oi.expiry_date, 'YYYY-MM-DD'), oi.qty_m, oi.amount_cents, oi.location
                 FROM lab_opening_item oi
                 JOIN lab_material m ON m.id = oi.catalog_id
                 WHERE oi.opening_id = $1 ORDER BY oi.id",
                &[&id],
            )?;
            let items: Vec<Value> = lines
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "catalogId": r.get::<_, i64>(1),
                        "name": r.get::<_, String>(2),
                        "spec": r.get::<_, String>(3),
                        "unit": r.get::<_, String>(4),
                        "warehouse": r.get::<_, String>(5),
                        "batch": r.get::<_, String>(6),
                        "expiryDate": r.get::<_, Option<String>>(7),
                        "qtyM": r.get::<_, i64>(8),
                        "amountCents": r.get::<_, i64>(9),
                        "location": r.get::<_, String>(10)
                    })
                })
                .collect();
            Ok(json!({
                "id": hdr.get::<_, i64>(0),
                "no": hdr.get::<_, String>(1),
                "title": hdr.get::<_, String>(2),
                "eventDate": hdr.get::<_, String>(3),
                "kind": hdr.get::<_, String>(4),
                "status": hdr.get::<_, String>(5),
                "version": hdr.get::<_, i32>(6),
                "items": items
            }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/legacy-archives
pub async fn list_legacy_archives(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "export:read", "backup:read"])?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT a.id, a.source_schema, a.sha256, to_char(a.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, u.user_name, '')
                 FROM lab_legacy_material_archive a
                 LEFT JOIN sys_user u ON u.user_id = a.created_by
                 ORDER BY a.id DESC",
                &[],
            )?;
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
            Ok(json!({ "items": items, "total": total }))
        })
        .await?;
    Ok(Json(res))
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
    let res = state
        .db
        .run(move |conn| {
            let table = match kind.as_str() {
                "issues" => "lab_legacy_issue_carry",
                "requests" => "lab_legacy_request_carry",
                _ => return Err(AppError::not_found("不支持的归档类型")),
            };
            let count: i64 = conn.query_one(&format!("SELECT count(*) FROM {table}"), &[])?.get(0);
            Ok(json!({ "items": [], "total": count, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/incidents/stocks/:id
pub async fn get_stock_incidents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "stockId")?;
    let res = state
        .db
        .run(move |conn| {
            let s = conn
                .query_opt(
                    "SELECT s.id, s.version, s.qty_m, s.warehouse, COALESCE(s.batch, ''),
                            m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), m.tracking_mode,
                            m.active, s.region_id, COALESCE(r.name, '')
                     FROM lab_stock s
                     JOIN lab_material m ON m.id = s.material_id
                     LEFT JOIN lab_material_region r ON r.id = s.region_id
                     WHERE s.id = $1",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
            Ok(json!({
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
            }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/watch/settings
pub async fn get_watch_settings(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_opt(
                "SELECT idle_days, near_days, push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, version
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
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/watch/deferred
pub async fn list_watch_deferred(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT a.id, a.warning_key, a.stock_id, to_char(a.original_due, 'YYYY-MM-DD'),
                        to_char(a.reminder_on, 'YYYY-MM-DD'), a.note, to_char(a.created_at, 'YYYY-MM-DD HH24:MI'),
                        m.name, COALESCE(m.specification, ''), s.warehouse, COALESCE(s.batch, '')
                 FROM lab_material_watch_action a
                 JOIN lab_stock s ON s.id = a.stock_id
                 JOIN lab_material m ON m.id = s.material_id
                 WHERE a.action = 'defer'
                 ORDER BY a.id DESC LIMIT 100",
                &[],
            )?;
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
            Ok(Value::Array(items))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/catalog/:id/barcodes
pub async fn list_catalog_barcodes(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:stock:view"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT id, code, to_char(created_at, 'YYYY-MM-DD HH24:MI')
                 FROM lab_material_barcode WHERE material_id = $1 ORDER BY id DESC",
                &[&id],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "code": r.get::<_, String>(1), "createdAt": r.get::<_, String>(2) }))
                .collect();
            let total = items.len() as i64;
            Ok(json!({ "items": items, "total": total }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/watch/reference-price/:id
pub async fn get_reference_price(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn.query_one(
                "SELECT COALESCE(SUM(s.qty_m), 0)::bigint, COALESCE(SUM(s.amount_cents), 0)::bigint
                 FROM lab_stock s WHERE s.material_id = $1 AND s.qty_m > 0",
                &[&id],
            )?;
            let qty_m: i64 = row.get(0);
            let amt: i64 = row.get(1);
            let unit_price_cents = if qty_m > 0 && amt > 0 {
                Some((amt * 1000) / qty_m)
            } else {
                None
            };
            Ok(json!({ "catalogId": id, "unitPriceCents": unit_price_cents, "qtyM": qty_m, "amountCents": amt }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/requests/:id/revisions
pub async fn list_request_revisions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT rr.revision, rr.reason, COALESCE(u.nick_name, u.user_name, ''), to_char(rr.created_at, 'YYYY-MM-DD HH24:MI')
                 FROM lab_request_revision rr
                 LEFT JOIN sys_user u ON u.user_id = rr.actor_id
                 WHERE rr.request_id = $1
                 ORDER BY rr.revision DESC",
                &[&id],
            )?;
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
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/requests/:id/snapshot
pub async fn get_request_snapshot(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let res = state
        .db
        .run(move |conn| {
            let req = conn
                .query_opt(
                    "SELECT r.no, r.title, COALESCE(u.nick_name, u.user_name, ''), to_char(r.submitted_at, 'YYYY-MM-DD HH24:MI'), r.purpose, r.revision
                     FROM lab_request r LEFT JOIN sys_user u ON u.user_id = r.created_by WHERE r.id = $1",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("申报单不存在"))?;
            let lines = conn.query(
                "SELECT l.id, COALESCE(l.snapshot->>'name', COALESCE(m.name, '')),
                        COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')),
                        COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')),
                        l.qty_m, COALESCE(l.manufacturer, ''), COALESCE(g.name, ''), l.warehouse, COALESCE(l.purpose, '')
                 FROM lab_request_line l
                 LEFT JOIN lab_material m ON m.id = l.material_id
                 LEFT JOIN lab_material_region g ON g.id = l.region_id
                 WHERE l.request_id = $1 ORDER BY l.id",
                &[&id],
            )?;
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
            Ok(json!({
                "currentRevision": rev,
                "snapshot": {
                    "no": req.get::<_, String>(0),
                    "title": req.get::<_, String>(1),
                    "creatorName": req.get::<_, String>(2),
                    "submittedAt": req.get::<_, Option<String>>(3),
                    "description": req.get::<_, String>(4),
                    "items": items
                }
            }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/:kind/:id/attachments (kind = requests | receipts)
pub async fn list_attachments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "ownerId")?;
    let col = match kind.as_str() {
        "requests" => "request_id",
        "receipts" => "receipt_id",
        _ => return Err(AppError::bad("不支持的附件类型")),
    };
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                &format!(
                    "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI')
                     FROM lab_material_attachment WHERE {col} = $1 AND active = true ORDER BY id DESC"
                ),
                &[&id],
            )?;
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
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/attachments/:id/download
pub async fn download_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "attachmentId")?;
    let (name, mime, bytes) = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT name, mime_type, content FROM lab_material_attachment WHERE id = $1 AND active = true",
                    &[&id],
                )?
                .ok_or_else(|| AppError::not_found("附件不存在"))?;
            Ok((
                row.get::<_, String>(0),
                row.get::<_, String>(1),
                row.get::<_, Vec<u8>>(2),
            ))
        })
        .await?;
    let disp = format!("attachment; filename=\"{}\"", name.replace('"', "_"));
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, disp),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct PaperQuery {
    pub revision: Option<i32>,
    pub kind: Option<String>,
    pub source: Option<String>,
}

fn build_paper_payload(
    conn: &mut postgres::Client,
    request_id: i64,
    kind: &str,
    source: &str,
    revision: i32,
) -> Result<Value, AppError> {
    let req = conn
        .query_opt(
            "SELECT r.no, r.title, COALESCE(u.nick_name, u.user_name, ''), to_char(r.submitted_at, 'YYYY-MM-DD'), \
                    COALESCE(au.nick_name, au.user_name, ''), r.revision \
             FROM lab_request r \
             LEFT JOIN sys_user u ON u.user_id = r.created_by \
             LEFT JOIN sys_user au ON au.user_id = r.review_approved_by \
             WHERE r.id = $1",
            &[&request_id],
        )?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let no: String = req.get(0);
    let title_text: String = req.get(1);
    let creator: String = req.get(2);
    let sub_date: String = req.get::<_, Option<String>>(3).unwrap_or_default();
    let reviewer: String = req.get(4);
    let rev: i32 = req.get(5);

    let lines = conn.query(
        "SELECT l.id, COALESCE(l.snapshot->>'code', COALESCE(m.code, '')), \
                COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), \
                COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
                COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
                l.qty_m, COALESCE(l.received_m, 0), COALESCE(g.name, ''), COALESCE(l.manufacturer, ''), COALESCE(l.purpose, '') \
         FROM lab_request_line l \
         LEFT JOIN lab_material m ON m.id = l.material_id \
         LEFT JOIN lab_material_region g ON g.id = l.region_id \
         WHERE l.request_id = $1 ORDER BY l.id",
        &[&request_id],
    )?;

    let fmt_qty = |m: i64| -> String {
        if m % 1000 == 0 {
            (m / 1000).to_string()
        } else {
            format!("{:.3}", m as f64 / 1000.0).trim_end_matches('0').trim_end_matches('.').to_string()
        }
    };

    let (paper_title, columns, widths, rows, signatures, landscape) = match kind {
        "acceptance" => {
            let mut r_rows = Vec::new();
            for (idx, r) in lines.iter().enumerate() {
                let lid: i64 = r.get(0);
                let rcpt = conn.query_opt(
                    "SELECT s.warehouse, COALESCE(s.location, ''), COALESCE(s.batch, ''), to_char(s.expiry_date, 'YYYY-MM-DD') \
                     FROM lab_receipt rec JOIN lab_stock s ON s.id = rec.stock_id \
                     WHERE rec.line_id = $1 AND rec.type = 'acceptance' ORDER BY rec.id DESC LIMIT 1",
                    &[&lid],
                )?;
                let (wh, loc, batch, exp) = match rcpt {
                    Some(rr) if source != "blank" => (
                        rr.get::<_, String>(0),
                        rr.get::<_, String>(1),
                        rr.get::<_, String>(2),
                        rr.get::<_, Option<String>>(3).unwrap_or_default(),
                    ),
                    _ => (String::new(), String::new(), String::new(), String::new()),
                };
                let rec_str = if source == "blank" { String::new() } else { fmt_qty(r.get::<_, i64>(6)) };
                r_rows.push(json!([
                    idx + 1,
                    r.get::<_, String>(2),
                    r.get::<_, String>(3),
                    r.get::<_, String>(4),
                    fmt_qty(r.get::<_, i64>(5)),
                    rec_str,
                    wh,
                    loc,
                    batch,
                    exp
                ]));
            }
            (
                "物资到货验收单",
                json!(["序号", "物资名称", "规格型号", "单位", "申报量", "实到量", "仓库", "存放位置", "批号", "有效期"]),
                json!([5, 16, 14, 6, 8, 8, 9, 14, 10, 10]),
                r_rows,
                json!([
                    format!("申报人：{creator}"),
                    "验收填写人：____________",
                    "验收复核人：____________",
                    "验收日期：____________"
                ]),
                true,
            )
        }
        "purchase" => {
            let r_rows: Vec<Value> = lines
                .iter()
                .enumerate()
                .map(|(idx, r)| {
                    json!([
                        idx + 1,
                        r.get::<_, String>(1),
                        r.get::<_, String>(2),
                        r.get::<_, String>(3),
                        r.get::<_, String>(4),
                        fmt_qty(r.get::<_, i64>(5)),
                        r.get::<_, String>(8),
                        r.get::<_, String>(9)
                    ])
                })
                .collect();
            (
                "物资采购申请单",
                json!(["序号", "物资编码", "物资名称", "规格型号", "单位", "采购数量", "参考厂家", "用途"]),
                json!([5, 14, 18, 16, 6, 10, 14, 17]),
                r_rows,
                json!([
                    format!("请购人：{creator}"),
                    format!("审核人：{}", if reviewer.is_empty() { "____________" } else { &reviewer }),
                    "采购经办：____________"
                ]),
                true,
            )
        }
        _ => {
            let r_rows: Vec<Value> = lines
                .iter()
                .enumerate()
                .map(|(idx, r)| {
                    json!([
                        idx + 1,
                        r.get::<_, String>(2),
                        r.get::<_, String>(3),
                        r.get::<_, String>(4),
                        fmt_qty(r.get::<_, i64>(5)),
                        r.get::<_, String>(7),
                        r.get::<_, String>(9),
                        ""
                    ])
                })
                .collect();
            (
                "实验室物资申报单",
                json!(["序号", "物资名称", "规格型号", "单位", "申报数量", "归属区域", "用途", "备注"]),
                json!([5, 20, 18, 7, 10, 12, 18, 10]),
                r_rows,
                json!([
                    format!("申报人签字：{creator}"),
                    format!("审核人签字：{}", if reviewer.is_empty() { "____________" } else { &reviewer }),
                    "审核日期：____________"
                ]),
                false,
            )
        }
    };

    Ok(json!({
        "title": paper_title,
        "no": no,
        "revision": if revision > 0 { revision } else { rev },
        "source": source,
        "options": [],
        "facts": [
            format!("单号：{no} · 主题：{title_text}"),
            format!("申报人：{creator} · 提交日期：{}", if sub_date.is_empty() { "未提交" } else { &sub_date })
        ],
        "columns": columns,
        "widths": widths,
        "rows": rows,
        "signatures": signatures,
        "landscape": landscape
    }))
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
    let source = q.source.unwrap_or_else(|| "summary".to_string());
    let revision = q.revision.unwrap_or(1);
    let res = state
        .db
        .run(move |conn| build_paper_payload(conn, id, &kind, &source, revision))
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/requests/:id/paper.xlsx
pub async fn export_request_paper_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Query(q): Query<PaperQuery>,
) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let kind = q.kind.unwrap_or_else(|| "request".to_string());
    let source = q.source.unwrap_or_else(|| "summary".to_string());
    let revision = q.revision.unwrap_or(1);

    let paper = state
        .db
        .run(move |conn| build_paper_payload(conn, id, &kind, &source, revision))
        .await?;

    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    let title = paper["title"].as_str().unwrap_or("单据");
    let _ = ws.write_string(0, 0, title);
    if let Some(cols) = paper["columns"].as_array() {
        for (c, col) in cols.iter().enumerate() {
            let _ = ws.write_string(2, c as u16, col.as_str().unwrap_or(""));
        }
    }
    if let Some(rows) = paper["rows"].as_array() {
        for (r_idx, row) in rows.iter().enumerate() {
            if let Some(cells) = row.as_array() {
                for (c, val) in cells.iter().enumerate() {
                    let text = match val {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => String::new(),
                    };
                    let _ = ws.write_string((r_idx + 3) as u32, c as u16, &text);
                }
            }
        }
    }
    let bytes = wb.save_to_buffer().map_err(AppError::internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"paper-{id}.xlsx\"")),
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
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    use base64::{engine::general_purpose::STANDARD as B64_STD, Engine};
    use sha2::{Digest, Sha256};
    auth.require_any_permi(&["materials:basic", "materials:receive"])?;
    let id = require_positive_id(&id_raw, "ownerId")?;
    let col = match kind.as_str() {
        "requests" => "request_id",
        "receipts" => "receipt_id",
        _ => return Err(AppError::bad("不支持的附件类型")),
    };
    let files = body
        .get("files")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .cloned()
        .ok_or_else(|| AppError::bad("请选择要上传的附件"))?;
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            for f in &files {
                let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("attachment.bin").trim();
                let mime = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("application/octet-stream");
                let b64 = f.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let bytes = B64_STD.decode(b64).map_err(|_| AppError::bad("附件内容解码失败"))?;
                if bytes.is_empty() || bytes.len() > 5_242_880 {
                    return Err(AppError::bad("附件大小须在 1B 至 5MB 之间"));
                }
                let sha = format!("{:x}", Sha256::digest(&bytes));
                tx.execute(
                    &format!(
                        "INSERT INTO lab_material_attachment({col}, name, mime_type, content, sha256, actor_id) \
                         VALUES($1, $2, $3, $4, $5, $6)"
                    ),
                    &[&id, &name, &mime, &bytes, &sha, &uid],
                )?;
            }
            tx.commit()?;
            let rows = conn.query(
                &format!(
                    "SELECT id, name, mime_type, to_char(created_at, 'YYYY-MM-DD HH24:MI') \
                     FROM lab_material_attachment WHERE {col} = $1 AND active = true ORDER BY id DESC"
                ),
                &[&id],
            )?;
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
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(Json(res))
}

/// DELETE /api/lab/materials/attachments/:id
pub async fn delete_attachment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:write"])?;
    let id = require_positive_id(&id_raw, "attachmentId")?;
    state
        .db
        .run(move |conn| {
            conn.execute("UPDATE lab_material_attachment SET active = false WHERE id = $1", &[&id])?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}

fn load_count_detail(conn: &mut postgres::Client, count_id: i64) -> Result<Value, AppError> {
    let hdr = conn
        .query_opt(
            "SELECT c.id, c.title, c.status, c.version, to_char(c.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, '')
             FROM lab_inventory_count c
             LEFT JOIN sys_user u ON u.user_id = c.created_by
             WHERE c.id = $1",
            &[&count_id],
        )?
        .ok_or_else(|| AppError::not_found("盘点单不存在"))?;
    let rows = conn.query(
        "SELECT l.id, l.stock_id, l.stock_version, l.book_qty_m, l.counted_qty_m, l.amount_cents, l.reason,
                m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), s.warehouse, COALESCE(s.batch, ''), s.qty_m
         FROM lab_inventory_count_line l
         JOIN lab_stock s ON s.id = l.stock_id
         JOIN lab_material m ON m.id = s.material_id
         WHERE l.count_id = $1 ORDER BY l.id ASC",
        &[&count_id],
    )?;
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

/// POST /api/lab/materials/inventory-counts/:id/lines
pub async fn add_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(count_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let stock_id = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择库存批次"))?;
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])?
                .ok_or_else(|| AppError::not_found("盘点单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可新增盘点明细"));
            }
            let srow = tx
                .query_opt("SELECT version, qty_m FROM lab_stock WHERE id = $1", &[&stock_id])?
                .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
            let ver: i32 = srow.get(0);
            let qty_m: i64 = srow.get(1);
            tx.execute(
                "INSERT INTO lab_inventory_count_line(count_id, stock_id, stock_version, book_qty_m)
                 VALUES($1, $2, $3, $4)
                 ON CONFLICT (count_id, stock_id) DO NOTHING",
                &[&count_id, &stock_id, &ver, &qty_m],
            )?;
            tx.execute("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id])?;
            tx.commit()?;
            load_count_detail(conn, count_id)
        })
        .await?;
    Ok(Json(res))
}

/// PUT /api/lab/materials/inventory-counts/:id/lines/:lineId
pub async fn update_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let counted_qty_m = body.get("countedQtyM").and_then(|v| v.as_i64()).filter(|v| *v >= 0);
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])?
                .ok_or_else(|| AppError::not_found("盘点单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可修改盘点实盘数"));
            }
            tx.execute(
                "UPDATE lab_inventory_count_line SET counted_qty_m = $1, reason = $2 WHERE id = $3 AND count_id = $4",
                &[&counted_qty_m, &reason, &line_id, &count_id],
            )?;
            tx.execute("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id])?;
            tx.commit()?;
            load_count_detail(conn, count_id)
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/inventory-counts/:id/lines/:lineId/remove
pub async fn remove_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.execute(
                "DELETE FROM lab_inventory_count_line WHERE id = $1 AND count_id = $2",
                &[&line_id, &count_id],
            )?;
            tx.execute("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id])?;
            tx.commit()?;
            load_count_detail(conn, count_id)
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/inventory-counts/:id/lines/:lineId/refresh
pub async fn refresh_count_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((count_id, line_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.execute(
                "UPDATE lab_inventory_count_line l
                 SET stock_version = s.version, book_qty_m = s.qty_m
                 FROM lab_stock s
                 WHERE l.stock_id = s.id AND l.id = $1 AND l.count_id = $2",
                &[&line_id, &count_id],
            )?;
            tx.execute("UPDATE lab_inventory_count SET version = version + 1 WHERE id = $1", &[&count_id])?;
            tx.commit()?;
            load_count_detail(conn, count_id)
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/inventory-counts/:id/submit
pub async fn submit_count(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(count_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_inventory_count WHERE id = $1 FOR UPDATE", &[&count_id])?
                .ok_or_else(|| AppError::not_found("盘点单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可提交盘点"));
            }
            let lines = tx.query(
                "SELECT id, stock_id, book_qty_m, counted_qty_m FROM lab_inventory_count_line WHERE count_id = $1 FOR UPDATE",
                &[&count_id],
            )?;
            for l in lines {
                let line_id: i64 = l.get(0);
                let stock_id: i64 = l.get(1);
                let book_qty_m: i64 = l.get(2);
                let counted_opt: Option<i64> = l.get(3);
                if let Some(counted) = counted_opt {
                    let delta = counted - book_qty_m;
                    if delta != 0 {
                        let loc: String = tx.query_one("SELECT COALESCE(location, '') FROM lab_stock WHERE id = $1", &[&stock_id])?.get(0);
                        tx.execute(
                            "UPDATE lab_stock SET qty_m = $1, version = version + 1 WHERE id = $2",
                            &[&counted, &stock_id],
                        )?;
                        tx.execute(
                            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id)
                             VALUES($1, $2, 0, $3, $4, $5)",
                            &[&stock_id, &delta, &format!("count:{count_id}:{line_id}"), &loc, &uid],
                        )?;
                    }
                }
            }
            tx.execute(
                "UPDATE lab_inventory_count SET status = 'completed', closed_by = $1, closed_at = now(), version = version + 1 WHERE id = $2",
                &[&uid, &count_id],
            )?;
            tx.commit()?;
            load_count_detail(conn, count_id)
        })
        .await?;
    Ok(Json(res))
}

/// GET /api/lab/materials/incidents/issues/:issue
pub async fn get_issue_incidents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(issue_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "SELECT i.id, i.stock_id, i.qty_m, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), s.warehouse
                     FROM lab_issue i
                     JOIN lab_stock s ON s.id = i.stock_id
                     JOIN lab_material m ON m.id = s.material_id
                     WHERE i.id = $1",
                    &[&issue_id],
                )?
                .ok_or_else(|| AppError::not_found("领用单不存在"))?;
            let rows = conn.query(
                "SELECT id, kind, qty_m, note, status, to_char(created_at, 'YYYY-MM-DD HH24:MI')
                 FROM lab_borrow_incident WHERE issue_id = $1 ORDER BY id DESC",
                &[&issue_id],
            )?;
            let reports: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "kind": r.get::<_, String>(1),
                        "qtyM": r.get::<_, i64>(2),
                        "note": r.get::<_, String>(3),
                        "status": r.get::<_, String>(4),
                        "createdAt": r.get::<_, String>(5),
                    })
                })
                .collect();
            Ok(json!({
                "id": row.get::<_, i64>(0),
                "stockId": row.get::<_, i64>(1),
                "qtyM": row.get::<_, i64>(2),
                "name": row.get::<_, String>(3),
                "spec": row.get::<_, String>(4),
                "unit": row.get::<_, String>(5),
                "warehouse": row.get::<_, String>(6),
                "reports": reports,
            }))
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/incidents/issues/:issue/report
pub async fn report_issue_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(issue_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue", "materials:adjust", "materials:basic"])?;
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("damaged").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let qty_m = body.get("qtyM").and_then(|v| v.as_i64()).unwrap_or(1000).max(1);
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let stock_id: i64 = conn
                .query_opt("SELECT stock_id FROM lab_issue WHERE id = $1", &[&issue_id])?
                .ok_or_else(|| AppError::not_found("领用单不存在"))?
                .get(0);
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_borrow_incident(issue_id, stock_id, kind, qty_m, note, status, created_by)
                     VALUES($1, $2, $3, $4, $5, 'open', $6) RETURNING id",
                    &[&issue_id, &stock_id, &kind, &qty_m, &note, &uid],
                )?
                .get(0);
            Ok(json!({ "ok": true, "id": id }))
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/incidents/stock/report
pub async fn report_stock_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let stock_id = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择库存批次"))?;
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("damaged").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let qty_m = body.get("qtyM").and_then(|v| v.as_i64()).unwrap_or(1000).max(1);
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_borrow_incident(stock_id, kind, qty_m, note, status, created_by)
                     VALUES($1, $2, $3, $4, 'open', $5) RETURNING id",
                    &[&stock_id, &kind, &qty_m, &note, &uid],
                )?
                .get(0);
            Ok(json!({ "ok": true, "id": id }))
        })
        .await?;
    Ok(Json(res))
}

/// POST /api/lab/materials/incidents/issues/:issue/reports/:report/resolve
pub async fn resolve_issue_incident(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((_issue_id, report_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:adjust", "materials:write"])?;
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();

    state
        .db
        .run(move |conn| {
            conn.execute(
                "UPDATE lab_borrow_incident SET status = 'resolved', resolved_by = $1, resolved_at = now(), resolution_note = $2 WHERE id = $3",
                &[&uid, &note, &report_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({ "ok": true })))
}
