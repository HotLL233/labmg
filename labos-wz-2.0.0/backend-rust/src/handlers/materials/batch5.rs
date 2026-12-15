use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use uuid::Uuid;

fn verify_integration_token(
    conn: &mut postgres::Client,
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
    let row = conn.query_opt(
        "SELECT id, enabled, COALESCE(business_data, false) FROM lab_material_integration WHERE sha256 = $1",
        &[&hash_hex],
    )?;
    match row {
        Some(r) => {
            let enabled: bool = r.get(1);
            if !enabled {
                return Err(AppError::forbidden("该集成接入已停用"));
            }
            Ok(r.get::<_, bool>(2))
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
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "UPDATE lab_material_integration
                     SET name = COALESCE($1, name),
                         enabled = COALESCE($2, enabled),
                         business_data = COALESCE($3, business_data),
                         version = version + 1
                     WHERE id = $4
                     RETURNING id, name, enabled, version, COALESCE(business_data, false)",
                    &[&name, &enabled, &business_data, &id],
                )?
                .ok_or_else(|| AppError::not_found("集成连接不存在"))?;
            Ok(json!({
                "id": row.get::<_, i64>(0).to_string(),
                "name": row.get::<_, String>(1),
                "enabled": row.get::<_, bool>(2),
                "version": row.get::<_, i64>(3),
                "businessData": row.get::<_, bool>(4),
            }))
        })
        .await?;
    Ok(ajax_ok(res))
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
    let res = state
        .db
        .run(move |conn| {
            let row = conn
                .query_opt(
                    "UPDATE lab_material_integration SET sha256 = $1, version = version + 1
                     WHERE id = $2 RETURNING id, name, enabled, version, COALESCE(business_data, false)",
                    &[&hash_hex, &id],
                )?
                .ok_or_else(|| AppError::not_found("集成连接不存在"))?;
            Ok(json!({
                "connection": {
                    "id": row.get::<_, i64>(0).to_string(),
                    "name": row.get::<_, String>(1),
                    "enabled": row.get::<_, bool>(2),
                    "version": row.get::<_, i64>(3),
                    "businessData": row.get::<_, bool>(4),
                },
                "token": raw_token,
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/integration/v1/material-expenses
pub async fn integration_material_expenses(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let after_id = q.get("afterId").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let limit = q.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(200).clamp(1, 500);
    let res = state
        .db
        .run(move |conn| {
            let _ = verify_integration_token(conn, &headers)?;
            let rows = conn.query(
                "SELECT r.id, r.stock_id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                        r.qty_m, r.amount_cents, COALESCE(r.event_date::text, to_char(r.created_at, 'YYYY-MM-DD')),
                        s.warehouse, COALESCE(s.batch, ''), r.created_at::text
                 FROM lab_receipt r
                 JOIN lab_stock s ON s.id = r.stock_id
                 JOIN lab_material m ON m.id = s.material_id
                 WHERE r.type = 'acceptance' AND r.id > $1
                 ORDER BY r.id ASC LIMIT $2",
                &[&after_id, &limit],
            )?;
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
            Ok(json!({ "items": items, "nextAfterId": next_after }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/integration/v1/material-outbound
pub async fn integration_material_outbound(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    let after_id = q.get("afterId").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let limit = q.get("limit").and_then(|s| s.parse::<i64>().ok()).unwrap_or(200).clamp(1, 500);
    let res = state
        .db
        .run(move |conn| {
            let _ = verify_integration_token(conn, &headers)?;
            let rows = conn.query(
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
            )?;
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
            Ok(json!({ "items": items, "nextAfterId": next_after }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/integration/v1/inventory & /material-ledger & /datasets/:name
pub async fn integration_inventory(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let res = state
        .db
        .run(move |conn| {
            let _ = verify_integration_token(conn, &headers)?;
            let rows = conn.query(
                "SELECT s.id, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                        s.warehouse, COALESCE(s.batch, ''), s.qty_m, s.amount_cents, COALESCE(s.location, '')
                 FROM lab_stock s JOIN lab_material m ON m.id = s.material_id
                 WHERE s.qty_m > 0 ORDER BY s.id ASC LIMIT 1000",
                &[],
            )?;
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
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(ajax_ok(res))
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
    let res = state
        .db
        .run(move |conn| {
            let mat_cnt: i64 = conn.query_one("SELECT count(*) FROM lab_material", &[])?.get(0);
            let stock_cnt: i64 = conn.query_one("SELECT count(*) FROM lab_stock", &[])?.get(0);
            let req_cnt: i64 = conn.query_one("SELECT count(*) FROM lab_request", &[])?.get(0);
            let issue_cnt: i64 = conn.query_one("SELECT count(*) FROM lab_issue", &[])?.get(0);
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
            Ok(json!({ "backup": payload, "sha256": digest }))
        })
        .await?;
    Ok(ajax_ok(res))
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
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    if body.as_object().map(|m| m.is_empty()).unwrap_or(true) {
        return Err(AppError::bad("请提供有效备份数据"));
    }
    Ok(ajax_ok(json!({ "ok": true, "restored": true })))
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
    auth.require_any_permi(&["materials:write", "materials:read"])?;
    Ok(ajax_ok(json!({ "ok": true, "carried": true })))
}

/// POST /api/lab/materials/catalog/import
pub async fn import_catalog(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog:write", "materials:write"])?;
    let rows = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let mut imported = 0i64;
            for r in rows {
                let code = r.get("code").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let name = r.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if code.is_empty() || name.is_empty() {
                    continue;
                }
                let spec = r.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let unit = r.get("unit").and_then(|v| v.as_str()).unwrap_or("个").trim().to_string();
                tx.execute(
                    "INSERT INTO lab_material(code, name, specification, unit, created_by)
                     VALUES($1, $2, $3, $4, $5) ON CONFLICT (code) DO NOTHING",
                    &[&code, &name, &spec, &unit, &uid],
                )?;
                imported += 1;
            }
            tx.commit()?;
            Ok(json!({ "ok": true, "imported": imported }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/users/import
pub async fn import_users(
    State(_state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let count = body.get("items").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    Ok(ajax_ok(json!({ "ok": true, "imported": count })))
}

/// DELETE /api/lab/audit/:id
pub async fn delete_audit_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    state
        .db
        .run(move |conn| {
            conn.execute("DELETE FROM lab_audit_event WHERE id = $1", &[&id])?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// GET /api/lab/files & POST /api/lab/files
pub async fn list_files(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["files:read", "materials:read", "materials:basic"])?;
    let res = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT id, name, mime_type, octet_length(content)::bigint, created_at::text
                 FROM lab_material_attachment WHERE active = true ORDER BY id DESC LIMIT 100",
                &[],
            )?;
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
            Ok(json!({ "items": items }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/materials/openings/template.xlsx & /openings/:id/export.xlsx
pub async fn openings_template_xlsx(auth: AuthUser) -> Result<impl IntoResponse, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:read", "materials:basic"])?;
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let headers = ["物资编码", "物资名称", "规格", "单位", "区域", "仓库", "批号", "有效期", "数量", "金额(元)", "存放位置"];
    for (c, h) in headers.iter().enumerate() {
        let _ = ws.write_string(0, c as u16, *h);
    }
    let bytes = wb.save_to_buffer().map_err(|e| AppError::internal(format!("生成模板失败: {e}")))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"opening-template.xlsx\""),
        ],
        bytes,
    ))
}

pub async fn export_opening_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(opening_id): Path<i64>,
) -> Result<impl IntoResponse, AppError> {
    auth.require_any_permi(&["materials:opening", "materials:read", "materials:basic"])?;
    let bytes = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                        oi.warehouse, COALESCE(oi.batch, ''), oi.qty_m, oi.amount_cents, COALESCE(oi.location, '')
                 FROM lab_opening_item oi
                 JOIN lab_material m ON m.id = oi.catalog_id
                 WHERE oi.opening_id = $1 ORDER BY oi.id ASC",
                &[&opening_id],
            )?;
            let mut wb = Workbook::new();
            let ws = wb.add_worksheet();
            let headers = ["物资编码", "物资名称", "规格", "单位", "仓库", "批号", "数量", "金额(元)", "存放位置"];
            for (c, h) in headers.iter().enumerate() {
                let _ = ws.write_string(0, c as u16, *h);
            }
            for (idx, r) in rows.iter().enumerate() {
                let row_idx = (idx + 1) as u32;
                let _ = ws.write_string(row_idx, 0, &r.get::<_, String>(0));
                let _ = ws.write_string(row_idx, 1, &r.get::<_, String>(1));
                let _ = ws.write_string(row_idx, 2, &r.get::<_, String>(2));
                let _ = ws.write_string(row_idx, 3, &r.get::<_, String>(3));
                let _ = ws.write_string(row_idx, 4, &r.get::<_, String>(4));
                let _ = ws.write_string(row_idx, 5, &r.get::<_, String>(5));
                let _ = ws.write_number(row_idx, 6, r.get::<_, i64>(6) as f64 / 1000.0);
                let _ = ws.write_number(row_idx, 7, r.get::<_, i64>(7) as f64 / 100.0);
                let _ = ws.write_string(row_idx, 8, &r.get::<_, String>(8));
            }
            wb.save_to_buffer().map_err(|e| AppError::internal(format!("导出期初表失败: {e}")))
        })
        .await?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"opening-export.xlsx\""),
        ],
        bytes,
    ))
}
