use crate::auth::AuthUser;
use crate::db::PgCached;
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
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let mut dict_dirty = false;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可添加期初明细"));
    }

    let region_id: i64 = if let Some(rid) = region_id_opt {
        rid
    } else if !region_name.is_empty() {
        if let Some(r) = tx
            .query_opt_c(
                "SELECT id FROM lab_material_region WHERE lower(name) = lower($1) LIMIT 1",
                &[&region_name],
            )
            .await?
        {
            r.get(0)
        } else {
            dict_dirty = true;
            tx.query_one_c(
                "INSERT INTO lab_material_region(name, active, created_by) VALUES($1, true, $2) RETURNING id",
                &[&region_name, &uid],
            )
            .await?
            .get(0)
        }
    } else if let Some(r) = tx
        .query_opt_c(
            "SELECT id FROM lab_material_region WHERE active ORDER BY (name = '默认区域') DESC, id LIMIT 1",
            &[],
        )
        .await?
    {
        r.get(0)
    } else {
        dict_dirty = true;
        tx.query_one_c(
            "INSERT INTO lab_material_region(name, active, created_by) VALUES('默认区域', true, $1) RETURNING id",
            &[&uid],
        )
        .await?
        .get(0)
    };

    let catalog_id: i64 = if let Some(cid) = catalog_id_opt {
        cid
    } else if let Some(m) = tx
        .query_opt_c(
            "SELECT id FROM lab_material WHERE lower(name) = lower($1) AND lower(specification) = lower($2) AND lower(unit) = lower($3) LIMIT 1",
            &[&mat_name, &mat_spec, &mat_unit],
        )
        .await?
    {
        m.get(0)
    } else {
        let cat_id: Option<i64> = if !cat_name.is_empty() {
            if let Some(c) = tx
                .query_opt_c(
                    "SELECT id FROM lab_material_category WHERE lower(name) = lower($1) LIMIT 1",
                    &[&cat_name],
                )
                .await?
            {
                Some(c.get(0))
            } else {
                let lt = if cat_name.contains("办公") || cat_name.contains("劳保") {
                    "office"
                } else {
                    "reagent_consumable"
                };
                Some(
                    tx.query_one_c(
                        "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) VALUES($1, 'general', $2, true, $3) RETURNING id",
                        &[&cat_name, &lt, &uid],
                    )
                    .await?
                    .get(0),
                )
            }
        } else {
            tx.query_opt_c("SELECT id FROM lab_material_category WHERE active ORDER BY id LIMIT 1", &[])
                .await?
                .map(|r| r.get(0))
        };
        dict_dirty = true;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let code = crate::handlers::materials::next_number(&tx, "catalog", &today).await?;
        tx.query_one_c(
            "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, cas_number, purity, storage_conditions, sds_url, remark, active, created_by)
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true, $12) RETURNING id",
            &[&code, &mat_name, &mat_spec, &mat_unit, &cat_id, &tracking_mode, &cas_number, &purity, &storage_conditions, &sds_url, &catalog_remark, &uid],
        )
        .await?
        .get(0)
    };

    let item_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_opening_item(opening_id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, zero_amount_reason, location, note)
             VALUES($1, $2, $3, $4, $5, NULLIF($6::text, '')::date, $7, $8, $9, $10, $11, $12) RETURNING id",
            &[&opening_id, &catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &qty_m, &amount_cents, &zero_reason, &location, &note],
        )
        .await?
        .get(0);
    tx.execute_c("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id]).await?;
    tx.commit().await?;
    drop(conn);
    if dict_dirty {
        state.read_cache.invalidate_meta_and_dicts();
    }
    Ok(Json(json!({ "ok": true, "id": item_id })))
}

/// PUT /api/lab/materials/openings/:id/items/:item
pub async fn update_opening_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((opening_id, item_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let qty_m = parse_qty_m(&body)?;
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").trim().to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let amount_cents = parse_amount_cents(&body);

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可修改期初明细"));
    }
    let updated = tx
        .execute_c(
            "UPDATE lab_opening_item SET warehouse = $1, batch = $2, location = $3, manufacturer = $4, note = $5, qty_m = $6, amount_cents = $7, version = version + 1
             WHERE id = $8 AND opening_id = $9",
            &[&warehouse, &batch, &location, &manufacturer, &note, &qty_m, &amount_cents, &item_id, &opening_id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::not_found("期初明细不存在"));
    }
    tx.execute_c("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id]).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/lab/materials/openings/:id/items/:item
pub async fn delete_opening_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((opening_id, item_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可删除期初明细"));
    }
    tx.execute_c("DELETE FROM lab_opening_item WHERE id = $1 AND opening_id = $2", &[&item_id, &opening_id]).await?;
    tx.execute_c("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id]).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/lab/materials/openings/:id/post
pub async fn post_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(opening_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("期初单已过账"));
    }
    let items = tx
        .query_c(
            "SELECT id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, location, note
             FROM lab_opening_item WHERE opening_id = $1 FOR UPDATE",
            &[&opening_id],
        )
        .await?;
    if items.is_empty() {
        return Err(AppError::bad("请先添加期初明细再过账"));
    }
    type StockKey = (i64, i64, String, String, Option<chrono::NaiveDate>, String);
    struct StockAgg {
        qty_m: i64,
        amount_cents: i64,
        cnt: i32,
        location: String,
        note: String,
    }
    let mut agg_map: std::collections::BTreeMap<StockKey, StockAgg> = std::collections::BTreeMap::new();
    let mut parsed_items: Vec<(i64, StockKey, i64, i64, String)> = Vec::with_capacity(items.len());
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

        let key = (catalog_id, region_id, warehouse, batch, expiry_date, manufacturer);
        let entry = agg_map.entry(key.clone()).or_insert_with(|| StockAgg {
            qty_m: 0,
            amount_cents: 0,
            cnt: 0,
            location: location.clone(),
            note,
        });
        entry.qty_m += qty_m;
        entry.amount_cents += amount_cents;
        entry.cnt += 1;
        parsed_items.push((item_id, key, qty_m, amount_cents, location));
    }

    let n_keys = agg_map.len();
    let mut s_mat: Vec<i64> = Vec::with_capacity(n_keys);
    let mut s_reg: Vec<i64> = Vec::with_capacity(n_keys);
    let mut s_wh: Vec<&str> = Vec::with_capacity(n_keys);
    let mut s_batch: Vec<&str> = Vec::with_capacity(n_keys);
    let mut s_exp: Vec<Option<chrono::NaiveDate>> = Vec::with_capacity(n_keys);
    let mut s_mfr: Vec<&str> = Vec::with_capacity(n_keys);
    let mut s_loc: Vec<&str> = Vec::with_capacity(n_keys);
    let mut s_qty: Vec<i64> = Vec::with_capacity(n_keys);
    let mut s_amt: Vec<i64> = Vec::with_capacity(n_keys);
    let mut s_note: Vec<&str> = Vec::with_capacity(n_keys);
    let mut s_cnt: Vec<i32> = Vec::with_capacity(n_keys);
    for ((mid, rid, wh, batch, exp, mfr), agg) in &agg_map {
        s_mat.push(*mid);
        s_reg.push(*rid);
        s_wh.push(wh.as_str());
        s_batch.push(batch.as_str());
        s_exp.push(*exp);
        s_mfr.push(mfr.as_str());
        s_loc.push(agg.location.as_str());
        s_qty.push(agg.qty_m);
        s_amt.push(agg.amount_cents);
        s_note.push(agg.note.as_str());
        s_cnt.push(agg.cnt);
    }

    let stock_rows = tx
        .query_c(
            "INSERT INTO lab_stock(material_id, region_id, warehouse, batch, expiry_date, manufacturer, location, qty_m, amount_cents, note, version) \
             SELECT u.mat, u.reg, u.wh, u.batch, u.exp, u.mfr, u.loc, u.qty, u.amt, u.note, u.cnt \
             FROM UNNEST($1::bigint[], $2::bigint[], $3::text[], $4::text[], $5::date[], $6::text[], $7::text[], $8::bigint[], $9::bigint[], $10::text[], $11::int[]) \
                  AS u(mat, reg, wh, batch, exp, mfr, loc, qty, amt, note, cnt) \
             ON CONFLICT (material_id, region_id, warehouse, batch, expiry_date, manufacturer) DO UPDATE SET \
                 qty_m = lab_stock.qty_m + EXCLUDED.qty_m, \
                 amount_cents = lab_stock.amount_cents + EXCLUDED.amount_cents, \
                 version = lab_stock.version + EXCLUDED.version \
             RETURNING id, material_id, region_id, warehouse, batch, expiry_date, manufacturer",
            &[&s_mat, &s_reg, &s_wh, &s_batch, &s_exp, &s_mfr, &s_loc, &s_qty, &s_amt, &s_note, &s_cnt],
        )
        .await?;
    let mut stock_id_map: HashMap<StockKey, i64> = HashMap::with_capacity(stock_rows.len());
    for sr in stock_rows {
        let sid: i64 = sr.get(0);
        let key: StockKey = (sr.get(1), sr.get(2), sr.get(3), sr.get(4), sr.get(5), sr.get(6));
        stock_id_map.insert(key, sid);
    }

    let n_items = parsed_items.len();
    let mut mv_stock: Vec<i64> = Vec::with_capacity(n_items);
    let mut mv_qty: Vec<i64> = Vec::with_capacity(n_items);
    let mut mv_amt: Vec<i64> = Vec::with_capacity(n_items);
    let mut mv_src: Vec<String> = Vec::with_capacity(n_items);
    let mut mv_loc: Vec<&str> = Vec::with_capacity(n_items);
    for (item_id, key, qty_m, amount_cents, location) in &parsed_items {
        let sid = *stock_id_map
            .get(key)
            .ok_or_else(|| AppError::internal("期初库存回填失败"))?;
        mv_stock.push(sid);
        mv_qty.push(*qty_m);
        mv_amt.push(*amount_cents);
        mv_src.push(format!("opening:{opening_id}:{item_id}"));
        mv_loc.push(location.as_str());
    }
    tx.execute_c(
        "WITH ins AS ( \
             INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id) \
             SELECT u.sid, u.qty, u.amt, u.src, u.loc, $6 \
             FROM UNNEST($1::bigint[], $2::bigint[], $3::bigint[], $4::text[], $5::text[]) \
                  AS u(sid, qty, amt, src, loc) \
             RETURNING id, source \
         ) \
         UPDATE lab_opening_item oi \
         SET movement_id = ins.id \
         FROM ins \
         WHERE oi.opening_id = $7 AND oi.id = split_part(ins.source, ':', 3)::bigint",
        &[&mv_stock, &mv_qty, &mv_amt, &mv_src, &mv_loc, &uid, &opening_id],
    )
    .await?;
    // Generate per-item unit codes for unit-tracked materials (trigger assigns code & records event).
    tx.execute_c(
        "INSERT INTO lab_stock_unit(code, stock_id, source_movement_id, state, version) \
         SELECT NULL, mv.stock_id, mv.id, 'in_stock', 1 \
         FROM lab_opening_item oi \
         JOIN lab_material m ON m.id = oi.catalog_id \
         JOIN lab_movement mv ON mv.id = oi.movement_id \
         CROSS JOIN LATERAL generate_series(1, (oi.qty_m / 1000)::int) AS g(n) \
         WHERE oi.opening_id = $1 AND m.tracking_mode = 'unit' AND oi.qty_m > 0 AND (oi.qty_m % 1000) = 0 AND (oi.qty_m / 1000) <= 1000 \
         ORDER BY oi.id, g.n",
        &[&opening_id],
    )
    .await?;
    tx.execute_c(
        "UPDATE lab_opening SET status = 'posted', posted_by = $1, posted_at = now(), version = version + 1 WHERE id = $2",
        &[&uid, &opening_id],
    )
    .await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/lab/materials/stock/opening/close
pub async fn close_opening_state(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let can_close = auth.is_admin()
        || (auth.has_role("MATERIAL")
            && auth.has_permi("materials:stock:initialize")
            && auth.has_permi("materials:amount:read"));
    if !can_close {
        return Err(AppError::forbidden("没有关闭期初的权限"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if reason.is_empty() {
        return Err(AppError::bad("请填写关闭期初的原因"));
    }
    if reason.chars().count() > 500 {
        return Err(AppError::bad("关闭期初原因不能超过 500 字符"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let cur_closed = tx
        .query_opt_c("SELECT closed FROM lab_opening_state WHERE id = 1 FOR UPDATE", &[])
        .await?
        .map(|r| r.get::<_, bool>(0));
    if cur_closed == Some(true) {
        return Err(AppError::conflict("期初已处于关闭状态"));
    }
    if cur_closed.is_some() {
        tx.execute_c(
            "UPDATE lab_opening_state SET closed = true, closed_by = $1, closed_at = now(), reason = $2 WHERE id = 1",
            &[&uid, &reason],
        )
        .await?;
    } else {
        tx.execute_c(
            "INSERT INTO lab_opening_state(id, closed, closed_by, closed_at, reason) VALUES(1, true, $1, now(), $2)",
            &[&uid, &reason],
        )
        .await?;
    }
    crate::db::audit_event(&tx, "CLOSE", "opening_state", "1", uid, &uname, &reason).await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(Json(json!({ "ok": true, "closed": true })))
}

/// POST /api/lab/materials/stock/opening/reopen
pub async fn reopen_opening_state(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.is_admin() || auth.has_role("LAB_MANAGER") || auth.has_role("MATERIAL")) {
        return Err(AppError::forbidden("仅系统管理员、实验室主任或物资管理员可重新开启期初"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if reason.is_empty() {
        return Err(AppError::bad("请填写重新开启期初的原因"));
    }
    if reason.chars().count() > 500 {
        return Err(AppError::bad("重新开启期初原因不能超过 500 字符"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let cur_closed = tx
        .query_opt_c("SELECT closed FROM lab_opening_state WHERE id = 1 FOR UPDATE", &[])
        .await?
        .map(|r| r.get::<_, bool>(0))
        .unwrap_or(false);
    if !cur_closed {
        return Err(AppError::conflict("期初当前未关闭，无需重开"));
    }
    tx.execute_c("SET LOCAL labos.opening_reopen = 'on'", &[]).await?;
    tx.execute_c(
        "UPDATE lab_opening_state SET closed = false, closed_by = NULL, closed_at = NULL, reason = $1 WHERE id = 1",
        &[&reason],
    )
    .await?;
    crate::db::audit_event(&tx, "REOPEN", "opening_state", "1", uid, &uname, &reason).await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(Json(json!({ "ok": true, "closed": false })))
}

/// PUT /api/lab/materials/catalog/:id/tracking-mode
pub async fn update_tracking_mode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let mode = body.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !matches!(mode.as_str(), "quantity" | "unit") {
        return Err(AppError::bad("管理方式仅支持 quantity 或 unit"));
    }
    let conn = state.db.get().await?;
    conn.execute_c(
        "UPDATE lab_material SET tracking_mode = $1, version = version + 1 WHERE id = $2",
        &[&mode, &id],
    )
    .await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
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
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT m.id, m.stock_id, m.location_snapshot, to_char(m.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(u.nick_name, '')
             FROM lab_movement m
             LEFT JOIN sys_user u ON u.user_id = m.actor_id
             WHERE ($1::bigint IS NULL OR m.stock_id = $1) AND COALESCE(m.location_snapshot, '') <> ''
             ORDER BY m.id DESC LIMIT 50",
            &[&stock_id],
        )
        .await?;
    drop(conn);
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
    Ok(ajax_ok(json!({ "items": items })))
}

/// POST /api/lab/materials/stock/adjustments
pub async fn create_stock_adjustment(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:adjust"])?;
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let srow = tx
        .query_opt_c(
            "SELECT s.qty_m, s.amount_cents, COALESCE(s.location, ''), COALESCE(m.tracking_mode, 'quantity') \
             FROM lab_stock s JOIN lab_material m ON m.id = s.material_id \
             WHERE s.id = $1 FOR UPDATE OF s",
            &[&stock_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
    let cur_qty: i64 = srow.get(0);
    let loc: String = srow.get(2);
    let tracking_mode: String = srow.get(3);
    let signed_qty = if direction == "increase" {
        qty_m
    } else {
        if cur_qty < qty_m {
            return Err(AppError::bad("扣减数量超过当前可用库存"));
        }
        -qty_m
    };
    let signed_amt = if direction == "increase" { amount_cents } else { -amount_cents };
    tx.execute_c(
        "UPDATE lab_stock SET qty_m = qty_m + $1, amount_cents = GREATEST(0, amount_cents + $2), version = version + 1 WHERE id = $3",
        &[&signed_qty, &signed_amt, &stock_id],
    )
    .await?;
    let mv_src = format!("adjustment:{stock_id}:{}", uuid::Uuid::new_v4().simple());
    let mv_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, location_snapshot, actor_id)
             VALUES($1, $2, $3, $4, $5, $6) RETURNING id",
            &[&stock_id, &signed_qty, &signed_amt, &mv_src, &loc, &uid],
        )
        .await?
        .get(0);
    if tracking_mode == "unit" && qty_m % 1000 == 0 && qty_m / 1000 <= 1000 {
        let count = qty_m / 1000;
        if direction == "decrease" {
            tx.execute_c(
                "UPDATE lab_stock_unit SET state = 'reversed', exit_movement_id = $1 \
                 WHERE id IN (SELECT id FROM lab_stock_unit WHERE stock_id = $2 AND state = 'in_stock' ORDER BY id DESC LIMIT $3 FOR UPDATE)",
                &[&mv_id, &stock_id, &count],
            )
            .await?;
        } else {
            let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
            let ucodes = crate::handlers::materials::next_number_batch(&tx, "unit", &today, count).await?;
            let refs: Vec<&str> = ucodes.iter().map(String::as_str).collect();
            tx.execute_c(
                "INSERT INTO lab_stock_unit(code, stock_id, source_movement_id, state) \
                 SELECT c, $2, $3, 'in_stock' FROM UNNEST($1::text[]) AS c",
                &[&refs, &stock_id, &mv_id],
            )
            .await?;
        }
    }
    let adj_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_stock_adjustment(stock_id, kind, direction, qty_m, amount_cents, reason, event_date, note, actor_id, movement_id)
             VALUES($1, 'adjustment', $2, $3, $4, $5, CURRENT_DATE, $6, $7, $8) RETURNING id",
            &[&stock_id, &direction, &qty_m, &amount_cents, &reason, &note, &uid, &mv_id],
        )
        .await?
        .get(0);
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true, "id": adj_id })))
}

/// POST /api/lab/materials/catalog/:id/barcodes
pub async fn add_catalog_barcode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let material_id = require_positive_id(&id_raw, "catalogId")?;
    let code = body.get("code").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("条码不能为空"))?.to_string();
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_material_barcode(code, material_id, created_by) VALUES($1, $2, $3) RETURNING id",
            &[&code, &material_id, &uid],
        )
        .await?
        .get(0);
    Ok(Json(json!({ "ok": true, "id": id, "code": code })))
}

/// DELETE /api/lab/materials/barcodes/:id
pub async fn delete_barcode(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "barcodeId")?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM lab_material_barcode WHERE id = $1", &[&id]).await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/lab/materials/scan/labels/:kind/:code
pub async fn get_scan_label(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, code)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let conn = state.db.get().await?;
    let borrow_uuid = uuid::Uuid::parse_str(&code).ok().map(|u| u.to_string());
    if kind == "unit" {
        if let Some(ref u_id) = borrow_uuid {
            if let Some(row) = conn
                .query_opt_c(
                    "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                            s.warehouse, CASE WHEN u.state = 'in_stock' THEN 1000::bigint ELSE 0::bigint END, \
                            u.id, u.code, u.state, s.region_id, COALESCE(g.name, ''), s.batch, \
                            COALESCE(s.expiry_date::text, ''), COALESCE(s.manufacturer, ''), COALESCE(s.location, ''), \
                            m.tracking_mode, u.public_borrow_enabled \
                     FROM lab_stock_unit u \
                     JOIN lab_stock s ON s.id = u.stock_id \
                     JOIN lab_material m ON m.id = s.material_id \
                     LEFT JOIN lab_material_region g ON g.id = s.region_id \
                     WHERE u.public_borrow_id = $1::text::uuid AND u.public_scan_enabled AND u.state <> 'reversed' AND m.active",
                    &[u_id],
                )
                .await?
            {
                let qty_m: i64 = row.get(7);
                return Ok(ajax_ok(json!({
                    "kind": "unit",
                    "code": code,
                    "stockId": row.get::<_, i64>(0),
                    "catalogId": row.get::<_, i64>(1),
                    "materialCode": row.get::<_, String>(2),
                    "name": row.get::<_, String>(3),
                    "spec": row.get::<_, String>(4),
                    "unitName": row.get::<_, String>(5),
                    "warehouse": row.get::<_, String>(6),
                    "qtyM": qty_m,
                    "availableQtyM": qty_m,
                    "available": qty_m > 0,
                    "unitId": row.get::<_, i64>(8),
                    "unitCode": row.get::<_, String>(9),
                    "unitStatus": row.get::<_, String>(10),
                    "regionId": row.get::<_, i64>(11),
                    "regionName": row.get::<_, String>(12),
                    "batch": row.get::<_, String>(13),
                    "expiryDate": row.get::<_, String>(14),
                    "manufacturer": row.get::<_, String>(15),
                    "location": row.get::<_, String>(16),
                    "trackingMode": row.get::<_, String>(17),
                    "guestBorrowEnabled": row.get::<_, bool>(18),
                    "catalog": {
                        "id": row.get::<_, i64>(1),
                        "code": row.get::<_, String>(2),
                        "name": row.get::<_, String>(3),
                        "spec": row.get::<_, String>(4),
                        "unit": row.get::<_, String>(5),
                    },
                    "unit": {
                        "id": row.get::<_, i64>(8),
                        "stockId": row.get::<_, i64>(0),
                        "code": row.get::<_, String>(9),
                        "status": row.get::<_, String>(10),
                        "regionId": row.get::<_, i64>(11),
                        "regionName": row.get::<_, String>(12),
                        "batch": row.get::<_, String>(13),
                        "expiryDate": row.get::<_, String>(14),
                        "manufacturer": row.get::<_, String>(15),
                        "location": row.get::<_, String>(16),
                    }
                })));
            }
        }
    } else if kind == "stock" {
        if let Some(ref u_id) = borrow_uuid {
            if let Some(row) = conn
                .query_opt_c(
                    "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                            s.warehouse, s.qty_m, s.region_id, COALESCE(g.name, ''), s.batch, \
                            COALESCE(s.expiry_date::text, ''), COALESCE(s.manufacturer, ''), COALESCE(s.location, ''), \
                            m.tracking_mode, s.public_borrow_enabled \
                     FROM lab_stock s \
                     JOIN lab_material m ON m.id = s.material_id \
                     LEFT JOIN lab_material_region g ON g.id = s.region_id \
                     WHERE s.public_borrow_id = $1::text::uuid AND s.public_scan_enabled AND m.active",
                    &[u_id],
                )
                .await?
            {
                let qty_m: i64 = row.get(7);
                return Ok(ajax_ok(json!({
                    "kind": "stock",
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
                    "regionId": row.get::<_, i64>(8),
                    "regionName": row.get::<_, String>(9),
                    "batch": row.get::<_, String>(10),
                    "expiryDate": row.get::<_, String>(11),
                    "manufacturer": row.get::<_, String>(12),
                    "location": row.get::<_, String>(13),
                    "trackingMode": row.get::<_, String>(14),
                    "guestBorrowEnabled": row.get::<_, bool>(15),
                    "catalog": {
                        "id": row.get::<_, i64>(1),
                        "code": row.get::<_, String>(2),
                        "name": row.get::<_, String>(3),
                        "spec": row.get::<_, String>(4),
                        "unit": row.get::<_, String>(5),
                        "trackingMode": row.get::<_, String>(14),
                    },
                    "batch": {
                        "id": row.get::<_, i64>(0),
                        "catalogId": row.get::<_, i64>(1),
                        "regionId": row.get::<_, i64>(8),
                        "regionName": row.get::<_, String>(9),
                        "warehouse": row.get::<_, String>(6),
                        "batch": row.get::<_, String>(10),
                        "expiryDate": row.get::<_, String>(11),
                        "manufacturer": row.get::<_, String>(12),
                        "location": row.get::<_, String>(13),
                        "qtyM": qty_m,
                    },
                })));
            }
        }
    }
    let row = conn
        .query_opt_c(
            "SELECT m.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, '')
             FROM lab_material m
             WHERE m.id IN (SELECT id FROM lab_material WHERE code = $1 UNION SELECT material_id FROM lab_material_barcode WHERE code = $1)
             LIMIT 1",
            &[&code],
        )
        .await?
        .ok_or_else(|| AppError::not_found("未找到对应条码物资"))?;
    Ok(ajax_ok(json!({
        "kind": kind,
        "code": code,
        "catalogId": row.get::<_, i64>(0),
        "materialCode": row.get::<_, String>(1),
        "name": row.get::<_, String>(2),
        "spec": row.get::<_, String>(3),
        "unit": row.get::<_, String>(4),
    })))
}

/// POST /api/lab/materials/guest-borrows/:id/approve & reject
pub async fn guest_borrow_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, action)): Path<(i64, String)>,
    body_raw: axum::body::Bytes,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue"])?;
    if !matches!(action.as_str(), "approve" | "reject") {
        return Err(AppError::bad("不支持的访客借用动作"));
    }
    let body: Value = if body_raw.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body_raw).map_err(|_| AppError::bad("请求参数格式无效"))?
    };
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let gb = tx
        .query_opt_c(
            "SELECT stock_id, unit_id, quantity_m, borrower_name, purpose, status \
             FROM lab_guest_borrow WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("借用申请不存在"))?;
    let stock_id: i64 = gb.get(0);
    let unit_id: Option<i64> = gb.get(1);
    let qty_m: i64 = gb.get(2);
    let borrower_name: String = gb.get(3);
    let purpose: String = gb.get(4);
    let status: String = gb.get(5);
    if status != "pending" {
        return Err(AppError::bad("仅待办理状态的借用单可操作"));
    }
    if action == "reject" {
        let reason = body
            .get("reason")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("不符合借用条件")
            .to_string();
        tx.execute_c(
            "UPDATE lab_guest_borrow SET status = 'rejected', rejection_reason = $1, processed_by = $2, processed_at = now(), version = version + 1 WHERE id = $3",
            &[&reason, &uid, &id],
        )
        .await?;
    } else {
        let srow = tx
            .query_opt_c("SELECT qty_m, amount_cents FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id])
            .await?
            .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
        let cur_qty: i64 = srow.get(0);
        let cur_amt: i64 = srow.get(1);
        if qty_m > cur_qty {
            return Err(AppError::bad("当前库存不足，无法批准借用"));
        }
        let deduct_amt = if cur_qty > 0 {
            ((cur_amt as i128 * qty_m as i128) / cur_qty as i128) as i64
        } else {
            0
        };
        let issue_purpose = format!("[无账号借用:{borrower_name}] {purpose}");
        let issue_id: i64 = tx
            .query_one_c(
                "INSERT INTO lab_issue(stock_id, qty_m, purpose, status, created_by, processed_by, processed_at) \
                 VALUES($1, $2, $3, 'issued', $4, $4, now()) RETURNING id",
                &[&stock_id, &qty_m, &issue_purpose, &uid],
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
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) \
                 VALUES($1, $2, $3, $4, $5) RETURNING id",
                &[&stock_id, &neg_qty, &neg_amt, &format!("issue:{issue_id}"), &uid],
            )
            .await?
            .get(0);
        if let Some(u_id) = unit_id {
            let u_upd = tx
                .execute_c(
                    "UPDATE lab_stock_unit SET state = 'issued', exit_movement_id = $1 WHERE id = $2 AND stock_id = $3 AND state = 'in_stock'",
                    &[&mv_id, &u_id, &stock_id],
                )
                .await?;
            if u_upd == 0 {
                return Err(AppError::bad("该单件已不在库，无法批准借用"));
            }
        }
        tx.execute_c(
            "UPDATE lab_guest_borrow SET status = 'issued', issue_id = $1, processed_by = $2, processed_at = now(), rejection_reason = '', version = version + 1 WHERE id = $3",
            &[&issue_id, &uid, &id],
        )
        .await?;
    }
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/public-borrow/items/:kind/:code
pub async fn public_borrow_item(
    State(state): State<AppState>,
    Path((kind, code)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    let borrow_uuid = uuid::Uuid::parse_str(&code).ok().map(|u| u.to_string());
    let conn = state.db.get().await?;
    if kind == "unit" {
        if let Some(ref u_id) = borrow_uuid {
            if let Some(row) = conn
                .query_opt_c(
                    "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                            s.warehouse, CASE WHEN u.state = 'in_stock' THEN 1000::bigint ELSE 0::bigint END, \
                            u.code, s.region_id, s.batch, COALESCE(s.expiry_date::text, ''), s.manufacturer, \
                            m.tracking_mode, u.public_borrow_enabled \
                     FROM lab_stock_unit u \
                     JOIN lab_stock s ON s.id = u.stock_id \
                     JOIN lab_material m ON m.id = s.material_id \
                     WHERE u.public_borrow_id = $1::text::uuid AND u.public_scan_enabled AND u.state <> 'reversed' AND m.active",
                    &[u_id],
                )
                .await?
            {
            let qty_m: i64 = row.get(7);
            return Ok(ajax_ok(json!({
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
            })));
            }
        }
    } else if let Some(ref u_id) = borrow_uuid {
        if let Some(row) = conn
            .query_opt_c(
                "SELECT s.id, s.material_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                        s.warehouse, s.qty_m, s.region_id, s.batch, COALESCE(s.expiry_date::text, ''), \
                        s.manufacturer, m.tracking_mode, s.public_borrow_enabled \
                 FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 WHERE s.public_borrow_id = $1::text::uuid AND s.public_scan_enabled AND m.active",
                &[u_id],
            )
            .await?
        {
            let qty_m: i64 = row.get(7);
            return Ok(ajax_ok(json!({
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
            })));
        }
    }

    Err(AppError::not_found("该扫码标签未启用公开访问或不存在"))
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let code: String = match kind.as_str() {
        "stock" => {
            tx.query_opt_c(
                "SELECT s.id FROM lab_stock s JOIN lab_material m ON m.id = s.material_id \
                 WHERE s.id = $1 AND m.active AND m.tracking_mode = 'quantity' FOR UPDATE",
                &[&id],
            )
            .await?
            .ok_or_else(|| AppError::bad("数量型库存不存在或已停用，请为逐件工具选择单件标签"))?;
            tx.query_one_c(
                "UPDATE lab_stock SET public_scan_enabled = true, public_borrow_enabled = (public_borrow_enabled OR $1) \
                 WHERE id = $2 RETURNING public_borrow_id::text",
                &[&allow_guest, &id],
            )
            .await?
            .get(0)
        }
        "unit" => {
            tx.query_opt_c(
                "SELECT u.id FROM lab_stock_unit u JOIN lab_stock s ON s.id = u.stock_id JOIN lab_material m ON m.id = s.material_id \
                 WHERE u.id = $1 AND u.state IN ('in_stock', 'issued') AND m.active AND m.tracking_mode = 'unit' FOR UPDATE",
                &[&id],
            )
            .await?
            .ok_or_else(|| AppError::bad("工具单件不存在、已作废或物资已停用"))?;
            tx.query_one_c(
                "UPDATE lab_stock_unit SET public_scan_enabled = true, public_borrow_enabled = (public_borrow_enabled OR $1) \
                 WHERE id = $2 RETURNING public_borrow_id::text",
                &[&allow_guest, &id],
            )
            .await?
            .get(0)
        }
        _ => return Err(AppError::bad("扫码标签类型无效")),
    };
    let _ = crate::db::audit_event(&tx, "ENABLE", "guest_borrow_label", &format!("{kind}:{id}"), uid, &uname, "启用手机扫码标签").await;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "kind": kind, "code": code })))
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
    let sql = match kind.as_str() {
        "stock" => "UPDATE lab_stock SET public_borrow_enabled = false, public_scan_enabled = false, public_borrow_id = gen_random_uuid() WHERE id = $1",
        "unit" => "UPDATE lab_stock_unit SET public_borrow_enabled = false, public_scan_enabled = false, public_borrow_id = gen_random_uuid() WHERE id = $1",
        _ => return Err(AppError::bad("扫码标签类型无效")),
    };
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let updated = tx.execute_c(sql, &[&id]).await?;
    if updated == 0 {
        return Err(AppError::not_found("物品不存在"));
    }
    let _ = crate::db::audit_event(&tx, "REVOKE", "guest_borrow_label", &format!("{kind}:{id}"), uid, &uname, "停用并轮换手机扫码标签").await;
    tx.commit().await?;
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

    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT g.status, g.return_requested_m, g.expected_return_date::text, g.rejection_reason, \
                    m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), g.issue_id, COALESCE(i.qty_m, 0) \
             FROM lab_guest_borrow g \
             JOIN lab_stock s ON s.id = g.stock_id \
             JOIN lab_material m ON m.id = s.material_id \
             LEFT JOIN lab_issue i ON i.id = g.issue_id \
             WHERE g.claim_hash = $1 OR g.claim_hash = $2 \
             LIMIT 1",
            &[&hashed, &raw_claim],
        )
        .await?
        .ok_or_else(|| AppError::not_found("凭证无效或记录不存在"))?;
    let issue_id: Option<i64> = row.get(7);
    let issued_qty_m: i64 = row.get(8);
    let borrowed_qty_m = if issue_id.is_some() { issued_qty_m } else { 0 };
    Ok(ajax_ok(json!({
        "status": row.get::<_, String>(0),
        "returnRequestedM": row.get::<_, Option<i64>>(1),
        "expectedReturnDate": row.get::<_, Option<String>>(2).unwrap_or_default(),
        "reason": row.get::<_, String>(3),
        "name": row.get::<_, String>(4),
        "spec": row.get::<_, String>(5),
        "unit": row.get::<_, String>(6),
        "borrowedQtyM": borrowed_qty_m,
        "damagedQtyM": 0,
        "lostQtyM": 0,
    })))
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

    let borrow_uuid = uuid::Uuid::parse_str(&code).ok().map(|u| u.to_string());
    let conn = state.db.get().await?;
    let (stock_id, unit_id): (i64, Option<i64>) = if kind == "unit" {
        let u_id = borrow_uuid.as_deref().ok_or_else(|| AppError::bad("该单件未开放无账号领用或已借出"))?;
        let row = conn
            .query_opt_c(
                "SELECT u.stock_id, u.id FROM lab_stock_unit u JOIN lab_stock s ON s.id = u.stock_id \
                 WHERE u.public_borrow_id = $1::text::uuid AND u.public_scan_enabled AND u.public_borrow_enabled AND u.state = 'in_stock'",
                &[&u_id],
            )
            .await?
            .ok_or_else(|| AppError::bad("该单件未开放无账号领用或已借出"))?;
        if qty_m != 1000 {
            return Err(AppError::bad("单件工具每次只能申请一件"));
        }
        (row.get(0), Some(row.get(1)))
    } else {
        let u_id = borrow_uuid.as_deref().ok_or_else(|| AppError::bad("该物资未开放无账号扫码借用"))?;
        let row = conn
            .query_opt_c(
                "SELECT s.id FROM lab_stock s WHERE s.public_borrow_id = $1::text::uuid AND s.public_scan_enabled AND s.public_borrow_enabled AND s.qty_m >= $2",
                &[&u_id, &qty_m],
            )
            .await?
            .ok_or_else(|| AppError::bad("该物资未开放无账号借用或库存不足"))?;
        (row.get(0), None)
    };

    let ts = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let claim_hash = match &claim_opt {
        Some(c) => format!("{:x}", Sha256::digest(c.as_bytes())),
        None => format!("{:x}", Sha256::digest(format!("claim:{stock_id}:{borrower}:{ts}").as_bytes())),
    };
    let payload_hash = format!("{:x}", Sha256::digest(format!("payload:{stock_id}:{qty_m}:{purpose}").as_bytes()));
    if let Some(existing) = conn
        .query_opt_c(
            "SELECT payload_hash, status FROM lab_guest_borrow WHERE claim_hash = $1",
            &[&claim_hash],
        )
        .await?
    {
        let old_payload: String = existing.get(0);
        let old_status: String = existing.get(1);
        if old_payload != payload_hash {
            return Err(AppError::conflict("同一借用凭证不能用于不同内容"));
        }
        return Ok(ajax_ok(json!({ "accepted": true, "ok": true, "status": old_status, "claimToken": claim_hash })));
    }
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_guest_borrow(claim_hash, payload_hash, stock_id, unit_id, borrower_name, contact, purpose, quantity_m, expected_return_date, status)
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, NULLIF($9::text, '')::date, 'pending') RETURNING id",
            &[&claim_hash, &payload_hash, &stock_id, &unit_id, &borrower, &contact, &purpose, &qty_m, &expected],
        )
        .await?
        .get(0);
    Ok(ajax_ok(json!({ "accepted": true, "ok": true, "id": id, "status": "pending", "claimToken": claim_hash })))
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
        let mut conn = state.db.get().await?;
        let tx = conn.transaction().await?;
        let row = tx
            .query_opt_c(
                "SELECT id, status, unit_id, quantity_m FROM lab_guest_borrow WHERE claim_hash = $1 OR claim_hash = $2 FOR UPDATE",
                &[&hashed, &raw_claim],
            )
            .await?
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
        tx.execute_c(
            "UPDATE lab_guest_borrow SET return_requested_m = $1, return_requested_at = now(), version = version + 1 WHERE id = $2",
            &[&qty_m, &id],
        )
        .await?;
        tx.commit().await?;
        return Ok(ajax_ok(json!({ "requested": true, "quantityM": qty_m })));
    }

    Err(AppError::bad("缺少有效的借用凭证"))
}

/// PATCH /api/lab/materials/categories/:id/profile
pub async fn patch_category_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:categories:write"])?;
    if id <= 0 {
        return Err(AppError::bad("分类编号无效"));
    }
    let profile = body
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !matches!(profile.as_str(), "general" | "chemical") {
        return Err(AppError::bad("分类字段类型无效，仅支持 general 或 chemical"));
    }
    let reason: String = body
        .get("reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(500)
        .collect();
    let incoming_ver = body.get("version").and_then(|v| v.as_i64());
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let old = tx
        .query_opt_c(
            "SELECT name, profile, version FROM lab_material_category WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("分类不存在"))?;
    let name: String = old.get(0);
    let old_profile: String = old.get(1);
    let cur_ver: i32 = old.get(2);
    if let Some(ver) = incoming_ver {
        if ver != cur_ver as i64 {
            return Err(AppError::conflict("版本已变化，请刷新后重试"));
        }
    }
    tx.execute_c(
        "UPDATE lab_material_category SET profile = $1, version = version + 1 WHERE id = $2",
        &[&profile, &id],
    )
    .await?;
    let detail = if reason.is_empty() {
        format!("{name} 字段类型：{old_profile} -> {profile}")
    } else {
        format!("{name} 字段类型：{old_profile} -> {profile}（{reason}）")
    };
    crate::db::audit_event(&tx, "UPDATE", "categories", &id.to_string(), uid, &uname, &detail).await?;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "id": id, "profile": profile, "version": cur_ver + 1 })))
}

/// PATCH / DELETE /api/lab/materials/storage-places/:id
pub async fn patch_storage_place(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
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
    let conn = state.db.get().await?;
    if let Some(pid) = parent_id {
        let mut cursor = Some(pid);
        let mut hops = 0usize;
        while let Some(cur) = cursor {
            if cur == id {
                return Err(AppError::bad("上级库位不能形成循环引用"));
            }
            hops += 1;
            if hops > 32 {
                return Err(AppError::bad("库位层级过深或存在异常环路"));
            }
            cursor = conn
                .query_opt_c("SELECT parent_id FROM lab_storage_place WHERE id = $1", &[&cur])
                .await?
                .and_then(|r| r.get::<_, Option<i64>>(0));
        }
    }
    let affected = if has_parent {
        conn.execute_c(
            "UPDATE lab_storage_place SET name = $1, parent_id = $2, version = version + 1 WHERE id = $3",
            &[&name, &parent_id, &id],
        )
        .await?
    } else {
        conn.execute_c(
            "UPDATE lab_storage_place SET name = $1, version = version + 1 WHERE id = $2",
            &[&name, &id],
        )
        .await?
    };
    if affected == 0 {
        return Err(AppError::not_found("库位不存在"));
    }
    if let Some(n) = layers {
        let n_i32 = n as i32;
        conn.execute_c(
            "INSERT INTO lab_storage_place(name, parent_id, active, created_by) \
             SELECT '第' || g::text || '层', $1, true, $2 \
             FROM generate_series(1, $3::int) AS g ON CONFLICT DO NOTHING",
            &[&id, &actor, &n_i32],
        )
        .await?;
    }
    let _ = crate::db::audit_event(&conn, "UPDATE", "storage_places", &id.to_string(), actor, &actor_name, &name).await;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn delete_storage_place(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();
    let conn = state.db.get().await?;
    let affected = conn
        .execute_c(
            "UPDATE lab_storage_place SET active = false, version = version + 1 WHERE id = $1",
            &[&id],
        )
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("库位不存在"));
    }
    let _ = crate::db::audit_event(&conn, "DELETE", "storage_places", &id.to_string(), actor, &actor_name, "停用库位").await;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/materials/stock/:scope/:id/opening
pub async fn get_stock_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let sql = match scope.as_str() {
        "batches" => "SELECT id, version, opened_date::text, opened_expiry FROM lab_stock WHERE id = $1",
        "units" => "SELECT id, version, opened_date::text, opened_expiry FROM lab_stock_unit WHERE id = $1",
        _ => return Err(AppError::not_found("无效的开封对象类型")),
    };
    let id = require_positive_id(&id_raw, "id")?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(sql, &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    Ok(ajax_ok(json!({
        "id": row.get::<_, i64>(0),
        "version": row.get::<_, i32>(1),
        "openedDate": row.get::<_, Option<String>>(2),
        "openedExpiry": row.get::<_, Option<String>>(3),
    })))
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
    let (sel_ver_sql, upd_sql, sel_row_sql) = match scope.as_str() {
        "batches" => (
            "SELECT version FROM lab_stock WHERE id = $1 FOR UPDATE",
            "UPDATE lab_stock SET opened_date = $1, opened_expiry = $2, version = version + 1 WHERE id = $3",
            "SELECT id, version, opened_date::text, opened_expiry FROM lab_stock WHERE id = $1",
        ),
        "units" => (
            "SELECT version FROM lab_stock_unit WHERE id = $1 FOR UPDATE",
            "UPDATE lab_stock_unit SET opened_date = $1, opened_expiry = $2, version = version + 1 WHERE id = $3",
            "SELECT id, version, opened_date::text, opened_expiry FROM lab_stock_unit WHERE id = $1",
        ),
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let current: i32 = tx
        .query_opt_c(sel_ver_sql, &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?
        .get(0);
    if current != version {
        return Err(AppError::conflict("版本已变化，请重新读取"));
    }
    tx.execute_c(upd_sql, &[&opened_date, &opened_expiry, &id]).await?;
    let row = tx.query_one_c(sel_row_sql, &[&id]).await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({
        "id": row.get::<_, i64>(0),
        "version": row.get::<_, i32>(1),
        "openedDate": row.get::<_, Option<String>>(2),
        "openedExpiry": row.get::<_, Option<String>>(3),
    })))
}
