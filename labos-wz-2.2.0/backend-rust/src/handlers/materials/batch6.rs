use crate::auth::AuthUser;
use crate::db::PgCached;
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

fn take_b64_payload(body: &mut Value) -> Result<String, AppError> {
    if let Some(obj) = body.as_object_mut() {
        for key in ["content", "data", "base64"] {
            if let Some(Value::String(s)) = obj.get_mut(key) {
                if !s.trim().is_empty() {
                    return Ok(std::mem::take(s));
                }
            }
        }
    }
    Err(AppError::bad("请选择要导入的文件"))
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let seq: i64 = tx.query_one_c("SELECT nextval('lab_opening_id_seq')", &[]).await?.get(0);
    let no = format!("QC-{}-{:06}", chrono::Local::now().format("%Y%m%d"), seq);
    let row = tx
        .query_one_c(
            "INSERT INTO lab_opening(id, no, kind, title, description, event_date, status, created_by, version)
             VALUES($1, $2, $3, $4, $5, COALESCE(NULLIF($6::text, '')::date, CURRENT_DATE), 'draft', $7, 1)
             RETURNING id, no, version",
            &[&seq, &no, &kind, &title, &note, &event_date, &uid],
        )
        .await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({
        "id": row.get::<_, i64>(0),
        "no": row.get::<_, String>(1),
        "version": row.get::<_, i32>(2),
        "status": "draft"
    })))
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
    let title = body.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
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

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可修改表头"));
    }
    let version: i32 = tx
        .query_one_c(
            "UPDATE lab_opening
             SET title = COALESCE(NULLIF($2, ''), title),
                 description = COALESCE($3, description),
                 event_date = COALESCE(NULLIF($4::text, '')::date, event_date),
                 version = version + 1
             WHERE id = $1
             RETURNING version",
            &[&id, &title, &note, &event_date],
        )
        .await?
        .get(0);
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true, "id": id, "version": version })))
}

/// DELETE /api/lab/materials/openings/:id
pub async fn delete_opening_draft(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let id = require_positive_id(&id_raw, "openingId")?;
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可删除"));
    }
    tx.execute_c("DELETE FROM lab_opening_item WHERE opening_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_opening_import WHERE opening_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_opening WHERE id = $1", &[&id]).await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true, "deleted": id })))
}

/// POST /api/lab/materials/openings/:id/import
pub async fn import_opening_rows(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(mut body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:stock:initialize", "materials:stock:adjust"])?;
    let opening_id = require_positive_id(&id_raw, "openingId")?;
    let raw_b64 = take_b64_payload(&mut body)?;
    drop(body);
    let uid = auth.user_id();

    struct ParsedOpeningRow {
        legacy_code: Option<String>,
        name: String,
        spec: String,
        unit: String,
        qty_raw: String,
        cat_name: String,
        tracking_mode: String,
        manufacturer: String,
        region_name: String,
        warehouse_raw: String,
        location: String,
        batch: String,
        expiry: Option<String>,
        amount_raw: String,
        zero_reason: String,
        note: String,
        cas_number: String,
        purity: String,
        storage_conditions: String,
        sds_url: String,
        remark: String,
    }

    let (digest, parsed) = tokio::task::spawn_blocking(move || -> Result<(String, Vec<ParsedOpeningRow>), AppError> {
        let trimmed = raw_b64.trim();
        let clean = trimmed.split_once(',').map(|(_, rhs)| rhs).unwrap_or(trimmed);
        let bytes = B64.decode(clean).map_err(|_| AppError::bad("文件内容编码无效"))?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(AppError::bad("导入文件不能超过 32 MiB"));
        }
        let digest = sha256_hex(&bytes);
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
        let is_legacy = cols.contains_key("物资编码");
        if is_legacy {
            if !cols.contains_key("实盘数量") || cols.contains_key("物资名称") {
                return Err(AppError::bad("旧版编码模板须有物资编码和数量；按名称导入请使用新模板"));
            }
        } else if !cols.contains_key("物资名称") || !cols.contains_key("单位") || !cols.contains_key("实盘数量") {
            return Err(AppError::bad("期初清单须包含物资名称、单位和实盘数量列"));
        }

        let col_code = cols.get("物资编码").copied();
        let col_name = cols.get("物资名称").copied();
        let col_spec = cols.get("规格").copied();
        let col_unit = cols.get("单位").copied();
        let col_qty = cols.get("实盘数量").copied();
        let col_cat = cols.get("物资分类").copied();
        let col_track = cols.get("管理方式").copied();
        let col_mfr = cols.get("厂家").copied();
        let col_reg = cols.get("区域").copied();
        let col_wh = cols.get("仓库").copied();
        let col_loc = cols.get("存放位置").copied();
        let col_batch = cols.get("批号").copied();
        let col_exp = cols.get("有效期").copied();
        let col_amt = cols.get("总金额（元）").copied();
        let col_zero = cols.get("零金额原因").copied();
        let col_note = cols.get("库存备注").copied();
        let col_cas = cols.get("CAS号").copied();
        let col_purity = cols.get("纯度／浓度").copied();
        let col_stor = cols.get("储存条件").copied();
        let col_sds = cols.get("SDS链接").copied();
        let col_rem = cols.get("物资备注").copied();
        let col_indices: Vec<usize> = cols.values().copied().collect();

        let get_col = |row: &[Data], c: Option<usize>| -> String {
            c.and_then(|i| row.get(i)).map(cell_text).unwrap_or_default()
        };

        let mut items = Vec::with_capacity(range.height().saturating_sub(1));
        for row in rows_iter {
            let mut has_data = false;
            for &i in &col_indices {
                if let Some(c) = row.get(i) {
                    if !cell_text(c).is_empty() {
                        has_data = true;
                        break;
                    }
                }
            }
            if !has_data {
                continue;
            }
            let exp_raw = get_col(row, col_exp);
            let exp_opt = if exp_raw.trim().is_empty() {
                None
            } else {
                Some(exp_raw.trim().to_string())
            };
            items.push(ParsedOpeningRow {
                legacy_code: if is_legacy { Some(get_col(row, col_code)) } else { None },
                name: get_col(row, col_name),
                spec: get_col(row, col_spec),
                unit: get_col(row, col_unit),
                qty_raw: get_col(row, col_qty),
                cat_name: get_col(row, col_cat),
                tracking_mode: get_col(row, col_track),
                manufacturer: get_col(row, col_mfr),
                region_name: get_col(row, col_reg),
                warehouse_raw: get_col(row, col_wh),
                location: get_col(row, col_loc),
                batch: get_col(row, col_batch),
                expiry: exp_opt,
                amount_raw: get_col(row, col_amt),
                zero_reason: get_col(row, col_zero),
                note: get_col(row, col_note),
                cas_number: get_col(row, col_cas),
                purity: get_col(row, col_purity),
                storage_conditions: get_col(row, col_stor),
                sds_url: get_col(row, col_sds),
                remark: get_col(row, col_rem),
            });
        }
        if items.is_empty() {
            return Err(AppError::bad("工作簿没有明细"));
        }
        Ok((digest, items))
    })
    .await
    .map_err(|_| AppError::internal("解析工作簿失败"))??;

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_opening WHERE id = $1 FOR UPDATE", &[&opening_id])
        .await?
        .ok_or_else(|| AppError::not_found("期初单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可导入明细"));
    }
    let exists = tx
        .query_opt_c(
            "SELECT opening_id FROM lab_opening_import WHERE opening_id = $1 AND sha256 = $2",
            &[&opening_id, &digest],
        )
        .await?;
    if exists.is_some() {
        tx.commit().await?;
        return Ok(ajax_ok(json!({ "created": 0, "skipped": true, "sha256": digest })));
    }

    // 3 bulk preloads: categories, regions, materials
    let cat_rows = tx
        .query_c(
            "SELECT id, lower(name), COALESCE(ledger_type, 'reagent_consumable'), active FROM lab_material_category ORDER BY active DESC, id",
            &[],
        )
        .await?;
    let mut default_category_id: i64 = 1;
    let mut found_active_cat = false;
    let mut cat_map: HashMap<String, (i64, String, bool)> = HashMap::with_capacity(cat_rows.len());
    for r in cat_rows {
        let id: i64 = r.get(0);
        let lname: String = r.get(1);
        let lt: String = r.get(2);
        let active: bool = r.get(3);
        if active && !found_active_cat {
            default_category_id = id;
            found_active_cat = true;
        }
        cat_map.entry(lname).or_insert((id, lt, active));
    }

    let reg_rows = tx
        .query_c(
            "SELECT id, lower(name), active FROM lab_material_region ORDER BY active DESC, id",
            &[],
        )
        .await?;
    let mut default_region_id: Option<i64> = None;
    let mut reg_map: HashMap<String, (i64, bool)> = HashMap::with_capacity(reg_rows.len());
    for r in reg_rows {
        let id: i64 = r.get(0);
        let lname: String = r.get(1);
        let active: bool = r.get(2);
        if active && default_region_id.is_none() {
            default_region_id = Some(id);
        }
        reg_map.entry(lname).or_insert((id, active));
    }
    let default_region_id = default_region_id.ok_or_else(|| AppError::bad("系统尚未配置可用区域"))?;

    let has_legacy = parsed.first().map(|p| p.legacy_code.is_some()).unwrap_or(false);
    let mut mat_by_code: HashMap<String, i64> = HashMap::new();
    let mut mat_by_id_key: HashMap<(String, String, String), (i64, i64)> = HashMap::new();
    if has_legacy {
        let mrows = tx
            .query_c("SELECT id, lower(code) FROM lab_material WHERE active = true", &[])
            .await?;
        mat_by_code.reserve(mrows.len());
        for r in mrows {
            mat_by_code.entry(r.get(1)).or_insert_with(|| r.get(0));
        }
    } else {
        let mrows = tx
            .query_c("SELECT id, lower(name), lower(specification), lower(unit), category_id FROM lab_material ORDER BY id", &[])
            .await?;
        mat_by_id_key.reserve(mrows.len());
        for r in mrows {
            let id: i64 = r.get(0);
            let key = (r.get::<_, String>(1), r.get::<_, String>(2), r.get::<_, String>(3));
            let cat_id: i64 = r.get::<_, Option<i64>>(4).unwrap_or(default_category_id);
            mat_by_id_key.entry(key).or_insert((id, cat_id));
        }
    }

    #[derive(Clone, Copy)]
    enum CatRef {
        Existing(i64),
        Pending(usize),
    }
    #[derive(Clone, Copy)]
    enum RegRef {
        Existing(i64),
        Pending(usize),
    }
    #[derive(Clone, Copy)]
    enum MatRef {
        Existing(i64),
        Pending(usize),
    }
    struct NewCat {
        name: String,
        lower_name: String,
        ledger_type: &'static str,
    }
    struct NewReg {
        name: String,
        lower_name: String,
    }
    struct NewMat<'a> {
        name: &'a str,
        spec: &'a str,
        unit: &'a str,
        cat_ref: Option<CatRef>,
        tracking: &'static str,
        cas: &'a str,
        purity: &'a str,
        storage_cond: &'a str,
        sds: &'a str,
        remark: &'a str,
    }
    struct PreparedItem<'a> {
        mat_ref: MatRef,
        reg_ref: RegRef,
        warehouse: String,
        batch: &'a str,
        expiry: Option<&'a str>,
        manufacturer: &'a str,
        qty_m: i64,
        amount_cents: i64,
        zero_reason: &'a str,
        location: &'a str,
        note: &'a str,
    }

    let mut new_cats: Vec<NewCat> = Vec::new();
    let mut new_cat_map: HashMap<String, (usize, &'static str)> = HashMap::new();
    let mut new_regs: Vec<NewReg> = Vec::new();
    let mut new_reg_map: HashMap<String, usize> = HashMap::new();
    let mut new_mats: Vec<NewMat<'_>> = Vec::new();
    let mut new_mat_map: HashMap<(String, String, String), usize> = HashMap::new();
    let mut mat_cat_updates: HashMap<i64, CatRef> = HashMap::new();
    let mut prepared: Vec<PreparedItem<'_>> = Vec::with_capacity(parsed.len());
    let mut dict_dirty = false;

    for row in &parsed {
        let qty_m = scale_decimal(&row.qty_raw, 3, false)?;
        let cat_name = row.cat_name.trim();
        let raw_wh = row.warehouse_raw.trim();

        let (resolved_cat, effective_ledger): (Option<CatRef>, &str) = if cat_name.is_empty() {
            (None, "reagent_consumable")
        } else {
            let lcat = cat_name.to_lowercase();
            if let Some((id, lt, active)) = cat_map.get(&lcat) {
                if !*active {
                    return Err(AppError::bad(format!("物资分类「{cat_name}」已停用，请先启用或改用启用中的分类")));
                }
                (Some(CatRef::Existing(*id)), lt.as_str())
            } else if let Some(&(idx, lt)) = new_cat_map.get(&lcat) {
                (Some(CatRef::Pending(idx)), lt)
            } else {
                dict_dirty = true;
                let lt: &'static str = if cat_name.contains("办公") || cat_name.contains("劳保") {
                    "office"
                } else {
                    "reagent_consumable"
                };
                let idx = new_cats.len();
                new_cats.push(NewCat {
                    name: cat_name.to_string(),
                    lower_name: lcat.clone(),
                    ledger_type: lt,
                });
                new_cat_map.insert(lcat, (idx, lt));
                (Some(CatRef::Pending(idx)), lt)
            }
        };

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

        let amount_str = row.amount_raw.trim();
        let amount_cents = if amount_str.is_empty() || amount_str == "待补" || amount_str == "金额待补" {
            0i64
        } else {
            scale_decimal(amount_str, 2, true)?
        };

        let region_name = row.region_name.trim();
        let reg_ref = if region_name.is_empty() {
            RegRef::Existing(default_region_id)
        } else {
            let lreg = region_name.to_lowercase();
            if let Some(&(id, active)) = reg_map.get(&lreg) {
                if !active {
                    return Err(AppError::bad(format!("区域「{region_name}」已停用，请先启用或改用启用中的区域")));
                }
                RegRef::Existing(id)
            } else if let Some(&idx) = new_reg_map.get(&lreg) {
                RegRef::Pending(idx)
            } else {
                dict_dirty = true;
                let idx = new_regs.len();
                new_regs.push(NewReg {
                    name: region_name.to_string(),
                    lower_name: lreg.clone(),
                });
                new_reg_map.insert(lreg, idx);
                RegRef::Pending(idx)
            }
        };

        let mat_ref = if let Some(ref code) = row.legacy_code {
            let mid = mat_by_code
                .get(&code.to_lowercase())
                .copied()
                .ok_or_else(|| AppError::bad(format!("旧版清单中的物资编码「{}」不存在或已停用", code)))?;
            MatRef::Existing(mid)
        } else {
            let name = row.name.trim();
            let unit = row.unit.trim();
            let spec = row.spec.trim();
            if name.is_empty() || unit.is_empty() {
                return Err(AppError::bad("物资名称和单位必填"));
            }
            let key = (name.to_lowercase(), spec.to_lowercase(), unit.to_lowercase());
            if let Some(&(mat_id, cur_cat_id)) = mat_by_id_key.get(&key) {
                if let Some(target_cat) = resolved_cat {
                    let needs_upd = match target_cat {
                        CatRef::Existing(tcid) => tcid != cur_cat_id,
                        CatRef::Pending(_) => true,
                    };
                    if needs_upd {
                        dict_dirty = true;
                        mat_cat_updates.insert(mat_id, target_cat);
                        if let CatRef::Existing(tcid) = target_cat {
                            if let Some(slot) = mat_by_id_key.get_mut(&key) {
                                slot.1 = tcid;
                            }
                        }
                    }
                }
                MatRef::Existing(mat_id)
            } else if let Some(&idx) = new_mat_map.get(&key) {
                MatRef::Pending(idx)
            } else {
                dict_dirty = true;
                let tracking = match row.tracking_mode.trim() {
                    "逐件" | "逐件管理" => "unit",
                    _ => "quantity",
                };
                let idx = new_mats.len();
                new_mats.push(NewMat {
                    name,
                    spec,
                    unit,
                    cat_ref: resolved_cat,
                    tracking,
                    cas: row.cas_number.as_str(),
                    purity: row.purity.as_str(),
                    storage_cond: row.storage_conditions.as_str(),
                    sds: row.sds_url.as_str(),
                    remark: row.remark.as_str(),
                });
                new_mat_map.insert(key, idx);
                MatRef::Pending(idx)
            }
        };

        prepared.push(PreparedItem {
            mat_ref,
            reg_ref,
            warehouse,
            batch: row.batch.as_str(),
            expiry: row.expiry.as_deref(),
            manufacturer: row.manufacturer.as_str(),
            qty_m,
            amount_cents,
            zero_reason: row.zero_reason.as_str(),
            location: row.location.as_str(),
            note: row.note.as_str(),
        });
    }

    // Batch insert new categories
    let mut new_cat_ids: Vec<i64> = vec![0; new_cats.len()];
    if !new_cats.is_empty() {
        let names: Vec<&str> = new_cats.iter().map(|c| c.name.as_str()).collect();
        let lts: Vec<&str> = new_cats.iter().map(|c| c.ledger_type).collect();
        let rows = tx
            .query_c(
                "INSERT INTO lab_material_category(name, profile, ledger_type, active, created_by) \
                 SELECT u.name, 'general', u.lt, true, $3 \
                 FROM UNNEST($1::text[], $2::text[]) AS u(name, lt) \
                 RETURNING id, lower(name)",
                &[&names, &lts, &uid],
            )
            .await?;
        let mut inserted_map: HashMap<String, i64> = HashMap::with_capacity(rows.len());
        for r in rows {
            inserted_map.insert(r.get(1), r.get(0));
        }
        for (idx, c) in new_cats.iter().enumerate() {
            new_cat_ids[idx] = *inserted_map
                .get(&c.lower_name)
                .ok_or_else(|| AppError::internal("新建物资分类回填失败"))?;
        }
    }
    let resolve_cat = |cr: CatRef| -> i64 {
        match cr {
            CatRef::Existing(id) => id,
            CatRef::Pending(idx) => new_cat_ids[idx],
        }
    };

    // Batch insert new regions
    let mut new_reg_ids: Vec<i64> = vec![0; new_regs.len()];
    if !new_regs.is_empty() {
        let names: Vec<&str> = new_regs.iter().map(|r| r.name.as_str()).collect();
        let rows = tx
            .query_c(
                "INSERT INTO lab_material_region(name, active, created_by) \
                 SELECT u.name, true, $2 \
                 FROM UNNEST($1::text[]) AS u(name) \
                 RETURNING id, lower(name)",
                &[&names, &uid],
            )
            .await?;
        let mut inserted_map: HashMap<String, i64> = HashMap::with_capacity(rows.len());
        for r in rows {
            inserted_map.insert(r.get(1), r.get(0));
        }
        for (idx, reg) in new_regs.iter().enumerate() {
            new_reg_ids[idx] = *inserted_map
                .get(&reg.lower_name)
                .ok_or_else(|| AppError::internal("新建区域回填失败"))?;
        }
    }

    // Batch update material categories
    if !mat_cat_updates.is_empty() {
        let mut upd_mids: Vec<i64> = Vec::with_capacity(mat_cat_updates.len());
        let mut upd_cids: Vec<i64> = Vec::with_capacity(mat_cat_updates.len());
        for (mid, cr) in mat_cat_updates {
            upd_mids.push(mid);
            upd_cids.push(resolve_cat(cr));
        }
        tx.execute_c(
            "UPDATE lab_material m SET category_id = u.cid \
             FROM UNNEST($1::bigint[], $2::bigint[]) AS u(mid, cid) \
             WHERE m.id = u.mid",
            &[&upd_mids, &upd_cids],
        )
        .await?;
    }

    // Batch insert new materials using atomic next_number_batch
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut new_mat_ids: Vec<i64> = vec![0; new_mats.len()];
    if !new_mats.is_empty() {
        let codes = crate::handlers::materials::next_number_batch(&tx, "catalog", &today, new_mats.len() as i64).await?;
        let code_refs: Vec<&str> = codes.iter().map(String::as_str).collect();
        let names: Vec<&str> = new_mats.iter().map(|m| m.name).collect();
        let specs: Vec<&str> = new_mats.iter().map(|m| m.spec).collect();
        let units: Vec<&str> = new_mats.iter().map(|m| m.unit).collect();
        let cats: Vec<i64> = new_mats
            .iter()
            .map(|m| m.cat_ref.map(resolve_cat).unwrap_or(default_category_id))
            .collect();
        let tracks: Vec<&str> = new_mats.iter().map(|m| m.tracking).collect();
        let cass: Vec<&str> = new_mats.iter().map(|m| m.cas).collect();
        let purities: Vec<&str> = new_mats.iter().map(|m| m.purity).collect();
        let stors: Vec<&str> = new_mats.iter().map(|m| m.storage_cond).collect();
        let sdss: Vec<&str> = new_mats.iter().map(|m| m.sds).collect();
        let rems: Vec<&str> = new_mats.iter().map(|m| m.remark).collect();
        let rows = tx
            .query_c(
                "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, cas_number, purity, storage_conditions, sds_url, remark, active, created_by) \
                 SELECT u.code, u.name, u.spec, u.unit, u.cat_id, u.tracking, u.cas, u.purity, u.stor, u.sds, u.rem, true, $12 \
                 FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::bigint[], $6::text[], $7::text[], $8::text[], $9::text[], $10::text[], $11::text[]) \
                      AS u(code, name, spec, unit, cat_id, tracking, cas, purity, stor, sds, rem) \
                 RETURNING id, code",
                &[&code_refs, &names, &specs, &units, &cats, &tracks, &cass, &purities, &stors, &sdss, &rems, &uid],
            )
            .await?;
        let mut by_code: HashMap<String, i64> = HashMap::with_capacity(rows.len());
        for r in rows {
            by_code.insert(r.get(1), r.get(0));
        }
        for (idx, code) in codes.iter().enumerate() {
            new_mat_ids[idx] = *by_code
                .get(code)
                .ok_or_else(|| AppError::internal("新建物资档案回填失败"))?;
        }
    }

    // Single UNNEST insert for all lab_opening_item rows
    let created = prepared.len();
    let mut oi_cat: Vec<i64> = Vec::with_capacity(created);
    let mut oi_reg: Vec<i64> = Vec::with_capacity(created);
    let mut oi_wh: Vec<&str> = Vec::with_capacity(created);
    let mut oi_batch: Vec<&str> = Vec::with_capacity(created);
    let mut oi_exp: Vec<Option<&str>> = Vec::with_capacity(created);
    let mut oi_mfr: Vec<&str> = Vec::with_capacity(created);
    let mut oi_qty: Vec<i64> = Vec::with_capacity(created);
    let mut oi_amt: Vec<i64> = Vec::with_capacity(created);
    let mut oi_zero: Vec<&str> = Vec::with_capacity(created);
    let mut oi_loc: Vec<&str> = Vec::with_capacity(created);
    let mut oi_note: Vec<&str> = Vec::with_capacity(created);
    for p in &prepared {
        let mid = match p.mat_ref {
            MatRef::Existing(id) => id,
            MatRef::Pending(idx) => new_mat_ids[idx],
        };
        let rid = match p.reg_ref {
            RegRef::Existing(id) => id,
            RegRef::Pending(idx) => new_reg_ids[idx],
        };
        oi_cat.push(mid);
        oi_reg.push(rid);
        oi_wh.push(p.warehouse.as_str());
        oi_batch.push(p.batch);
        oi_exp.push(p.expiry);
        oi_mfr.push(p.manufacturer);
        oi_qty.push(p.qty_m);
        oi_amt.push(p.amount_cents);
        oi_zero.push(p.zero_reason);
        oi_loc.push(p.location);
        oi_note.push(p.note);
    }
    tx.execute_c(
        "INSERT INTO lab_opening_item(opening_id, catalog_id, region_id, warehouse, batch, expiry_date, manufacturer, qty_m, amount_cents, zero_amount_reason, location, note) \
         SELECT $1, u.cid, u.rid, u.wh, u.batch, NULLIF(u.exp, '')::date, u.mfr, u.qty, u.amt, u.zero, u.loc, u.note \
         FROM UNNEST($2::bigint[], $3::bigint[], $4::text[], $5::text[], $6::text[], $7::text[], $8::bigint[], $9::bigint[], $10::text[], $11::text[], $12::text[]) \
              AS u(cid, rid, wh, batch, exp, mfr, qty, amt, zero, loc, note)",
        &[&opening_id, &oi_cat, &oi_reg, &oi_wh, &oi_batch, &oi_exp, &oi_mfr, &oi_qty, &oi_amt, &oi_zero, &oi_loc, &oi_note],
    )
    .await?;

    tx.execute_c(
        "INSERT INTO lab_opening_import(opening_id, sha256, created_by) VALUES($1, $2, $3)",
        &[&opening_id, &digest, &uid],
    )
    .await?;
    tx.execute_c("UPDATE lab_opening SET version = version + 1 WHERE id = $1", &[&opening_id]).await?;
    tx.commit().await?;
    drop(conn);
    if dict_dirty {
        state.read_cache.invalidate_meta_and_dicts();
    }
    Ok(ajax_ok(json!({ "created": created, "skipped": false, "sha256": digest })))
}

fn decode_legacy_file(name_raw: &str, b64: &str, expected_sha: Option<&str>) -> Result<(String, Vec<u8>), AppError> {
    let name = name_raw.replace(['/', '\\'], "_");
    let bytes = B64.decode(b64).map_err(|_| AppError::conflict("历史附件解码失败"))?;
    if let Some(sha) = expected_sha {
        if !sha.is_empty() && sha256_hex(&bytes) != sha {
            return Err(AppError::conflict("历史附件摘要不一致"));
        }
    }
    Ok((name, bytes))
}

async fn fetch_legacy_archive_file(
    state: &AppState,
    archive_id: i64,
    file_id: i64,
    filter_req_id: Option<i64>,
) -> Result<(String, Vec<u8>), AppError> {
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "WITH doc AS ( \
                 SELECT payload::jsonb AS j FROM lab_legacy_material_archive WHERE id = $1 \
             ) \
             SELECT true AS found, \
                 (SELECT COALESCE(m->>'name', 'archive-file') \
                  FROM jsonb_array_elements(COALESCE(doc.j->'data'->'material_attachments', '[]'::jsonb)) m \
                  WHERE (m->>'id')::bigint = $2 \
                    AND ($3::bigint IS NULL OR (m->>'request_id')::bigint = $3) \
                  LIMIT 1) AS fname, \
                 (SELECT f->>'content' \
                  FROM jsonb_array_elements(COALESCE(doc.j->'files', '[]'::jsonb)) f \
                  WHERE (f->>'id')::bigint = $2 \
                  LIMIT 1) AS fcontent, \
                 (SELECT f->>'sha256' \
                  FROM jsonb_array_elements(COALESCE(doc.j->'files', '[]'::jsonb)) f \
                  WHERE (f->>'id')::bigint = $2 \
                  LIMIT 1) AS fsha \
             FROM doc",
            &[&archive_id, &file_id, &filter_req_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("历史归档不存在"))?;
    drop(conn);
    let fname: String = row
        .get::<_, Option<String>>(1)
        .ok_or_else(|| AppError::not_found("历史附件不存在"))?;
    let b64: String = row
        .get::<_, Option<String>>(2)
        .ok_or_else(|| AppError::not_found("历史附件内容不存在"))?;
    let fsha: Option<String> = row.get(3);
    tokio::task::spawn_blocking(move || decode_legacy_file(&fname, &b64, fsha.as_deref()))
        .await
        .map_err(AppError::internal)?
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
    let (name, bytes) = fetch_legacy_archive_file(&state, archive_id, file_id, None).await?;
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
    let (name, bytes) = fetch_legacy_archive_file(&state, archive_id, file_id, Some(request_id)).await?;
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

    let conn = state.db.get().await?;
    let payload_str: String = conn
        .query_opt_c("SELECT payload::text FROM lab_legacy_material_archive WHERE id = $1", &[&archive_id])
        .await?
        .ok_or_else(|| AppError::not_found("历史归档不存在"))?
        .get(0);
    drop(conn);

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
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
        let snap = serde_json::from_str::<Value>(raw_snap).map_err(|_| AppError::conflict("历史快照格式无效"))?;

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
        wb.save_to_buffer().map_err(|_| AppError::internal("导出工作簿失败"))
    })
    .await
    .map_err(AppError::internal)??;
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
    let conn = state.db.get().await?;
    let deleted = conn.execute_c("DELETE FROM lab_audit_event", &[]).await?;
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
    let name = body.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
    let spec = body.get("spec").or_else(|| body.get("specification")).and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let unit = body.get("unit").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
    let category_id = body.get("categoryId").and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let cas_number = body.get("casNumber").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let purity = body.get("purity").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let storage_conditions = body.get("storageConditions").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let sds_url = body.get("sdsUrl").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let remark = body.get("remark").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let active = body.get("active").and_then(|v| v.as_bool());

    let conn = state.db.get().await?;
    let n = conn
        .execute_c(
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
            &[&id, &name, &spec, &unit, &category_id, &cas_number, &purity, &storage_conditions, &sds_url, &remark, &active],
        )
        .await?;
    if n == 0 {
        return Err(AppError::not_found("物资档案不存在"));
    }
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "id": id })))
}

/// DELETE /api/lab/materials/catalog/:id
pub async fn delete_catalog_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let used: bool = tx
        .query_one_c(
            "SELECT EXISTS(SELECT 1 FROM lab_stock WHERE material_id = $1) \
             OR EXISTS(SELECT 1 FROM lab_request_line WHERE material_id = $1) \
             OR EXISTS(SELECT 1 FROM lab_opening_item WHERE catalog_id = $1) \
             OR EXISTS(SELECT 1 FROM lab_stock_location WHERE material_id = $1)",
            &[&id],
        )
        .await?
        .get(0);
    if used {
        return Err(AppError::conflict("该物资已被库存、申报单或期初单引用，不可删除"));
    }
    tx.execute_c("DELETE FROM lab_material_threshold WHERE material_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_material_barcode WHERE material_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_material_family_member WHERE material_id = $1", &[&id]).await?;
    let n = tx.execute_c("DELETE FROM lab_material WHERE id = $1", &[&id]).await?;
    if n == 0 {
        return Err(AppError::not_found("物资档案不存在"));
    }
    let _ = crate::db::audit_event(&tx, "DELETE", "catalog", &id.to_string(), uid, &uname, "删除物资档案").await;
    tx.commit().await?;
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "deleted": id })))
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
    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_storage_place(name, parent_id, active, created_by)
             VALUES($1, $2, true, $3) RETURNING id",
            &[&name, &parent_id, &actor],
        )
        .await?
        .get(0);
    if let Some(n) = layers {
        let n_i32 = n as i32;
        conn.execute_c(
            "INSERT INTO lab_storage_place(name, parent_id, active, created_by) \
             SELECT '第' || g::text || '层', $1, true, $2 \
             FROM generate_series(1, $3::int) AS g ON CONFLICT DO NOTHING",
            &[&id, &actor, &n_i32],
        )
        .await?;
    }
    let _ = crate::db::audit_event(&conn, "CREATE", "storage_places", &id.to_string(), actor, &actor_name, &name).await;
    drop(conn);
    state.read_cache.invalidate_storage_places();
    Ok(ajax_ok(json!({ "id": id, "name": name })))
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
    let (perm, sql) = match kind.as_str() {
        "categories" => ("materials:categories:write", "UPDATE lab_material_category SET active = false WHERE id = $1"),
        "regions" => ("materials:regions:write", "UPDATE lab_material_region SET active = false WHERE id = $1"),
        "suppliers" => ("materials:suppliers:write", "UPDATE lab_material_supplier SET active = false WHERE id = $1"),
        _ => return Err(AppError::bad("未知字典类型")),
    };
    auth.require_any_permi(&[perm])?;
    let id = require_positive_id(&id_raw, "dictId")?;
    let conn = state.db.get().await?;
    let n = conn.execute_c(sql, &[&id]).await?;
    if n == 0 {
        return Err(AppError::not_found("字典项不存在"));
    }
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "id": id, "active": false })))
}

/// PUT /api/lab/materials/:scope/:id/environment
pub async fn set_environment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((scope, id_raw)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:environment:write"])?;
    let id = require_positive_id(&id_raw, "scopeId")?;
    let (upd_sql, ins_sql) = match scope.as_str() {
        "regions" => (
            "UPDATE lab_storage_environment \
             SET temperature_min = $2::float8::numeric, temperature_max = $3::float8::numeric, humidity_min = $4::float8::numeric, humidity_max = $5::float8::numeric, updated_by = $6, updated_at = now(), version = version + 1 \
             WHERE region_id = $1",
            "INSERT INTO lab_storage_environment(region_id, temperature_min, temperature_max, humidity_min, humidity_max, updated_by, version) \
             VALUES($1, $2::float8::numeric, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric, $6, 1)",
        ),
        "storage-places" => (
            "UPDATE lab_storage_environment \
             SET temperature_min = $2::float8::numeric, temperature_max = $3::float8::numeric, humidity_min = $4::float8::numeric, humidity_max = $5::float8::numeric, updated_by = $6, updated_at = now(), version = version + 1 \
             WHERE place_id = $1",
            "INSERT INTO lab_storage_environment(place_id, temperature_min, temperature_max, humidity_min, humidity_max, updated_by, version) \
             VALUES($1, $2::float8::numeric, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric, $6, 1)",
        ),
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
    let conn = state.db.get().await?;
    let updated = conn.execute_c(upd_sql, &[&id, &t_min, &t_max, &h_min, &h_max, &uid]).await?;
    if updated == 0 {
        conn.execute_c(ins_sql, &[&id, &t_min, &t_max, &h_min, &h_max, &uid]).await?;
    }
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true })))
}

/// PUT /api/lab/materials/catalog/:id/thresholds
pub async fn set_catalog_thresholds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id_raw): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:thresholds:write"])?;
    let id = require_positive_id(&id_raw, "catalogId")?;
    let min_stock_m = body.get("minStockM").and_then(|v| v.as_i64());
    let expiry_days = body.get("expiryWarningDays").and_then(|v| v.as_i64()).map(|v| v as i32);
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let updated = conn
        .execute_c(
            "UPDATE lab_material_threshold
             SET min_stock_m = $2, expiry_warning_days = $3, updated_by = $4, version = version + 1
             WHERE material_id = $1",
            &[&id, &min_stock_m, &expiry_days, &uid],
        )
        .await?;
    if updated == 0 {
        conn.execute_c(
            "INSERT INTO lab_material_threshold(material_id, min_stock_m, expiry_warning_days, updated_by, version)
             VALUES($1, $2, $3, $4, 1)",
            &[&id, &min_stock_m, &expiry_days, &uid],
        )
        .await?;
    }
    drop(conn);
    state.read_cache.invalidate_meta_and_dicts();
    Ok(ajax_ok(json!({ "ok": true, "materialId": id })))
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
    let title = body.get("title").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
    let purpose = body.get("purpose").and_then(|v| v.as_str()).map(|s| s.trim().to_string());
    let scope = body.get("scope").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).unwrap_or_default();

    let conn = state.db.get().await?;
    let status: String = conn
        .query_opt_c("SELECT status FROM lab_request WHERE id = $1", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可修改申报表头"));
    }
    let version: i32 = conn
        .query_one_c(
            "UPDATE lab_request
             SET title = COALESCE(NULLIF($2, ''), title),
                 purpose = COALESCE($3, purpose),
                 scope = COALESCE(NULLIF($4, ''), scope),
                 version = version + 1
             WHERE id = $1
             RETURNING version",
            &[&id, &title, &purpose, &scope],
        )
        .await?
        .get(0);
    Ok(ajax_ok(json!({ "ok": true, "id": id, "version": version })))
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

    let conn = state.db.get().await?;
    let (total, rows) = if state_filter == "all" {
        let total: i64 = conn.query_one_c("SELECT count(*) FROM lab_receipt_price p", &[]).await?.get(0);
        let rows = conn
            .query_c(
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
                 ORDER BY p.updated_at DESC, p.receipt_id DESC
                 LIMIT $1 OFFSET $2",
                &[&page_size, &offset],
            )
            .await?;
        (total, rows)
    } else {
        let total: i64 = conn
            .query_one_c("SELECT count(*) FROM lab_receipt_price p WHERE p.state = $1", &[&state_filter])
            .await?
            .get(0);
        let rows = conn
            .query_c(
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
                 WHERE p.state = $1
                 ORDER BY p.updated_at DESC, p.receipt_id DESC
                 LIMIT $2 OFFSET $3",
                &[&state_filter, &page_size, &offset],
            )
            .await?;
        (total, rows)
    };
    drop(conn);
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
    Ok(ajax_ok(json!({ "items": items, "total": total, "page": page, "pageSize": page_size })))
}
