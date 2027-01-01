use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::require_positive_id;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use calamine::{open_workbook_auto_from_rs, DataType as Data, Reader};
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

fn cell_text(c: &Data) -> String {
    match c {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if (f.fract()).abs() < 1e-9 {
                format!("{}", *f as i64)
            } else {
                let s = format!("{:.6}", f);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
            .and_then(|d| d.checked_add_signed(chrono::Duration::days(*dt as i64)))
            .map(|d| d.to_string())
            .unwrap_or_default(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.trim().to_string(),
        Data::Duration(_) | Data::Error(_) => String::new(),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

fn decode_b64_payload(body: &Value) -> Result<Vec<u8>, AppError> {
    let raw = body
        .get("content")
        .or_else(|| body.get("data"))
        .or_else(|| body.get("base64"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("请选择要导入的文件"))?;
    let clean = raw.split_once(',').map(|(_, rhs)| rhs).unwrap_or(raw);
    B64.decode(clean).map_err(|_| AppError::bad("文件内容编码无效"))
}

fn scale_decimal(raw: &str, scale: i32, allow_zero: bool) -> Result<i64, AppError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(AppError::bad("数值不能为空"));
    }
    let val: f64 = s.parse().map_err(|_| AppError::bad("数值格式无效"))?;
    let factor = 10f64.powi(scale);
    let scaled = (val * factor).round() as i64;
    if (!allow_zero && scaled <= 0) || (allow_zero && scaled < 0) {
        return Err(AppError::bad(if allow_zero { "数值不能为负" } else { "数值必须大于 0" }));
    }
    Ok(scaled)
}

fn resolve_warehouse_code(raw: &str) -> Result<String, AppError> {
    let w = raw.trim();
    if w.is_empty() {
        return Ok("MAIN".to_string());
    }
    match w.to_ascii_uppercase().as_str() {
        "MAIN" | "默认仓库" | "主仓" | "总库" => Ok("MAIN".to_string()),
        "REAGENT" | "试剂库" => Ok("REAGENT".to_string()),
        "CONSUMABLE" | "耗材库" => Ok("CONSUMABLE".to_string()),
        "OFFICE" | "办公库" | "办公劳保库" | "劳保库" => Ok("OFFICE".to_string()),
        "SPARE" | "备用库" => Ok("SPARE".to_string()),
        _ => Err(AppError::bad("仓库不存在，请填写默认仓库/试剂库/耗材库/办公库/备用库或留空")),
    }
}

fn alias_column(label: &str) -> &str {
    match label {
        "规格型号" => "规格",
        "数量" => "实盘数量",
        "分类" => "物资分类",
        "生产厂家" => "厂家",
        "归属区域" => "区域",
        "仓库编码" => "仓库",
        "位置" | "库位" => "存放位置",
        "总金额" | "含税总金额（元）" | "金额(元)" | "金额（元）" => "总金额（元）",
        "备注" | "批次备注" => "库存备注",
        "CAS" | "CAS 号" => "CAS号",
        "纯度/浓度" | "纯度 / 浓度" | "纯度" => "纯度／浓度",
        "SDS" | "SDS 链接" => "SDS链接",
        other => other,
    }
}

/// POST /api/lab/materials/openings
pub async fn create_opening(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if title.is_empty() {
        return Err(AppError::bad("请填写期初或补录标题"));
    }
    let kind = body.get("kind").and_then(|v| v.as_str()).unwrap_or("opening").trim().to_string();
    let note = body
        .get("description")
        .or_else(|| body.get("note"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let event_date = body
        .get("eventDate")
        .or_else(|| body.get("date"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let uid = auth.user_id();

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let seq: i64 = tx.query_one("SELECT nextval('lab_opening_id_seq')", &[])?.get(0);
            let no = format!("QC-{}-{:06}", chrono::Local::now().format("%Y%m%d"), seq);
            let row = tx.query_one(
                "INSERT INTO lab_opening(id, no, kind, title, description, event_date, status, created_by, version)
                 VALUES($1, $2, $3, $4, $5, COALESCE(NULLIF($6::text, '')::date, CURRENT_DATE), 'draft', $7, 1)
                 RETURNING id, no, version",
                &[&seq, &no, &kind, &title, &note, &event_date, &uid],
            )?;
            tx.commit()?;
            Ok(json!({
                "id": row.get::<_, i64>(0),
                "no": row.get::<_, String>(1),
                "version": row.get::<_, i32>(2),
                "status": "draft"
            }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// PATCH /api/lab/materials/openings/:id
pub async fn update_opening_header(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let id = require_positive_id(&id_raw, "openingId")?;
    let title = body.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let note = body
        .get("description")
        .or_else(|| body.get("note"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string());
    let event_date = body
        .get("eventDate")
        .or_else(|| body.get("date"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可修改表头"));
            }
            let version: i32 = tx
                .query_one(
                    "UPDATE lab_opening
                     SET title = COALESCE(NULLIF($2, ''), title),
                         description = COALESCE($3, description),
                         event_date = COALESCE(NULLIF($4::text, '')::date, event_date),
                         version = version + 1
                     WHERE id = $1
                     RETURNING version",
                    &[&id, &title.unwrap_or_default(), &note, &event_date],
                )?
                .get(0);
            tx.commit()?;
            Ok(json!({ "ok": true, "id": id, "version": version }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// DELETE /api/lab/materials/openings/:id
pub async fn delete_opening_draft(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let id = require_positive_id(&id_raw, "openingId")?;
    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可删除"));
            }
            tx.execute("DELETE FROM lab_opening_item WHERE opening_id = $1", &[&id])?;
            tx.execute("DELETE FROM lab_opening_import WHERE opening_id = $1", &[&id])?;
            tx.execute("DELETE FROM lab_opening WHERE id = $1", &[&id])?;
            tx.commit()?;
            Ok(json!({ "ok": true, "deleted": id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/openings/:id/import
pub async fn import_opening_rows(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let opening_id = require_positive_id(&id_raw, "openingId")?;
    let bytes = decode_b64_payload(&body)?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err(AppError::bad("导入文件不能超过 32 MiB"));
    }
    let digest = sha256_hex(&bytes);
    let uid = auth.user_id();

    let parsed = tokio::task::spawn_blocking(move || -> Result<Vec<HashMap<String, String>>, AppError> {
        let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes))
            .map_err(|_| AppError::bad("无法读取 .xlsx 工作簿"))?;
        let sheets = wb.sheet_names().to_vec();
        if sheets.is_empty() {
            return Err(AppError::bad("工作簿为空"));
        }
        let range = wb
            .worksheet_range(&sheets[0])
            .map_err(|_| AppError::bad("无法读取工作表"))?;
        if range.height() > 5001 {
            return Err(AppError::bad("最多导入 5000 行"));
        }
        let mut rows_iter = range.rows();
        let header_row = rows_iter.next().ok_or_else(|| AppError::bad("缺少期初清单表头"))?;
        let mut cols: HashMap<String, usize> = HashMap::new();
        let allowed: HashSet<&str> = [
            "物资名称", "规格", "单位", "实盘数量", "物资分类", "管理方式", "厂家", "区域",
            "仓库", "存放位置", "批号", "有效期", "总金额（元）", "零金额原因", "库存备注",
            "CAS号", "纯度／浓度", "储存条件", "SDS链接", "物资备注", "物资编码",
        ]
        .into_iter()
        .collect();
        for (idx, cell) in header_row.iter().enumerate() {
            let lbl = cell_text(cell);
            if lbl.is_empty() {
                continue;
            }
            let norm = alias_column(&lbl).to_string();
            if !allowed.contains(norm.as_str()) {
                return Err(AppError::bad(format!("期初清单包含未知列「{}」，请使用期初模板", lbl)));
            }
            if cols.insert(norm.clone(), idx).is_some() {
                return Err(AppError::bad(format!("期初清单列重复「{}」", lbl)));
            }
        }
        if cols.contains_key("物资编码") {
            if !cols.contains_key("实盘数量") || cols.contains_key("物资名称") {
                return Err(AppError::bad("旧版编码模板须有物资编码和数量；按名称导入请使用新模板"));
            }
        } else if !cols.contains_key("物资名称") || !cols.contains_key("单位") || !cols.contains_key("实盘数量") {
            return Err(AppError::bad("期初清单须包含物资名称、单位和实盘数量列"));
        }

        let mut items = Vec::new();
        for row in rows_iter {
            let mut has_data = false;
            for c in row {
                if !cell_text(c).is_empty() {
                    has_data = true;
                    break;
                }
            }
            if !has_data {
                continue;
            }
            let mut map = HashMap::new();
            for (name, idx) in &cols {
                let val = row.get(*idx).map(cell_text).unwrap_or_default();
                map.insert(name.clone(), val);
            }
            items.push(map);
        }
        if items.is_empty() {
            return Err(AppError::bad("工作簿没有明细"));
        }
        Ok(items)
    })
    .await
    .map_err(|_| AppError::internal("解析工作簿失败"))??;

    let res = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            let status: String = tx
                .query_opt("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])?
                .ok_or_else(|| AppError::not_found("期初单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可导入明细"));
            }
            let exists = tx.query_opt(
                "SELECT opening_id FROM lab_opening_import WHERE opening_id = $1 AND sha256 = $2",
                &[&opening_id, &digest],
            )?;
            if exists.is_some() {
                tx.commit()?;
                return Ok(json!({ "created": 0, "skipped": true, "sha256": digest }));
            }

            let default_region_id: i64 = tx
                .query_opt("SELECT id FROM lab_material_region WHERE active ORDER BY id LIMIT 1", &[])?
                .map(|r| r.get(0))
                .ok_or_else(|| AppError::bad("系统尚未配置可用区域"))?;
            let default_category_id: i64 = tx
                .query_opt("SELECT id FROM lab_material_category WHERE active ORDER BY id LIMIT 1", &[])?
                .map(|r| r.get(0))
                .unwrap_or(1);

            let mut created = 0usize;
            for values in &parsed {
                let qty_m = scale_decimal(values.get("实盘数量").map(String::as_str).unwrap_or(""), 3, false)?;
                let cat_name = values.get("物资分类").map(|s| s.trim()).unwrap_or("");
                let raw_wh = values.get("仓库").map(|s| s.trim()).unwrap_or("");
                let resolved_cat: Option<(i64, String)> = if cat_name.is_empty() {
                    None
                } else if let Some(c) = tx.query_opt(
                    "SELECT id, COALESCE(ledger_type, 'reagent_consumable'), active FROM lab_material_category WHERE lower(name) = lower($1) ORDER BY active DESC, id LIMIT 1",
                    &[&cat_name],
                )? {
                    let active: bool = c.get(2);
                    if !active {
                        return Err(AppError::bad(format!("物资分类「{cat_name}」已停用，请先启用或改用启用中的分类")));
                    }
                    Some((c.get(0), c.get(1)))
                } else {
                    let lt = if cat_name.contains("办公") || cat_name.contains("劳保") {
                        "office"
                    } else {
                        "reagent_consumable"
                    };
                    let new_id: i64 = tx
                        .query_one(
                            "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) VALUES($1, 'general', $2, true, $3) RETURNING id",
                            &[&cat_name, &lt, &uid],
                        )?
                        .get(0);
                    Some((new_id, lt.to_string()))
                };
                let effective_ledger = resolved_cat
                    .as_ref()
                    .map(|(_, lt)| lt.as_str())
                    .unwrap_or("reagent_consumable");
                let warehouse = if raw_wh.is_empty() {
                    if effective_ledger == "office" {
                        "OFFICE".to_string()
                    } else if cat_name.contains("耗材") {
                        "CONSUMABLE".to_string()
                    } else if cat_name.contains("试剂") {
                        "REAGENT".to_string()
                    } else if cat_name.contains("备用") {
                        "SPARE".to_string()
                    } else {
                        "MAIN".to_string()
                    }
                } else {
                    resolve_warehouse_code(raw_wh)?
                };
                let amount_str = values.get("总金额（元）").map(String::as_str).unwrap_or("").trim();
                let amount_cents = if amount_str.is_empty() || amount_str == "待补" || amount_str == "金额待补" {
                    0i64
                } else {
                    scale_decimal(amount_str, 2, true)?
                };
                let zero_reason = values.get("零金额原因").cloned().unwrap_or_default();
                let batch = values.get("批号").cloned().unwrap_or_default();
                let expiry = values
                    .get("有效期")
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let location = values.get("存放位置").cloned().unwrap_or_default();
                let manufacturer = values.get("厂家").cloned().unwrap_or_default();
                let note = values.get("库存备注").cloned().unwrap_or_default();

                let region_name = values.get("区域").map(|s| s.trim()).unwrap_or("");
                let region_id = if region_name.is_empty() {
                    default_region_id
                } else if let Some(r) = tx.query_opt(
                    "SELECT id, active FROM lab_material_region WHERE lower(name) = lower($1) ORDER BY active DESC, id LIMIT 1",
                    &[&region_name],
                )? {
                    let active: bool = r.get(1);
                    if !active {
                        return Err(AppError::bad(format!("区域「{region_name}」已停用，请先启用或改用启用中的区域")));
                    }
                    r.get(0)
                } else {
                    tx.query_one(
                        "INSERT INTO lab_material_region(name, active, created_by) VALUES($1, true, $2) RETURNING id",
                        &[&region_name, &uid],
                    )?
                    .get(0)
                };

                let catalog_id: i64 = if let Some(code) = values.get("物资编码") {
                    tx.query_opt("SELECT id FROM lab_material WHERE lower(code) = lower($1) AND active", &[&code])?
                        .ok_or_else(|| AppError::bad(format!("旧版清单中的物资编码「{}」不存在或已停用", code)))?
                        .get(0)
                } else {
                    let name = values.get("物资名称").map(|s| s.trim()).unwrap_or("");
                    let unit = values.get("单位").map(|s| s.trim()).unwrap_or("");
                    let spec = values.get("规格").map(|s| s.trim()).unwrap_or("");
                    if name.is_empty() || unit.is_empty() {
                        return Err(AppError::bad("物资名称和单位必填"));
                    }
                    if let Some(m) = tx.query_opt(
                        "SELECT id, category_id FROM lab_material WHERE lower(name) = lower($1) AND lower(specification) = lower($2) AND lower(unit) = lower($3) LIMIT 1",
                        &[&name, &spec, &unit],
                    )? {
                        let mat_id: i64 = m.get(0);
                        let cur_cat_id: i64 = m.get(1);
                        if let Some((target_cat_id, _)) = resolved_cat.as_ref() {
                            if *target_cat_id != cur_cat_id {
                                tx.execute(
                                    "UPDATE lab_material SET category_id = $1 WHERE id = $2",
                                    &[target_cat_id, &mat_id],
                                )?;
                            }
                        }
                        mat_id
                    } else {
                        let cat_id = resolved_cat
                            .as_ref()
                            .map(|(id, _)| *id)
                            .unwrap_or(default_category_id);
                        let tracking = match values.get("管理方式").map(|s| s.trim()).unwrap_or("") {
                            "逐件" | "逐件管理" => "unit",
                            _ => "quantity",
                        };
                        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                        let code = crate::handlers::materials::next_number(&mut tx, "catalog", &today)?;
                        let cas = values.get("CAS号").cloned().unwrap_or_default();
                        let purity = values.get("纯度／浓度").cloned().unwrap_or_default();
                        let storage_cond = values.get("储存条件").cloned().unwrap_or_default();
                        let sds = values.get("SDS链接").cloned().unwrap_or_default();
                        let remark = values.get("物资备注").cloned().unwrap_or_default();
                        tx.query_one(
                            "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, cas_number, purity, storage_conditions, sds_url, remark, active, created_by)
                             VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, true, $12) RETURNING id",
                            &[&code, &name, &spec, &unit, &cat_id, &tracking, &cas, &purity, &storage_cond, &sds, &remark, &uid],
                        )?
                        .get(0)
                    }
                };

                tx.execute(
                    "INSERT INTO lab_opening_item(opening_id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, zero_amount_reason, location, note)
                     VALUES($1, $2, $3, $4, $5, NULLIF($6::text, '')::date, $7, $8, $9, $10, $11, $12)",
                    &[&opening_id, &catalog_id, &region_id, &warehouse, &batch, &expiry, &manufacturer, &qty_m, &amount_cents, &zero_reason, &location, &note],
                )?;
                created += 1;
            }

            tx.execute(
                "INSERT INTO lab_opening_import(opening_id, sha256, created_by) VALUES($1, $2, $3)",
                &[&opening_id, &digest, &uid],
            )?;
            tx.execute("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id])?;
            tx.commit()?;
            Ok(json!({ "created": created, "skipped": false, "sha256": digest }))
        })
        .await?;
    Ok(ajax_ok(res))
}

fn load_legacy_file_bytes(root: &Value, file_id: i64, filter_req_id: Option<i64>) -> Result<(String, Vec<u8>), AppError> {
    let data = root.get("data").ok_or_else(|| AppError::not_found("历史归档数据缺失"))?;
    let meta = data
        .get("material_attachments")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find(|x| {
                x.get("id").and_then(|v| v.as_i64()) == Some(file_id)
                    && filter_req_id
                        .map(|rid| x.get("request_id").and_then(|v| v.as_i64()) == Some(rid))
                        .unwrap_or(true)
            })
        })
        .ok_or_else(|| AppError::not_found("历史附件不存在"))?;
    let content_node = root
        .get("files")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.iter().find(|x| x.get("id").and_then(|v| v.as_i64()) == Some(file_id)))
        .ok_or_else(|| AppError::not_found("历史附件内容不存在"))?;
    let name = meta
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("archive-file")
        .replace(['/', '\\'], "_");
    let b64 = content_node
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::conflict("历史附件内容缺失"))?;
    let bytes = B64.decode(b64).map_err(|_| AppError::conflict("历史附件解码失败"))?;
    if let Some(expected_sha) = content_node.get("sha256").and_then(|v| v.as_str()) {
        if !expected_sha.is_empty() && sha256_hex(&bytes) != expected_sha {
            return Err(AppError::conflict("历史附件摘要不一致"));
        }
    }
    Ok((name, bytes))
}

/// GET /api/lab/materials/legacy-archives/:id/attachments/:file/download
pub async fn legacy_archive_file_download(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id_raw, file_raw)): Path<(String, String)>,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let archive_id = require_positive_id(&id_raw, "archiveId")?;
    let file_id = require_positive_id(&file_raw, "fileId")?;
    let (name, bytes) = state
        .db
        .run(move |conn| {
            let payload_str: String = conn
                .query_opt("SELECT payload::text FROM lab_legacy_material_archive WHERE id = $1", &[&archive_id])?
                .ok_or_else(|| AppError::not_found("历史归档不存在"))?
                .get(0);
            let root: Value = serde_json::from_str(&payload_str).map_err(|_| AppError::conflict("历史归档格式无效"))?;
            load_legacy_file_bytes(&root, file_id, None)
        })
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", name)),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// GET /api/lab/materials/legacy-archives/:id/requests/:requestId/attachments/:file/download
pub async fn legacy_request_file_download(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id_raw, req_raw, file_raw)): Path<(String, String, String)>,
) -> Result<Response, AppError> {
    auth.require_any_permi(&["materials:read"])?;
    let archive_id = require_positive_id(&id_raw, "archiveId")?;
    let request_id = require_positive_id(&req_raw, "requestId")?;
    let file_id = require_positive_id(&file_raw, "fileId")?;
    let (name, bytes) = state
        .db
        .run(move |conn| {
            let payload_str: String = conn
                .query_opt("SELECT payload::text FROM lab_legacy_material_archive WHERE id = $1", &[&archive_id])?
                .ok_or_else(|| AppError::not_found("历史归档不存在"))?
                .get(0);
            let root: Value = serde_json::from_str(&payload_str).map_err(|_| AppError::conflict("历史归档格式无效"))?;
            load_legacy_file_bytes(&root, file_id, Some(request_id))
        })
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", name)),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// GET /api/lab/materials/legacy-archives/:id/requests/:requestId/snapshot/export.xlsx
pub async fn legacy_snapshot_export_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id_raw, req_raw)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有物资导出权限"));
    }
    let archive_id = require_positive_id(&id_raw, "archiveId")?;
    let request_id = require_positive_id(&req_raw, "requestId")?;
    let revision: i64 = q.get("revision").and_then(|s| s.parse().ok()).unwrap_or(1);

    let snap = state
        .db
        .run(move |conn| {
            let payload_str: String = conn
                .query_opt("SELECT payload::text FROM lab_legacy_material_archive WHERE id = $1", &[&archive_id])?
                .ok_or_else(|| AppError::not_found("历史归档不存在"))?
                .get(0);
            let root: Value = serde_json::from_str(&payload_str).map_err(|_| AppError::conflict("历史归档格式无效"))?;
            let data = root.get("data").ok_or_else(|| AppError::conflict("历史归档缺少 data"))?;
            let order = data
                .get("material_requests")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.iter().find(|r| r.get("id").and_then(|v| v.as_i64()) == Some(request_id)))
                .ok_or_else(|| AppError::not_found("历史申报单不存在"))?;
            let raw_snap = if revision <= 1 {
                order.get("original_snapshot").and_then(|v| v.as_str())
            } else {
                data.get("material_request_revisions")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| {
                        arr.iter().find(|r| {
                            r.get("request_id").and_then(|v| v.as_i64()) == Some(request_id)
                                && r.get("revision").and_then(|v| v.as_i64()) == Some(revision)
                        })
                    })
                    .and_then(|r| r.get("after_snapshot").and_then(|v| v.as_str()))
            }
            .ok_or_else(|| AppError::conflict("历史固定快照缺失"))?;
            serde_json::from_str::<Value>(raw_snap).map_err(|_| AppError::conflict("历史快照格式无效"))
        })
        .await?;

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let bold = Format::new().set_bold();
    ws.write_string_with_format(0, 0, "历史申报快照单", &bold).ok();
    ws.write_string(1, 0, format!("单号: {}", snap.get("no").and_then(|v| v.as_str()).unwrap_or(""))).ok();
    ws.write_string(1, 2, format!("主题: {}", snap.get("title").and_then(|v| v.as_str()).unwrap_or(""))).ok();
    let headers = ["序号", "物资名称", "规格", "单位", "申报数量", "用途", "厂家"];
    for (c, h) in headers.iter().enumerate() {
        ws.write_string_with_format(3, c as u16, *h, &bold).ok();
    }
    if let Some(items) = snap.get("items").and_then(|v| v.as_array()) {
        for (idx, it) in items.iter().enumerate() {
            let r = (idx + 4) as u32;
            let qty = it.get("qtyM").and_then(|v| v.as_i64()).unwrap_or(0) as f64 / 1000.0;
            ws.write_number(r, 0, (idx + 1) as f64).ok();
            ws.write_string(r, 1, it.get("name").and_then(|v| v.as_str()).unwrap_or("")).ok();
            ws.write_string(r, 2, it.get("spec").and_then(|v| v.as_str()).unwrap_or("")).ok();
            ws.write_string(r, 3, it.get("unit").and_then(|v| v.as_str()).unwrap_or("")).ok();
            ws.write_number(r, 4, qty).ok();
            ws.write_string(r, 5, it.get("purpose").and_then(|v| v.as_str()).unwrap_or("")).ok();
            ws.write_string(r, 6, it.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("")).ok();
        }
    }
    let bytes = wb.save_to_buffer().map_err(|_| AppError::internal("导出工作簿失败"))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"legacy-request-r{}.xlsx\"", revision)),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

/// POST/DELETE /api/lab/permissions/roles & /api/lab/permissions/roles/:role
pub async fn fixed_roles_forbidden(auth: AuthUser) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["permissions:write"])?;
    Err(AppError::forbidden("内置角色不可新增或删除"))
}

/// DELETE /api/lab/audit
pub async fn clear_audit_events(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["audit:delete"])?;
    let deleted = state
        .db
        .run(move |conn| {
            let n = conn.execute("DELETE FROM lab_audit", &[])?;
            Ok(n)
        })
        .await?;
    Ok(ajax_ok(json!({ "ok": true, "deleted": deleted })))
}

/// PATCH /api/lab/materials/catalog/:id
pub async fn edit_catalog_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let name = body.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let spec = body.get("spec").or_else(|| body.get("specification")).and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let unit = body.get("unit").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let category_id = body.get("categoryId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let cas_number = body.get("casNumber").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let purity = body.get("purity").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let storage_conditions = body.get("storageConditions").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let sds_url = body.get("sdsUrl").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let remark = body.get("remark").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let active = body.get("active").and_then(|v| v.as_bool());

    let res = state
        .db
        .run(move |conn| {
            let n = conn.execute(
                "UPDATE lab_material
                 SET name = COALESCE(NULLIF($2, ''), name),
                     specification = COALESCE($3, specification),
                     unit = COALESCE(NULLIF($4, ''), unit),
                     category_id = COALESCE($5, category_id),
                     cas_number = COALESCE($6, cas_number),
                     purity = COALESCE($7, purity),
                     storage_conditions = COALESCE($8, storage_conditions),
                     sds_url = COALESCE($9, sds_url),
                     remark = COALESCE($10, remark),
                     active = COALESCE($11, active),
                     version = version + 1
                 WHERE id = $1",
                &[&id, &name.unwrap_or_default(), &spec, &unit.unwrap_or_default(), &category_id, &cas_number, &purity, &storage_conditions, &sds_url, &remark, &active],
            )?;
            if n == 0 {
                return Err(AppError::not_found("物资档案不存在"));
            }
            Ok(json!({ "ok": true, "id": id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// DELETE /api/lab/materials/catalog/:id
pub async fn delete_catalog_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let res = state
        .db
        .run(move |conn| {
            let used: i64 = conn
                .query_one(
                    "SELECT (SELECT count(*) FROM lab_stock WHERE material_id = $1) + (SELECT count(*) FROM lab_request_line WHERE material_id = $1)",
                    &[&id],
                )?
                .get(0);
            if used > 0 {
                return Err(AppError::conflict("该物资已被库存或申报单引用，不可删除"));
            }
            let n = conn.execute("DELETE FROM lab_material WHERE id = $1", &[&id])?;
            if n == 0 {
                return Err(AppError::not_found("物资档案不存在"));
            }
            Ok(json!({ "ok": true, "deleted": id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/storage-places
pub async fn create_storage_place(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:location"])?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::bad("请填写存放位置名称（不超过60字符）"));
    }
    let parent_id = body.get("parentId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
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
    let res = state
        .db
        .run(move |conn| {
            let id: i64 = conn
                .query_one(
                    "INSERT INTO lab_storage_place(name, parent_id, active, created_by)
                     VALUES($1, $2, true, $3) RETURNING id",
                    &[&name, &parent_id, &actor],
                )?
                .get(0);
            if let Some(n) = layers {
                for i in 1..=n {
                    let layer_name = format!("第{i}层");
                    conn.execute(
                        "INSERT INTO lab_storage_place(name, parent_id, active, created_by)
                         VALUES($1, $2, true, $3) ON CONFLICT DO NOTHING",
                        &[&layer_name, &id, &actor],
                    )?;
                }
            }
            let _ = crate::db::audit_event(conn, "CREATE", "storage_places", &id.to_string(), actor, &actor_name, &name);
            Ok(json!({ "id": id, "name": name }))
        })
        .await?;
    Ok(ajax_ok(res))
}

pub async fn retire_category(s: State<AppState>, a: AuthUser, Path(id): Path<String>) -> Result<Json<Value>, AppError> {
    retire_dict_item(s, a, Path(("categories".into(), id))).await
}
pub async fn retire_region(s: State<AppState>, a: AuthUser, Path(id): Path<String>) -> Result<Json<Value>, AppError> {
    retire_dict_item(s, a, Path(("regions".into(), id))).await
}
pub async fn retire_supplier(s: State<AppState>, a: AuthUser, Path(id): Path<String>) -> Result<Json<Value>, AppError> {
    retire_dict_item(s, a, Path(("suppliers".into(), id))).await
}

/// DELETE /api/lab/materials/:kind/:id (categories|regions|suppliers)
pub async fn retire_dict_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((kind, id_raw)): Path<(String, String)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:write"])?;
    let id = require_positive_id(&id_raw, "dictId")?;
    let table = match kind.as_str() {
        "categories" => "lab_material_category",
        "regions" => "lab_material_region",
        "suppliers" => "lab_material_supplier",
        _ => return Err(AppError::bad("未知字典类型")),
    };
    let res = state
        .db
        .run(move |conn| {
            let n = conn.execute(&format!("UPDATE {table} SET active = false WHERE id = $1"), &[&id])?;
            if n == 0 {
                return Err(AppError::not_found("字典项不存在"));
            }
            Ok(json!({ "ok": true, "id": id, "active": false }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// PUT /api/lab/materials/:scope/:id/environment
pub async fn set_environment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:write"])?;
    let id = require_positive_id(&id_raw, "scopeId")?;
    let (col, is_region) = match scope.as_str() {
        "regions" => ("region_id", true),
        "storage-places" => ("place_id", false),
        _ => return Err(AppError::bad("无效的环境作用域")),
    };
    let t_min = body.get("temperatureMin").and_then(|v| v.as_f64());
    let t_max = body.get("temperatureMax").and_then(|v| v.as_f64());
    let h_min = body.get("humidityMin").and_then(|v| v.as_f64());
    let h_max = body.get("humidityMax").and_then(|v| v.as_f64());
    if let (Some(a), Some(b)) = (t_min, t_max) {
        if a > b {
            return Err(AppError::bad("温度下限不能大于温度上限"));
        }
    }
    if let (Some(a), Some(b)) = (h_min, h_max) {
        if a > b {
            return Err(AppError::bad("湿度下限不能大于湿度上限"));
        }
    }
    for h in [h_min, h_max].into_iter().flatten() {
        if !(0.0..=100.0).contains(&h) {
            return Err(AppError::bad("湿度限值须在 0 到 100 之间"));
        }
    }
    let uid = auth.user_id();
    let res = state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                &format!(
                    "UPDATE lab_storage_environment
                     SET temperature_min = $2::float8::numeric, temperature_max = $3::float8::numeric, humidity_min = $4::float8::numeric, humidity_max = $5::float8::numeric, updated_by = $6, updated_at = now(), version = version + 1
                     WHERE {col} = $1"
                ),
                &[&id, &t_min, &t_max, &h_min, &h_max, &uid],
            )?;
            if updated == 0 {
                if is_region {
                    conn.execute(
                        "INSERT INTO lab_storage_environment(region_id, temperature_min, temperature_max, humidity_min, humidity_max, updated_by, version)
                         VALUES($1, $2::float8::numeric, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric, $6, 1)",
                        &[&id, &t_min, &t_max, &h_min, &h_max, &uid],
                    )?;
                } else {
                    conn.execute(
                        "INSERT INTO lab_storage_environment(place_id, temperature_min, temperature_max, humidity_min, humidity_max, updated_by, version)
                         VALUES($1, $2::float8::numeric, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric, $6, 1)",
                        &[&id, &t_min, &t_max, &h_min, &h_max, &uid],
                    )?;
                }
            }
            Ok(json!({ "ok": true }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// PUT /api/lab/materials/catalog/:id/thresholds
pub async fn set_catalog_thresholds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:catalog", "materials:write"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let min_stock_m = body.get("minStockM").and_then(|v| v.as_i64());
    let expiry_days = body.get("expiryWarningDays").and_then(|v| v.as_i64()).map(|v| v as i32);
    let res = state
        .db
        .run(move |conn| {
            let updated = conn.execute(
                "UPDATE lab_material_threshold
                 SET min_stock_m = $2, expiry_warning_days = $3, version = version + 1
                 WHERE material_id = $1",
                &[&id, &min_stock_m, &expiry_days],
            )?;
            if updated == 0 {
                conn.execute(
                    "INSERT INTO lab_material_threshold(material_id, min_stock_m, expiry_warning_days, version)
                     VALUES($1, $2, $3, 1)",
                    &[&id, &min_stock_m, &expiry_days],
                )?;
            }
            Ok(json!({ "ok": true, "materialId": id }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// PATCH /api/lab/materials/requests/:id
pub async fn update_request_header(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:apply", "materials:write"])?;
    let id = require_positive_id(&id_raw, "requestId")?;
    let title = body.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let purpose = body.get("purpose").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let scope = body.get("scope").and_then(|v| v.as_str()).map(|s| s.trim().to_string());

    let res = state
        .db
        .run(move |conn| {
            let status: String = conn
                .query_opt("SELECT status FROM lab_request WHERE id = $1", &[&id])?
                .ok_or_else(|| AppError::not_found("申报单不存在"))?
                .get(0);
            if status != "draft" {
                return Err(AppError::bad("仅草稿状态可修改申报表头"));
            }
            let version: i32 = conn
                .query_one(
                    "UPDATE lab_request
                     SET title = COALESCE(NULLIF($2, ''), title),
                         purpose = COALESCE($3, purpose),
                         scope = COALESCE(NULLIF($4, ''), scope),
                         version = version + 1
                     WHERE id = $1
                     RETURNING version",
                    &[&id, &title.unwrap_or_default(), &purpose, &scope.unwrap_or_default()],
                )?
                .get(0);
            Ok(json!({ "ok": true, "id": id, "version": version }))
        })
        .await?;
    Ok(ajax_ok(res))
}

/// GET /api/lab/materials/prices
pub async fn list_prices(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_permi("materials:receive") && auth.has_permi("materials:amount:read")) {
        return Err(AppError::forbidden("没有补价查看权限"));
    }
    let page: i64 = q.get("page").and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let page_size: i64 = q.get("pageSize").and_then(|s| s.parse().ok()).unwrap_or(20).clamp(1, 100);
    let state_filter = q.get("state").map(|s| s.trim()).unwrap_or("pending").to_string();
    let offset = (page - 1) * page_size;

    let res = state
        .db
        .run(move |conn| {
            let where_sql = if state_filter == "all" {
                ""
            } else {
                " WHERE p.state = $1"
            };
            let total: i64 = if state_filter == "all" {
                conn.query_one("SELECT count(*) FROM lab_receipt_price p", &[])?.get(0)
            } else {
                conn.query_one(&format!("SELECT count(*) FROM lab_receipt_price p{where_sql}"), &[&state_filter])?.get(0)
            };
            let query_sql = format!(
                "SELECT e.id, oi.id, o.id, COALESCE(o.kind, 'receipt'), p.stock_id, p.state, p.amount_cents, p.version,
                        COALESCE(p.updated_at::text, ''), COALESCE(s.version, 0), COALESCE(e.qty_m, oi.qty_m, 0),
                        COALESCE(e.created_at::text, o.posted_at::text, ''), r.id, COALESCE(r.no, o.no, ''),
                        COALESCE(r.title, o.title, ''), COALESCE(m.name, ''), COALESCE(m.specification, ''), COALESCE(m.unit, ''),
                        COALESCE(g.name, ''), s.warehouse, COALESCE(s.batch, ''), COALESCE(s.expiry_date::text, ''), COALESCE(s.manufacturer, '')
                 FROM lab_receipt_price p
                 LEFT JOIN lab_receipt e ON e.id = p.receipt_id AND e.stock_id = p.stock_id
                 LEFT JOIN lab_request_line l ON l.id = e.line_id
                 LEFT JOIN lab_request r ON r.id = l.request_id
                 LEFT JOIN lab_opening_item oi ON oi.id = p.opening_ref
                 LEFT JOIN lab_opening o ON o.id = oi.opening_id
                 JOIN lab_stock s ON s.id = p.stock_id
                 JOIN lab_material m ON m.id = s.material_id
                 LEFT JOIN lab_material_region g ON g.id = s.region_id
                 {where_sql}
                 ORDER BY p.updated_at DESC, p.receipt_id DESC
                 LIMIT {} OFFSET {}",
                page_size, offset
            );
            let rows = if state_filter == "all" {
                conn.query(&query_sql, &[])?
            } else {
                conn.query(&query_sql, &[&state_filter])?
            };
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "receiptId": r.get::<_, Option<i64>>(0),
                        "openingItemId": r.get::<_, Option<i64>>(1),
                        "openingId": r.get::<_, Option<i64>>(2),
                        "sourceKind": r.get::<_, String>(3),
                        "stockId": r.get::<_, i64>(4),
                        "state": r.get::<_, String>(5),
                        "amountCents": r.get::<_, Option<i64>>(6),
                        "priceVersion": r.get::<_, i32>(7),
                        "updatedAt": r.get::<_, String>(8),
                        "stockVersion": r.get::<_, i32>(9),
                        "qtyM": r.get::<_, i64>(10),
                        "receivedAt": r.get::<_, String>(11),
                        "requestId": r.get::<_, Option<i64>>(12),
                        "requestNo": r.get::<_, String>(13),
                        "requestTitle": r.get::<_, String>(14),
                        "name": r.get::<_, String>(15),
                        "spec": r.get::<_, String>(16),
                        "unit": r.get::<_, String>(17),
                        "regionName": r.get::<_, String>(18),
                        "warehouse": r.get::<_, String>(19),
                        "batch": r.get::<_, String>(20),
                        "expiryDate": r.get::<_, String>(21),
                        "manufacturer": r.get::<_, String>(22)
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "page": page, "pageSize": page_size }))
        })
        .await?;
    Ok(ajax_ok(res))
}
