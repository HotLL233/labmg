use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Multipart, Query, State},
    Json,
};
use calamine::{open_workbook_auto, open_workbook_auto_from_rs, DataType, Reader};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::PathBuf;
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
const INSERT_BATCH_SIZE: usize = 500;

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
    for &h in HEADERS {
        if !col_idx.contains_key(h) {
            return Err(AppError::bad(format!("缺少表头：{h}")));
        }
    }

    let mut seen_codes = HashSet::new();
    let mut out = Vec::new();
    for (idx, row) in rows_iter.enumerate() {
        let vals: Vec<String> = HEADERS
            .iter()
            .map(|&h| row.get(col_idx[h]).map(cell_text).unwrap_or_default())
            .collect();
        if vals.iter().all(|s| s.is_empty()) {
            continue;
        }
        let (code, name, spec, unit, cat_code, cat_name, purchase) = (
            &vals[0], &vals[1], &vals[2], &vals[3], &vals[4], &vals[5], &vals[6],
        );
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
        out.push((
            code.clone(),
            name.clone(),
            spec.clone(),
            unit.clone(),
            cat_code.clone(),
            cat_name.clone(),
            purchase == "是",
        ));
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
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    if kw.len() > 200 {
        return Err(AppError::bad("查询参数无效"));
    }
    let (page, _) = parse_page_params(q.get("page").map(String::as_str), None, 30, 30)?;
    let offset = (page - 1) * 30;

    let res = state
        .db
        .run(move |conn| {
            let total: i64 = conn
                .query_one(
                    "SELECT count(*) FROM lab_purchase_catalog \
                     WHERE strpos(lower(concat_ws(' ', code, name, specification, category_name)), lower($1)) > 0",
                    &[&kw],
                )?
                .get(0);
            let order_expr = crate::handlers::materials::keyword_order_expr("$1", "name", "code");
            let rows = conn.query(
                &format!(
                    "SELECT code, name, specification, unit, category_code, category_name, purchasable \
                     FROM lab_purchase_catalog \
                     WHERE strpos(lower(concat_ws(' ', code, name, specification, category_name)), lower($1)) > 0 \
                     ORDER BY {order_expr}, purchasable DESC, code LIMIT 30 OFFSET $2"
                ),
                &[&kw, &offset],
            )?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "code": r.get::<_, String>(0),
                        "name": r.get::<_, String>(1),
                        "spec": r.get::<_, String>(2),
                        "unit": r.get::<_, String>(3),
                        "categoryCode": r.get::<_, String>(4),
                        "categoryName": r.get::<_, String>(5),
                        "purchasable": r.get::<_, bool>(6),
                    })
                })
                .collect();
            Ok(json!({ "items": items, "total": total, "pageSize": 30 }))
        })
        .await?;

    Ok(ajax_ok(res))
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
    let mode_for_db = mode.clone();
    let total = state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.query("SELECT pg_advisory_xact_lock(74265, 1)", &[])?;
            if mode_for_db == "replace" {
                tx.execute("DELETE FROM lab_purchase_catalog", &[])?;
            }
            for chunk in parsed.chunks(INSERT_BATCH_SIZE) {
                let mut sql = String::from(
                    "INSERT INTO lab_purchase_catalog(code, name, specification, unit, category_code, category_name, purchasable) VALUES ",
                );
                let mut params: Vec<&(dyn postgres::types::ToSql + Sync)> =
                    Vec::with_capacity(chunk.len() * 7);
                for (i, (code, name, spec, unit, cat_code, cat_name, purch)) in chunk.iter().enumerate() {
                    if i > 0 {
                        sql.push(',');
                    }
                    let b = i * 7;
                    sql.push_str(&format!(
                        "(${}, ${}, ${}, ${}, ${}, ${}, ${})",
                        b + 1,
                        b + 2,
                        b + 3,
                        b + 4,
                        b + 5,
                        b + 6,
                        b + 7
                    ));
                    params.push(code);
                    params.push(name);
                    params.push(spec);
                    params.push(unit);
                    params.push(cat_code);
                    params.push(cat_name);
                    params.push(purch);
                }
                if mode_for_db == "update" {
                    sql.push_str(
                        " ON CONFLICT (code) DO UPDATE SET \
                         name = EXCLUDED.name, \
                         specification = EXCLUDED.specification, \
                         unit = EXCLUDED.unit, \
                         category_code = EXCLUDED.category_code, \
                         category_name = EXCLUDED.category_name, \
                         purchasable = EXCLUDED.purchasable",
                    );
                }
                tx.execute(&sql, &params)?;
            }
            let total: i64 = tx
                .query_one("SELECT count(*) FROM lab_purchase_catalog", &[])?
                .get(0);
            tx.commit()?;
            Ok(total)
        })
        .await?;

    Ok(ajax_ok(json!({
        "imported": count,
        "mode": mode,
        "total": total,
        "streaming": streaming
    })))
}
