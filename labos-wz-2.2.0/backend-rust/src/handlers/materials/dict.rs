use crate::auth::AuthUser;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, json_bytes_response, AppError};
use crate::handlers::materials::parse_page_params;
use crate::read_cache::{MetaBase, ViewerScope};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const WAREHOUSES: &[(&str, &str)] = &[
    ("MAIN", "默认仓库"),
    ("REAGENT", "试剂库"),
    ("CONSUMABLE", "耗材库"),
    ("OFFICE", "办公库"),
    ("SPARE", "备用库"),
];

pub fn warehouse_name(code: &str) -> &str {
    WAREHOUSES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| *n)
        .unwrap_or(code)
}

pub async fn load_viewer_scope_cached(state: &AppState) -> Result<Arc<ViewerScope>, AppError> {
    if let Some(cached) = state.read_cache.get_viewer_scope() {
        return Ok(cached);
    }
    let conn = state.db.get().await?;
    let scope_text: String = conn
        .query_opt_c(
            "SELECT wz_inventory_scope::text FROM sys_role WHERE role_key = 'INVENTORY_VIEWER' AND status = '0' AND del_flag = '0'",
            &[],
        )
        .await?
        .and_then(|r| r.get::<_, Option<String>>(0))
        .unwrap_or_else(|| "{}".into());
    drop(conn);

    let scope: Value = serde_json::from_str(&scope_text).unwrap_or_else(|_| json!({}));
    let mode = scope.get("mode").and_then(|v| v.as_str()).unwrap_or("none").to_string();
    let region_ids: Vec<i64> = scope
        .get("regionIds")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let warehouses: Vec<String> = scope
        .get("warehouses")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let vs = ViewerScope {
        empty: mode == "none"
            || !matches!(mode.as_str(), "all" | "selected")
            || (mode == "selected" && region_ids.is_empty() && warehouses.is_empty()),
        mode,
        region_ids,
        warehouses,
    };
    Ok(state.read_cache.put_viewer_scope(vs))
}

async fn load_meta_base_cached(state: &AppState) -> Result<Arc<MetaBase>, AppError> {
    if let Some(cached) = state.read_cache.get_meta_base() {
        return Ok(cached);
    }
    let conn = state.db.get().await?;
    let opening_closed: bool = conn
        .query_opt_c("SELECT closed FROM lab_opening_state WHERE id = 1", &[])
        .await?
        .map(|r| r.get(0))
        .unwrap_or(false);
    let categories: Vec<Value> = conn
        .query_c(
            "SELECT id, name, profile, COALESCE(ledger_type, 'reagent_consumable'), version FROM lab_material_category WHERE active ORDER BY id",
            &[],
        )
        .await?
        .into_iter()
        .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "version": r.get::<_, i32>(4) }))
        .collect();
    let regions_rows = conn
        .query_c("SELECT id, name, version FROM lab_material_region WHERE active ORDER BY id", &[])
        .await?;
    let regions: Vec<Value> = regions_rows
        .iter()
        .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "version": r.get::<_, i32>(2) }))
        .collect();
    let mut viewer_pairs: Vec<(i64, String)> = regions_rows
        .iter()
        .map(|r| (r.get::<_, i64>(0), r.get::<_, String>(1)))
        .collect();
    viewer_pairs.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let viewer_regions: Vec<Value> = viewer_pairs
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    let units: Vec<String> = conn
        .query_c("SELECT DISTINCT unit FROM lab_material WHERE unit <> '' ORDER BY unit", &[])
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    drop(conn);

    Ok(state.read_cache.put_meta_base(MetaBase {
        opening_closed,
        categories,
        regions,
        viewer_regions,
        units,
    }))
}

pub async fn meta(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:stock:view"])?;
    let base = load_meta_base_cached(&state).await?;

    if !auth.has_permi("materials:basic") {
        let scope = load_viewer_scope_cached(&state).await?;
        let region_ids: HashSet<i64> = scope.region_ids.iter().copied().collect();
        let warehouse_ids: HashSet<&str> = scope.warehouses.iter().map(String::as_str).collect();
        let visible = !scope.empty;
        let regions: Vec<Value> = if visible {
            base.viewer_regions
                .iter()
                .filter(|v| {
                    let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
                    region_ids.is_empty() || region_ids.contains(&id)
                })
                .cloned()
                .collect()
        } else {
            vec![]
        };
        let whs: Vec<Value> = if visible {
            WAREHOUSES
                .iter()
                .filter(|(c, _)| warehouse_ids.is_empty() || warehouse_ids.contains(*c))
                .map(|(c, n)| json!({ "code": c, "name": n }))
                .collect()
        } else {
            vec![]
        };
        return Ok(ajax_ok(json!({
            "categories": [],
            "regions": regions,
            "warehouses": whs,
            "quantityScale": 1000,
            "amountScale": 100,
            "capabilities": { "stockViewer": true },
            "openingClosed": true,
        })));
    }

    let is_material = auth.has_role("MATERIAL");
    let is_admin = auth.is_admin();
    let opening_closed = base.opening_closed;

    let mut caps = serde_json::Map::new();
    caps.insert("manageCategories".into(), json!(auth.has_permi("materials:categories:write")));
    caps.insert("manageRegions".into(), json!(auth.has_permi("materials:regions:write")));
    caps.insert("manageLocation".into(), json!(auth.has_permi("materials:stock:location")));
    caps.insert("manageSuppliers".into(), json!(auth.has_permi("materials:suppliers:write")));
    caps.insert("manageEnvironment".into(), json!(auth.has_permi("materials:environment:write")));
    caps.insert("manageThresholds".into(), json!(auth.has_permi("materials:thresholds:write")));
    caps.insert("manageCatalog".into(), json!(is_material && auth.has_permi("materials:catalog")));
    caps.insert("export".into(), json!(auth.has_permi("materials:export")));
    caps.insert("reopenOpening".into(), json!(opening_closed && (is_admin || auth.has_role("LAB_MANAGER") || is_material)));
    caps.insert("initialize".into(), json!(is_material && auth.has_permi("materials:stock:initialize") && auth.has_permi("materials:amount:read")));
    caps.insert("adjustStock".into(), json!(is_material && auth.has_permi("materials:stock:adjust") && auth.has_permi("materials:amount:read")));
    caps.insert("receive".into(), json!(auth.has_permi("materials:receive")));
    caps.insert("closeReceipt".into(), json!(auth.has_permi("materials:receipt:close")));
    caps.insert("withdrawReceipt".into(), json!(auth.has_permi("materials:receipt:withdraw")));
    caps.insert("reverseReceipt".into(), json!(auth.has_permi("materials:receipt:reverse")));
    caps.insert("reviewReceipt".into(), json!(auth.has_permi("materials:receipt:review")));
    caps.insert("confirmReceipt".into(), json!(is_material && auth.has_permi("materials:receive") && auth.has_permi("materials:receipt:review")));
    caps.insert("priceReceipt".into(), json!((is_admin || is_material) && auth.has_permi("materials:receive") && auth.has_permi("materials:amount:read")));
    caps.insert("viewAmount".into(), json!(auth.has_permi("materials:amount:read")));
    caps.insert("advancedRead".into(), json!(auth.has_permi("materials:read")));
    caps.insert("createIssue".into(), json!(auth.has_permi("materials:basic")));
    caps.insert("issueStock".into(), json!(is_material && auth.has_permi("materials:issue")));
    caps.insert("reviewIssue".into(), json!(is_material && auth.has_permi("materials:issue:review")));
    caps.insert("backup".into(), json!(auth.has_permi("backup:read") && auth.has_permi("materials:amount:read")));
    caps.insert("restore".into(), json!(auth.has_permi("backup:restore") && auth.has_permi("materials:amount:read")));
    caps.insert("createRequest".into(), json!(auth.has_permi("materials:basic")));
    caps.insert("submitRequest".into(), json!(!is_admin && is_material && auth.has_permi("materials:request:submit")));
    caps.insert("editSubmitted".into(), json!(is_material && auth.has_permi("materials:request:edit_submitted")));

    let whs: Vec<Value> = WAREHOUSES.iter().map(|(c, n)| json!({ "code": c, "name": n })).collect();
    let ai_cfg = crate::handlers::materials::storage_recommend::resolve_ai_config_cached(&state).await;

    Ok(ajax_ok(json!({
        "categories": base.categories,
        "regions": base.regions,
        "trackingModes": [
            { "code": "quantity", "name": "数量管理" },
            { "code": "unit", "name": "单品追踪" }
        ],
        "units": base.units,
        "warehouses": whs,
        "quantityScale": 1000,
        "amountScale": 100,
        "capabilities": caps,
        "openingClosed": opening_closed,
        "storageAiEnabled": ai_cfg.enabled,
        "mobileBaseUrl": "",
    })))
}

fn dict_table(kind: &str) -> Result<(&'static str, &'static str, &'static str), AppError> {
    match kind {
        "categories" => Ok(("lab_material_category", "materials:categories:write", "id, name, profile, COALESCE(ledger_type, 'reagent_consumable'), active, version")),
        "regions" => Ok(("lab_material_region", "materials:regions:write", "id, name, active, version")),
        "suppliers" => Ok(("lab_material_supplier", "materials:suppliers:write", "id, name, active, version")),
        _ => Err(AppError::not_found("字典类型不存在")),
    }
}

pub async fn list_categories(State(s): State<AppState>, a: AuthUser, q: Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> { list_basic_dict(State(s), a, Path("categories".into()), q).await }
pub async fn list_regions(State(s): State<AppState>, a: AuthUser, q: Query<HashMap<String, String>>) -> Result<Json<Value>, AppError> { list_basic_dict(State(s), a, Path("regions".into()), q).await }
pub async fn create_category(State(s): State<AppState>, a: AuthUser, b: Json<Value>) -> Result<Json<Value>, AppError> { create_dict(State(s), a, Path("categories".into()), b).await }
pub async fn create_region(State(s): State<AppState>, a: AuthUser, b: Json<Value>) -> Result<Json<Value>, AppError> { create_dict(State(s), a, Path("regions".into()), b).await }
pub async fn create_supplier(State(s): State<AppState>, a: AuthUser, b: Json<Value>) -> Result<Json<Value>, AppError> { create_dict(State(s), a, Path("suppliers".into()), b).await }
pub async fn patch_category(State(s): State<AppState>, a: AuthUser, Path(id): Path<i64>, b: Json<Value>) -> Result<Json<Value>, AppError> { patch_dict(State(s), a, Path(("categories".into(), id)), b).await }
pub async fn patch_region(State(s): State<AppState>, a: AuthUser, Path(id): Path<i64>, b: Json<Value>) -> Result<Json<Value>, AppError> { patch_dict(State(s), a, Path(("regions".into(), id)), b).await }
pub async fn patch_supplier(State(s): State<AppState>, a: AuthUser, Path(id): Path<i64>, b: Json<Value>) -> Result<Json<Value>, AppError> { patch_dict(State(s), a, Path(("suppliers".into(), id)), b).await }

pub async fn list_basic_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    if kind == "suppliers" {
        auth.require_any_permi(&["materials:read"])?;
    } else {
        auth.require_any_permi(&["materials:basic", "materials:read"])?;
    }
    list_dict_inner(state, &kind, q).await
}

pub async fn list_suppliers(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    list_dict_inner(state, "suppliers", q).await
}

async fn list_dict_inner(
    state: AppState,
    kind: &str,
    q: HashMap<String, String>,
) -> Result<Json<Value>, AppError> {
    let (table, _, cols) = dict_table(kind)?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let active = q.get("active").map(String::as_str).unwrap_or("true").to_string();
    if !matches!(active.as_str(), "true" | "false" | "all") {
        return Err(AppError::bad("启用筛选无效"));
    }
    let active_cond = match active.as_str() {
        "true" => " AND active",
        "false" => " AND NOT active",
        _ => "",
    };
    let has_kw = !kw.is_empty();
    let kw_like = if has_kw {
        crate::handlers::materials::like_contains_lower(&kw)
    } else {
        String::new()
    };
    let kw_where = if has_kw {
        "lower(t.name) LIKE $1 ESCAPE '\\'"
    } else {
        "true"
    };
    let conn = state.db.get().await?;
    let total: i64 = if has_kw {
        conn.query_one_c(
            &format!("SELECT count(*) FROM {table} t WHERE {kw_where}{active_cond}"),
            &[&kw_like],
        )
        .await?
        .get(0)
    } else {
        conn.query_one_c(
            &format!("SELECT count(*) FROM {table} t WHERE true{active_cond}"),
            &[],
        )
        .await?
        .get(0)
    };
    let offset = (page - 1) * size;
    let dict_order = if has_kw {
        format!("{}, t.id", crate::handlers::materials::keyword_order_expr("$4", "t.name", "t.name"))
    } else {
        "t.id".to_string()
    };
    let items: Vec<Value> = if kind == "regions" {
        let rows = if has_kw {
            conn.query_c(
                &format!(
                    "SELECT t.id, t.name, t.active, t.version, \
                     e.temperature_min::float8, e.temperature_max::float8, \
                     e.humidity_min::float8, e.humidity_max::float8 \
                     FROM {table} t \
                     LEFT JOIN lab_storage_environment e ON e.region_id = t.id \
                     WHERE {kw_where}{active_cond} \
                     ORDER BY {dict_order} LIMIT $2 OFFSET $3"
                ),
                &[&kw_like, &size, &offset, &kw],
            )
            .await?
        } else {
            conn.query_c(
                &format!(
                    "SELECT t.id, t.name, t.active, t.version, \
                     e.temperature_min::float8, e.temperature_max::float8, \
                     e.humidity_min::float8, e.humidity_max::float8 \
                     FROM {table} t \
                     LEFT JOIN lab_storage_environment e ON e.region_id = t.id \
                     WHERE true{active_cond} \
                     ORDER BY t.id LIMIT $1 OFFSET $2"
                ),
                &[&size, &offset],
            )
            .await?
        };
        rows.into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<_, i64>(0),
                    "name": r.get::<_, String>(1),
                    "active": r.get::<_, bool>(2),
                    "version": r.get::<_, i32>(3),
                    "tempMin": r.get::<_, Option<f64>>(4),
                    "tempMax": r.get::<_, Option<f64>>(5),
                    "humidityMin": r.get::<_, Option<f64>>(6),
                    "humidityMax": r.get::<_, Option<f64>>(7),
                })
            })
            .collect()
    } else {
        let rows = if has_kw {
            conn.query_c(
                &format!("SELECT {cols} FROM {table} t WHERE {kw_where}{active_cond} ORDER BY {dict_order} LIMIT $2 OFFSET $3"),
                &[&kw_like, &size, &offset, &kw],
            )
            .await?
        } else {
            conn.query_c(
                &format!("SELECT {cols} FROM {table} t WHERE true{active_cond} ORDER BY t.id LIMIT $1 OFFSET $2"),
                &[&size, &offset],
            )
            .await?
        };
        rows.into_iter()
            .map(|r| {
                if kind == "categories" {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "name": r.get::<_, String>(1),
                        "profile": r.get::<_, String>(2),
                        "ledgerType": r.get::<_, String>(3),
                        "active": r.get::<_, bool>(4),
                        "version": r.get::<_, i32>(5),
                    })
                } else {
                    json!({
                        "id": r.get::<_, i64>(0),
                        "name": r.get::<_, String>(1),
                        "active": r.get::<_, bool>(2),
                        "version": r.get::<_, i32>(3),
                    })
                }
            })
            .collect()
    };
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": size })))
}

pub async fn create_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(kind): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let (table, perm, cols) = dict_table(&kind)?;
    auth.require_any_permi(&[perm])?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 80)
        .ok_or_else(|| AppError::bad("名称不能为空且不超过80字符"))?
        .to_string();
    let profile = body.get("profile").and_then(|v| v.as_str()).unwrap_or("general").to_string();
    let ledger_type = body.get("ledgerType").and_then(|v| v.as_str()).unwrap_or("reagent_consumable").to_string();
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();

    let conn = state.db.get().await?;
    let new_id: i64 = if kind == "categories" {
        if !matches!(profile.as_str(), "general" | "chemical") {
            return Err(AppError::bad("分类资料类型无效"));
        }
        if !matches!(ledger_type.as_str(), "reagent_consumable" | "office") {
            return Err(AppError::bad("分类台账类型无效"));
        }
        conn.query_one_c(
            "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) VALUES($1, $2, $3, $4, $5) RETURNING id",
            &[&name, &profile, &ledger_type, &active, &actor],
        )
        .await?
        .get(0)
    } else {
        conn.query_one_c(
            &format!("INSERT INTO {table}(name, active, created_by) VALUES($1, $2, $3) RETURNING id"),
            &[&name, &active, &actor],
        )
        .await?
        .get(0)
    };
    let _ = audit_event(&conn, "CREATE", &kind, &new_id.to_string(), actor, &actor_name, &name).await;
    let r = conn
        .query_one_c(&format!("SELECT {cols} FROM {table} WHERE id = $1"), &[&new_id])
        .await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    let item = if kind == "categories" {
        json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "active": r.get::<_, bool>(4), "version": r.get::<_, i32>(5) })
    } else {
        json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "active": r.get::<_, bool>(2), "version": r.get::<_, i32>(3) })
    };
    Ok(ajax_ok(item))
}

pub async fn patch_dict(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, id)): Path<(String, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let (table, perm, cols) = dict_table(&kind)?;
    auth.require_any_permi(&[perm])?;
    let actor = auth.user_id();
    let actor_name = auth.username().to_string();

    let conn = state.db.get().await?;
    let old = conn
        .query_opt_c(&format!("SELECT name, active, version FROM {table} WHERE id = $1 FOR UPDATE"), &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在"))?;
    let old_name: String = old.get(0);
    let old_active: bool = old.get(1);
    let old_ver: i32 = old.get(2);
    let ver = body.get("version").and_then(|v| v.as_i64()).ok_or_else(|| AppError::bad("须提供整数版本"))?;
    if ver != old_ver as i64 {
        return Err(AppError::conflict("版本已变化，请刷新后重试"));
    }
    let name = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&old_name).to_string();
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(old_active);
    if kind == "categories" {
        let profile = body.get("profile").and_then(|v| v.as_str()).map(String::from);
        if let Some(ref p) = profile {
            if !matches!(p.as_str(), "general" | "chemical") {
                return Err(AppError::bad("分类资料类型无效"));
            }
        }
        let ledger_type = body.get("ledgerType").and_then(|v| v.as_str()).map(String::from);
        if let Some(ref lt) = ledger_type {
            if !matches!(lt.as_str(), "reagent_consumable" | "office") {
                return Err(AppError::bad("分类台账类型无效"));
            }
        }
        conn.execute_c(
            "UPDATE lab_material_category SET name = $1, active = $2, profile = COALESCE($3, profile), ledger_type = COALESCE($4, ledger_type), version = version + 1 WHERE id = $5",
            &[&name, &active, &profile, &ledger_type, &id],
        )
        .await?;
    } else {
        conn.execute_c(
            &format!("UPDATE {table} SET name = $1, active = $2, version = version + 1 WHERE id = $3"),
            &[&name, &active, &id],
        )
        .await?;
    }
    let _ = audit_event(&conn, "UPDATE", &kind, &id.to_string(), actor, &actor_name, &name).await;
    let r = conn
        .query_one_c(&format!("SELECT {cols} FROM {table} WHERE id = $1"), &[&id])
        .await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    let item = if kind == "categories" {
        json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "active": r.get::<_, bool>(4), "version": r.get::<_, i32>(5) })
    } else {
        json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "active": r.get::<_, bool>(2), "version": r.get::<_, i32>(3) })
    };
    Ok(ajax_ok(item))
}

pub async fn list_places(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let active_filter = q.get("active").map(String::as_str).unwrap_or("true").to_string();
    if !matches!(active_filter.as_str(), "true" | "false" | "all") {
        return Err(AppError::bad("启用筛选无效"));
    }
    if let Some(cached) = state.read_cache.get_storage_places(&active_filter) {
        return Ok(json_bytes_response(cached));
    }

    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT p.id, p.name, p.parent_id, p.active, p.version, \
             e.temperature_min::float8, e.temperature_max::float8, \
             e.humidity_min::float8, e.humidity_max::float8, \
             p.node_kind, p.cabinet_type_id, COALESCE(ct.name, ''), p.default_region_id, \
             (r.place_id IS NOT NULL), COALESCE(r.is_restricted, false), COALESCE(r.is_quarantine, false), \
             COALESCE(r.physical_state, '') \
             FROM lab_storage_place p \
             LEFT JOIN lab_storage_environment e ON e.place_id = p.id \
             LEFT JOIN lab_cabinet_type ct ON ct.id = p.cabinet_type_id \
             LEFT JOIN lab_storage_place_rule r ON r.place_id = p.id \
             ORDER BY p.parent_id NULLS FIRST, p.id",
            &[],
        )
        .await?;
    drop(conn);

    struct PlaceMeta {
        name: String,
        parent_id: Option<i64>,
        active: bool,
        version: i32,
        t_min: Option<f64>,
        t_max: Option<f64>,
        h_min: Option<f64>,
        h_max: Option<f64>,
        node_kind: String,
        cabinet_type_id: Option<i64>,
        cabinet_type_name: String,
        default_region_id: Option<i64>,
        has_rule: bool,
        is_restricted: bool,
        is_quarantine: bool,
        rule_state: String,
    }
    let mut by_id: HashMap<i64, PlaceMeta> = HashMap::with_capacity(rows.len());
    let mut ordered_ids: Vec<i64> = Vec::with_capacity(rows.len());
    for r in rows {
        let id: i64 = r.get(0);
        ordered_ids.push(id);
        by_id.insert(
            id,
            PlaceMeta {
                name: r.get(1),
                parent_id: r.get(2),
                active: r.get(3),
                version: r.get(4),
                t_min: r.get(5),
                t_max: r.get(6),
                h_min: r.get(7),
                h_max: r.get(8),
                node_kind: r.get(9),
                cabinet_type_id: r.get(10),
                cabinet_type_name: r.get(11),
                default_region_id: r.get(12),
                has_rule: r.get(13),
                is_restricted: r.get(14),
                is_quarantine: r.get(15),
                rule_state: r.get(16),
            },
        );
    }
    let mut result = Vec::new();
    for id in ordered_ids {
        let pm = &by_id[&id];
        let mut parts = vec![pm.name.clone()];
        let mut effective_active = pm.active;
        let mut cur = pm.parent_id;
        let mut depth = 0;
        while let Some(pid) = cur {
            depth += 1;
            if depth > 16 {
                break;
            }
            if let Some(parent) = by_id.get(&pid) {
                parts.push(parent.name.clone());
                if !parent.active {
                    effective_active = false;
                }
                cur = parent.parent_id;
            } else {
                break;
            }
        }
        parts.reverse();
        let keep = match active_filter.as_str() {
            "true" => pm.active,
            "false" => !pm.active,
            _ => true,
        };
        if keep {
            let node_kind_label = match pm.node_kind.as_str() {
                "room" => "房间",
                "cabinet" => "试剂柜",
                "shelf" => "层位",
                "zone" => "分区/格位",
                _ => "未分类",
            };
            let rule_state_label = match pm.rule_state.as_str() {
                "liquid" => "液体",
                "solid" => "固体",
                "gas" => "气体",
                "any" => "不限",
                _ => "",
            };
            result.push(json!({
                "id": id,
                "name": pm.name,
                "path": parts.join(" / "),
                "parentId": pm.parent_id,
                "active": pm.active,
                "effectiveActive": effective_active,
                "version": pm.version,
                "tempMin": pm.t_min,
                "tempMax": pm.t_max,
                "humidityMin": pm.h_min,
                "humidityMax": pm.h_max,
                "nodeKind": pm.node_kind,
                "nodeKindLabel": node_kind_label,
                "cabinetTypeId": pm.cabinet_type_id,
                "cabinetTypeName": pm.cabinet_type_name,
                "defaultRegionId": pm.default_region_id,
                "hasRule": pm.has_rule,
                "isRestricted": pm.is_restricted,
                "isQuarantine": pm.is_quarantine,
                "ruleState": pm.rule_state,
                "ruleStateLabel": rule_state_label,
            }));
        }
    }
    let payload = json!({ "code": 200, "msg": "操作成功", "data": { "items": result, "total": result.len() } });
    let bytes = Bytes::from(serde_json::to_vec(&payload).map_err(AppError::internal)?);
    state.read_cache.put_storage_places(active_filter, bytes.clone());
    Ok(json_bytes_response(bytes))
}
