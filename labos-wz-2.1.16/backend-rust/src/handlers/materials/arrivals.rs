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

pub async fn list_arrivals(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let status = q.get("status").map(String::as_str).unwrap_or("").to_string();
    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn
                .query_one("SELECT count(*) FROM lab_arrival WHERE ($1 = '' OR status = $1)", &[&status])?
                .get(0);
            let offset = (page - 1) * size;
            let rows = conn.query(
                "SELECT a.id, a.request_id, r.no, r.title, a.status, a.version, a.operator_name, \
                 a.recipient_name, a.reviewer_name, a.items, a.reason, a.created_at::text, a.reviewed_at::text \
                 FROM lab_arrival a JOIN lab_request r ON r.id = a.request_id \
                 WHERE ($1 = '' OR a.status = $1) ORDER BY a.id DESC LIMIT $2 OFFSET $3",
                &[&status, &size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let items_json: Value = serde_json::from_str(&r.get::<_, String>(9)).unwrap_or_else(|_| json!([]));
                    json!({
                        "id": r.get::<_, i64>(0),
                        "requestId": r.get::<_, i64>(1),
                        "requestNo": r.get::<_, String>(2),
                        "requestTitle": r.get::<_, String>(3),
                        "status": r.get::<_, String>(4),
                        "version": r.get::<_, i32>(5),
                        "operatorName": r.get::<_, String>(6),
                        "recipientName": r.get::<_, String>(7),
                        "reviewerName": r.get::<_, Option<String>>(8),
                        "items": items_json,
                        "reason": r.get::<_, Option<String>>(10),
                        "createdAt": r.get::<_, String>(11),
                        "reviewedAt": r.get::<_, Option<String>>(12),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn list_receipts(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let req_id: Option<i64> = q.get("requestId").filter(|s| !s.is_empty()).and_then(|s| s.parse().ok());
    let item_id: Option<i64> = q.get("itemId").filter(|s| !s.is_empty()).and_then(|s| s.parse().ok());
    let show_amount = auth.has_permi("materials:amount:read");

    let res = state
        .db
        .run(move |conn| {
            let from_sql = " FROM lab_receipt re \
                JOIN lab_request_line l ON l.id = re.line_id \
                JOIN lab_request r ON r.id = l.request_id \
                JOIN sys_user u ON u.user_id = re.created_by \
                LEFT JOIN lab_stock s ON s.id = re.stock_id \
                WHERE ($1::bigint IS NULL OR r.id = $1) AND ($2::bigint IS NULL OR l.id = $2)";
            let total: i64 = conn.query_one(&format!("SELECT count(*){from_sql}"), &[&req_id, &item_id])?.get(0);
            let offset = (page - 1) * size;
            let rows = conn.query(
                &format!(
                    "SELECT re.id, re.line_id, r.id, r.no, COALESCE(l.snapshot->>'name', ''), COALESCE(l.snapshot->>'spec', ''), COALESCE(l.snapshot->>'unit', ''), \
                     re.type, re.qty_m, re.amount_cents, re.rejected_m, re.closed_m, \
                     re.event_date::text, re.reason, u.nick_name, re.created_at::text, \
                     COALESCE(r.revision, 1), COALESCE(l.snapshot->>'code', ''), COALESCE(s.warehouse, ''), COALESCE(s.batch, ''), COALESCE(s.location, '') \
                     {from_sql} \
                     ORDER BY re.id DESC LIMIT $3 OFFSET $4"
                ),
                &[&req_id, &item_id, &size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let r_type: String = r.get(7);
                    let event_date: Option<String> = r.get(12);
                    let created_at: String = r.get(15);
                    let date_str = event_date.clone().unwrap_or_else(|| created_at.chars().take(10).collect());
                    let name: String = r.get(4);
                    let spec: String = r.get(5);
                    let unit: String = r.get(6);
                    let code: String = r.get(17);
                    let warehouse: String = r.get(18);
                    let batch: String = r.get(19);
                    let location: String = r.get(20);
                    let mut obj = json!({
                        "id": r.get::<_, i64>(0),
                        "itemId": r.get::<_, i64>(1),
                        "requestId": r.get::<_, i64>(2),
                        "requestNo": r.get::<_, String>(3),
                        "requestRevision": r.get::<_, i32>(16),
                        "name": name,
                        "spec": spec,
                        "unit": unit,
                        "type": r_type,
                        "date": date_str,
                        "eventDate": event_date,
                        "qtyM": r.get::<_, i64>(8),
                        "rejectedM": r.get::<_, i64>(10),
                        "rejectedQtyM": r.get::<_, i64>(10),
                        "closedM": r.get::<_, i64>(11),
                        "closedQtyM": r.get::<_, i64>(11),
                        "reversed": r_type == "reversal",
                        "amountPending": false,
                        "warehouse": warehouse,
                        "batch": batch,
                        "location": location,
                        "snapshot": {
                            "code": code,
                            "name": name,
                            "spec": spec,
                            "unit": unit,
                            "warehouse": warehouse,
                            "batch": batch,
                            "location": location,
                        },
                        "reason": r.get::<_, String>(13),
                        "actorName": r.get::<_, String>(14),
                        "createdAt": created_at,
                    });
                    if show_amount {
                        obj["amountCents"] = json!(r.get::<_, i64>(9));
                    }
                    obj
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn list_recipients(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let items: Vec<Value> = state
        .db
        .run(|conn| {
            let rows = conn.query(
                "SELECT user_id, user_name, COALESCE(nick_name, user_name) FROM sys_user WHERE del_flag = '0' AND status = '0' ORDER BY user_id",
                &[],
            )?;
            Ok(rows
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "username": r.get::<_, String>(1), "name": r.get::<_, String>(2) }))
                .collect())
        })
        .await?;
    Ok(ajax_ok(json!({ "items": items })))
}

pub async fn close_line(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((request_id, item_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !auth.has_permi("materials:receipt:close") {
        return Err(AppError::forbidden("没有采购差缺结案权限"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("采购差缺结案").trim().to_string();
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let row = tx
                .query_opt(
                    "SELECT qty_m, COALESCE(received_m, 0), 0::bigint, COALESCE(closed_m, 0) \
                     FROM lab_request_line WHERE id = $1 AND request_id = $2 FOR UPDATE",
                    &[&item_id, &request_id],
                )?
                .ok_or_else(|| AppError::not_found("申报明细不存在"))?;
            let qty_m: i64 = row.get(0);
            let rec_m: i64 = row.get(1);
            let rej_m: i64 = row.get(2);
            let closed_m: i64 = row.get(3);
            let rem = qty_m - rec_m - rej_m - closed_m;
            if rem <= 0 {
                return Err(AppError::bad("该明细已无待结案数量"));
            }
            tx.execute(
                "UPDATE lab_request_line SET closed_m = closed_m + $1 WHERE id = $2",
                &[&rem, &item_id],
            )?;
            tx.execute(
                "INSERT INTO lab_receipt(line_id, type, qty_m, amount_cents, closed_m, reason, created_by) \
                 VALUES($1, 'close', 0, 0, $2, $3, $4)",
                &[&item_id, &rem, &reason, &uid],
            )?;
            tx.commit()?;
            Ok(json!({ "closedM": rem }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn request_arrivals(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(request_id): Path<i64>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn
                .query_one("SELECT count(*) FROM lab_arrival WHERE request_id = $1", &[&request_id])?
                .get(0);
            let offset = (page - 1) * size;
            let rows = conn.query(
                "SELECT id, status, version, operator_name, recipient_name, reviewer_name, items, reason, created_at::text, reviewed_at::text \
                 FROM lab_arrival WHERE request_id = $1 ORDER BY id DESC LIMIT $2 OFFSET $3",
                &[&request_id, &size, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let items_json: Value = serde_json::from_str(&r.get::<_, String>(6)).unwrap_or_else(|_| json!([]));
                    json!({
                        "id": r.get::<_, i64>(0),
                        "requestId": request_id,
                        "status": r.get::<_, String>(1),
                        "version": r.get::<_, i32>(2),
                        "operatorName": r.get::<_, String>(3),
                        "recipientName": r.get::<_, String>(4),
                        "reviewerName": r.get::<_, Option<String>>(5),
                        "items": items_json,
                        "reason": r.get::<_, Option<String>>(7),
                        "createdAt": r.get::<_, String>(8),
                        "reviewedAt": r.get::<_, Option<String>>(9),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn acceptance(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    list_arrivals(State(state), auth, Query(q)).await
}

fn parse_qty_m_val(v: Option<&Value>) -> Result<i64, AppError> {
    let raw = match v {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                return Ok(i);
            }
            n.as_f64().unwrap_or(0.0)
        }
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    let m = (raw * 1000.0).round() as i64;
    if m <= 0 {
        return Err(AppError::bad("验收数量必须大于 0"));
    }
    Ok(m)
}

fn post_acceptance_items_tx(
    tx: &mut postgres::Transaction,
    request_id: i64,
    req_revision: i32,
    arrival_id: Option<i64>,
    items: &[Value],
    uid: i64,
    uname: &str,
) -> Result<Vec<i64>, AppError> {
    let mut receipt_ids = Vec::new();
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();

    for item in items {
        let item_id = item
            .get("itemId")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| AppError::bad("缺少申报明细编号"))?;
        let qty_m = item
            .get("qtyM")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
            .map(Ok)
            .unwrap_or_else(|| parse_qty_m_val(item.get("quantity")))?;

        let line = tx
            .query_opt(
                "SELECT l.material_id, l.region_id, l.qty_m, COALESCE(l.received_m, 0), COALESCE(l.closed_m, 0), \
                        COALESCE(l.snapshot->>'name', ''), COALESCE(l.snapshot->>'spec', ''), COALESCE(l.snapshot->>'unit', ''), \
                        COALESCE(l.manufacturer, ''), COALESCE(l.snapshot::text, '{}'), l.category_id \
                 FROM lab_request_line l WHERE l.id = $1 AND l.request_id = $2 FOR UPDATE",
                &[&item_id, &request_id],
            )?
            .ok_or_else(|| AppError::not_found("申报明细不存在"))?;

        let existing_material_id: Option<i64> = line.get(0);
        let old_snap_text: String = line.get(9);
        let old_cat_id: Option<i64> = line.get(10);
        let material_id: i64 = if let Some(mid) = existing_material_id {
            mid
        } else if let Some(cid) = item.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0) {
            let mrow = tx
                .query_opt(
                    "SELECT id, code, name, COALESCE(specification, ''), COALESCE(unit, ''), category_id, tracking_mode \
                     FROM lab_material WHERE id = $1 AND active = true",
                    &[&cid],
                )?
                .ok_or_else(|| AppError::bad("所选物资档案不存在或已停用"))?;
            let mid: i64 = mrow.get(0);
            let mut snap: Value = serde_json::from_str(&old_snap_text).unwrap_or_else(|_| json!({}));
            snap["code"] = json!(mrow.get::<_, String>(1));
            snap["name"] = json!(mrow.get::<_, String>(2));
            snap["spec"] = json!(mrow.get::<_, String>(3));
            snap["unit"] = json!(mrow.get::<_, String>(4));
            snap["trackingMode"] = json!(mrow.get::<_, String>(6));
            let mcat: Option<i64> = mrow.get(5);
            tx.execute(
                "UPDATE lab_request_line SET material_id = $1, category_id = COALESCE($2, category_id), snapshot = $3 WHERE id = $4",
                &[&mid, &mcat, &snap, &item_id],
            )?;
            mid
        } else if let Some(nc) = item.get("newCatalog").filter(|v| v.is_object()) {
            let fallback_name = line.get::<_, String>(5);
            let fallback_spec = line.get::<_, String>(6);
            let fallback_unit = line.get::<_, String>(7);
            let n_name = nc.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&fallback_name).to_string();
            let n_spec = nc.get("spec").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&fallback_spec).to_string();
            let n_unit = nc.get("unit").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&fallback_unit).to_string();
            if n_name.is_empty() || n_unit.is_empty() {
                return Err(AppError::bad("新建物资档案缺少名称或单位"));
            }
            let n_cat = nc.get("categoryId").and_then(|v| v.as_i64()).filter(|v| *v > 0).or(old_cat_id);
            let n_mode = match nc.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("quantity").trim() {
                "unit" => "unit".to_string(),
                _ => "quantity".to_string(),
            };
            let n_remark = nc.get("remark").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let n_cas = nc.get("casNumber").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let n_purity = nc.get("purity").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let n_storage = nc.get("storageConditions").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let n_sds = nc.get("sdsUrl").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let code = crate::handlers::materials::next_number(tx, "catalog", &today)?;
            let mid: i64 = tx
                .query_one(
                    "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, remark, cas_number, purity, storage_conditions, sds_url, active, created_by) \
                     VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true, $12) RETURNING id",
                    &[&code, &n_name, &n_spec, &n_unit, &n_cat, &n_mode, &n_remark, &n_cas, &n_purity, &n_storage, &n_sds, &uid],
                )?
                .get(0);
            let mut snap: Value = serde_json::from_str(&old_snap_text).unwrap_or_else(|_| json!({}));
            snap["code"] = json!(code);
            snap["name"] = json!(n_name);
            snap["spec"] = json!(n_spec);
            snap["unit"] = json!(n_unit);
            snap["trackingMode"] = json!(n_mode);
            tx.execute(
                "UPDATE lab_request_line SET material_id = $1, category_id = COALESCE($2, category_id), snapshot = $3 WHERE id = $4",
                &[&mid, &n_cat, &snap, &item_id],
            )?;
            mid
        } else {
            return Err(AppError::bad("请先为该申报明细关联或新建物资档案"));
        };
        let region_id: i64 = line
            .get::<_, Option<i64>>(1)
            .ok_or_else(|| AppError::bad("申报明细缺少归属区域"))?;
        let req_qty_m: i64 = line.get(2);
        let rec_m: i64 = line.get(3);
        let closed_m: i64 = line.get(4);
        if qty_m > req_qty_m - rec_m - closed_m {
            return Err(AppError::bad("验收数量超过申报剩余未验数量"));
        }

        let explicit_wh = item
            .get("warehouse")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let warehouse = match explicit_wh {
            Some(w) => w,
            None => {
                let cat_info = tx.query_opt(
                    "SELECT COALESCE(c.ledger_type, 'reagent_consumable'), COALESCE(c.name, ''), COALESCE(r.scope, '')
                     FROM lab_material m
                     LEFT JOIN lab_material_category c ON c.id = m.category_id
                     LEFT JOIN lab_request r ON r.id = $2
                     WHERE m.id = $1",
                    &[&material_id, &request_id],
                )?;
                let (pk, cname, rscope) = cat_info
                    .map(|r| (r.get::<_, String>(0), r.get::<_, String>(1), r.get::<_, String>(2)))
                    .unwrap_or_default();
                if pk == "office" || cname.contains("办公") || cname.contains("劳保") || rscope.contains("办公") || rscope.contains("劳保") {
                    "OFFICE".to_string()
                } else {
                    "MAIN".to_string()
                }
            }
        };
        let batch = item.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let expiry_str = item.get("expiryDate").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let expiry_date: Option<chrono::NaiveDate> = if expiry_str.is_empty() {
            None
        } else {
            Some(chrono::NaiveDate::parse_from_str(&expiry_str, "%Y-%m-%d").map_err(|_| AppError::bad("有效期格式须为 YYYY-MM-DD"))?)
        };
        let declared_manufacturer = line.get::<_, String>(8);
        let manufacturer = item
            .get("manufacturer")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or_else(|| declared_manufacturer.as_str())
            .to_string();
        let brand_note = if !declared_manufacturer.trim().is_empty()
            && !manufacturer.is_empty()
            && declared_manufacturer.trim() != manufacturer
        {
            format!("品牌变更：原{} -> 现{}", declared_manufacturer.trim(), manufacturer)
        } else {
            String::new()
        };
        let location = item.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let amount_pending = item.get("amountPending").and_then(|v| v.as_bool()).unwrap_or(true);
        let amount_cents: i64 = if amount_pending {
            0
        } else if let Some(c) = item.get("amountCents").and_then(|v| v.as_i64()) {
            c.max(0)
        } else {
            let f = item
                .get("amount")
                .and_then(|v| match v {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                })
                .unwrap_or(0.0);
            (f * 100.0).round().max(0.0) as i64
        };
        let event_date_str = item.get("date").and_then(|v| v.as_str()).unwrap_or(&today);
        let event_date = chrono::NaiveDate::parse_from_str(event_date_str, "%Y-%m-%d").unwrap_or_else(|_| chrono::Utc::now().date_naive());

        // Upsert lab_stock
        let existing_stock = tx.query_opt(
            "SELECT id FROM lab_stock \
             WHERE material_id = $1 AND region_id = $2 AND warehouse = $3 AND batch = $4 \
               AND expiry_date IS NOT DISTINCT FROM $5 AND manufacturer = $6 \
             FOR UPDATE",
            &[&material_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer],
        )?;

        let stock_id: i64 = if let Some(sr) = existing_stock {
            let sid: i64 = sr.get(0);
            tx.execute(
                "UPDATE lab_stock SET qty_m = qty_m + $1, amount_cents = amount_cents + $2, \
                 location = CASE WHEN $3 <> '' THEN $3 ELSE location END, version = version + 1 WHERE id = $4",
                &[&qty_m, &amount_cents, &location, &sid],
            )?;
            sid
        } else {
            tx.query_one(
                "INSERT INTO lab_stock(material_id, region_id, warehouse, batch, expiry_date, manufacturer, location, qty_m, amount_cents) \
                 VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
                &[&material_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &location, &qty_m, &amount_cents],
            )?
            .get(0)
        };

        let receipt_id: i64 = tx
            .query_one(
                "INSERT INTO lab_receipt(line_id, stock_id, arrival_id, type, qty_m, amount_cents, event_date, request_revision, created_by) \
                 VALUES($1, $2, $3, 'acceptance', $4, $5, $6, $7, $8) RETURNING id",
                &[&item_id, &stock_id, &arrival_id, &qty_m, &amount_cents, &event_date, &req_revision, &uid],
            )?
            .get(0);

        let mv_source = format!("receipt:{receipt_id}");
        let mv_id: i64 = tx
            .query_one(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id) \
                 VALUES($1, $2, $3, $4, $5, $6) RETURNING id",
                &[&stock_id, &qty_m, &amount_cents, &mv_source, &location, &uid],
            )?
            .get(0);

        let tracking_mode: String = tx
            .query_one("SELECT tracking_mode FROM lab_material WHERE id = $1", &[&material_id])?
            .get(0);
        if tracking_mode == "unit" && qty_m % 1000 == 0 && qty_m / 1000 <= 1000 {
            let unit_count = qty_m / 1000;
            for _ in 0..unit_count {
                let ucode = crate::handlers::materials::next_number(tx, "unit", &today)?;
                let unit_id: i64 = tx
                    .query_one(
                        "INSERT INTO lab_stock_unit(code, stock_id, state) VALUES($1, $2, 'available') RETURNING id",
                        &[&ucode, &stock_id],
                    )?
                    .get(0);
                tx.execute(
                    "INSERT INTO lab_stock_unit_event(unit_id, movement_id, state, source, actor_id, location_snapshot) \
                     VALUES($1, $2, 'available', $3, $4, $5)",
                    &[&unit_id, &mv_id, &mv_source, &uid, &location],
                )?;
            }
        }

        if amount_pending {
            tx.execute(
                "INSERT INTO lab_receipt_price(receipt_id, stock_id, state, amount_cents, version, actor_id) \
                 VALUES($1, $2, 'pending', NULL, 1, NULL) ON CONFLICT (receipt_id) DO NOTHING",
                &[&receipt_id, &stock_id],
            )?;
        } else {
            tx.execute(
                "INSERT INTO lab_receipt_price(receipt_id, stock_id, state, amount_cents, version, actor_id) \
                 VALUES($1, $2, 'confirmed', $3, 2, $4) ON CONFLICT (receipt_id) DO NOTHING",
                &[&receipt_id, &stock_id, &amount_cents, &uid],
            )?;
        }

        tx.execute(
            "UPDATE lab_request_line SET received_m = COALESCE(received_m, 0) + $1 WHERE id = $2",
            &[&qty_m, &item_id],
        )?;
        receipt_ids.push(receipt_id);
    }

    let remaining_lines: i64 = tx
        .query_one(
            "SELECT count(*) FROM lab_request_line WHERE request_id = $1 AND qty_m - COALESCE(received_m, 0) - COALESCE(closed_m, 0) > 0",
            &[&request_id],
        )?
        .get(0);
    let next_status = if remaining_lines == 0 { "completed" } else { "partial" };
    tx.execute(
        "UPDATE lab_request SET status = $1, version = version + 1 WHERE id = $2",
        &[&next_status, &request_id],
    )?;
    let _ = crate::db::audit_event(tx, "RECEIPT", "requests", &request_id.to_string(), uid, uname, "确认验收入库");
    Ok(receipt_ids)
}

/// POST /api/lab/materials/requests/:id/receipts/confirm
pub async fn confirm_receipts(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(request_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receive", "materials:receipt:review"])?;
    let items = body
        .get("items")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .cloned()
        .ok_or_else(|| AppError::bad("请至少选择一条验收明细"))?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let req = tx
                .query_opt(
                    "SELECT status, revision FROM lab_request WHERE id = $1 FOR UPDATE",
                    &[&request_id],
                )?
                .ok_or_else(|| AppError::not_found("申报单不存在"))?;
            let status: String = req.get(0);
            let revision: i32 = req.get(1);
            if !matches!(status.as_str(), "submitted" | "partial") {
                return Err(AppError::bad("仅已提交或部分到货的申报单可办理验收"));
            }
            let receipt_ids = post_acceptance_items_tx(&mut tx, request_id, revision.max(1), None, &items, uid, &uname)?;
            tx.commit()?;
            Ok(json!({ "ok": true, "arrivalId": receipt_ids.first().copied().unwrap_or(0), "receiptIds": receipt_ids }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/requests/:id/receipts/batch
pub async fn batch_arrival(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(request_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receive"])?;
    let items = body
        .get("items")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .cloned()
        .ok_or_else(|| AppError::bad("请至少选择一条到货明细"))?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let req = tx
                .query_opt("SELECT status, revision, version FROM lab_request WHERE id = $1 FOR UPDATE", &[&request_id])?
                .ok_or_else(|| AppError::not_found("申报单不存在"))?;
            let status: String = req.get(0);
            let revision: i32 = req.get(1);
            let req_ver: i32 = req.get(2);
            if !matches!(status.as_str(), "submitted" | "partial") {
                return Err(AppError::bad("仅已提交或部分到货的申报单可提交到货复核"));
            }
            let post_id: i64 = tx
                .query_opt("SELECT post_id FROM sys_user_post WHERE user_id = $1 LIMIT 1", &[&uid])?
                .or(tx.query_opt("SELECT post_id FROM sys_post ORDER BY post_id LIMIT 1", &[])?)
                .map(|r| r.get(0))
                .ok_or_else(|| AppError::bad("缺少岗位配置"))?;
            let items_str = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
            let arrival_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_arrival(request_id, request_revision, request_version, status, operator_id, operator_name, operator_post, recipient_id, recipient_name, recipient_post, items) \
                     VALUES($1, $2, $3, 'pending', $4, $5, $6, $4, $5, $6, $7) RETURNING id",
                    &[&request_id, &revision.max(1), &req_ver, &uid, &uname, &post_id, &items_str],
                )?
                .get(0);
            tx.commit()?;
            Ok(json!({ "ok": true, "arrivalId": arrival_id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/arrivals/:id/approve
pub async fn approve_arrival(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(arrival_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receipt:review"])?;
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let arr = tx
                .query_opt(
                    "SELECT request_id, request_revision, status, operator_id, recipient_id, items \
                     FROM lab_arrival WHERE id = $1 FOR UPDATE",
                    &[&arrival_id],
                )?
                .ok_or_else(|| AppError::not_found("到货记录不存在"))?;
            let request_id: i64 = arr.get(0);
            let req_rev: i32 = arr.get(1);
            let status: String = arr.get(2);
            let op_id: i64 = arr.get(3);
            let rec_id: i64 = arr.get(4);
            let items_str: String = arr.get(5);
            if status != "pending" {
                return Err(AppError::bad("仅待复核状态的到货单可复核通过"));
            }
            if uid == op_id || uid == rec_id {
                return Err(AppError::bad("复核人不能与经办人或收领人相同"));
            }
            let items: Vec<Value> = serde_json::from_str(&items_str).unwrap_or_default();
            let post_id: i64 = tx
                .query_opt("SELECT post_id FROM sys_user_post WHERE user_id = $1 LIMIT 1", &[&uid])?
                .or(tx.query_opt("SELECT post_id FROM sys_post ORDER BY post_id LIMIT 1", &[])?)
                .map(|r| r.get(0))
                .ok_or_else(|| AppError::bad("缺少岗位配置"))?;
            post_acceptance_items_tx(&mut tx, request_id, req_rev, Some(arrival_id), &items, uid, &uname)?;
            tx.execute(
                "UPDATE lab_arrival SET status = 'approved', reviewer_id = $1, reviewer_name = $2, reviewer_post = $3, reason = $4, reviewed_at = now(), version = version + 1 WHERE id = $5",
                &[&uid, &uname, &post_id, &reason, &arrival_id],
            )?;
            tx.commit()?;
            Ok(json!({ "ok": true }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/arrivals/:id/reject
pub async fn reject_arrival(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(arrival_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receipt:review"])?;
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if reason.is_empty() {
        return Err(AppError::bad("请填写驳回原因"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let arr = tx
                .query_opt("SELECT status, operator_id, recipient_id FROM lab_arrival WHERE id = $1 FOR UPDATE", &[&arrival_id])?
                .ok_or_else(|| AppError::not_found("到货记录不存在"))?;
            let status: String = arr.get(0);
            let op_id: i64 = arr.get(1);
            let rec_id: i64 = arr.get(2);
            if status != "pending" {
                return Err(AppError::bad("仅待复核状态的到货单可驳回"));
            }
            if uid == op_id || uid == rec_id {
                return Err(AppError::bad("复核人不能与经办人或收领人相同"));
            }
            let post_id: i64 = tx
                .query_opt("SELECT post_id FROM sys_user_post WHERE user_id = $1 LIMIT 1", &[&uid])?
                .or(tx.query_opt("SELECT post_id FROM sys_post ORDER BY post_id LIMIT 1", &[])?)
                .map(|r| r.get(0))
                .ok_or_else(|| AppError::bad("缺少岗位配置"))?;
            tx.execute(
                "UPDATE lab_arrival SET status = 'rejected', reviewer_id = $1, reviewer_name = $2, reviewer_post = $3, reason = $4, reviewed_at = now(), version = version + 1 WHERE id = $5",
                &[&uid, &uname, &post_id, &reason, &arrival_id],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// POST /api/lab/materials/arrivals/:id/:action (withdraw | approve | reject)
pub async fn arrival_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((arrival_id, action)): Path<(i64, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    match action.as_str() {
        "approve" => approve_arrival(State(state), auth, Path(arrival_id), Json(body)).await,
        "reject" => reject_arrival(State(state), auth, Path(arrival_id), Json(body)).await,
        "withdraw" => {
            auth.require_any_permi(&["materials:receive", "materials:receipt:review"])?;
            let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            let uid = auth.user_id();
            let uname = auth.username().to_string();
            state
                .db
                .run(move |conn| {
                    let mut tx = conn.transaction()?;
                    let arr = tx
                        .query_opt("SELECT status, operator_id FROM lab_arrival WHERE id = $1 FOR UPDATE", &[&arrival_id])?
                        .ok_or_else(|| AppError::not_found("到货记录不存在"))?;
                    let status: String = arr.get(0);
                    let op_id: i64 = arr.get(1);
                    if status != "pending" {
                        return Err(AppError::bad("仅待复核状态可撤回"));
                    }
                    if op_id != uid && !auth.is_admin() {
                        return Err(AppError::forbidden("仅经办人或管理员可撤回"));
                    }
                    tx.execute(
                        "UPDATE lab_arrival SET status = 'withdrawn', reason = $1, reviewer_name = $2, reviewed_at = now(), version = version + 1 WHERE id = $3",
                        &[&reason, &uname, &arrival_id],
                    )?;
                    tx.commit()?;
                    Ok(())
                })
                .await?;
            Ok(ajax_ok(json!({ "ok": true })))
        }
        _ => Err(AppError::bad("不支持的到货动作")),
    }
}

/// POST /api/lab/materials/receipts/:id/:action (reverse | withdraw)
pub async fn receipt_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((receipt_id, action)): Path<(i64, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receive", "materials:receipt:review"])?;
    if !matches!(action.as_str(), "reverse" | "withdraw") {
        return Err(AppError::bad("不支持的验收记录动作"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if reason.is_empty() {
        return Err(AppError::bad("请填写操作原因"));
    }
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let rec = tx
                .query_opt(
                    "SELECT r.line_id, r.stock_id, r.qty_m, r.amount_cents, r.type, r.arrival_id, l.request_id, s.location \
                     FROM lab_receipt r \
                     JOIN lab_request_line l ON l.id = r.line_id \
                     JOIN lab_stock s ON s.id = r.stock_id \
                     WHERE r.id = $1 FOR UPDATE",
                    &[&receipt_id],
                )?
                .ok_or_else(|| AppError::not_found("验收记录不存在"))?;
            let line_id: i64 = rec.get(0);
            let stock_id: i64 = rec.get(1);
            let qty_m: i64 = rec.get(2);
            let amount_cents: i64 = rec.get(3);
            let r_type: String = rec.get(4);
            let arrival_id: Option<i64> = rec.get(5);
            let request_id: i64 = rec.get(6);
            let location: String = rec.get(7);
            if r_type != "acceptance" {
                return Err(AppError::bad("仅入库验收记录可冲正/撤回"));
            }
            let already: bool = tx
                .query_one(
                    "SELECT EXISTS(SELECT 1 FROM lab_receipt WHERE line_id = $1 AND type = 'reversal' AND reason LIKE $2)",
                    &[&line_id, &format!("%#{receipt_id}%")],
                )?
                .get(0);
            if already {
                return Err(AppError::bad("该笔验收记录已冲正"));
            }
            let srow = tx.query_one("SELECT qty_m, amount_cents FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id])?;
            let cur_qty: i64 = srow.get(0);
            if cur_qty < qty_m {
                return Err(AppError::bad("当前库存不足以冲正本次验收数量"));
            }
            tx.execute(
                "UPDATE lab_stock SET qty_m = qty_m - $1, amount_cents = GREATEST(0, amount_cents - $2), version = version + 1 WHERE id = $3",
                &[&qty_m, &amount_cents, &stock_id],
            )?;
            let neg_qty = -qty_m;
            let neg_amt = -amount_cents;
            tx.execute(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id) VALUES($1, $2, $3, 'reversal', $4, $5)",
                &[&stock_id, &neg_qty, &neg_amt, &location, &uid],
            )?;
            let rev_reason = format!("[冲正#{receipt_id}] {reason}");
            let rev_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_receipt(line_id, stock_id, arrival_id, type, qty_m, amount_cents, rejected_m, closed_m, event_date, reason, created_by) \
                     VALUES($1, $2, $3, 'reversal', $4, $5, 0, 0, CURRENT_DATE, $6, $7) RETURNING id",
                    &[&line_id, &stock_id, &arrival_id, &qty_m, &amount_cents, &rev_reason, &uid],
                )?
                .get(0);
            tx.execute(
                "UPDATE lab_request_line SET received_m = GREATEST(0, received_m - $1) WHERE id = $2",
                &[&qty_m, &line_id],
            )?;
            let pending_cnt: i64 = tx
                .query_one(
                    "SELECT count(*) FROM lab_request_line WHERE request_id = $1 AND (received_m + closed_m) < qty_m",
                    &[&request_id],
                )?
                .get(0);
            let done_cnt: i64 = tx
                .query_one(
                    "SELECT count(*) FROM lab_request_line WHERE request_id = $1 AND (received_m + closed_m) > 0",
                    &[&request_id],
                )?
                .get(0);
            let next_status = if pending_cnt == 0 {
                "completed"
            } else if done_cnt > 0 {
                "partial"
            } else {
                "submitted"
            };
            tx.execute(
                "UPDATE lab_request SET status = $1, version = version + 1 WHERE id = $2",
                &[&next_status, &request_id],
            )?;
            tx.commit()?;
            Ok(json!({ "ok": true, "id": rev_id, "requestId": request_id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/materials/arrivals/:id/documents
pub async fn list_arrival_documents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(arrival_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT d.id, d.version, d.reason, d.created_at::text, COALESCE(u.nick_name, ''),
                        a.id, a.name, a.mime_type, octet_length(a.content)::bigint
                 FROM lab_arrival_document d
                 LEFT JOIN sys_user u ON u.user_id = d.actor_id
                 LEFT JOIN lab_material_attachment a ON a.document_id = d.id AND a.active = true
                 WHERE d.arrival_id = $1
                 ORDER BY d.version DESC, a.id ASC",
                &[&arrival_id],
            )?;
            let mut versions: Vec<Value> = Vec::new();
            let mut cur_ver: Option<i32> = None;
            for r in rows {
                let ver: i32 = r.get(1);
                if cur_ver != Some(ver) {
                    cur_ver = Some(ver);
                    versions.push(json!({
                        "id": r.get::<_, i64>(0),
                        "version": ver,
                        "reason": r.get::<_, String>(2),
                        "createdAt": r.get::<_, String>(3),
                        "actorName": r.get::<_, String>(4),
                        "files": []
                    }));
                }
                if let Some(fid) = r.get::<_, Option<i64>>(5) {
                    if let Some(last) = versions.last_mut() {
                        if let Some(arr) = last.get_mut("files").and_then(|v| v.as_array_mut()) {
                            arr.push(json!({
                                "id": fid,
                                "name": r.get::<_, String>(6),
                                "mimeType": r.get::<_, String>(7),
                                "size": r.get::<_, i64>(8),
                            }));
                        }
                    }
                }
            }
            Ok(json!({ "items": versions }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/arrivals/:id/documents
pub async fn upload_arrival_documents(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(arrival_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:receive", "materials:receipt:review", "materials:basic"])?;
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("补传到货资料").trim().to_string();
    let files = body.get("files").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if files.is_empty() {
        return Err(AppError::bad("请至少选择一个资料文件"));
    }
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            use base64::Engine;
            use sha2::{Digest, Sha256};
            let mut tx = conn.transaction()?;
            let arr = tx
                .query_opt("SELECT document_version FROM lab_arrival WHERE id = $1 FOR UPDATE", &[&arrival_id])?
                .ok_or_else(|| AppError::not_found("到货记录不存在"))?;
            let next_ver: i32 = arr.get::<_, i32>(0) + 1;
            let doc_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_arrival_document(arrival_id, version, reason, actor_id) VALUES($1, $2, $3, $4) RETURNING id",
                    &[&arrival_id, &next_ver, &reason, &uid],
                )?
                .get(0);
            tx.execute(
                "UPDATE lab_arrival SET document_version = $1 WHERE id = $2",
                &[&next_ver, &arrival_id],
            )?;
            for f in files {
                let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("file.bin").trim().to_string();
                let mime = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("application/octet-stream").to_string();
                let b64 = f.get("contentBase64").or_else(|| f.get("base64")).and_then(|v| v.as_str()).unwrap_or("");
                let raw = base64::engine::general_purpose::STANDARD
                    .decode(b64.split(',').next_back().unwrap_or(b64))
                    .map_err(|_| AppError::bad("文件内容编码无效"))?;
                if raw.is_empty() || raw.len() > 20 * 1024 * 1024 {
                    return Err(AppError::bad("文件大小须在 1B 到 20 MiB 之间"));
                }
                let hash = format!("{:x}", Sha256::digest(&raw));
                tx.execute(
                    "INSERT INTO lab_material_attachment(document_id, name, mime_type, content, sha256, actor_id) \
                     VALUES($1, $2, $3, $4, $5, $6)",
                    &[&doc_id, &name, &mime, &raw, &hash, &uid],
                )?;
            }
            tx.commit()?;
            Ok(json!({ "ok": true, "documentId": doc_id, "version": next_ver }))
        })
        .await?;
    Ok(ajax_ok(res))
}
