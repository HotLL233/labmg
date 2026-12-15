use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

pub async fn export_stock_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<impl IntoResponse, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有导出物资报表权限"));
    }
    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let show_amount = auth.has_permi("materials:amount:read");

    let rows_data = state
        .db
        .run(move |conn| {
            let rows = conn.query(
                "SELECT m.code, m.name, m.specification, m.unit, s.warehouse, COALESCE(g.name,''), \
                 s.batch, COALESCE(s.expiry_date::text,''), s.qty_m, s.amount_cents, s.location \
                 FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 WHERE ($1 = '' OR s.warehouse = $1) \
                 ORDER BY s.warehouse, m.code, s.id",
                &[&warehouse],
            )?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    (
                        r.get::<_, String>(0),
                        r.get::<_, String>(1),
                        r.get::<_, String>(2),
                        r.get::<_, String>(3),
                        r.get::<_, String>(4),
                        r.get::<_, String>(5),
                        r.get::<_, String>(6),
                        r.get::<_, String>(7),
                        r.get::<_, i64>(8),
                        r.get::<_, i64>(9),
                        r.get::<_, String>(10),
                    )
                })
                .collect::<Vec<_>>())
        })
        .await?;

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let mut wb = Workbook::new();
        let sheet = wb.add_worksheet();
        sheet.set_name("库存台账").map_err(AppError::internal)?;
        let header_fmt = Format::new().set_bold();

        let mut headers = vec![
            "物资编码", "物资名称", "规格型号", "单位", "仓库", "区域", "批号", "有效期", "现存数量", "库位",
        ];
        if show_amount {
            headers.push("金额（元）");
        }
        for (col, title) in headers.iter().enumerate() {
            sheet
                .write_string_with_format(0, col as u16, *title, &header_fmt)
                .map_err(AppError::internal)?;
        }

        for (idx, r) in rows_data.into_iter().enumerate() {
            let row_idx = (idx + 1) as u32;
            sheet.write_string(row_idx, 0, &r.0).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 1, &r.1).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 2, &r.2).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 3, &r.3).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 4, &r.4).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 5, &r.5).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 6, &r.6).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 7, &r.7).map_err(AppError::internal)?;
            sheet.write_number(row_idx, 8, (r.8 as f64) / 1000.0).map_err(AppError::internal)?;
            sheet.write_string(row_idx, 9, &r.10).map_err(AppError::internal)?;
            if show_amount {
                sheet.write_number(row_idx, 10, (r.9 as f64) / 100.0).map_err(AppError::internal)?;
            }
        }
        wb.save_to_buffer().map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)??;

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-materials-export.xlsx\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    ))
}

pub async fn integration_manifest() -> Json<Value> {
    ajax_ok(json!({
        "appId": "labos-wz",
        "name": "LabOS 物资管理",
        "apiVersion": 1,
        "roles": ["admin", "LAB_MANAGER", "MATERIAL", "common", "INVENTORY_VIEWER"],
        "inventoryPath": "/api/lab/integration/v1/inventory",
        "materialExpensesPath": "/api/lab/integration/v1/material-expenses",
        "materialOutboundPath": "/api/lab/integration/v1/material-outbound",
        "materialLedgerPath": "/api/lab/integration/v1/material-ledger",
        "datasets": ["material-ledger", "material-expenses", "material-outbound"],
    }))
}

pub async fn list_connections(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let items: Vec<Value> = state
        .db
        .run(|conn| {
            let rows = conn.query(
                "SELECT id, name, enabled, version, COALESCE(business_data, false) FROM lab_material_integration ORDER BY id",
                &[],
            )?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get::<_, i64>(0).to_string(),
                        "name": r.get::<_, String>(1),
                        "enabled": r.get::<_, bool>(2),
                        "version": r.get::<_, i64>(3),
                        "businessData": r.get::<_, bool>(4),
                    })
                })
                .collect())
        })
        .await?;
    Ok(ajax_ok(json!({
        "items": items,
        "manifestPath": "/api/lab/integration/v1/manifest",
        "datasetPath": "/api/lab/integration/v1/material-expenses",
    })))
}

pub async fn create_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 80)
        .ok_or_else(|| AppError::bad("接入名称不能为空"))?
        .to_string();
    let enabled = body.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    let business_data = body.get("businessData").and_then(|v| v.as_bool()).unwrap_or(false);
    let raw_token = format!("labos_{}", Uuid::new_v4().simple());
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            use sha2::{Digest, Sha256};
            let mut hasher = Sha256::new();
            hasher.update(raw_token.as_bytes());
            let hash_hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_material_integration(name, sha256, enabled, business_data) \
                     VALUES($1, $2, $3, $4) RETURNING id",
                    &[&name, &hash_hex, &enabled, &business_data],
                )?
                .get(0);
            Ok(json!({
                "connection": {
                    "id": id.to_string(),
                    "name": name,
                    "enabled": enabled,
                    "version": 1,
                    "businessData": business_data,
                },
                "token": raw_token,
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn delete_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    state
        .db
        .run(move |conn| {
            conn.execute("DELETE FROM lab_material_integration WHERE id = $1", &[&id])?;
            Ok(())
        })
        .await?;
    Ok(ajax_ok(json!({ "deleted": true })))
}
