use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::{next_number, parse_page_params};
use crate::read_cache::WatchScheduleCache;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

pub async fn list_openings(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;
    let conn = state.db.get().await?;
    let total: i64 = conn.query_one_c("SELECT count(*) FROM lab_opening", &[]).await?.get(0);
    let rows = conn
        .query_c(
            "WITH page_ops AS ( \
                    SELECT id FROM lab_opening ORDER BY id DESC LIMIT $1 OFFSET $2 \
             ), item_counts AS ( \
                    SELECT oi.opening_id, count(*)::bigint AS cnt \
                    FROM lab_opening_item oi JOIN page_ops p ON p.id = oi.opening_id GROUP BY oi.opening_id \
             ) \
             SELECT o.id, o.no, o.title, o.kind, o.status, o.version, o.created_by, u.nick_name, o.created_at::text, o.posted_at::text, \
                    to_char(o.event_date, 'YYYY-MM-DD'), o.description, COALESCE(ic.cnt, 0)::bigint \
             FROM page_ops p JOIN lab_opening o ON o.id = p.id \
             JOIN sys_user u ON u.user_id = o.created_by \
             LEFT JOIN item_counts ic ON ic.opening_id = o.id \
             ORDER BY o.id DESC",
            &[&size, &offset],
        )
        .await?;
    drop(conn);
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
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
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
    let conn = state.db.get().await?;
    let total: i64 = conn.query_one_c("SELECT count(*) FROM lab_inventory_count", &[]).await?.get(0);
    let rows = conn
        .query_c(
            "WITH page_cnts AS ( \
                    SELECT id FROM lab_inventory_count ORDER BY id DESC LIMIT $1 OFFSET $2 \
             ), line_stats AS ( \
                    SELECT l.count_id, count(*)::bigint AS total_cnt, \
                           count(*) FILTER (WHERE l.counted_qty_m IS NOT NULL)::bigint AS counted_cnt \
                    FROM lab_inventory_count_line l JOIN page_cnts p ON p.id = l.count_id GROUP BY l.count_id \
             ) \
             SELECT c.id, c.title, c.status, c.version, c.created_by, u.nick_name, c.created_at::text, c.closed_at::text, \
                    COALESCE(ls.total_cnt, 0)::bigint, COALESCE(ls.counted_cnt, 0)::bigint \
             FROM page_cnts p JOIN lab_inventory_count c ON c.id = p.id \
             JOIN sys_user u ON u.user_id = c.created_by \
             LEFT JOIN line_stats ls ON ls.count_id = c.id \
             ORDER BY c.id DESC",
            &[&size, &offset],
        )
        .await?;
    drop(conn);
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
                "lineCount": r.get::<_, i64>(8),
                "countedCount": r.get::<_, i64>(9),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn watch_warnings(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let offset = (page - 1) * size;

    let base_where = "FROM lab_stock s \
        JOIN lab_material m ON m.id = s.material_id \
        JOIN lab_material_threshold t ON t.material_id = m.id \
        LEFT JOIN ( \
            SELECT material_id, SUM(qty_m)::bigint AS total_qty_m \
            FROM lab_stock WHERE qty_m > 0 GROUP BY material_id \
        ) tot ON tot.material_id = m.id \
        LEFT JOIN LATERAL ( \
            SELECT action, reminder_on FROM lab_material_watch_action \
            WHERE warning_key = ('stock:' || s.id::text) ORDER BY id DESC LIMIT 1 \
        ) la ON true \
        WHERE m.active AND s.qty_m > 0 \
        AND ((t.min_stock_m IS NOT NULL AND COALESCE(tot.total_qty_m, 0) < t.min_stock_m) \
          OR (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days)) \
        AND COALESCE(la.action, '') NOT IN ('ignore', 'ignored', 'dismiss', 'acknowledge')";
    let count_sql = format!("SELECT count(*)::bigint {base_where}");
    let sql = format!(
        "SELECT m.id, m.code, m.name, m.specification, m.unit, s.id, s.warehouse, s.batch, s.expiry_date::text, \
        s.qty_m, t.min_stock_m, t.expiry_warning_days, \
        (t.min_stock_m IS NOT NULL AND COALESCE(tot.total_qty_m, 0) < t.min_stock_m) AS low_stock, \
        (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days) AS near_expiry, \
        la.action, la.reminder_on::text, COALESCE(tot.total_qty_m, 0)::bigint \
        {base_where} \
        ORDER BY s.expiry_date ASC NULLS LAST, s.id DESC LIMIT $1 OFFSET $2"
    );
    let conn = state.db.get().await?;
    let total: i64 = conn.query_one_c(&count_sql, &[]).await?.get(0);
    let rows = conn.query_c(&sql, &[&size, &offset]).await?;
    drop(conn);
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
                "totalQtyM": r.get::<_, i64>(16),
                "minStockM": r.get::<_, Option<i64>>(10),
                "expiryWarningDays": r.get::<_, Option<i32>>(11),
                "lowStock": low,
                "expiryWarning": near,
                "action": r.get::<_, Option<String>>(14),
                "reminderOn": r.get::<_, Option<String>>(15),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn notifications_inbox(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT to_char(n.month, 'YYYY-MM'), n.item_count, n.items, n.robot_state, n.created_at::text, (r.month IS NOT NULL) AS is_read \
             FROM lab_material_watch_notice n \
             LEFT JOIN lab_material_watch_read r ON r.month = n.month AND r.user_id = $1 \
             ORDER BY n.month DESC LIMIT 24",
            &[&uid],
        )
        .await?;
    drop(conn);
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
    Ok(Json(Value::Array(items)))
}

fn normalize_watch_month(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let candidate = if trimmed.len() == 7 {
        format!("{trimmed}-01")
    } else {
        trimmed.to_string()
    };
    chrono::NaiveDate::parse_from_str(&candidate, "%Y-%m-%d")
        .map(|d| d.format("%Y-%m-%d").to_string())
        .map_err(|_| AppError::bad("月份格式无效，请使用 YYYY-MM 或 YYYY-MM-DD"))
}

fn parse_scaled_decimal(val: &Value, scale: usize, allow_zero: bool, label: &str) -> Result<i64, AppError> {
    const MAX_SAFE: i128 = 9_007_199_254_740_991;
    let raw = match val {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return Err(AppError::bad(format!("{label}格式无效"))),
    };
    if raw.is_empty() || raw.starts_with('-') || raw.contains(['e', 'E', '+']) {
        return Err(AppError::bad(format!("{label}必须为非负数字")));
    }
    let mut parts = raw.split('.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next();
    if parts.next().is_some()
        || int_part.is_empty()
        || !int_part.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(AppError::bad(format!("{label}格式无效")));
    }
    let frac_str = frac_part.unwrap_or("");
    if !frac_str.bytes().all(|b| b.is_ascii_digit()) || frac_str.len() > scale {
        return Err(AppError::bad(format!("{label}最多支持 {scale} 位小数")));
    }
    let int_val = int_part
        .parse::<i128>()
        .map_err(|_| AppError::bad(format!("{label}超出范围")))?;
    let mut mul = 1i128;
    for _ in 0..scale {
        mul *= 10;
    }
    let padded = format!("{:0<width$}", frac_str, width = scale);
    let frac_val = if scale == 0 {
        0i128
    } else {
        padded
            .parse::<i128>()
            .map_err(|_| AppError::bad(format!("{label}格式无效")))?
    };
    let total = int_val
        .checked_mul(mul)
        .and_then(|v| v.checked_add(frac_val))
        .ok_or_else(|| AppError::bad(format!("{label}超出范围")))?;
    if total > MAX_SAFE || (!allow_zero && total <= 0) {
        return Err(AppError::bad(if allow_zero {
            format!("{label}超出范围")
        } else {
            format!("{label}必须大于 0")
        }));
    }
    Ok(total as i64)
}

pub async fn mark_notification_read(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(month): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let normalized = normalize_watch_month(&month)?;
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    conn.execute_c(
        "INSERT INTO lab_material_watch_read(month, user_id) \
         SELECT NULLIF($1::text, '')::date, $2 \
         WHERE EXISTS (SELECT 1 FROM lab_material_watch_notice WHERE month = NULLIF($1::text, '')::date) \
         ON CONFLICT DO NOTHING",
        &[&normalized, &uid],
    )
    .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn quick_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    if !auth.has_permi("materials:amount:read") {
        return Err(AppError::forbidden("没有物资金额权限"));
    }

    let new_catalog = body.get("newCatalog").filter(|v| !v.is_null());
    let catalog_id_opt = body.get("catalogId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let new_cat_spec = if let Some(nc) = new_catalog {
        let name = nc.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let spec = nc.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let unit = nc.get("unit").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(AppError::bad("请填写有效的物资名称"));
        }
        if unit.is_empty() || unit.chars().count() > 20 {
            return Err(AppError::bad("请填写有效的单位"));
        }
        let category_id = nc.get("categoryId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
        let tracking_mode = match nc.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("").trim() {
            "" | "quantity" => "quantity".to_string(),
            "unit" => "unit".to_string(),
            _ => return Err(AppError::bad("管理方式仅支持 quantity 或 unit")),
        };
        let cas_number = nc.get("casNumber").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        Some((name, spec, unit, category_id, tracking_mode, cas_number))
    } else {
        if catalog_id_opt.is_none() {
            return Err(AppError::bad("请选择已有物资或填写新物资资料"));
        }
        None
    };

    let new_category_name = body
        .get("newCategoryName")
        .or_else(|| body.get("categoryName"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let region_id_opt = body.get("regionId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let new_region_name = body
        .get("newRegionName")
        .or_else(|| body.get("regionName"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let warehouse = body
        .get("warehouse")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("MAIN")
        .to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let note = body.get("note").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let expiry_date = match body.get("expiryDate").and_then(|v| v.as_str()).map(str::trim) {
        Some(s) if !s.is_empty() => {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| AppError::bad("有效期格式无效，请使用 YYYY-MM-DD"))?;
            Some(s.to_string())
        }
        _ => None,
    };

    let qty_m = if let Some(qm) = body.get("qtyM").and_then(|v| v.as_i64()) {
        if qm <= 0 {
            return Err(AppError::bad("入库数量必须大于 0"));
        }
        qm
    } else if let Some(qv) = body.get("quantity") {
        parse_scaled_decimal(qv, 3, false, "入库数量")?
    } else {
        return Err(AppError::bad("入库数量必须大于 0"));
    };

    let has_amount_input = body.get("amount").map(|v| !v.is_null() && v.as_str() != Some("")).unwrap_or(false)
        || body.get("amountCents").map(|v| !v.is_null()).unwrap_or(false);
    let amount_pending = body
        .get("amountPending")
        .and_then(|v| v.as_bool())
        .unwrap_or(!has_amount_input);
    let (amount_cents, zero_amount_reason) = if amount_pending {
        (0i64, String::new())
    } else {
        let cents = if let Some(ac) = body.get("amountCents").and_then(|v| v.as_i64()) {
            if ac < 0 {
                return Err(AppError::bad("含税总金额不能为负"));
            }
            ac
        } else if let Some(av) = body.get("amount") {
            parse_scaled_decimal(av, 2, true, "含税总金额")?
        } else {
            return Err(AppError::bad("请填写含税总金额或勾选金额待补"));
        };
        let zr = body
            .get("zeroAmountReason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if cents == 0 && zr.is_empty() {
            return Err(AppError::bad("零金额入库请填写零金额原因"));
        }
        (cents, zr)
    };

    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut dict_dirty = false;

    let closed = tx
        .query_opt_c("SELECT closed FROM lab_opening_state WHERE id = 1", &[])
        .await?
        .map(|r| r.get::<_, bool>(0))
        .unwrap_or(false);
    let kind = if closed { "supplement" } else { "opening" };
    if closed && reason.is_empty() {
        return Err(AppError::bad("期初已关闭，请填写补录原因"));
    }

    let region_id: i64 = if let Some(rid) = region_id_opt {
        tx.query_opt_c("SELECT id FROM lab_material_region WHERE id = $1", &[&rid])
            .await?
            .ok_or_else(|| AppError::bad("归属区域不存在"))?
            .get(0)
    } else if !new_region_name.is_empty() {
        if let Some(r) = tx
            .query_opt_c(
                "SELECT id FROM lab_material_region WHERE lower(name) = lower($1) LIMIT 1",
                &[&new_region_name],
            )
            .await?
        {
            r.get(0)
        } else {
            dict_dirty = true;
            tx.query_one_c(
                "INSERT INTO lab_material_region(name, active, created_by) VALUES($1, true, $2) RETURNING id",
                &[&new_region_name, &uid],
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

    let (catalog_id, category_id, tracking_mode, mat_name): (i64, Option<i64>, String, String) =
        if let Some((name, spec, unit, nc_cat_id, nc_tracking, cas_number)) = new_cat_spec {
            if let Some(m) = tx
                .query_opt_c(
                    "SELECT id, category_id, tracking_mode, name FROM lab_material \
                     WHERE lower(name) = lower($1) AND lower(specification) = lower($2) AND lower(unit) = lower($3) LIMIT 1",
                    &[&name, &spec, &unit],
                )
                .await?
            {
                (m.get(0), m.get(1), m.get(2), m.get(3))
            } else {
                let resolved_cat_id: Option<i64> = if let Some(cid) = nc_cat_id {
                    Some(
                        tx.query_opt_c("SELECT id FROM lab_material_category WHERE id = $1", &[&cid])
                            .await?
                            .ok_or_else(|| AppError::bad("所选物资分类不存在"))?
                            .get(0),
                    )
                } else if !new_category_name.is_empty() {
                    if let Some(c) = tx
                        .query_opt_c(
                            "SELECT id FROM lab_material_category WHERE lower(name) = lower($1) LIMIT 1",
                            &[&new_category_name],
                        )
                        .await?
                    {
                        Some(c.get(0))
                    } else {
                        let lt = if new_category_name.contains("办公") || new_category_name.contains("劳保") {
                            "office"
                        } else {
                            "reagent_consumable"
                        };
                        Some(
                            tx.query_one_c(
                                "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) \
                                 VALUES($1, 'general', $2, true, $3) RETURNING id",
                                &[&new_category_name, &lt, &uid],
                            )
                            .await?
                            .get(0),
                        )
                    }
                } else {
                    tx.query_opt_c(
                        "SELECT id FROM lab_material_category WHERE active ORDER BY id LIMIT 1",
                        &[],
                    )
                    .await?
                    .map(|r| r.get(0))
                };
                dict_dirty = true;
                let code = next_number(&tx, "catalog", &today).await?;
                let inserted = tx
                    .query_one_c(
                        "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, cas_number, active, created_by) \
                         VALUES($1, $2, $3, $4, $5, $6, $7, true, $8) RETURNING id, category_id, tracking_mode, name",
                        &[&code, &name, &spec, &unit, &resolved_cat_id, &nc_tracking, &cas_number, &uid],
                    )
                    .await?;
                (inserted.get(0), inserted.get(1), inserted.get(2), inserted.get(3))
            }
        } else {
            let cid = catalog_id_opt.unwrap();
            let row = tx
                .query_opt_c(
                    "SELECT id, category_id, tracking_mode, name FROM lab_material WHERE id = $1",
                    &[&cid],
                )
                .await?
                .ok_or_else(|| AppError::bad("所选物资不存在"))?;
            (row.get(0), row.get(1), row.get(2), row.get(3))
        };

    if tracking_mode == "unit" && (qty_m % 1000 != 0 || qty_m > 1_000_000) {
        return Err(AppError::bad("逐件管理数量须为整数，每次最多 1000 件"));
    }

    let opening_no = next_number(&tx, kind, &today).await?;
    let prefix = if kind == "supplement" { "快速补录：" } else { "期初快速建库：" };
    let title: String = format!("{prefix}{mat_name}").chars().take(120).collect();
    let opening_reason = if closed { reason.as_str() } else { "" };
    let opening_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_opening(no, title, event_date, description, kind, reason, status, version, created_by, posted_by, posted_at) \
             VALUES($1, $2, CURRENT_DATE, $3, $4, $5, 'posted', 1, $6, $6, now()) RETURNING id",
            &[&opening_no, &title, &note, &kind, &opening_reason, &uid],
        )
        .await?
        .get(0);

    let stock_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_stock(material_id, region_id, warehouse, batch, expiry_date, manufacturer, location, qty_m, amount_cents, note) \
             VALUES($1, $2, $3, $4, NULLIF($5::text, '')::date, $6, $7, $8, $9, $10) \
             ON CONFLICT (material_id, region_id, warehouse, batch, expiry_date, manufacturer) DO UPDATE SET \
                 qty_m = lab_stock.qty_m + EXCLUDED.qty_m, \
                 amount_cents = lab_stock.amount_cents + EXCLUDED.amount_cents, \
                 version = lab_stock.version + 1 \
             RETURNING id",
            &[&catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &location, &qty_m, &amount_cents, &note],
        )
        .await?
        .get(0);

    let item_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_opening_item(opening_id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, zero_amount_reason, location, note, amount_pending) \
             VALUES($1, $2, $3, $4, $5, NULLIF($6::text, '')::date, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
            &[&opening_id, &catalog_id, &region_id, &warehouse, &batch, &expiry_date, &manufacturer, &qty_m, &amount_cents, &zero_amount_reason, &location, &note, &amount_pending],
        )
        .await?
        .get(0);

    let src = format!("opening:{opening_id}:{item_id}");
    let movement_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id, location_snapshot) \
             VALUES($1, $2, $3, $4, $5, $6) RETURNING id",
            &[&stock_id, &qty_m, &amount_cents, &src, &uid, &location],
        )
        .await?
        .get(0);

    tx.execute_c(
        "UPDATE lab_opening_item SET movement_id = $1 WHERE id = $2",
        &[&movement_id, &item_id],
    )
    .await?;

    let mut units: Vec<Value> = Vec::new();
    if tracking_mode == "unit" {
        let count = qty_m / 1000;
        let unit_codes = crate::handlers::materials::next_number_batch(&tx, "unit", &today, count).await?;
        let code_refs: Vec<&str> = unit_codes.iter().map(String::as_str).collect();
        let urows = tx
            .query_c(
                "INSERT INTO lab_stock_unit(code, stock_id, source_movement_id, state, version) \
                 SELECT u.code, $2, $3, 'in_stock', 1 \
                 FROM UNNEST($1::text[]) WITH ORDINALITY AS u(code, ord) \
                 ORDER BY u.ord \
                 RETURNING id, code",
                &[&code_refs, &stock_id, &movement_id],
            )
            .await?;
        units.reserve(urows.len());
        for ur in urows {
            units.push(json!({ "id": ur.get::<_, i64>(0), "code": ur.get::<_, String>(1) }));
        }
    }

    tx.commit().await?;
    drop(conn);
    if dict_dirty {
        state.read_cache.invalidate_meta_and_dicts();
    }
    Ok(ajax_ok(json!({
        "itemId": item_id,
        "amountPending": amount_pending,
        "kind": kind,
        "openingId": opening_id,
        "stockId": stock_id,
        "catalogId": catalog_id,
        "regionId": region_id,
        "categoryId": category_id,
        "movementId": movement_id,
        "units": units
    })))
}

pub async fn watch_history(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(stock_id): Path<i64>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 100)?;
    let offset = (page - 1) * size;
    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c("SELECT count(*) FROM lab_movement WHERE stock_id = $1", &[&stock_id])
        .await?
        .get(0);
    let rows = conn
        .query_c(
            "SELECT mv.id, mv.qty_m, mv.source, COALESCE(mv.location_snapshot, ''), \
                    to_char(mv.created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD'), \
                    rl.request_id \
             FROM lab_movement mv \
             LEFT JOIN lab_receipt rc ON mv.source LIKE 'receipt:%' AND rc.id = NULLIF(split_part(mv.source, ':', 2), '')::bigint \
             LEFT JOIN lab_request_line rl ON rl.id = rc.line_id \
             WHERE mv.stock_id = $1 ORDER BY mv.id DESC LIMIT $2 OFFSET $3",
            &[&stock_id, &size, &offset],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let source: String = r.get(2);
            let kind = source.split(':').next().unwrap_or("movement").to_string();
            let ref_id = source.split(':').nth(1).and_then(|s| s.parse::<i64>().ok());
            let req_id: Option<i64> = r.get(5);
            json!({
                "id": r.get::<_, i64>(0),
                "qtyM": r.get::<_, i64>(1),
                "event": kind,
                "info": r.get::<_, String>(3),
                "date": r.get::<_, String>(4),
                "issueId": if kind == "issue" { ref_id } else { None },
                "requestId": if kind == "receipt" { req_id } else { None },
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

async fn load_watch_settings_json<C: PgCached + Sync>(conn: &C) -> Result<Value, AppError> {
    let row = conn
        .query_opt_c(
            "SELECT idle_days, near_days, push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, version \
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
    auth.require_any_permi(&["materials:thresholds:write", "materials:catalog"])?;
    let idle_days = body.get("idleDays").and_then(|v| v.as_i64()).map(|n| n as i32).filter(|d| (1..=3650).contains(d));
    let near_days = body.get("nearDays").and_then(|v| v.as_i64()).unwrap_or(7).clamp(0, 90) as i32;
    let push_enabled = body.get("pushEnabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let push_day = body.get("pushDay").and_then(|v| v.as_i64()).unwrap_or(1).clamp(1, 31) as i32;
    let push_time = body.get("pushTime").and_then(|v| v.as_str()).unwrap_or("09:00").trim().to_string();

    let conn = state.db.get().await?;
    conn.execute_c(
        "INSERT INTO lab_material_watch_settings(id, idle_days, near_days, push_enabled, push_day, push_time, version) \
         VALUES(1, $1, $2, $3, $4, COALESCE(NULLIF($5::text, ''), '09:00')::time, 1) \
         ON CONFLICT (id) DO UPDATE SET idle_days = EXCLUDED.idle_days, near_days = EXCLUDED.near_days, \
         push_enabled = EXCLUDED.push_enabled, push_day = EXCLUDED.push_day, push_time = EXCLUDED.push_time, \
         version = lab_material_watch_settings.version + 1",
        &[&idle_days, &near_days, &push_enabled, &push_day, &push_time],
    )
    .await?;
    let res = load_watch_settings_json(&conn).await?;
    drop(conn);
    state.read_cache.invalidate_watch_settings();
    if let Ok(bytes) = serde_json::to_vec(&res) {
        state.read_cache.put_watch_settings(bytes.into());
    }
    Ok(Json(res))
}

/// PUT /api/lab/materials/watch/rules/:kind/:target
pub async fn save_watch_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, target_id)): Path<(String, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:thresholds:write", "materials:catalog"])?;
    if !matches!(kind.as_str(), "catalog" | "category") || target_id <= 0 {
        return Err(AppError::bad("预警规则目标无效"));
    }
    let idle_days = body.get("idleDays").and_then(|v| v.as_i64()).map(|n| n as i32);
    let conn = state.db.get().await?;
    if let Some(days) = idle_days {
        if !(1..=3650).contains(&days) {
            return Err(AppError::bad("提醒天数须在 1 到 3650 之间"));
        }
        conn.execute_c(
            "INSERT INTO lab_material_watch_rule(kind, target_id, idle_days) VALUES($1, $2, $3) \
             ON CONFLICT (kind, target_id) DO UPDATE SET idle_days = EXCLUDED.idle_days",
            &[&kind, &target_id, &days],
        )
        .await?;
    } else {
        conn.execute_c(
            "DELETE FROM lab_material_watch_rule WHERE kind = $1 AND target_id = $2",
            &[&kind, &target_id],
        )
        .await?;
    }
    let res = load_watch_settings_json(&conn).await?;
    drop(conn);
    state.read_cache.invalidate_watch_settings();
    if let Ok(bytes) = serde_json::to_vec(&res) {
        state.read_cache.put_watch_settings(bytes.into());
    }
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
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT s.id, m.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
             s.warehouse, COALESCE(s.batch, ''), s.qty_m, s.expiry_date::text \
             FROM lab_stock s JOIN lab_material m ON m.id = s.material_id WHERE s.id = $1",
            &[&stock_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
    let actions = conn
        .query_c(
            "SELECT id, action, to_char(reminder_on, 'YYYY-MM-DD'), note, created_at::text \
             FROM lab_material_watch_action WHERE stock_id = $1 ORDER BY id DESC LIMIT 20",
            &[&stock_id],
        )
        .await?;
    drop(conn);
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
    Ok(Json(json!({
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
    })))
}

/// POST /api/lab/materials/watch/:key/actions
pub async fn watch_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(key): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:thresholds:write", "materials:stock:adjust", "materials:issue"])?;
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

    let conn = state.db.get().await?;
    let new_id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_material_watch_action(warning_key, stock_id, action, original_due, reminder_on, note, actor_id) \
             VALUES($1, $2, $3, CURRENT_DATE, NULLIF($4::text, '')::date, $5, $6) RETURNING id",
            &[&key, &stock_id, &action, &reminder_on, &note, &uid],
        )
        .await?
        .get(0);
    Ok(Json(json!({ "ok": true, "id": new_id })))
}

/// GET /api/lab/notifications/channel
pub async fn get_notification_channel(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT robot_enabled, (COALESCE(robot_token, '') <> ''), version FROM lab_material_watch_settings WHERE id = 1",
            &[],
        )
        .await?;
    drop(conn);
    if let Some(r) = row {
        Ok(Json(json!({
            "robotEnabled": r.get::<_, bool>(0),
            "robotConfigured": r.get::<_, bool>(1),
            "version": r.get::<_, i32>(2),
        })))
    } else {
        Ok(Json(json!({ "robotEnabled": false, "robotConfigured": false, "version": 1 })))
    }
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

    let conn = state.db.get().await?;
    if clear {
        conn.execute_c(
            "UPDATE lab_material_watch_settings SET robot_enabled = false, robot_token = NULL, robot_secret = NULL, version = version + 1 WHERE id = 1",
            &[],
        )
        .await?;
    } else {
        conn.execute_c(
            "INSERT INTO lab_material_watch_settings(id, robot_enabled, robot_token, robot_secret, version) \
             VALUES(1, $1, NULLIF($2, ''), NULLIF($3, ''), 1) \
             ON CONFLICT (id) DO UPDATE SET robot_enabled = EXCLUDED.robot_enabled, \
             robot_token = COALESCE(NULLIF($2, ''), lab_material_watch_settings.robot_token), \
             robot_secret = COALESCE(NULLIF($3, ''), lab_material_watch_settings.robot_secret), \
             version = lab_material_watch_settings.version + 1",
            &[&enabled, &webhook, &secret],
        )
        .await?;
    }
    let row = conn
        .query_one_c(
            "SELECT robot_enabled, (COALESCE(robot_token, '') <> ''), version FROM lab_material_watch_settings WHERE id = 1",
            &[],
        )
        .await?;
    drop(conn);
    state.read_cache.invalidate_watch_settings();
    Ok(Json(json!({
        "robotEnabled": row.get::<_, bool>(0),
        "robotConfigured": row.get::<_, bool>(1),
        "version": row.get::<_, i32>(2),
    })))
}

async fn send_dingtalk_message(
    http: &reqwest::Client,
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
    let payload = json!({
        "msgtype": "markdown",
        "markdown": { "title": title, "text": markdown_text }
    });
    let resp = http
        .post(&url)
        .timeout(Duration::from_secs(8))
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
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT robot_enabled, COALESCE(robot_token, ''), COALESCE(robot_secret, '') FROM lab_material_watch_settings WHERE id = 1",
            &[],
        )
        .await?
        .ok_or_else(|| AppError::bad("尚未配置钉钉机器人"))?;
    let enabled: bool = row.get(0);
    let token_or_url: String = row.get(1);
    let secret: String = row.get(2);
    drop(conn);
    if !enabled || token_or_url.trim().is_empty() {
        return Err(AppError::bad("请先启用并填写钉钉机器人 Webhook 地址"));
    }
    send_dingtalk_message(
        &state.http,
        &token_or_url,
        &secret,
        "LabOS 物资管理测试消息",
        "### LabOS 物资管理\n> 钉钉通知渠道测试消息：连接正常。",
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn run_watch_push_cycle(state: &AppState, force: bool) -> Result<Option<(i32, String)>, AppError> {
    let now = chrono::Local::now();
    let month_str = now.format("%Y-%m").to_string();
    if !force {
        if let Some(sched) = state.read_cache.get_watch_schedule() {
            if !sched.push_enabled {
                return Ok(None);
            }
            if sched.already_pushed_month.as_deref() == Some(month_str.as_str()) {
                return Ok(None);
            }
            use chrono::Datelike;
            let today_day = now.day() as i32;
            let hhmm = now.format("%H:%M").to_string();
            if today_day < sched.push_day || (today_day == sched.push_day && hhmm < sched.push_time) {
                return Ok(None);
            }
        }
    }

    let conn = state.db.get().await?;
    let cfg = conn
        .query_opt_c(
            "SELECT push_enabled, push_day, to_char(push_time, 'HH24:MI'), robot_enabled, COALESCE(robot_token, ''), COALESCE(robot_secret, '')
             FROM lab_material_watch_settings WHERE id = 1",
            &[],
        )
        .await?;
    let Some(cfg) = cfg else {
        state.read_cache.put_watch_schedule(WatchScheduleCache {
            push_enabled: false,
            push_day: 1,
            push_time: "09:00".to_string(),
            last_checked_month: Some(month_str),
            already_pushed_month: None,
        });
        return Ok(None);
    };
    let push_enabled: bool = cfg.get(0);
    let push_day: i32 = cfg.get(1);
    let push_time: String = cfg.get(2);
    let robot_enabled: bool = cfg.get(3);
    let robot_token: String = cfg.get(4);
    let robot_secret: String = cfg.get(5);

    if !force && !push_enabled {
        state.read_cache.put_watch_schedule(WatchScheduleCache {
            push_enabled,
            push_day,
            push_time,
            last_checked_month: Some(month_str),
            already_pushed_month: None,
        });
        return Ok(None);
    }
    if !force {
        use chrono::Datelike;
        let today_day = now.day() as i32;
        let hhmm = now.format("%H:%M").to_string();
        if today_day < push_day || (today_day == push_day && hhmm < push_time) {
            state.read_cache.put_watch_schedule(WatchScheduleCache {
                push_enabled,
                push_day,
                push_time,
                last_checked_month: Some(month_str),
                already_pushed_month: None,
            });
            return Ok(None);
        }
        let already: bool = conn
            .query_one_c(
                "SELECT EXISTS(SELECT 1 FROM lab_material_watch_notice WHERE month = date_trunc('month', CURRENT_DATE)::date)",
                &[],
            )
            .await?
            .get(0);
        if already {
            state.read_cache.put_watch_schedule(WatchScheduleCache {
                push_enabled,
                push_day,
                push_time,
                last_checked_month: Some(month_str.clone()),
                already_pushed_month: Some(month_str),
            });
            return Ok(None);
        }
    }

    let rows = conn
        .query_c(
            "SELECT m.name, COALESCE(m.specification, ''), s.warehouse, COALESCE(s.batch, ''),
                    s.qty_m, COALESCE(s.expiry_date::text, ''),
                    (s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE) AS expired
             FROM lab_stock s
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN lab_material_threshold t ON t.material_id = m.id
             LEFT JOIN (
                 SELECT material_id, SUM(qty_m)::bigint AS total_qty_m
                 FROM lab_stock WHERE qty_m > 0 GROUP BY material_id
             ) tot ON tot.material_id = m.id
             LEFT JOIN LATERAL (
                 SELECT action, reminder_on FROM lab_material_watch_action
                 WHERE warning_key = ('stock:' || s.id::text) ORDER BY id DESC LIMIT 1
             ) la ON true
             WHERE m.active AND s.qty_m > 0
               AND ((t.min_stock_m IS NOT NULL AND COALESCE(tot.total_qty_m, 0) < t.min_stock_m)
                 OR (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days)
                 OR (la.action = 'defer' AND la.reminder_on <= CURRENT_DATE))
               AND COALESCE(la.action, '') <> 'usable'
               AND NOT (la.action = 'defer' AND la.reminder_on > CURRENT_DATE)
             ORDER BY expired DESC, s.expiry_date ASC NULLS LAST LIMIT 50",
            &[],
        )
        .await?;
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
    conn.execute_c(
        "INSERT INTO lab_material_watch_notice(month, item_count, items, robot_state)
         VALUES(date_trunc('month', CURRENT_DATE)::date, $1, $2, $3)
         ON CONFLICT (month) DO UPDATE SET item_count = EXCLUDED.item_count, items = EXCLUDED.items, robot_state = EXCLUDED.robot_state, created_at = now()",
        &[&count, &items_json, &initial_state],
    )
    .await?;
    let summary_list: Vec<String> = items
        .iter()
        .take(5)
        .map(|it| format!("{} {}", it["name"].as_str().unwrap_or(""), it["spec"].as_str().unwrap_or("")))
        .collect();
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
        &conn,
        "watch_warning",
        "lab_watch_notice",
        &month_str,
        &dedupe,
        &payload,
    )
    .await;
    drop(conn);
    state.read_cache.put_watch_schedule(WatchScheduleCache {
        push_enabled,
        push_day,
        push_time,
        last_checked_month: Some(month_str.clone()),
        already_pushed_month: Some(month_str),
    });

    let mut final_state = initial_state.to_string();
    if robot_enabled && !robot_token.trim().is_empty() && count > 0 {
        let mut lines = vec![format!("### LabOS 物资库存预警（本月共 {count} 项）")];
        for it in items.iter().take(15) {
            let nm = it["name"].as_str().unwrap_or("");
            let sp = it["spec"].as_str().unwrap_or("");
            let exp = it["expiryDate"].as_str().unwrap_or("");
            let tag = if it["expired"].as_bool().unwrap_or(false) { "【已过期】" } else if !exp.is_empty() { "【近效期】" } else { "【预警】" };
            lines.push(format!("- {tag} {nm} {sp}（效期：{exp}）"));
        }
        let res = send_dingtalk_message(&state.http, &robot_token, &robot_secret, "LabOS 物资库存预警", &lines.join("\n")).await;
        final_state = if res.is_ok() { "sent".to_string() } else { "failed".to_string() };
        if let Ok(conn2) = state.db.get().await {
            let _ = conn2
                .execute_c(
                    "UPDATE lab_material_watch_notice SET robot_state = $1 WHERE month = date_trunc('month', CURRENT_DATE)::date",
                    &[&final_state],
                )
                .await;
        }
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
    let res = run_watch_push_cycle(&state, true).await?;
    let _ = crate::handlers::notifications_center::process_pending(&state, 20).await;
    match res {
        Some((count, robot_state)) => Ok(ajax_ok(json!({ "ok": true, "itemCount": count, "robotState": robot_state }))),
        None => Ok(ajax_ok(json!({ "ok": true, "itemCount": 0, "robotState": "off" }))),
    }
}
