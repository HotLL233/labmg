use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, ajax_ok_typed, json_bytes_response, AjaxOk, AppError};
use crate::handlers::materials::{next_number, parse_page_params};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use bytes::Bytes;
use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const CATALOG_FIELDS: &str = "m.id, m.code, m.name, m.specification, m.unit, m.category_id, \
    COALESCE(c.name, ''), m.active, m.tracking_mode, m.version, COALESCE(m.remark, ''), \
    COALESCE(m.material_type, ''), m.supplier_id, COALESCE(m.cas_number, ''), COALESCE(m.purity, ''), \
    COALESCE(m.storage_conditions, ''), COALESCE(m.sds_url, ''), COALESCE(m.certificate_no, ''), \
    COALESCE(m.standard_value, ''), COALESCE(m.standard_value_unit, ''), COALESCE(m.uncertainty, ''), \
    COALESCE(m.traceability, '')";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItemDto {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub spec: String,
    pub unit: String,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub active: bool,
    pub tracking_mode: String,
    pub version: i32,
    pub remark: String,
    pub material_type: String,
    pub supplier_id: Option<i64>,
    pub cas_number: String,
    pub purity: String,
    pub storage_conditions: String,
    pub sds_url: String,
    pub certificate_no: String,
    pub standard_value: String,
    pub standard_value_unit: String,
    pub uncertainty: String,
    pub traceability: String,
    pub stock_qty_m: i64,
    pub family_id: Option<i64>,
    pub referenced: bool,
    pub can_delete: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogListOut {
    pub items: Vec<CatalogItemDto>,
    pub page: i64,
    pub page_size: i64,
    pub total: i64,
}

fn row_to_catalog_dto(r: &tokio_postgres::Row) -> CatalogItemDto {
    let referenced: bool = r.get(24);
    CatalogItemDto {
        id: r.get(0),
        code: r.get(1),
        name: r.get(2),
        spec: r.get(3),
        unit: r.get(4),
        category_id: r.get(5),
        category_name: r.get(6),
        active: r.get(7),
        tracking_mode: r.get(8),
        version: r.get(9),
        remark: r.get(10),
        material_type: r.get(11),
        supplier_id: r.get(12),
        cas_number: r.get(13),
        purity: r.get(14),
        storage_conditions: r.get(15),
        sds_url: r.get(16),
        certificate_no: r.get(17),
        standard_value: r.get(18),
        standard_value_unit: r.get(19),
        uncertainty: r.get(20),
        traceability: r.get(21),
        stock_qty_m: r.get(22),
        family_id: r.get(23),
        referenced,
        can_delete: !referenced,
    }
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<AjaxOk<CatalogListOut>>, AppError> {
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

    let active_sql = match active.as_str() {
        "true" => " AND m.active = true",
        "false" => " AND m.active = false",
        _ => "",
    };
    let scope_sql = match scope.as_str() {
        "reagent" => " AND (COALESCE(c.ledger_type, 'reagent_consumable') = 'reagent_consumable' AND (m.material_type IN ('reagent','standard','化学试剂','标准物质') OR COALESCE(c.name,'') ~ '试剂|标物|溶液|标准') AND COALESCE(m.material_type,'') NOT IN ('consumable','耗材') AND COALESCE(c.name,'') !~ '耗材|器皿|玻璃|滤膜|色谱柱')",
        "consumable" => " AND (COALESCE(c.ledger_type, 'reagent_consumable') = 'reagent_consumable' AND (m.material_type IN ('consumable','耗材') OR COALESCE(c.name,'') ~ '耗材|器皿|玻璃|滤膜|色谱柱'))",
        "office" => " AND (COALESCE(c.ledger_type, 'reagent_consumable') = 'office' OR m.material_type IN ('office','ppe','办公','劳保') OR COALESCE(c.name,'') ~ '办公|劳保|防护|日杂')",
        _ => "",
    };
    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let search_sql = if has_search {
        "lower(concat_ws(' ', m.code, m.name, m.specification, COALESCE(c.name,''))) LIKE $1 ESCAPE '\\' \
         AND (lower(m.code) LIKE $1 ESCAPE '\\' OR lower(m.name) LIKE $1 ESCAPE '\\' \
              OR lower(m.specification) LIKE $1 ESCAPE '\\' OR lower(COALESCE(c.name,'')) LIKE $1 ESCAPE '\\')"
    } else {
        "true"
    };
    let from_sql = " FROM lab_material m LEFT JOIN lab_material_category c ON c.id = m.category_id";
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let (total, rows) = if has_search {
        let base_where = format!(
            " WHERE {search_sql} {active_sql}{scope_sql} \
             AND ($2::bigint IS NULL OR m.category_id = $2) \
             AND ($3 = '' OR m.tracking_mode = $3)"
        );
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}{base_where}"), &[&search_like, &category_id, &tracking])
            .await?
            .get(0);
        let order_expr = crate::handlers::materials::keyword_order_expr("$6", "m.name", "m.code");
        let select_sql = format!(
            "WITH page_ids AS ( \
               SELECT m.id {from_sql}{base_where} \
               ORDER BY {order_expr}, m.id DESC LIMIT $4 OFFSET $5 \
             ) \
             SELECT {CATALOG_FIELDS}, \
              COALESCE(st.qty_m, 0)::bigint, \
              fm.family_id, \
              (EXISTS(SELECT 1 FROM lab_material_barcode bc WHERE bc.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_request_line l WHERE l.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.catalog_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_stock s WHERE s.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_material_threshold t WHERE t.material_id=m.id)) \
             FROM page_ids p \
             JOIN lab_material m ON m.id = p.id \
             LEFT JOIN lab_material_category c ON c.id = m.category_id \
             LEFT JOIN LATERAL (SELECT sum(s.qty_m) AS qty_m FROM lab_stock s WHERE s.material_id = m.id AND s.qty_m > 0) st ON true \
             LEFT JOIN LATERAL (SELECT fm0.family_id FROM lab_material_family_member fm0 WHERE fm0.material_id = m.id LIMIT 1) fm ON true \
             ORDER BY {order_expr}, m.id DESC"
        );
        let rows = conn.query_c(&select_sql, &[&search_like, &category_id, &tracking, &size, &offset, &search]).await?;
        (total, rows)
    } else {
        let base_where = format!(
            " WHERE true {active_sql}{scope_sql} \
             AND ($1::bigint IS NULL OR m.category_id = $1) \
             AND ($2 = '' OR m.tracking_mode = $2)"
        );
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}{base_where}"), &[&category_id, &tracking])
            .await?
            .get(0);
        let select_sql = format!(
            "WITH page_ids AS ( \
               SELECT m.id {from_sql}{base_where} \
               ORDER BY m.id DESC LIMIT $3 OFFSET $4 \
             ) \
             SELECT {CATALOG_FIELDS}, \
              COALESCE(st.qty_m, 0)::bigint, \
              fm.family_id, \
              (EXISTS(SELECT 1 FROM lab_material_barcode bc WHERE bc.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_request_line l WHERE l.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_opening_item i WHERE i.catalog_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_stock s WHERE s.material_id=m.id) \
               OR EXISTS(SELECT 1 FROM lab_material_threshold t WHERE t.material_id=m.id)) \
             FROM page_ids p \
             JOIN lab_material m ON m.id = p.id \
             LEFT JOIN lab_material_category c ON c.id = m.category_id \
             LEFT JOIN LATERAL (SELECT sum(s.qty_m) AS qty_m FROM lab_stock s WHERE s.material_id = m.id AND s.qty_m > 0) st ON true \
             LEFT JOIN LATERAL (SELECT fm0.family_id FROM lab_material_family_member fm0 WHERE fm0.material_id = m.id LIMIT 1) fm ON true \
             ORDER BY m.id DESC"
        );
        let rows = conn.query_c(&select_sql, &[&category_id, &tracking, &size, &offset]).await?;
        (total, rows)
    };
    let items: Vec<CatalogItemDto> = rows.iter().map(row_to_catalog_dto).collect();

    Ok(ajax_ok_typed(CatalogListOut {
        items,
        page,
        page_size: size,
        total,
    }))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let conn = state.db.get().await?;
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
    let row = conn
        .query_opt_c(&sql, &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    let dto = row_to_catalog_dto(&row);
    Ok(ajax_ok(json!({ "catalog": dto })))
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let code = next_number(&tx, "catalog", &today).await?;
    let new_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, material_type, remark, active, created_by) \
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, true, $9) RETURNING id",
            &[&code, &name, &spec, &unit, &category_id, &tracking, &material_type, &remark, &actor],
        )
        .await?
        .get(0);
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "id": new_id, "code": code })))
}

pub async fn numbering_rules(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    if let Some(cached) = state.read_cache.get_numbering_rules() {
        return Ok(json_bytes_response(cached));
    }
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT kind, label, template, padding, version, updated_by, last_seq + 1 \
             FROM lab_number_rule WHERE kind IN ('catalog', 'request', 'opening', 'supplement') ORDER BY kind",
            &[],
        )
        .await?;
    drop(conn);
    let items: Vec<Value> = rows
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
        .collect();
    let payload = json!({ "code": 200, "msg": "操作成功", "data": { "items": items } });
    let bytes = Bytes::from(serde_json::to_vec(&payload).map_err(AppError::internal)?);
    state.read_cache.put_numbering_rules(bytes.clone());
    Ok(json_bytes_response(bytes))
}
