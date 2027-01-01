use crate::auth::AuthUser;
use crate::db::audit_event;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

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

pub async fn meta(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:stock:view"])?;
    let auth_clone = auth.clone();

    let data = state
        .db
        .run(move |conn| {
            if !auth_clone.has_permi("materials:basic") {
                let scope_text: String = conn
                    .query_opt(
                        "SELECT wz_inventory_scope::text FROM sys_role WHERE role_key = 'INVENTORY_VIEWER' AND status = '0' AND del_flag = '0'",
                        &[],
                    )?
                    .and_then(|r| r.get::<_, Option<String>>(0))
                    .unwrap_or_else(|| "{}".into());
                let scope: Value = serde_json::from_str(&scope_text).unwrap_or_else(|_| json!({}));
                let mode = scope.get("mode").and_then(|v| v.as_str()).unwrap_or("none");
                let region_ids: HashSet<i64> = scope
                    .get("regionIds")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_i64()).collect())
                    .unwrap_or_default();
                let warehouse_ids: HashSet<String> = scope
                    .get("warehouses")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();

                let visible = mode != "none";
                let regions: Vec<Value> = if visible {
                    conn.query("SELECT id, name FROM lab_material_region WHERE active ORDER BY name, id", &[])?
                        .into_iter()
                        .filter(|r| region_ids.is_empty() || region_ids.contains(&r.get::<_, i64>(0)))
                        .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1) }))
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
                return Ok(json!({
                    "categories": [],
                    "regions": regions,
                    "warehouses": whs,
                    "quantityScale": 1000,
                    "amountScale": 100,
                    "capabilities": { "stockViewer": true },
                    "openingClosed": true,
                }));
            }

            let is_material = auth_clone.has_role("MATERIAL");
            let is_admin = auth_clone.is_admin();
            let opening_closed: bool = conn
                .query_opt("SELECT closed FROM lab_opening_state WHERE id = 1", &[])?
                .map(|r| r.get(0))
                .unwrap_or(false);

            let mut caps = serde_json::Map::new();
            caps.insert("manageCategories".into(), json!(auth_clone.has_permi("materials:categories:write")));
            caps.insert("manageRegions".into(), json!(auth_clone.has_permi("materials:regions:write")));
            caps.insert("manageLocation".into(), json!(auth_clone.has_permi("materials:stock:location")));
            caps.insert("manageSuppliers".into(), json!(auth_clone.has_permi("materials:suppliers:write")));
            caps.insert("manageEnvironment".into(), json!(auth_clone.has_permi("materials:environment:write")));
            caps.insert("manageThresholds".into(), json!(auth_clone.has_permi("materials:thresholds:write")));
            caps.insert("manageCatalog".into(), json!(is_material && auth_clone.has_permi("materials:catalog")));
            caps.insert("export".into(), json!(auth_clone.has_permi("materials:export")));
            caps.insert("reopenOpening".into(), json!(opening_closed && (is_admin || auth_clone.has_role("LAB_MANAGER") || is_material)));
            caps.insert("initialize".into(), json!(is_material && auth_clone.has_permi("materials:stock:initialize") && auth_clone.has_permi("materials:amount:read")));
            caps.insert("adjustStock".into(), json!(is_material && auth_clone.has_permi("materials:stock:adjust") && auth_clone.has_permi("materials:amount:read")));
            caps.insert("receive".into(), json!(auth_clone.has_permi("materials:receive")));
            caps.insert("closeReceipt".into(), json!(auth_clone.has_permi("materials:receipt:close")));
            caps.insert("withdrawReceipt".into(), json!(auth_clone.has_permi("materials:receipt:withdraw")));
            caps.insert("reverseReceipt".into(), json!(auth_clone.has_permi("materials:receipt:reverse")));
            caps.insert("reviewReceipt".into(), json!(auth_clone.has_permi("materials:receipt:review")));
            caps.insert("confirmReceipt".into(), json!(is_material && auth_clone.has_permi("materials:receive") && auth_clone.has_permi("materials:receipt:review")));
            caps.insert("priceReceipt".into(), json!((is_admin || is_material) && auth_clone.has_permi("materials:receive") && auth_clone.has_permi("materials:amount:read")));
            caps.insert("viewAmount".into(), json!(auth_clone.has_permi("materials:amount:read")));
            caps.insert("advancedRead".into(), json!(auth_clone.has_permi("materials:read")));
            caps.insert("createIssue".into(), json!(auth_clone.has_permi("materials:basic")));
            caps.insert("issueStock".into(), json!(is_material && auth_clone.has_permi("materials:issue")));
            caps.insert("reviewIssue".into(), json!(is_material && auth_clone.has_permi("materials:issue:review")));
            caps.insert("backup".into(), json!(auth_clone.has_permi("backup:read") && auth_clone.has_permi("materials:amount:read")));
            caps.insert("restore".into(), json!(auth_clone.has_permi("backup:restore") && auth_clone.has_permi("materials:amount:read")));
            caps.insert("createRequest".into(), json!(auth_clone.has_permi("materials:basic")));
            caps.insert("submitRequest".into(), json!(!is_admin && is_material && auth_clone.has_permi("materials:request:submit")));
            caps.insert("editSubmitted".into(), json!(is_material && auth_clone.has_permi("materials:request:edit_submitted")));

            let categories: Vec<Value> = conn
                .query("SELECT id, name, profile, COALESCE(ledger_type, 'reagent_consumable'), version FROM lab_material_category WHERE active ORDER BY id", &[])?
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "version": r.get::<_, i32>(4) }))
                .collect();
            let regions: Vec<Value> = conn
                .query("SELECT id, name, version FROM lab_material_region WHERE active ORDER BY id", &[])?
                .into_iter()
                .map(|r| json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "version": r.get::<_, i32>(2) }))
                .collect();
            let units: Vec<String> = conn
                .query("SELECT DISTINCT unit FROM lab_material WHERE unit <> '' ORDER BY unit", &[])?
                .into_iter()
                .map(|r| r.get(0))
                .collect();
            let whs: Vec<Value> = WAREHOUSES.iter().map(|(c, n)| json!({ "code": c, "name": n })).collect();

            Ok(json!({
                "categories": categories,
                "regions": regions,
                "trackingModes": [
                    { "code": "quantity", "name": "数量管理" },
                    { "code": "unit", "name": "单品追踪" }
                ],
                "units": units,
                "warehouses": whs,
                "quantityScale": 1000,
                "amountScale": 100,
                "capabilities": caps,
                "openingClosed": opening_closed,
                "mobileBaseUrl": "",
            }))
        })
        .await?;

    Ok(ajax_ok(data))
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
    let kind_owned = kind.to_string();
    let res = state
        .db
        .run(move |conn| {
            let active_cond = match active.as_str() {
                "true" => " AND active",
                "false" => " AND NOT active",
                _ => "",
            };
            let total: i64 = conn
                .query_one(
                    &format!("SELECT count(*) FROM {table} WHERE strpos(lower(name), lower($1)) > 0{active_cond}"),
                    &[&kw],
                )?
                .get(0);
            let offset = (page - 1) * size;
            let dict_order = crate::handlers::materials::keyword_order_expr("$1", "t.name", "t.name");
            let items: Vec<Value> = if kind_owned == "regions" {
                let rows = conn.query(
                    &format!(
                        "SELECT t.id, t.name, t.active, t.version, \
                         e.temperature_min::float8, e.temperature_max::float8, \
                         e.humidity_min::float8, e.humidity_max::float8 \
                         FROM {table} t \
                         LEFT JOIN lab_storage_environment e ON e.region_id = t.id \
                         WHERE strpos(lower(t.name), lower($1)) > 0{active_cond} \
                         ORDER BY {dict_order}, t.id LIMIT $2 OFFSET $3"
                    ),
                    &[&kw, &size, &offset],
                )?;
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
                let rows = conn.query(
                    &format!("SELECT {cols} FROM {table} t WHERE strpos(lower(t.name), lower($1)) > 0{active_cond} ORDER BY {dict_order}, t.id LIMIT $2 OFFSET $3"),
                    &[&kw, &size, &offset],
                )?;
                rows.into_iter()
                    .map(|r| {
                        if kind_owned == "categories" {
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
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": size }))
        })
        .await?;
    Ok(ajax_ok(res))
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
    let kind_owned = kind.clone();

    let item = state
        .db
        .run(move |conn| {
            let new_id: i64 = if kind_owned == "categories" {
                if !matches!(profile.as_str(), "general" | "chemical") {
                    return Err(AppError::bad("分类资料类型无效"));
                }
                if !matches!(ledger_type.as_str(), "reagent_consumable" | "office") {
                    return Err(AppError::bad("分类台账类型无效"));
                }
                conn.query_one(
                    "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) VALUES($1, $2, $3, $4, $5) RETURNING id",
                    &[&name, &profile, &ledger_type, &active, &actor],
                )?
                .get(0)
            } else {
                conn.query_one(
                    &format!("INSERT INTO {table}(name, active, created_by) VALUES($1, $2, $3) RETURNING id"),
                    &[&name, &active, &actor],
                )?
                .get(0)
            };
            let _ = audit_event(conn, "CREATE", &kind_owned, &new_id.to_string(), actor, &actor_name, &name);
            let r = conn.query_one(&format!("SELECT {cols} FROM {table} WHERE id = $1"), &[&new_id])?;
            Ok(if kind_owned == "categories" {
                json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "active": r.get::<_, bool>(4), "version": r.get::<_, i32>(5) })
            } else {
                json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "active": r.get::<_, bool>(2), "version": r.get::<_, i32>(3) })
            })
        })
        .await?;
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
    let kind_owned = kind.clone();

    let item = state
        .db
        .run(move |conn| {
            let old = conn
                .query_opt(&format!("SELECT name, active, version FROM {table} WHERE id = $1 FOR UPDATE"), &[&id])?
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
            if kind_owned == "categories" {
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
                conn.execute(
                    "UPDATE lab_material_category SET name = $1, active = $2, profile = COALESCE($3, profile), ledger_type = COALESCE($4, ledger_type), version = version + 1 WHERE id = $5",
                    &[&name, &active, &profile, &ledger_type, &id],
                )?;
            } else {
                conn.execute(
                    &format!("UPDATE {table} SET name = $1, active = $2, version = version + 1 WHERE id = $3"),
                    &[&name, &active, &id],
                )?;
            }
            let _ = audit_event(conn, "UPDATE", &kind_owned, &id.to_string(), actor, &actor_name, &name);
            let r = conn.query_one(&format!("SELECT {cols} FROM {table} WHERE id = $1"), &[&id])?;
            Ok(if kind_owned == "categories" {
                json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "profile": r.get::<_, String>(2), "ledgerType": r.get::<_, String>(3), "active": r.get::<_, bool>(4), "version": r.get::<_, i32>(5) })
            } else {
                json!({ "id": r.get::<_, i64>(0), "name": r.get::<_, String>(1), "active": r.get::<_, bool>(2), "version": r.get::<_, i32>(3) })
            })
        })
        .await?;
    Ok(ajax_ok(item))
}

pub async fn list_places(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let active_filter = q.get("active").map(String::as_str).unwrap_or("true").to_string();
    if !matches!(active_filter.as_str(), "true" | "false" | "all") {
        return Err(AppError::bad("启用筛选无效"));
    }
    let items: Vec<Value> = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT p.id, p.name, p.parent_id, p.active, p.version, \
                 e.temperature_min::float8, e.temperature_max::float8, \
                 e.humidity_min::float8, e.humidity_max::float8 \
                 FROM lab_storage_place p \
                 LEFT JOIN lab_storage_environment e ON e.place_id = p.id \
                 ORDER BY p.parent_id NULLS FIRST, p.id",
                &[],
            )?;
            type PlaceInfo = (String, Option<i64>, bool, i32, Option<f64>, Option<f64>, Option<f64>, Option<f64>);
            let mut by_id: HashMap<i64, PlaceInfo> = HashMap::new();
            let mut ordered_ids: Vec<i64> = Vec::with_capacity(rows.len());
            for r in rows {
                let id: i64 = r.get(0);
                ordered_ids.push(id);
                by_id.insert(id, (r.get(1), r.get(2), r.get(3), r.get(4), r.get(5), r.get(6), r.get(7), r.get(8)));
            }
            let mut result = Vec::new();
            for id in ordered_ids {
                let (name, parent_id, active, version, t_min, t_max, h_min, h_max) = &by_id[&id];
                let mut parts = vec![name.clone()];
                let mut effective_active = *active;
                let mut cur = *parent_id;
                let mut depth = 0;
                while let Some(pid) = cur {
                    depth += 1;
                    if depth > 16 {
                        break;
                    }
                    if let Some((pname, pparent, pactive, _, _, _, _, _)) = by_id.get(&pid) {
                        parts.push(pname.clone());
                        if !*pactive {
                            effective_active = false;
                        }
                        cur = *pparent;
                    } else {
                        break;
                    }
                }
                parts.reverse();
                let keep = match active_filter.as_str() {
                    "true" => *active,
                    "false" => !*active,
                    _ => true,
                };
                if keep {
                    result.push(json!({
                        "id": id,
                        "name": name,
                        "path": parts.join(" / "),
                        "parentId": parent_id,
                        "active": active,
                        "effectiveActive": effective_active,
                        "version": version,
                        "tempMin": t_min,
                        "tempMax": t_max,
                        "humidityMin": h_min,
                        "humidityMax": h_max,
                    }));
                }
            }
            Ok(result)
        })
        .await?;
    Ok(ajax_ok(json!({ "items": items, "total": items.len() })))
}
