use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, ajax_ok_typed, AjaxOk, AppError};
use crate::handlers::materials::dict::load_viewer_scope_cached;
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemDto {
    pub id: i64,
    pub catalog_id: i64,
    pub code: String,
    pub name: String,
    pub spec: String,
    pub unit: String,
    pub active: bool,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub tracking_mode: String,
    pub catalog_remark: String,
    pub region_id: Option<i64>,
    pub region_name: String,
    pub warehouse: String,
    pub batch: String,
    pub expiry_date: String,
    pub manufacturer: String,
    pub qty_m: i64,
    pub opened_date: Option<String>,
    pub location: String,
    pub note: String,
    pub expiry_warning: bool,
    pub expired: bool,
    pub material_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_version: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_conflict: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_stock_m: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expiry_warning_days: Option<Option<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_stock: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borrowed_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damaged_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracked_assets_qty_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_cents: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchListOut {
    pub items: Vec<BatchItemDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

async fn load_viewer_scope(
    state: &AppState,
) -> Result<(bool, Option<Vec<i64>>, Option<Vec<String>>), AppError> {
    let scope = load_viewer_scope_cached(state).await?;
    if scope.empty {
        return Ok((true, None, None));
    }
    let mut scope_regions = None;
    let mut scope_warehouses = None;
    if scope.mode == "selected" {
        if !scope.region_ids.is_empty() {
            scope_regions = Some(scope.region_ids.clone());
        }
        if !scope.warehouses.is_empty() {
            scope_warehouses = Some(scope.warehouses.clone());
        }
    }
    Ok((false, scope_regions, scope_warehouses))
}

pub async fn batches(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<AjaxOk<BatchListOut>>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:stock:view"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let region_id: Option<i64> = q.get("regionId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let category_id: Option<i64> = q.get("categoryId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let catalog_id: Option<i64> = q.get("catalogId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let specification_id: Option<i64> = q.get("specificationId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());

    let viewer = !auth.has_permi("materials:basic");
    let show_amount = !viewer && auth.has_permi("materials:amount:read");
    let detailed = !q.get("mode").map(String::as_str).unwrap_or("").eq_ignore_ascii_case("compact");

    let mut scope_regions: Option<Vec<i64>> = None;
    let mut scope_warehouses: Option<Vec<String>> = None;
    if viewer {
        let (empty, rids, whs) = load_viewer_scope(&state).await?;
        if empty {
            return Ok(ajax_ok_typed(BatchListOut {
                items: vec![],
                total: 0,
                page,
                page_size: size,
            }));
        }
        scope_regions = rids;
        scope_warehouses = whs;
    }

    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let viewer_only_active = if viewer { " AND m.active = true" } else { "" };
    let offset = (page - 1) * size;
    let conn = state.db.get().await?;
    let (total, rows) = if has_search {
        let filter_sql = format!(
            " WHERE lower(concat_ws(' ', m.code, m.name, m.specification, s.batch, s.location, c.name, g.name)) LIKE $1 ESCAPE '\\' \
             AND ($2 = '' OR ($2 = 'REAGENT_CONSUMABLE' AND COALESCE(c.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($2 = 'OFFICE' AND COALESCE(c.ledger_type, 'reagent_consumable') = 'office') OR ($2 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $2) \
             AND ($3::bigint IS NULL OR s.region_id = $3) \
             AND ($4::bigint IS NULL OR m.category_id = $4) \
             AND ($5::bigint IS NULL OR s.material_id = $5) \
             AND ($6::bigint[] IS NULL OR s.region_id = ANY($6)) \
             AND ($7::text[] IS NULL OR s.warehouse = ANY($7)) \
             AND ($8::bigint IS NULL OR EXISTS ( \
                 SELECT 1 FROM lab_material sm WHERE sm.id = $8 \
                   AND lower(btrim(sm.name)) = lower(btrim(m.name)) \
                   AND lower(btrim(sm.specification)) = lower(btrim(m.specification)) \
                   AND lower(btrim(sm.unit)) = lower(btrim(m.unit)) \
                   AND sm.tracking_mode = m.tracking_mode \
             )) \
             {viewer_only_active}"
        );
        if detailed {
            let count_from = format!(
                " FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category c ON c.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 {filter_sql}"
            );
            let total: i64 = conn
                .query_one_c(
                    &format!("SELECT count(*){count_from}"),
                    &[&search_like, &warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id],
                )
                .await?
                .get(0);
            let order_expr = crate::handlers::materials::keyword_order_expr("$11", "m.name", "m.code");
            let select_sql = format!(
                "WITH page_rows AS ( \
                   SELECT s.id \
                   FROM lab_stock s \
                   JOIN lab_material m ON m.id = s.material_id \
                   LEFT JOIN lab_material_category c ON c.id = m.category_id \
                   LEFT JOIN lab_material_region g ON g.id = s.region_id \
                   {filter_sql} \
                   ORDER BY {order_expr}, s.id DESC LIMIT $9 OFFSET $10 \
                 ) \
                 SELECT s.id, m.id, m.code, m.name, m.specification, m.unit, m.active, \
                  m.category_id, COALESCE(c.name, ''), m.tracking_mode, COALESCE(m.remark, ''), \
                  s.region_id, COALESCE(g.name, ''), s.warehouse, s.batch, COALESCE(s.expiry_date::text, ''), \
                  s.manufacturer, s.qty_m, s.amount_cents, \
                  CASE WHEN s.qty_m > 0 THEN s.opened_date::text END, \
                  s.version, COALESCE(pl.version, s.location_version), COALESCE(pl.conflicted, false), \
                  s.location, s.note, \
                  COALESCE(z.stock_qty_m, 0)::bigint, \
                  t.min_stock_m, t.expiry_warning_days, \
                  (t.min_stock_m IS NOT NULL AND COALESCE(z.stock_qty_m, 0) < t.min_stock_m), \
                  (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days), \
                  (s.expiry_date IS NOT NULL AND s.expiry_date < CURRENT_DATE), \
                  COALESCE(m.material_type, '') \
                 FROM page_rows p \
                 JOIN lab_stock s ON s.id = p.id \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category c ON c.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 LEFT JOIN lab_material_threshold t ON t.material_id = m.id \
                 LEFT JOIN lab_stock_location pl ON pl.material_id = s.material_id \
                   AND pl.region_id IS NOT DISTINCT FROM s.region_id \
                   AND pl.warehouse = s.warehouse AND pl.batch = s.batch \
                   AND pl.expiry_date IS NOT DISTINCT FROM s.expiry_date \
                 LEFT JOIN LATERAL (SELECT sum(z0.qty_m) AS stock_qty_m FROM lab_stock z0 WHERE z0.material_id = m.id AND z0.qty_m > 0) z ON true \
                 ORDER BY {order_expr}, s.id DESC"
            );
            let rows = conn
                .query_c(
                    &select_sql,
                    &[&search_like, &warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id, &size, &offset, &search],
                )
                .await?;
            (total, rows)
        } else {
            let from_sql = format!(
                " FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category c ON c.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 LEFT JOIN lab_material_threshold t ON t.material_id = m.id \
                 LEFT JOIN lab_stock_location pl ON pl.material_id = s.material_id \
                   AND pl.region_id IS NOT DISTINCT FROM s.region_id \
                   AND pl.warehouse = s.warehouse AND pl.batch = s.batch \
                   AND pl.expiry_date IS NOT DISTINCT FROM s.expiry_date \
                 {filter_sql}"
            );
            let group_sql = " GROUP BY m.id, c.name, g.name, s.region_id, s.warehouse, s.batch, s.expiry_date, \
                 t.min_stock_m, t.expiry_warning_days, pl.version, pl.conflicted";
            let order_sql = format!("{}, min_id DESC", crate::handlers::materials::keyword_order_expr("$11", "name", "code"));
            let cte_sql = format!(
                "WITH grouped AS ( \
                   SELECT min(s.id) AS min_id, m.id AS mat_id, m.code, m.name, m.specification, m.unit, m.active, \
                    m.category_id, COALESCE(c.name, '') AS cat_name, m.tracking_mode, COALESCE(m.remark, '') AS remark, \
                    s.region_id, COALESCE(g.name, '') AS reg_name, s.warehouse, s.batch, s.expiry_date, \
                    sum(s.qty_m)::bigint AS qty_m, sum(s.amount_cents)::bigint AS amount_cents, \
                    CASE WHEN sum(s.qty_m) > 0 AND min(s.opened_date) = max(s.opened_date) THEN min(s.opened_date)::text END AS opened_date, \
                    max(s.version) AS ver, COALESCE(pl.version, max(s.location_version)) AS loc_ver, COALESCE(pl.conflicted, false) AS loc_conf, \
                    CASE WHEN min(s.location) = max(s.location) THEN min(s.location) ELSE '' END AS loc, \
                    CASE WHEN min(s.note) = max(s.note) THEN min(s.note) ELSE '' END AS note, \
                    t.min_stock_m, t.expiry_warning_days, COALESCE(m.material_type, '') AS mat_type \
                   {from_sql}{group_sql} \
                 ), cnt AS (SELECT count(*)::bigint AS total FROM grouped), \
                 page_rows AS (SELECT * FROM grouped ORDER BY {order_sql} LIMIT $9 OFFSET $10) \
                 SELECT p.min_id, p.mat_id, p.code, p.name, p.specification, p.unit, p.active, \
                  p.category_id, p.cat_name, p.tracking_mode, p.remark, \
                  p.region_id, p.reg_name, p.warehouse, p.batch, COALESCE(p.expiry_date::text, ''), \
                  ''::text, p.qty_m, p.amount_cents, p.opened_date, p.ver, p.loc_ver, p.loc_conf, p.loc, p.note, \
                  COALESCE(z.stock_qty_m, 0)::bigint, p.min_stock_m, p.expiry_warning_days, \
                  (p.min_stock_m IS NOT NULL AND COALESCE(z.stock_qty_m, 0) < p.min_stock_m), \
                  (p.expiry_warning_days IS NOT NULL AND p.expiry_date IS NOT NULL AND p.expiry_date <= CURRENT_DATE + p.expiry_warning_days), \
                  (p.expiry_date IS NOT NULL AND p.expiry_date < CURRENT_DATE), \
                  p.mat_type, cnt.total \
                 FROM cnt LEFT JOIN page_rows p ON true \
                 LEFT JOIN LATERAL (SELECT sum(z0.qty_m) AS stock_qty_m FROM lab_stock z0 WHERE z0.material_id = p.mat_id AND z0.qty_m > 0) z ON p.min_id IS NOT NULL \
                 ORDER BY {order_sql}"
            );
            let raw_rows = conn
                .query_c(
                    &cte_sql,
                    &[&search_like, &warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id, &size, &offset, &search],
                )
                .await?;
            let total: i64 = raw_rows.first().map(|r| r.get(32)).unwrap_or(0);
            let filtered_rows: Vec<_> = raw_rows.into_iter().filter(|r| r.get::<_, Option<i64>>(0).is_some()).collect();
            (total, filtered_rows)
        }
    } else {
        let filter_sql = format!(
            " WHERE ($1 = '' OR ($1 = 'REAGENT_CONSUMABLE' AND COALESCE(c.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($1 = 'OFFICE' AND COALESCE(c.ledger_type, 'reagent_consumable') = 'office') OR ($1 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $1) \
             AND ($2::bigint IS NULL OR s.region_id = $2) \
             AND ($3::bigint IS NULL OR m.category_id = $3) \
             AND ($4::bigint IS NULL OR s.material_id = $4) \
             AND ($5::bigint[] IS NULL OR s.region_id = ANY($5)) \
             AND ($6::text[] IS NULL OR s.warehouse = ANY($6)) \
             AND ($7::bigint IS NULL OR EXISTS ( \
                 SELECT 1 FROM lab_material sm WHERE sm.id = $7 \
                   AND lower(btrim(sm.name)) = lower(btrim(m.name)) \
                   AND lower(btrim(sm.specification)) = lower(btrim(m.specification)) \
                   AND lower(btrim(sm.unit)) = lower(btrim(m.unit)) \
                   AND sm.tracking_mode = m.tracking_mode \
             )) \
             {viewer_only_active}"
        );
        if detailed {
            let fast_count = warehouse.is_empty()
                && category_id.is_none()
                && specification_id.is_none()
                && !viewer;
            let total: i64 = if fast_count {
                conn.query_one_c(
                    "SELECT count(*) FROM lab_stock s \
                     WHERE ($1::bigint IS NULL OR s.region_id = $1) \
                       AND ($2::bigint IS NULL OR s.material_id = $2) \
                       AND ($3::bigint[] IS NULL OR s.region_id = ANY($3)) \
                       AND ($4::text[] IS NULL OR s.warehouse = ANY($4))",
                    &[&region_id, &catalog_id, &scope_regions, &scope_warehouses],
                )
                .await?
                .get(0)
            } else {
                let count_from = format!(
                    " FROM lab_stock s \
                     JOIN lab_material m ON m.id = s.material_id \
                     LEFT JOIN lab_material_category c ON c.id = m.category_id \
                     {filter_sql}"
                );
                conn.query_one_c(
                    &format!("SELECT count(*){count_from}"),
                    &[&warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id],
                )
                .await?
                .get(0)
            };
            let select_sql = format!(
                "WITH page_rows AS ( \
                   SELECT s.id \
                   FROM lab_stock s \
                   JOIN lab_material m ON m.id = s.material_id \
                   LEFT JOIN lab_material_category c ON c.id = m.category_id \
                   {filter_sql} \
                   ORDER BY s.id DESC LIMIT $8 OFFSET $9 \
                 ) \
                 SELECT s.id, m.id, m.code, m.name, m.specification, m.unit, m.active, \
                  m.category_id, COALESCE(c.name, ''), m.tracking_mode, COALESCE(m.remark, ''), \
                  s.region_id, COALESCE(g.name, ''), s.warehouse, s.batch, COALESCE(s.expiry_date::text, ''), \
                  s.manufacturer, s.qty_m, s.amount_cents, \
                  CASE WHEN s.qty_m > 0 THEN s.opened_date::text END, \
                  s.version, COALESCE(pl.version, s.location_version), COALESCE(pl.conflicted, false), \
                  s.location, s.note, \
                  COALESCE(z.stock_qty_m, 0)::bigint, \
                  t.min_stock_m, t.expiry_warning_days, \
                  (t.min_stock_m IS NOT NULL AND COALESCE(z.stock_qty_m, 0) < t.min_stock_m), \
                  (t.expiry_warning_days IS NOT NULL AND s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + t.expiry_warning_days), \
                  (s.expiry_date IS NOT NULL AND s.expiry_date < CURRENT_DATE), \
                  COALESCE(m.material_type, '') \
                 FROM page_rows p \
                 JOIN lab_stock s ON s.id = p.id \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category c ON c.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 LEFT JOIN lab_material_threshold t ON t.material_id = m.id \
                 LEFT JOIN lab_stock_location pl ON pl.material_id = s.material_id \
                   AND pl.region_id IS NOT DISTINCT FROM s.region_id \
                   AND pl.warehouse = s.warehouse AND pl.batch = s.batch \
                   AND pl.expiry_date IS NOT DISTINCT FROM s.expiry_date \
                 LEFT JOIN LATERAL (SELECT sum(z0.qty_m) AS stock_qty_m FROM lab_stock z0 WHERE z0.material_id = m.id AND z0.qty_m > 0) z ON true \
                 ORDER BY s.id DESC"
            );
            let rows = conn
                .query_c(
                    &select_sql,
                    &[&warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id, &size, &offset],
                )
                .await?;
            (total, rows)
        } else {
            let from_sql = format!(
                " FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category c ON c.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 LEFT JOIN lab_material_threshold t ON t.material_id = m.id \
                 LEFT JOIN lab_stock_location pl ON pl.material_id = s.material_id \
                   AND pl.region_id IS NOT DISTINCT FROM s.region_id \
                   AND pl.warehouse = s.warehouse AND pl.batch = s.batch \
                   AND pl.expiry_date IS NOT DISTINCT FROM s.expiry_date \
                 {filter_sql}"
            );
            let group_sql = " GROUP BY m.id, c.name, g.name, s.region_id, s.warehouse, s.batch, s.expiry_date, \
                 t.min_stock_m, t.expiry_warning_days, pl.version, pl.conflicted";
            let cte_sql = format!(
                "WITH grouped AS ( \
                   SELECT min(s.id) AS min_id, m.id AS mat_id, m.code, m.name, m.specification, m.unit, m.active, \
                    m.category_id, COALESCE(c.name, '') AS cat_name, m.tracking_mode, COALESCE(m.remark, '') AS remark, \
                    s.region_id, COALESCE(g.name, '') AS reg_name, s.warehouse, s.batch, s.expiry_date, \
                    sum(s.qty_m)::bigint AS qty_m, sum(s.amount_cents)::bigint AS amount_cents, \
                    CASE WHEN sum(s.qty_m) > 0 AND min(s.opened_date) = max(s.opened_date) THEN min(s.opened_date)::text END AS opened_date, \
                    max(s.version) AS ver, COALESCE(pl.version, max(s.location_version)) AS loc_ver, COALESCE(pl.conflicted, false) AS loc_conf, \
                    CASE WHEN min(s.location) = max(s.location) THEN min(s.location) ELSE '' END AS loc, \
                    CASE WHEN min(s.note) = max(s.note) THEN min(s.note) ELSE '' END AS note, \
                    t.min_stock_m, t.expiry_warning_days, COALESCE(m.material_type, '') AS mat_type \
                   {from_sql}{group_sql} \
                 ), cnt AS (SELECT count(*)::bigint AS total FROM grouped), \
                 page_rows AS (SELECT * FROM grouped ORDER BY min_id DESC LIMIT $8 OFFSET $9) \
                 SELECT p.min_id, p.mat_id, p.code, p.name, p.specification, p.unit, p.active, \
                  p.category_id, p.cat_name, p.tracking_mode, p.remark, \
                  p.region_id, p.reg_name, p.warehouse, p.batch, COALESCE(p.expiry_date::text, ''), \
                  ''::text, p.qty_m, p.amount_cents, p.opened_date, p.ver, p.loc_ver, p.loc_conf, p.loc, p.note, \
                  COALESCE(z.stock_qty_m, 0)::bigint, p.min_stock_m, p.expiry_warning_days, \
                  (p.min_stock_m IS NOT NULL AND COALESCE(z.stock_qty_m, 0) < p.min_stock_m), \
                  (p.expiry_warning_days IS NOT NULL AND p.expiry_date IS NOT NULL AND p.expiry_date <= CURRENT_DATE + p.expiry_warning_days), \
                  (p.expiry_date IS NOT NULL AND p.expiry_date < CURRENT_DATE), \
                  p.mat_type, cnt.total \
                 FROM cnt LEFT JOIN page_rows p ON true \
                 LEFT JOIN LATERAL (SELECT sum(z0.qty_m) AS stock_qty_m FROM lab_stock z0 WHERE z0.material_id = p.mat_id AND z0.qty_m > 0) z ON p.min_id IS NOT NULL \
                 ORDER BY min_id DESC"
            );
            let raw_rows = conn
                .query_c(
                    &cte_sql,
                    &[&warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses, &specification_id, &size, &offset],
                )
                .await?;
            let total: i64 = raw_rows.first().map(|r| r.get(32)).unwrap_or(0);
            let filtered_rows: Vec<_> = raw_rows.into_iter().filter(|r| r.get::<_, Option<i64>>(0).is_some()).collect();
            (total, filtered_rows)
        }
    };

    let items = rows
        .into_iter()
        .map(|r| {
            let qty_m: i64 = r.get(17);
            let amount_cents: i64 = r.get(18);
            BatchItemDto {
                id: r.get(0),
                catalog_id: r.get(1),
                code: r.get(2),
                name: r.get(3),
                spec: r.get(4),
                unit: r.get(5),
                active: r.get(6),
                category_id: r.get(7),
                category_name: r.get(8),
                tracking_mode: r.get(9),
                catalog_remark: r.get(10),
                region_id: r.get(11),
                region_name: r.get(12),
                warehouse: r.get(13),
                batch: r.get(14),
                expiry_date: r.get(15),
                manufacturer: r.get(16),
                qty_m,
                opened_date: r.get(19),
                location: r.get(23),
                note: r.get(24),
                expiry_warning: r.get(29),
                expired: r.get(30),
                material_type: r.get(31),
                version: if !viewer { Some(r.get(20)) } else { None },
                location_version: if !viewer { Some(r.get(21)) } else { None },
                location_conflict: if !viewer { Some(r.get(22)) } else { None },
                stock_qty_m: if !viewer { Some(r.get(25)) } else { None },
                min_stock_m: if !viewer { Some(r.get(26)) } else { None },
                expiry_warning_days: if !viewer { Some(r.get(27)) } else { None },
                low_stock: if !viewer { Some(r.get(28)) } else { None },
                borrowed_qty_m: if !viewer { Some(0) } else { None },
                damaged_qty_m: if !viewer { Some(0) } else { None },
                lost_qty_m: if !viewer { Some(0) } else { None },
                owned_qty_m: if !viewer { Some(qty_m) } else { None },
                tracked_assets_qty_m: if !viewer { Some(qty_m) } else { None },
                amount_cents: if show_amount { Some(amount_cents) } else { None },
            }
        })
        .collect();

    Ok(ajax_ok_typed(BatchListOut {
        items,
        total,
        page,
        page_size: size,
    }))
}

pub async fn movements(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let mv_type = q.get("type").map(|s| s.trim().to_string()).unwrap_or_default();
    let stock_id: Option<i64> = q.get("stockId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let catalog_id: Option<i64> = q.get("catalogId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let _specification_id: Option<i64> = q.get("specificationId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let show_amount = auth.has_permi("materials:amount:read");

    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let (total, rows) = if has_search {
        let from_sql = " FROM lab_movement m \
             JOIN lab_stock s ON s.id = m.stock_id \
             JOIN lab_material c ON c.id = s.material_id \
             LEFT JOIN lab_material_category cat ON cat.id = c.category_id \
             LEFT JOIN lab_material_region g ON g.id = s.region_id \
             WHERE lower(concat_ws(' ', c.code, c.name, c.specification)) LIKE $1 ESCAPE '\\' \
             AND ($2 = '' OR ($2 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($2 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR ($2 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $2) \
             AND ($3 = '' OR split_part(m.source, ':', 1) = $3) \
             AND ($4::bigint IS NULL OR s.id = $4) \
             AND ($5::bigint IS NULL OR s.material_id = $5)";
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}"), &[&search_like, &warehouse, &mv_type, &stock_id, &catalog_id])
            .await?
            .get(0);
        let mv_order = crate::handlers::materials::keyword_order_expr("$8", "c.name", "c.code");
        let rows = conn
            .query_c(
                &format!(
                    "SELECT m.id, m.stock_id, s.material_id, c.code, c.name, c.specification, c.unit, \
                     s.warehouse, COALESCE(g.name, ''), s.batch, m.qty_m, m.amount_cents, m.source, \
                     COALESCE(m.location_snapshot, ''), m.created_at::text \
                     {from_sql} ORDER BY {mv_order}, m.id DESC LIMIT $6 OFFSET $7"
                ),
                &[&search_like, &warehouse, &mv_type, &stock_id, &catalog_id, &size, &offset, &search],
            )
            .await?;
        (total, rows)
    } else {
        let from_sql = " FROM lab_movement m \
             JOIN lab_stock s ON s.id = m.stock_id \
             JOIN lab_material c ON c.id = s.material_id \
             LEFT JOIN lab_material_category cat ON cat.id = c.category_id \
             LEFT JOIN lab_material_region g ON g.id = s.region_id \
             WHERE ($1 = '' OR ($1 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($1 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR ($1 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $1) \
             AND ($2 = '' OR split_part(m.source, ':', 1) = $2) \
             AND ($3::bigint IS NULL OR s.id = $3) \
             AND ($4::bigint IS NULL OR s.material_id = $4)";
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}"), &[&warehouse, &mv_type, &stock_id, &catalog_id])
            .await?
            .get(0);
        let rows = conn
            .query_c(
                &format!(
                    "SELECT m.id, m.stock_id, s.material_id, c.code, c.name, c.specification, c.unit, \
                     s.warehouse, COALESCE(g.name, ''), s.batch, m.qty_m, m.amount_cents, m.source, \
                     COALESCE(m.location_snapshot, ''), m.created_at::text \
                     {from_sql} ORDER BY m.id DESC LIMIT $5 OFFSET $6"
                ),
                &[&warehouse, &mv_type, &stock_id, &catalog_id, &size, &offset],
            )
            .await?;
        (total, rows)
    };
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let mut obj = json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "catalogId": r.get::<_, i64>(2),
                "code": r.get::<_, String>(3),
                "name": r.get::<_, String>(4),
                "spec": r.get::<_, String>(5),
                "unit": r.get::<_, String>(6),
                "warehouse": r.get::<_, String>(7),
                "regionName": r.get::<_, String>(8),
                "batch": r.get::<_, String>(9),
                "qtyM": r.get::<_, i64>(10),
                "source": r.get::<_, String>(12),
                "note": r.get::<_, String>(13),
                "createdAt": r.get::<_, String>(14),
            });
            if show_amount {
                obj["amountCents"] = json!(r.get::<_, i64>(11));
            }
            obj
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn specifications(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:stock:view"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let region_id: Option<i64> = q.get("regionId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let viewer = !auth.has_permi("materials:basic");
    let show_amount = !viewer && auth.has_permi("materials:amount:read");

    let mut scope_regions: Option<Vec<i64>> = None;
    let mut scope_warehouses: Option<Vec<String>> = None;
    if viewer {
        let (empty, rids, whs) = load_viewer_scope(&state).await?;
        if empty {
            return Ok(ajax_ok(json!({ "items": [], "total": 0, "page": page, "pageSize": size })));
        }
        scope_regions = rids;
        scope_warehouses = whs;
    }
    let viewer_only_active = if viewer { " AND m.active = true" } else { "" };
    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let (total, rows) = if has_search {
        let group_sql = format!(
            " FROM lab_stock s JOIN lab_material m ON m.id = s.material_id \
            LEFT JOIN lab_material_category cat ON cat.id = m.category_id \
            WHERE lower(concat_ws(' ', m.name, m.specification, m.code)) LIKE $1 ESCAPE '\\' \
            AND ($2 = '' OR ($2 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($2 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR ($2 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $2) \
            AND ($3::bigint[] IS NULL OR s.region_id = ANY($3)) \
            AND ($4::text[] IS NULL OR s.warehouse = ANY($4)) \
            AND ($5::bigint IS NULL OR s.region_id = $5) \
            {viewer_only_active} \
            GROUP BY lower(btrim(m.name)), lower(btrim(m.specification)), lower(btrim(m.unit)), m.tracking_mode"
        );
        let total: i64 = conn
            .query_one_c(
                &format!("SELECT count(*) FROM (SELECT min(m.id){group_sql}) specs"),
                &[&search_like, &warehouse, &scope_regions, &scope_warehouses, &region_id],
            )
            .await?
            .get(0);
        let spec_order = crate::handlers::materials::keyword_order_expr("$8", "min(m.name)", "min(m.code)");
        let rows = conn
            .query_c(
                &format!(
                    "SELECT min(m.id), min(m.name), min(m.specification), min(m.unit), m.tracking_mode, \
                     sum(s.qty_m)::bigint, sum(s.amount_cents)::bigint, count(DISTINCT s.id)::bigint \
                     {group_sql} ORDER BY {spec_order}, min(m.id) DESC LIMIT $6 OFFSET $7"
                ),
                &[&search_like, &warehouse, &scope_regions, &scope_warehouses, &region_id, &size, &offset, &search],
            )
            .await?;
        (total, rows)
    } else {
        let group_sql = format!(
            " FROM lab_stock s JOIN lab_material m ON m.id = s.material_id \
            LEFT JOIN lab_material_category cat ON cat.id = m.category_id \
            WHERE ($1 = '' OR ($1 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($1 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR ($1 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $1) \
            AND ($2::bigint[] IS NULL OR s.region_id = ANY($2)) \
            AND ($3::text[] IS NULL OR s.warehouse = ANY($3)) \
            AND ($4::bigint IS NULL OR s.region_id = $4) \
            {viewer_only_active} \
            GROUP BY lower(btrim(m.name)), lower(btrim(m.specification)), lower(btrim(m.unit)), m.tracking_mode"
        );
        let total: i64 = conn
            .query_one_c(
                &format!("SELECT count(*) FROM (SELECT min(m.id){group_sql}) specs"),
                &[&warehouse, &scope_regions, &scope_warehouses, &region_id],
            )
            .await?
            .get(0);
        let rows = conn
            .query_c(
                &format!(
                    "SELECT min(m.id), min(m.name), min(m.specification), min(m.unit), m.tracking_mode, \
                     sum(s.qty_m)::bigint, sum(s.amount_cents)::bigint, count(DISTINCT s.id)::bigint \
                     {group_sql} ORDER BY min(m.id) DESC LIMIT $5 OFFSET $6"
                ),
                &[&warehouse, &scope_regions, &scope_warehouses, &region_id, &size, &offset],
            )
            .await?;
        (total, rows)
    };
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let mut obj = json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "spec": r.get::<_, String>(2),
                "unit": r.get::<_, String>(3),
                "trackingMode": r.get::<_, String>(4),
                "qtyM": r.get::<_, i64>(5),
                "batchCount": r.get::<_, i64>(7),
            });
            if show_amount {
                obj["amountCents"] = json!(r.get::<_, i64>(6));
            }
            obj
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

/// GET /api/lab/materials/stock/summary
/// Full-dataset SQL aggregation for inventory KPI cards (never truncated by pageSize or cached across refreshes).
pub async fn summary(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:stock:view"])?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let region_id: Option<i64> = q.get("regionId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let category_id: Option<i64> = q.get("categoryId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let catalog_id: Option<i64> = q.get("catalogId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let viewer = !auth.has_permi("materials:basic");
    let show_amount = !viewer && auth.has_permi("materials:amount:read");

    let mut scope_regions: Option<Vec<i64>> = None;
    let mut scope_warehouses: Option<Vec<String>> = None;
    if viewer {
        let (empty, rids, whs) = load_viewer_scope(&state).await?;
        if empty {
            let mut out = json!({
                "specCount": 0,
                "batchCount": 0,
                "totalQtyM": 0,
                "warningCount": 0,
                "zeroCount": 0,
                "lowStockCount": 0,
                "nearExpiryCount": 0,
            });
            if show_amount {
                out["totalAmountCents"] = json!(0);
            }
            return Ok(ajax_ok(out));
        }
        scope_regions = rids;
        scope_warehouses = whs;
    }

    let search_like = if search.is_empty() {
        None
    } else {
        Some(crate::handlers::materials::like_contains_lower(&search))
    };
    let viewer_only_active = if viewer { " AND m.active = true" } else { "" };
    let conn = state.db.get().await?;
    let sql = format!(
        "SELECT \
           count(DISTINCT (lower(btrim(m.name)), lower(btrim(m.specification)), lower(btrim(m.unit)), m.tracking_mode))::bigint, \
           count(s.id)::bigint, \
           COALESCE(sum(s.qty_m), 0)::bigint, \
           COALESCE(sum(s.amount_cents), 0)::bigint, \
           count(s.id) FILTER (WHERE s.qty_m <= 0 \
             OR (t.min_stock_m IS NOT NULL AND s.qty_m < t.min_stock_m) \
             OR (s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + COALESCE(t.expiry_warning_days, 30)))::bigint, \
           count(s.id) FILTER (WHERE s.qty_m <= 0)::bigint, \
           count(s.id) FILTER (WHERE t.min_stock_m IS NOT NULL AND s.qty_m < t.min_stock_m)::bigint, \
           count(s.id) FILTER (WHERE s.expiry_date IS NOT NULL AND s.expiry_date <= CURRENT_DATE + COALESCE(t.expiry_warning_days, 30))::bigint \
         FROM lab_stock s \
         JOIN lab_material m ON m.id = s.material_id \
         LEFT JOIN lab_material_category cat ON cat.id = m.category_id \
         LEFT JOIN lab_material_threshold t ON t.material_id = m.id \
         WHERE ($1::text IS NULL OR lower(concat_ws(' ', m.name, m.specification, m.code)) LIKE $1 ESCAPE '\\') \
           AND ($2 = '' OR ($2 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($2 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR ($2 = 'REAGENT' AND s.warehouse IN ('MAIN', 'REAGENT')) OR s.warehouse = $2) \
           AND ($3::bigint IS NULL OR s.region_id = $3) \
           AND ($4::bigint IS NULL OR m.category_id = $4) \
           AND ($5::bigint IS NULL OR s.material_id = $5) \
           AND ($6::bigint[] IS NULL OR s.region_id = ANY($6)) \
           AND ($7::text[] IS NULL OR s.warehouse = ANY($7)) \
           {viewer_only_active}"
    );
    let r = conn
        .query_one_c(
            &sql,
            &[&search_like, &warehouse, &region_id, &category_id, &catalog_id, &scope_regions, &scope_warehouses],
        )
        .await?;
    let mut out = json!({
        "specCount": r.get::<_, i64>(0),
        "batchCount": r.get::<_, i64>(1),
        "totalQtyM": r.get::<_, i64>(2),
        "warningCount": r.get::<_, i64>(4),
        "zeroCount": r.get::<_, i64>(5),
        "lowStockCount": r.get::<_, i64>(6),
        "nearExpiryCount": r.get::<_, i64>(7),
    });
    if show_amount {
        out["totalAmountCents"] = json!(r.get::<_, i64>(3));
    }
    Ok(ajax_ok(out))
}

pub async fn position(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let catalog_id: i64 = q.get("catalogId").and_then(|s| s.parse().ok()).unwrap_or(0);
    let region_id: i64 = q.get("regionId").and_then(|s| s.parse().ok()).unwrap_or(0);
    let warehouse = q.get("warehouse").map(String::as_str).unwrap_or("").trim().to_string();
    let batch = q.get("batch").map(String::as_str).unwrap_or("").trim().to_string();
    let expiry_date = q.get("expiryDate").map(String::as_str).unwrap_or("").trim().to_string();

    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT id, qty_m, COALESCE(location, ''), COALESCE(location_version, 1) \
             FROM lab_stock WHERE material_id = $1 AND region_id = $2 AND warehouse = $3 \
             AND batch = $4 AND expiry_date IS NOT DISTINCT FROM NULLIF($5::text, '')::date ORDER BY id LIMIT 1",
            &[&catalog_id, &region_id, &warehouse, &batch, &expiry_date],
        )
        .await?;
    Ok(ajax_ok(match row {
        Some(r) => json!({
            "exists": true,
            "stockId": r.get::<_, i64>(0),
            "qtyM": r.get::<_, i64>(1),
            "location": r.get::<_, String>(2),
            "locationVersion": r.get::<_, i32>(3),
        }),
        None => json!({ "exists": false, "location": "", "locationVersion": 1, "qtyM": 0 }),
    }))
}

pub async fn units(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:read"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let status = q.get("status").map(|s| s.trim().to_string()).unwrap_or_default();
    let stock_id: Option<i64> = q.get("stockId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let catalog_id: Option<i64> = q.get("catalogId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let region_id: Option<i64> = q.get("regionId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let batch = q.get("batch").map(|s| s.trim().to_string()).unwrap_or_default();
    let expiry_date = q.get("expiryDate").map(|s| s.trim().to_string()).unwrap_or_default();
    let manufacturer = q.get("manufacturer").map(|s| s.trim().to_string()).unwrap_or_default();
    let opening_id: Option<i64> = q.get("openingId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let receipt_id: Option<i64> = q.get("receiptId").filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse().ok());
    let has_batch = q.contains_key("batch");
    let has_expiry = q.contains_key("expiryDate");
    let has_mfr = q.contains_key("manufacturer");

    let from_sql = " FROM lab_stock_unit u \
         JOIN lab_stock s ON s.id = u.stock_id \
         JOIN lab_material m ON m.id = s.material_id \
         LEFT JOIN lab_material_region g ON g.id = s.region_id \
         WHERE ($1 = '' OR lower(concat_ws(' ', u.code, m.name, m.code, m.specification, s.batch, s.manufacturer, s.location, g.name)) LIKE $2 ESCAPE '\\') \
           AND ($3 = '' OR u.state = $3) \
           AND ($4::bigint IS NULL OR u.stock_id = $4) \
           AND ($5::bigint IS NULL OR s.material_id = $5) \
           AND ($6::bigint IS NULL OR s.region_id = $6) \
           AND ($7 = '' OR s.warehouse = $7) \
           AND (NOT $8::boolean OR s.batch = $9) \
           AND (NOT $10::boolean OR COALESCE(s.expiry_date::text, '') = $11) \
           AND (NOT $12::boolean OR s.manufacturer = $13) \
           AND ($14::bigint IS NULL OR EXISTS (SELECT 1 FROM lab_movement mv WHERE mv.id = u.source_movement_id AND mv.source LIKE 'opening:' || $14::text || ':%')) \
           AND ($15::bigint IS NULL OR EXISTS (SELECT 1 FROM lab_movement mv WHERE mv.id = u.source_movement_id AND mv.source = 'receipt:' || $15::text))";
    let conn = state.db.get().await?;
    let total: i64 = conn
        .query_one_c(
            &format!("SELECT count(*){from_sql}"),
            &[
                &search, &search_like, &status, &stock_id, &catalog_id, &region_id,
                &warehouse, &has_batch, &batch, &has_expiry, &expiry_date, &has_mfr, &manufacturer,
                &opening_id, &receipt_id,
            ],
        )
        .await?
        .get(0);
    let offset = (page - 1) * size;
    let order_clause = if has_search {
        format!("{}, u.id ASC", crate::handlers::materials::keyword_order_expr("$1", "m.name", "u.code"))
    } else {
        "u.id ASC".to_string()
    };
    let rows = conn
        .query_c(
            &format!(
                "SELECT u.id, u.stock_id, u.code, u.state, COALESCE(s.location, ''), \
                 m.name, m.specification, m.unit, s.warehouse, s.batch, \
                 m.id, m.code, COALESCE(s.manufacturer, ''), s.region_id, COALESCE(g.name, ''), \
                 COALESCE(s.expiry_date::text, ''), u.public_scan_enabled, u.public_borrow_enabled, \
                 u.opened_date::text, COALESCE(u.opened_expiry, ''), u.version \
                 {from_sql} ORDER BY {order_clause} LIMIT $16 OFFSET $17"
            ),
            &[
                &search, &search_like, &status, &stock_id, &catalog_id, &region_id,
                &warehouse, &has_batch, &batch, &has_expiry, &expiry_date, &has_mfr, &manufacturer,
                &opening_id, &receipt_id, &size, &offset,
            ],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "code": r.get::<_, String>(2),
                "status": r.get::<_, String>(3),
                "location": r.get::<_, String>(4),
                "name": r.get::<_, String>(5),
                "spec": r.get::<_, String>(6),
                "unit": r.get::<_, String>(7),
                "warehouse": r.get::<_, String>(8),
                "batch": r.get::<_, String>(9),
                "catalogId": r.get::<_, i64>(10),
                "catalogCode": r.get::<_, String>(11),
                "manufacturer": r.get::<_, String>(12),
                "regionId": r.get::<_, i64>(13),
                "regionName": r.get::<_, String>(14),
                "expiryDate": r.get::<_, String>(15),
                "publicScanEnabled": r.get::<_, bool>(16),
                "publicBorrowEnabled": r.get::<_, bool>(17),
                "openedDate": r.get::<_, Option<String>>(18),
                "openedExpiry": r.get::<_, String>(19),
                "version": r.get::<_, i32>(20),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn unit_movements(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    let conn = state.db.get().await?;
    let unit_row = conn
        .query_opt_c(
            "SELECT id, code, state, stock_id FROM lab_stock_unit WHERE id = $1",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("单件记录不存在"))?;
    let unit_obj = json!({
        "id": unit_row.get::<_, i64>(0),
        "code": unit_row.get::<_, String>(1),
        "status": unit_row.get::<_, String>(2),
        "stockId": unit_row.get::<_, i64>(3),
    });
    let list = conn
        .query_c(
            "SELECT e.id, e.movement_id, e.state, e.created_at::text, \
                    COALESCE(m.source, ''), COALESCE(m.location_snapshot, ''), COALESCE(m.qty_m, 0), \
                    COALESCE(su.nick_name, su.user_name, '') \
             FROM lab_stock_unit_event e \
             JOIN lab_movement m ON m.id = e.movement_id \
             LEFT JOIN sys_user su ON su.user_id = m.actor_id \
             WHERE e.unit_id = $1 ORDER BY e.id DESC LIMIT 50",
            &[&id],
        )
        .await?;
    let rows: Vec<Value> = list
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "movementId": r.get::<_, i64>(1),
                "state": r.get::<_, String>(2),
                "createdAt": r.get::<_, String>(3),
                "source": r.get::<_, String>(4),
                "locationAtMovement": r.get::<_, String>(5),
                "note": r.get::<_, String>(5),
                "qtyM": r.get::<_, i64>(6),
                "actorName": r.get::<_, String>(7),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "unit": unit_obj, "items": rows, "incidents": [] })))
}

pub async fn put_location(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let catalog_id = body.get("catalogId").and_then(|v| v.as_i64()).unwrap_or(0);
    let region_id = body.get("regionId").and_then(|v| v.as_i64()).unwrap_or(0);
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let batch = body.get("batch").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let expiry_date = body.get("expiryDate").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let location = body.get("location").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let conn = state.db.get().await?;
    let place_id = crate::handlers::materials::storage_recommend::resolve_place_id_by_path(&conn, &location).await;
    conn.execute_c(
        "UPDATE lab_stock SET location = $1, storage_place_id = $2, location_version = location_version + 1 \
         WHERE material_id = $3 AND region_id = $4 AND warehouse = $5 AND batch = $6 \
         AND expiry_date IS NOT DISTINCT FROM NULLIF($7::text, '')::date",
        &[&location, &place_id, &catalog_id, &region_id, &warehouse, &batch, &expiry_date],
    )
    .await?;
    Ok(ajax_ok(json!({ "location": location, "storagePlaceId": place_id })))
}
