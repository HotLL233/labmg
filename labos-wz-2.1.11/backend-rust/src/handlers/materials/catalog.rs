use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::{next_number, parse_page_params};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashMap;

const CATALOG_FIELDS: &str = "m.id, m.code, m.name, m.specification, m.unit, m.category_id, \
    COALESCE(c.name, ''), m.active, m.tracking_mode, m.version, COALESCE(m.remark, ''), \
    COALESCE(m.material_type, ''), m.supplier_id, COALESCE(m.cas_number, ''), COALESCE(m.purity, ''), \
    COALESCE(m.storage_conditions, ''), COALESCE(m.sds_url, ''), COALESCE(m.certificate_no, ''), \
    COALESCE(m.standard_value, ''), COALESCE(m.standard_value_unit, ''), COALESCE(m.uncertainty, ''), \
    COALESCE(m.traceability, '')";

fn row_to_catalog(r: &postgres::Row) -> Value {
    let referenced: bool = r.get(24);
    json!({
        "id": r.get::<_, i64>(0),
        "code": r.get::<_, String>(1),
        "name": r.get::<_, String>(2),
        "spec": r.get::<_, String>(3),
        "unit": r.get::<_, String>(4),
        "categoryId": r.get::<_, Option<i64>>(5),
        "categoryName": r.get::<_, String>(6),
        "active": r.get::<_, bool>(7),
        "trackingMode": r.get::<_, String>(8),
        "version": r.get::<_, i32>(9),
        "remark": r.get::<_, String>(10),
        "materialType": r.get::<_, String>(11),
        "supplierId": r.get::<_, Option<i64>>(12),
        "casNumber": r.get::<_, String>(13),
        "purity": r.get::<_, String>(14),
        "storageConditions": r.get::<_, String>(15),
        "sdsUrl": r.get::<_, String>(16),
        "certificateNo": r.get::<_, String>(17),
        "standardValue": r.get::<_, String>(18),
        "standardValueUnit": r.get::<_, String>(19),
        "uncertainty": r.get::<_, String>(20),
        "traceability": r.get::<_, String>(21),
        "stockQtyM": r.get::<_, i64>(22),
        "familyId": r.get::<_, Option<i64>>(23),
        "referenced": referenced,
        "canDelete": !referenced,
    })
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let active = q.get("active").map(String::as_str).unwrap_or("true").to_string();
    let tracking = q.get("trackingMode").map(String::as_str).unwrap_or("").to_string();
    let scope = q.get("scope").map(String::as_str).unwrap_or("").trim().to_string();
    let category_id: Option<i64> = q
        .get("categoryId")
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| s.trim().parse().ok());

    if !matches!(active.as_str(), "true" | "false" | "all") || !matches!(tracking.as_str(), "" | "quantity" | "unit") {
        return Err(AppError::bad("物资目录分页或筛选参数无效"));
    }

    let res = state
        .db
        .run(move |conn| {
            let active_sql = match active.as_str() {
                "true" => " AND m.active = true",
                "false" => " AND m.active = false",
                _ => "",
            };
            let track_sql = if tracking.is_empty() {
                ""
            } else {
                " AND m.tracking_mode = $4"
            };
            let cat_sql = if category_id.is_some() {
                " AND m.category_id = $3"
            } else {
                ""
            };
            let scope_sql = match scope.as_str() {
                "reagent" => " AND (m.material_type IN ('reagent','standard','化学试剂','标准物质') OR COALESCE(c.name,'') ~ '试剂|标物|溶液|标准' OR EXISTS(SELECT 1 FROM lab_stock st WHERE st.material_id = m.id AND st.warehouse = 'REAGENT'))",
                "consumable" => " AND (m.material_type IN ('consumable','耗材') OR COALESCE(c.name,'') ~ '耗材|器皿|玻璃|滤膜|色谱柱' OR EXISTS(SELECT 1 FROM lab_stock st WHERE st.material_id = m.id AND st.warehouse = 'CONSUMABLE'))",
                "office" => " AND (m.material_type IN ('office','ppe','办公','劳保') OR COALESCE(c.name,'') ~ '办公|劳保|防护|日杂' OR EXISTS(SELECT 1 FROM lab_stock st WHERE st.material_id = m.id AND st.warehouse = 'OFFICE'))",
                _ => "",
            };
            let where_sql = format!(
                " WHERE ($1 = '' OR strpos(lower(m.code), lower($1)) > 0 OR strpos(lower(m.name), lower($1)) > 0 \
                 OR strpos(lower(m.specification), lower($1)) > 0 OR strpos(lower(COALESCE(c.name,'')), lower($1)) > 0) \
                 {active_sql}{cat_sql}{track_sql}{scope_sql}"
            );
            let from_sql = " FROM lab_material m LEFT JOIN lab_material_category c ON c.id = m.category_id";

            let cat_val = category_id.unwrap_or(0);
            let total: i64 = if !tracking.is_empty() && category_id.is_some() {
                conn.query_one(&format!("SELECT count(*){from_sql}{where_sql}"), &[&search, &cat_val, &tracking])?
            } else if !tracking.is_empty() {
                let w = where_sql.replace("$4", "$2");
                conn.query_one(&format!("SELECT count(*){from_sql}{w}"), &[&search, &tracking])?
            } else if category_id.is_some() {
                conn.query_one(&format!("SELECT count(*){from_sql}{where_sql}"), &[&search, &cat_val])?
            } else {
                conn.query_one(&format!("SELECT count(*){from_sql}{where_sql}"), &[&search])?
            }
            .get(0);

            let offset = (page - 1) * size;
            let order_expr = crate::handlers::materials::keyword_order_expr("$1", "m.name", "m.code");
            let select_sql = format!(
                "SELECT {CATALOG_FIELDS}, \
                 COALESCE((SELECT sum(s.qty_m) FROM lab_stock s WHERE s.material_id = m.id), 0)::bigint, \
                 (SELECT fm.family_id FROM lab_material_family_member fm WHERE fm.material_id = m.id LIMIT 1), \
                 (EXISTS(SELECT 1 FROM lab_material_barcode bc WHERE bc.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_request_line l WHERE l.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.catalog_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_stock s WHERE s.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_material_threshold t WHERE t.material_id=m.id)) \
                 {from_sql} WHERE ($1 = '' OR strpos(lower(m.code), lower($1)) > 0 OR strpos(lower(m.name), lower($1)) > 0 \
                 OR strpos(lower(m.specification), lower($1)) > 0 OR strpos(lower(COALESCE(c.name,'')), lower($1)) > 0) \
                 {active_sql}{scope_sql} \
                 AND ($2::bigint IS NULL OR m.category_id = $2) \
                 AND ($3 = '' OR m.tracking_mode = $3) \
                 ORDER BY {order_expr}, m.id DESC LIMIT $4 OFFSET $5"
            );
            let rows = conn.query(&select_sql, &[&search, &category_id, &tracking, &size, &offset])?;
            let items: Vec<Value> = rows.iter().map(row_to_catalog).collect();
            Ok(json!({ "items": items, "page": page, "pageSize": size, "total": total }))
        })
        .await?;

    Ok(ajax_ok(res))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let item = state
        .db
        .run(move |conn| {
            let sql = format!(
                "SELECT {CATALOG_FIELDS}, \
                 COALESCE((SELECT sum(s.qty_m) FROM lab_stock s WHERE s.material_id = m.id), 0)::bigint, \
                 (SELECT fm.family_id FROM lab_material_family_member fm WHERE fm.material_id = m.id LIMIT 1), \
                 (EXISTS(SELECT 1 FROM lab_material_barcode bc WHERE bc.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_request_line l WHERE l.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.catalog_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_stock s WHERE s.material_id=m.id) \
                  OR EXISTS(SELECT 1 FROM lab_material_threshold t WHERE t.material_id=m.id)) \
                 FROM lab_material m LEFT JOIN lab_material_category c ON c.id = m.category_id WHERE m.id = $1"
            );
            let row = conn.query_opt(&sql, &[&id])?.ok_or_else(|| AppError::not_found("记录不存在"))?;
            Ok(row_to_catalog(&row))
        })
        .await?;
    Ok(ajax_ok(json!({ "catalog": item })))
}

pub async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_role("MATERIAL") && auth.has_permi("materials:read") && auth.has_permi("materials:catalog")) {
        return Err(AppError::forbidden("没有物资建档权限"));
    }
    let name = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("名称不能为空"))?.to_string();
    let spec = body.get("spec").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("规格不能为空"))?.to_string();
    let unit = body.get("unit").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("单位不能为空"))?.to_string();
    let category_id = body.get("categoryId").and_then(|v| v.as_i64());
    let tracking = body.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("quantity").to_string();
    let material_type = body.get("materialType").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    if let Some(ref mt) = material_type {
        if !matches!(mt.as_str(), "试剂" | "耗材" | "标准品" | "办公用品" | "办公") {
            return Err(AppError::bad("物资类型无效"));
        }
    }
    let remark = body.get("remark").and_then(|v| v.as_str()).map(String::from);
    let actor = auth.user_id();

    let created = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let today = Utc::now().format("%Y-%m-%d").to_string();
            let code = next_number(&mut tx, "catalog", &today)?;
            let new_id: i64 = tx
                .query_one(
                    "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, material_type, remark, active, created_by) \
                     VALUES($1, $2, $3, $4, $5, $6, $7, $8, true, $9) RETURNING id",
                    &[&code, &name, &spec, &unit, &category_id, &tracking, &material_type, &remark, &actor],
                )?
                .get(0);
            tx.commit()?;
            Ok(json!({ "id": new_id, "code": code }))
        })
        .await?;
    Ok(ajax_ok(created))
}

pub async fn numbering_rules(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let items: Vec<Value> = state
        .db
        .run(|conn| {
            let rows = conn.query(
                "SELECT kind, label, template, padding, version, updated_by, last_seq + 1 \
                 FROM lab_number_rule WHERE kind IN ('catalog', 'request', 'opening', 'supplement') ORDER BY kind",
                &[],
            )?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    json!({
                        "kind": r.get::<_, String>(0),
                        "label": r.get::<_, String>(1),
                        "nextSequence": r.get::<_, i64>(6),
                        "dateBasis": "UTC",
                        "rule": {
                            "template": r.get::<_, String>(2),
                            "padding": r.get::<_, i32>(3),
                            "version": r.get::<_, i32>(4),
                            "actorId": r.get::<_, Option<i64>>(5),
                        }
                    })
                })
                .collect())
        })
        .await?;
    Ok(ajax_ok(json!({ "items": items })))
}
