use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, ajax_ok_typed, AjaxOk, AppError};
use crate::handlers::materials::parse_page_params;
use crate::read_cache::{PurchaseCatalogIndex, PurchaseCatalogItemDto};
use crate::state::AppState;
use axum::{
    extract::{Multipart, Query, State},
    Json,
};
use calamine::{open_workbook_auto, open_workbook_auto_from_rs, DataType, Reader};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

const HEADERS: &[&str] = &[
    "存货编码",
    "存货名称",
    "规格型号",
    "主计量单位名称",
    "存货大类编码",
    "存货大类名称",
    "是否采购",
];
const NORMAL_MAX_BYTES: usize = 50 * 1024 * 1024;
const HARD_MAX_BYTES: usize = 200 * 1024 * 1024;
const MAX_ROWS: usize = 200_000;
const UNNEST_BATCH_SIZE: usize = 20_000;

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

enum UploadPayload {
    Memory(Vec<u8>),
    TempFile(TempFileGuard),
}

type CatalogRow = (String, String, String, String, String, String, bool);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseCatalogListOut {
    pub items: Vec<PurchaseCatalogItemDto>,
    pub total: usize,
    pub page_size: usize,
}

fn parse_range(range: &calamine::Range<DataType>) -> Result<Vec<CatalogRow>, AppError> {
    if range.height() == 0 || range.height() > MAX_ROWS + 1 {
        return Err(AppError::bad(format!("缺少表头，或明细超过 {MAX_ROWS} 行")));
    }

    let mut rows_iter = range.rows();
    let header_row = rows_iter.next().ok_or_else(|| AppError::bad("缺少表头"))?;
    let mut col_idx = HashMap::new();
    for (i, cell) in header_row.iter().enumerate() {
        let lbl = cell_text(cell);
        if HEADERS.contains(&lbl.as_str()) && col_idx.insert(lbl.clone(), i).is_some() {
            return Err(AppError::bad(format!("表头重复：{lbl}")));
        }
    }
    let mut cols = [0usize; 7];
    for (pos, &h) in HEADERS.iter().enumerate() {
        cols[pos] = *col_idx
            .get(h)
            .ok_or_else(|| AppError::bad(format!("缺少表头：{h}")))?;
    }

    let mut seen_codes = HashSet::with_capacity(range.height());
    let mut out = Vec::with_capacity(range.height().saturating_sub(1));
    for (idx, row) in rows_iter.enumerate() {
        let code = row.get(cols[0]).map(cell_text).unwrap_or_default();
        let name = row.get(cols[1]).map(cell_text).unwrap_or_default();
        let spec = row.get(cols[2]).map(cell_text).unwrap_or_default();
        let unit = row.get(cols[3]).map(cell_text).unwrap_or_default();
        let cat_code = row.get(cols[4]).map(cell_text).unwrap_or_default();
        let cat_name = row.get(cols[5]).map(cell_text).unwrap_or_default();
        let purchase = row.get(cols[6]).map(cell_text).unwrap_or_default();
        if code.is_empty()
            && name.is_empty()
            && spec.is_empty()
            && unit.is_empty()
            && cat_code.is_empty()
            && cat_name.is_empty()
            && purchase.is_empty()
        {
            continue;
        }
        let valid_code = !code.is_empty()
            && code.len() <= 64
            && code.as_bytes()[0].is_ascii_alphanumeric()
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'));
        if !valid_code
            || !seen_codes.insert(code.to_ascii_lowercase())
            || name.is_empty()
            || name.chars().count() > 200
            || spec.chars().count() > 200
            || unit.is_empty()
            || unit.chars().count() > 30
            || cat_code.chars().count() > 64
            || cat_name.chars().count() > 200
            || !matches!(purchase.as_str(), "是" | "否")
        {
            return Err(AppError::bad(format!(
                "第 {} 行编码重复，或档案字段无效",
                idx + 2
            )));
        }
        let purch = purchase == "是";
        out.push((code, name, spec, unit, cat_code, cat_name, purch));
    }
    if out.is_empty() {
        return Err(AppError::bad("存货档案没有数据行"));
    }
    Ok(out)
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<AjaxOk<PurchaseCatalogListOut>>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    if kw.len() > 200 {
        return Err(AppError::bad("查询参数无效"));
    }
    let (page, _) = parse_page_params(q.get("page").map(String::as_str), None, 30, 30)?;

    let idx = state.read_cache.get_or_load_purchase_catalog(&state.db).await?;
    let (items, total) = idx.search(&kw, page, 30);

    Ok(ajax_ok_typed(PurchaseCatalogListOut {
        items,
        total,
        page_size: 30,
    }))
}

fn cell_text(cell: &DataType) -> String {
    match cell {
        DataType::Empty => String::new(),
        DataType::String(s) => s.trim().to_string(),
        DataType::Int(i) => i.to_string(),
        DataType::Float(f) => {
            if f.fract() == 0.0 {
                (*f as i64).to_string()
            } else {
                f.to_string()
            }
        }
        DataType::Bool(b) => if *b { "true".into() } else { "false".into() },
        _ => cell.to_string().trim().to_string(),
    }
}

pub async fn import_xls(
    State(state): State<AppState>,
    auth: AuthUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    if !(auth.has_role("MATERIAL") && auth.has_permi("materials:read") && auth.has_permi("materials:catalog")) {
        return Err(AppError::forbidden("没有导入存货档案的权限"));
    }

    let mut payload: Option<UploadPayload> = None;
    let mut filename = String::new();
    let mut total_bytes: usize = 0;
    let mut mode: Option<String> = None;

    while let Some(mut field) = multipart.next_field().await.map_err(|e| {
        tracing::warn!("purchase catalog multipart field error: {e}");
        AppError::bad(format!("无法读取上传表单：{e}"))
    })? {
        match field.name() {
            Some("mode") => {
                let text = field.text().await.map_err(|e| {
                    tracing::warn!("purchase catalog mode field error: {e}");
                    AppError::bad("无法读取导入模式参数")
                })?;
                let normalized = text.trim().to_ascii_lowercase();
                if !normalized.is_empty() {
                    if !matches!(normalized.as_str(), "update" | "replace") {
                        return Err(AppError::bad("导入模式无效，仅支持更新（update）或覆盖（replace）"));
                    }
                    mode = Some(normalized);
                }
            }
            Some("file") => {
                filename = field.file_name().unwrap_or("").to_string();
                let lower = filename.to_ascii_lowercase();
                let ext = if lower.ends_with(".xlsx") {
                    "xlsx"
                } else if lower.ends_with(".xls") {
                    "xls"
                } else {
                    return Err(AppError::bad("请选择公司导出的 .xls 或 .xlsx 存货档案"));
                };

                let mut mem: Option<Vec<u8>> = Some(Vec::new());
                let mut temp_file: Option<(TempFileGuard, tokio::fs::File)> = None;
                let mut field_bytes: usize = 0;

                while let Some(chunk) = field.chunk().await.map_err(|e| {
                    tracing::warn!(filename = %filename, error = %e, "purchase catalog upload chunk error");
                    let msg = e.to_string().to_ascii_lowercase();
                    if msg.contains("length limit") {
                        AppError::bad("上传文件超过大小限制")
                    } else {
                        AppError::bad("无法读取上传文件，请重试")
                    }
                })? {
                    let next_total = field_bytes.saturating_add(chunk.len());
                    if next_total > HARD_MAX_BYTES {
                        return Err(AppError::bad("文件超过最大安全上限 200 MiB，请拆分或压缩后重试"));
                    }
                    if next_total > NORMAL_MAX_BYTES {
                        if temp_file.is_none() {
                            let path = std::env::temp_dir().join(format!(
                                "labos-purchase-catalog-{}.{}",
                                uuid::Uuid::new_v4(),
                                ext
                            ));
                            let mut file = tokio::fs::File::create(&path).await.map_err(|e| {
                                tracing::warn!("failed to create temp file for large upload: {e}");
                                AppError::internal("服务器无法创建临时文件")
                            })?;
                            let guard = TempFileGuard(path);
                            if let Some(existing) = mem.take() {
                                if !existing.is_empty() {
                                    file.write_all(&existing).await.map_err(|e| {
                                        tracing::warn!("failed to spill upload buffer to temp file: {e}");
                                        AppError::internal("写入临时文件失败")
                                    })?;
                                }
                            }
                            temp_file = Some((guard, file));
                        }
                        if let Some((_, file)) = temp_file.as_mut() {
                            file.write_all(&chunk).await.map_err(|e| {
                                tracing::warn!("failed to write upload chunk to temp file: {e}");
                                AppError::internal("写入临时文件失败")
                            })?;
                        }
                    } else if let Some(buf) = mem.as_mut() {
                        buf.extend_from_slice(&chunk);
                    }
                    field_bytes = next_total;
                }

                total_bytes = field_bytes;
                if let Some((guard, mut file)) = temp_file {
                    file.flush().await.map_err(|e| {
                        tracing::warn!("failed to flush temp upload file: {e}");
                        AppError::internal("写入临时文件失败")
                    })?;
                    drop(file);
                    payload = Some(UploadPayload::TempFile(guard));
                } else {
                    payload = Some(UploadPayload::Memory(mem.unwrap_or_default()));
                }
            }
            _ => {}
        }
    }

    let payload = payload.ok_or_else(|| AppError::bad("请选择上传文件"))?;
    if total_bytes < 8 {
        return Err(AppError::bad("上传文件内容为空或已损坏"));
    }
    let streaming = matches!(payload, UploadPayload::TempFile(_));
    let mode = mode.unwrap_or_else(|| "replace".to_string());
    tracing::info!(
        filename = %filename,
        bytes = total_bytes,
        streaming,
        mode = %mode,
        "importing purchase catalog"
    );

    let parsed = tokio::task::spawn_blocking(move || -> Result<Vec<CatalogRow>, AppError> {
        let range = match payload {
            UploadPayload::Memory(bytes) => {
                let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes))
                    .map_err(|_| AppError::bad("无法读取公司存货档案，请使用有效的 .xls 或 .xlsx 原文件"))?;
                let sheets = wb.sheet_names().to_vec();
                if sheets.len() != 1 {
                    return Err(AppError::bad("请选择含一个存货档案工作表的公司导出文件"));
                }
                wb.worksheet_range(&sheets[0])
                    .map_err(|_| AppError::bad("无法读取工作表数据"))?
            }
            UploadPayload::TempFile(guard) => {
                let mut wb = open_workbook_auto(&guard.0)
                    .map_err(|_| AppError::bad("无法读取公司存货档案，请使用有效的 .xls 或 .xlsx 原文件"))?;
                let sheets = wb.sheet_names().to_vec();
                if sheets.len() != 1 {
                    return Err(AppError::bad("请选择含一个存货档案工作表的公司导出文件"));
                }
                wb.worksheet_range(&sheets[0])
                    .map_err(|_| AppError::bad("无法读取工作表数据"))?
            }
        };
        parse_range(&range)
    })
    .await
    .map_err(AppError::internal)??;

    let count = parsed.len();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    tx.query_c("SELECT pg_advisory_xact_lock(74265, 1)", &[]).await?;
    if mode == "replace" {
        tx.execute_c("TRUNCATE TABLE lab_purchase_catalog", &[]).await?;
    }
    let insert_sql = if mode == "update" {
        "INSERT INTO lab_purchase_catalog(code, name, specification, unit, category_code, category_name, purchasable) \
         SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::bool[]) \
         ON CONFLICT (code) DO UPDATE SET \
         name = EXCLUDED.name, \
         specification = EXCLUDED.specification, \
         unit = EXCLUDED.unit, \
         category_code = EXCLUDED.category_code, \
         category_name = EXCLUDED.category_name, \
         purchasable = EXCLUDED.purchasable \
         WHERE (lab_purchase_catalog.name, lab_purchase_catalog.specification, lab_purchase_catalog.unit, \
                lab_purchase_catalog.category_code, lab_purchase_catalog.category_name, lab_purchase_catalog.purchasable) \
               IS DISTINCT FROM \
               (EXCLUDED.name, EXCLUDED.specification, EXCLUDED.unit, \
                EXCLUDED.category_code, EXCLUDED.category_name, EXCLUDED.purchasable)"
    } else {
        "INSERT INTO lab_purchase_catalog(code, name, specification, unit, category_code, category_name, purchasable) \
         SELECT * FROM UNNEST($1::text[], $2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::bool[])"
    };
    for chunk in parsed.chunks(UNNEST_BATCH_SIZE) {
        let len = chunk.len();
        let mut codes: Vec<&str> = Vec::with_capacity(len);
        let mut names: Vec<&str> = Vec::with_capacity(len);
        let mut specs: Vec<&str> = Vec::with_capacity(len);
        let mut units: Vec<&str> = Vec::with_capacity(len);
        let mut cat_codes: Vec<&str> = Vec::with_capacity(len);
        let mut cat_names: Vec<&str> = Vec::with_capacity(len);
        let mut purchs: Vec<bool> = Vec::with_capacity(len);
        for (code, name, spec, unit, cat_code, cat_name, purch) in chunk {
            codes.push(code.as_str());
            names.push(name.as_str());
            specs.push(spec.as_str());
            units.push(unit.as_str());
            cat_codes.push(cat_code.as_str());
            cat_names.push(cat_name.as_str());
            purchs.push(*purch);
        }
        tx.execute_c(
            insert_sql,
            &[&codes, &names, &specs, &units, &cat_codes, &cat_names, &purchs],
        )
        .await?;
    }
    if mode == "replace" {
        let _ = tx.execute_c("ANALYZE lab_purchase_catalog", &[]).await;
    }
    let total: i64 = if mode == "replace" {
        count as i64
    } else {
        tx.query_one_c("SELECT count(*) FROM lab_purchase_catalog", &[])
            .await?
            .get(0)
    };
    tx.commit().await?;

    // Atomically rebuild in-memory index after commit so readers stay 100% strongly consistent with zero cold miss
    let rows = conn
        .query_c(
            "SELECT code, name, specification, unit, category_code, category_name, purchasable \
             FROM lab_purchase_catalog ORDER BY purchasable DESC, code ASC",
            &[],
        )
        .await;
    drop(conn);
    match rows {
        Ok(r) => {
            let idx = tokio::task::spawn_blocking(move || Arc::new(PurchaseCatalogIndex::from_rows(r)))
                .await
                .map_err(AppError::internal)?;
            state.read_cache.set_purchase_catalog(idx);
        }
        Err(_) => {
            state.read_cache.invalidate_purchase_catalog();
        }
    }

    Ok(ajax_ok(json!({
        "imported": count,
        "mode": mode,
        "total": total,
        "streaming": streaming
    })))
}
