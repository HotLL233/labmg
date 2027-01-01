use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use bytes::Bytes;
use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

async fn verify_integration_token(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<bool, AppError> {
    let token = headers
        .get("X-Labos-Integration-Token")
        .or_else(|| headers.get("x-labos-integration-token"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");
    if token.is_empty() {
        return Err(AppError::unauthorized("缺少 X-Labos-Integration-Token"));
    }
    let hash_hex: String = Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if let Some((enabled, business_data)) = state.read_cache.get_integration_token(&hash_hex) {
        if !enabled {
            return Err(AppError::forbidden("该集成接入已停用"));
        }
        return Ok(business_data);
    }
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT id, enabled, COALESCE(business_data, false) FROM lab_material_integration WHERE sha256 = $1",
            &[&hash_hex],
        )
        .await?;
    drop(conn);
    match row {
        Some(r) => {
            let enabled: bool = r.get(1);
            let business_data: bool = r.get(2);
            state
                .read_cache
                .put_integration_token(hash_hex, (enabled, business_data));
            if !enabled {
                return Err(AppError::forbidden("该集成接入已停用"));
            }
            Ok(business_data)
        }
        None => Err(AppError::unauthorized("集成访问令牌无效")),
    }
}

/// PATCH /api/lab/integration/v1/connections/:id
pub async fn patch_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let enabled = body.get("enabled").and_then(|v| v.as_bool());
    let business_data = body.get("businessData").and_then(|v| v.as_bool());
    let name = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "UPDATE lab_material_integration
             SET name = COALESCE($1, name),
                 enabled = COALESCE($2, enabled),
                 business_data = COALESCE($3, business_data),
                 version = version + 1
             WHERE id = $4
             RETURNING id, name, enabled, version, COALESCE(business_data, false)",
            &[&name, &enabled, &business_data, &id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("集成连接不存在"))?;
    drop(conn);
    state.read_cache.invalidate_integration_tokens();
    Ok(ajax_ok(json!({
        "id": row.get::<_, i64>(0).to_string(),
        "name": row.get::<_, String>(1),
        "enabled": row.get::<_, bool>(2),
        "version": row.get::<_, i64>(3),
        "businessData": row.get::<_, bool>(4),
    })))
}

/// POST /api/lab/integration/v1/connections/:id/rotate
pub async fn rotate_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let raw_token = format!("labos_{}", Uuid::new_v4().simple());
    let hash_hex: String = Sha256::digest(raw_token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "UPDATE lab_material_integration SET sha256 = $1, version = version + 1
             WHERE id = $2 RETURNING id, name, enabled, version, COALESCE(business_data, false)",
            &[&hash_hex, &id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("集成连接不存在"))?;
    drop(conn);
    state.read_cache.invalidate_integration_tokens();
    Ok(ajax_ok(json!({
        "connection": {
            "id": row.get::<_, i64>(0).to_string(),
            "name": row.get::<_, String>(1),
            "enabled": row.get::<_, bool>(2),
            "version": row.get::<_, i64>(3),
            "businessData": row.get::<_, bool>(4),
        },
        "token": raw_token,
    })))
}

/// GET /api/lab/integration/v1/material-expenses
pub async fn integration_material_expenses(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let _ = verify_integration_token(&state, &headers).await?;
    let after_id = q.get("afterId").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let limit = q.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(200).clamp(1, 500);
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT r.id, r.stock_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                    r.qty_m, r.amount_cents, COALESCE(r.event_date::text, to_char(r.created_at, 'YYYY-MM-DD')),
                    s.warehouse, COALESCE(s.batch, ''), r.created_at::text
             FROM lab_receipt r
             JOIN lab_stock s ON s.id = r.stock_id
             JOIN lab_material m ON m.id = s.material_id
             WHERE r.type = 'acceptance' AND r.id > $1
             ORDER BY r.id ASC LIMIT $2",
            &[&after_id, &limit],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "code": r.get::<_, String>(2),
                "name": r.get::<_, String>(3),
                "spec": r.get::<_, String>(4),
                "unit": r.get::<_, String>(5),
                "qtyM": r.get::<_, i64>(6),
                "amountCents": r.get::<_, i64>(7),
                "eventDate": r.get::<_, String>(8),
                "warehouse": r.get::<_, String>(9),
                "batch": r.get::<_, String>(10),
                "createdAt": r.get::<_, String>(11),
            })
        })
        .collect();
    let next_after = items.last().and_then(|v| v["id"].as_i64()).unwrap_or(after_id);
    Ok(ajax_ok(json!({ "items": items, "nextAfterId": next_after })))
}

/// GET /api/lab/integration/v1/material-outbound
pub async fn integration_material_outbound(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let _ = verify_integration_token(&state, &headers).await?;
    let after_id = q.get("afterId").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let limit = q.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(200).clamp(1, 500);
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT i.id, i.stock_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                    i.qty_m, i.purpose, COALESCE(u.nick_name, ''), s.warehouse, COALESCE(s.batch, ''),
                    COALESCE(i.processed_at::text, i.created_at::text)
             FROM lab_issue i
             JOIN lab_stock s ON s.id = i.stock_id
             JOIN lab_material m ON m.id = s.material_id
             LEFT JOIN sys_user u ON u.user_id = i.created_by
             WHERE i.status = 'issued' AND i.id > $1
             ORDER BY i.id ASC LIMIT $2",
            &[&after_id, &limit],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "stockId": r.get::<_, i64>(1),
                "code": r.get::<_, String>(2),
                "name": r.get::<_, String>(3),
                "spec": r.get::<_, String>(4),
                "unit": r.get::<_, String>(5),
                "qtyM": r.get::<_, i64>(6),
                "purpose": r.get::<_, String>(7),
                "applicant": r.get::<_, String>(8),
                "warehouse": r.get::<_, String>(9),
                "batch": r.get::<_, String>(10),
                "issuedAt": r.get::<_, String>(11),
            })
        })
        .collect();
    let next_after = items.last().and_then(|v| v["id"].as_i64()).unwrap_or(after_id);
    Ok(ajax_ok(json!({ "items": items, "nextAfterId": next_after })))
}

/// GET /api/lab/integration/v1/inventory & /material-ledger & /datasets/:name
pub async fn integration_inventory(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let business_data = verify_integration_token(&state, &headers).await?;
    if !business_data {
        return Err(AppError::forbidden("该集成接入未开通业务数据读取权限"));
    }
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT s.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                    s.warehouse, COALESCE(s.batch, ''), s.qty_m, s.amount_cents, COALESCE(s.location, '')
             FROM lab_stock s JOIN lab_material m ON m.id = s.material_id
             WHERE s.qty_m > 0 ORDER BY s.id ASC LIMIT 1000",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "stockId": r.get::<_, i64>(0),
                "code": r.get::<_, String>(1),
                "name": r.get::<_, String>(2),
                "spec": r.get::<_, String>(3),
                "unit": r.get::<_, String>(4),
                "warehouse": r.get::<_, String>(5),
                "batch": r.get::<_, String>(6),
                "qtyM": r.get::<_, i64>(7),
                "amountCents": r.get::<_, i64>(8),
                "location": r.get::<_, String>(9),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items })))
}

pub async fn integration_dataset(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    match name.as_str() {
        "material-expenses" => integration_material_expenses(State(state), headers, Query(q)).await,
        "material-outbound" => integration_material_outbound(State(state), headers, Query(q)).await,
        "inventory" | "material-ledger" => integration_inventory(State(state), headers).await,
        _ => Err(AppError::not_found("数据集不存在")),
    }
}

/// GET /api/lab/materials/backup
pub async fn export_backup(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["backup:read", "backup:export"])?;
    let conn = state.db.get().await?;
    let mat_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_material", &[]).await?.get(0);
    let stock_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_stock", &[]).await?.get(0);
    let req_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_request", &[]).await?.get(0);
    let issue_cnt: i64 = conn.query_one_c("SELECT count(*) FROM lab_issue", &[]).await?.get(0);
    drop(conn);
    let payload = json!({
        "version": "2.0.0",
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "counts": {
            "materials": mat_cnt,
            "stocks": stock_cnt,
            "requests": req_cnt,
            "issues": issue_cnt,
        }
    });
    let digest = format!("{:x}", Sha256::digest(payload.to_string().as_bytes()));
    Ok(ajax_ok(json!({ "backup": payload, "sha256": digest })))
}

/// POST /api/lab/materials/backup/preflight
pub async fn backup_preflight(
    State(_state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["backup:restore", "backup:read"])?;
    let valid = body.get("backup").is_some() || body.get("counts").is_some() || body.get("version").is_some();
    if !valid {
        return Err(AppError::bad("备份包格式无效"));
    }
    Ok(ajax_ok(json!({ "ok": true, "compatible": true, "warnings": [] })))
}

/// POST /api/lab/materials/restore
pub async fn restore_backup(
    State(_state): State<AppState>,
    auth: AuthUser,
    Json(_body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    Err(AppError::bad("请通过「导出与备份」页面上传完整 .zip 备份包并执行 /api/lab/materials/backup/restore-zip"))
}

/// Legacy archive sub-endpoints
pub async fn legacy_empty_list(
    State(_state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    Ok(Json(json!({ "items": [], "total": 0 })))
}

pub async fn legacy_detail_empty(
    State(_state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:basic"])?;
    Ok(Json(json!({ "items": [], "tables": [] })))
}

pub async fn legacy_carry_ok(
    State(_state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:read", "materials:request:submit"])?;
    Ok(ajax_ok(json!({ "ok": true, "carried": true })))
}

/// POST /api/lab/materials/catalog/import
pub async fn import_catalog(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let rows = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if rows.is_empty() {
        return Err(AppError::bad("导入明细为空，请通过期初导入或传入 items 数组"));
    }
    let uid = auth.user_id();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let existing_rows = tx.query_c("SELECT lower(code) FROM lab_material", &[]).await?;
    let mut existing: std::collections::HashSet<String> = existing_rows.into_iter().map(|r| r.get(0)).collect();
    let mut codes: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut specs: Vec<String> = Vec::new();
    let mut units: Vec<String> = Vec::new();
    let mut skipped = 0i64;
    for r in rows {
        let code = r.get("code").and_then(|v| v.as_str()).unwrap_or("").trim();
        let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        if code.is_empty() || name.is_empty() {
            skipped += 1;
            continue;
        }
        if !existing.insert(code.to_lowercase()) {
            skipped += 1;
            continue;
        }
        let spec = r.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim();
        let unit = r.get("unit").and_then(|v| v.as_str()).unwrap_or("个").trim();
        codes.push(code.to_string());
        names.push(name.to_string());
        specs.push(spec.to_string());
        units.push(unit.to_string());
    }
    let imported = codes.len() as i64;
    if !codes.is_empty() {
        tx.execute_c(
            "INSERT INTO lab_material(code, name, specification, unit, created_by) \
             SELECT u.code, u.name, u.spec, u.unit, $5 \
             FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[]) AS u(code, name, spec, unit)",
            &[&codes, &names, &specs, &units, &uid],
        )
        .await?;
    }
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "imported": imported, "skipped": skipped })))
}

/// POST /api/lab/users/import
pub async fn import_users(
    State(_state): State<AppState>,
    auth: AuthUser,
    Json(_body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    Err(AppError::bad("批量导入账号功能暂未开放，请在「人员账号」页面逐个新建账号"))
}

/// DELETE /api/lab/audit/:id
pub async fn delete_audit_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM lab_audit_event WHERE id = $1", &[&id])
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/files
pub async fn list_files(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["files:read", "materials:read", "materials:basic"])?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, name, mime_type, COALESCE(size_bytes, octet_length(content))::bigint, created_at::text
             FROM lab_material_attachment WHERE active = true ORDER BY id DESC LIMIT 100",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "name": r.get::<_, String>(1),
                "mimeType": r.get::<_, String>(2),
                "size": r.get::<_, i64>(3),
                "createdAt": r.get::<_, String>(4),
            })
        })
        .collect();
    Ok(ajax_ok(json!({ "items": items })))
}

const OPENING_TEMPLATE_HEAD: [&str; 8] = [
    "物资名称", "规格", "单位", "实盘数量", "分类", "厂家", "区域", "存放位置",
];

const OPENING_HEAD: [&str; 20] = [
    "物资名称", "规格", "单位", "实盘数量",
    "物资分类", "管理方式", "厂家", "区域", "仓库", "存放位置",
    "批号", "有效期", "总金额（元）", "零金额原因", "库存备注",
    "CAS号", "纯度／浓度", "储存条件", "SDS链接", "物资备注",
];

fn add_opening_tips_sheet(wb: &mut Workbook) {
    let info = wb.add_worksheet();
    let _ = info.set_name("填写说明");
    let tips = [
        "必填「物资名称」「单位」「实盘数量」。规格和厂家可按实物填写或留空。",
        "「分类」用于区分试剂、耗材、办公、劳保等：填「试剂」默认归入试剂库，填「耗材」自动归入耗材库，填「办公」「劳保」或所属台账为办公劳保的分类自动归入办公库；也可在「仓库」列显式填写默认仓库/试剂库/耗材库/办公库/备用库。系统不存在该分类时入库自动创建。",
        "按「物资名称 + 规格 + 单位」匹配已有档案；整单入库时为新增物资自动建档并关联所填分类。",
        "区域留空时使用默认区域；不同厂家或分放不同位置时可分别填写一行或补充「批号」列。",
        "存放位置可填「试剂柜 A / 第二层」或「西侧试剂柜」，入库时自动复用或创建库位。",
        "默认金额待补，也可按需补充「批号」「有效期」「总金额（元）」「管理方式」等选填列（或直接导入导出的 20 列清单）。",
        "Excel 导入保存为草稿，核对后点「整单入库」。同一单据重复上传同一文件时只导入一次。",
    ];
    for (i, tip) in tips.iter().enumerate() {
        let _ = info.write_string(i as u32, 0, *tip);
    }
    let _ = info.set_column_width(0, 115.0);
}

fn prepare_opening_sheet_with_headers<'a>(wb: &'a mut Workbook, headers: &[&str]) -> &'a mut rust_xlsxwriter::Worksheet {
    let ws = wb.add_worksheet();
    let _ = ws.set_name("期初补录明细");
    let header_fmt = rust_xlsxwriter::Format::new()
        .set_bold()
        .set_font_color(rust_xlsxwriter::Color::White)
        .set_background_color(rust_xlsxwriter::Color::RGB(0x000080));
    for (c, h) in headers.iter().enumerate() {
        let _ = ws.write_string_with_format(0, c as u16, *h, &header_fmt);
        let width = if matches!(*h, "物资名称" | "规格" | "厂家" | "区域" | "存放位置" | "库存备注" | "储存条件" | "SDS链接" | "物资备注") {
            24.0
        } else {
            14.0
        };
        let _ = ws.set_column_width(c as u16, width);
    }
    let _ = ws.set_freeze_panes(1, 0);
    ws
}

fn prepare_opening_sheet(wb: &mut Workbook) -> &mut rust_xlsxwriter::Worksheet {
    prepare_opening_sheet_with_headers(wb, &OPENING_HEAD)
}

fn warehouse_label(code: &str) -> &str {
    crate::handlers::materials::dict::warehouse_name(code)
}

/// GET /api/lab/materials/openings/template.xlsx (cached in OnceLock<Bytes>)
pub async fn openings_template_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust", "materials:read"])?;
    let bytes = if let Some(b) = state.read_cache.openings_template_xlsx.get() {
        b.clone()
    } else {
        let raw = tokio::task::spawn_blocking(|| -> Result<Vec<u8>, AppError> {
            let mut wb = Workbook::new();
            let _ = prepare_opening_sheet_with_headers(&mut wb, &OPENING_TEMPLATE_HEAD);
            add_opening_tips_sheet(&mut wb);
            wb.save_to_buffer().map_err(|e| AppError::internal(format!("生成模板失败: {e}")))
        })
        .await
        .map_err(AppError::internal)??;
        let b = Bytes::from(raw);
        let _ = state.read_cache.openings_template_xlsx.set(b.clone());
        b
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"opening-template.xlsx\""),
        ],
        bytes,
    ))
}

struct OpeningExportRow {
    name: String,
    spec: String,
    unit: String,
    qty_m: i64,
    cat_name: String,
    tracking_mode: String,
    manufacturer: String,
    region_name: String,
    warehouse: String,
    location: String,
    batch: String,
    expiry: String,
    amount_cents: i64,
    zero_reason: String,
    note: String,
    cas_number: String,
    purity: String,
    storage_conditions: String,
    sds_url: String,
    remark: String,
}

/// GET /api/lab/materials/openings/:id/export.xlsx
pub async fn export_opening_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(opening_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust", "materials:read"])?;
    // Fetch rows and immediately release DB connection before spawn_blocking Excel build
    let rows_data: Vec<OpeningExportRow> = {
        let conn = state.db.get().await?;
        let rows = conn
            .query_c(
                "SELECT m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), oi.qty_m,
                        COALESCE(c.name, ''), m.tracking_mode, COALESCE(oi.manufacturer, ''), COALESCE(r.name, ''),
                        oi.warehouse, COALESCE(oi.location, ''), COALESCE(oi.batch, ''),
                        COALESCE(to_char(oi.expiry_date, 'YYYY-MM-DD'), ''), oi.amount_cents,
                        COALESCE(oi.zero_amount_reason, ''), COALESCE(oi.note, ''),
                        COALESCE(m.cas_number, ''), COALESCE(m.purity, ''), COALESCE(m.storage_conditions, ''),
                        COALESCE(m.sds_url, ''), COALESCE(m.remark, '')
                 FROM lab_opening_item oi
                 JOIN lab_material m ON m.id = oi.catalog_id
                 LEFT JOIN lab_material_category c ON c.id = m.category_id
                 LEFT JOIN lab_material_region r ON r.id = oi.region_id
                 WHERE oi.opening_id = $1 ORDER BY oi.id ASC",
                &[&opening_id],
            )
            .await?;
        rows.into_iter()
            .map(|r| OpeningExportRow {
                name: r.get(0),
                spec: r.get(1),
                unit: r.get(2),
                qty_m: r.get(3),
                cat_name: r.get(4),
                tracking_mode: r.get(5),
                manufacturer: r.get(6),
                region_name: r.get(7),
                warehouse: r.get(8),
                location: r.get(9),
                batch: r.get(10),
                expiry: r.get(11),
                amount_cents: r.get(12),
                zero_reason: r.get(13),
                note: r.get(14),
                cas_number: r.get(15),
                purity: r.get(16),
                storage_conditions: r.get(17),
                sds_url: r.get(18),
                remark: r.get(19),
            })
            .collect()
    };

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let mut wb = Workbook::new();
        {
            let ws = prepare_opening_sheet(&mut wb);
            for (idx, r) in rows_data.iter().enumerate() {
                let row_idx = (idx + 1) as u32;
                let tracking = if r.tracking_mode == "unit" { "逐件" } else { "数量" };
                let _ = ws.write_string(row_idx, 0, &r.name);
                let _ = ws.write_string(row_idx, 1, &r.spec);
                let _ = ws.write_string(row_idx, 2, &r.unit);
                let _ = ws.write_number(row_idx, 3, r.qty_m as f64 / 1000.0);
                let _ = ws.write_string(row_idx, 4, &r.cat_name);
                let _ = ws.write_string(row_idx, 5, tracking);
                let _ = ws.write_string(row_idx, 6, &r.manufacturer);
                let _ = ws.write_string(row_idx, 7, &r.region_name);
                let _ = ws.write_string(row_idx, 8, warehouse_label(&r.warehouse));
                let _ = ws.write_string(row_idx, 9, &r.location);
                let _ = ws.write_string(row_idx, 10, &r.batch);
                let _ = ws.write_string(row_idx, 11, &r.expiry);
                let _ = ws.write_number(row_idx, 12, r.amount_cents as f64 / 100.0);
                let _ = ws.write_string(row_idx, 13, &r.zero_reason);
                let _ = ws.write_string(row_idx, 14, &r.note);
                let _ = ws.write_string(row_idx, 15, &r.cas_number);
                let _ = ws.write_string(row_idx, 16, &r.purity);
                let _ = ws.write_string(row_idx, 17, &r.storage_conditions);
                let _ = ws.write_string(row_idx, 18, &r.sds_url);
                let _ = ws.write_string(row_idx, 19, &r.remark);
            }
        }
        add_opening_tips_sheet(&mut wb);
        wb.save_to_buffer().map_err(|e| AppError::internal(format!("导出期初表失败: {e}")))
    })
    .await
    .map_err(AppError::internal)??;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"opening-export.xlsx\""),
        ],
        bytes,
    ))
}
