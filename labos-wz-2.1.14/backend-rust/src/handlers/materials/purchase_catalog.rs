use crate::auth::AuthUser;
use crate::error::{ajax_ok, AppError};
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Multipart, Query, State},
    Json,
};
use calamine::{open_workbook_auto_from_rs, DataType, Reader};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

const HEADERS: &[&str] = &[
    "存货编码",
    "存货名称",
    "规格型号",
    "主计量单位名称",
    "存货大类编码",
    "存货大类名称",
    "是否采购",
];
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 20_000;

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

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename = String::new();
    while let Some(field) = multipart.next_field().await.map_err(|_| AppError::bad("无法读取上传表单"))? {
        if field.name() == Some("file") {
            filename = field.file_name().unwrap_or("").to_string();
            let data = field.bytes().await.map_err(|_| AppError::bad("无法读取上传文件"))?;
            file_bytes = Some(data.to_vec());
            break;
        }
    }

    if !filename.to_ascii_lowercase().ends_with(".xls") && !filename.to_ascii_lowercase().ends_with(".xlsx") {
        return Err(AppError::bad("请选择公司导出的 .xls 存货档案"));
    }
    let bytes = file_bytes.ok_or_else(|| AppError::bad("请选择上传文件"))?;
    if bytes.len() < 8 || bytes.len() > MAX_BYTES {
        return Err(AppError::bad("请选择不超过 8 MiB 的公司存货档案 .xls 文件"));
    }

    let parsed = tokio::task::spawn_blocking(move || -> Result<Vec<(String, String, String, String, String, String, bool)>, AppError> {
        let mut wb = open_workbook_auto_from_rs(Cursor::new(bytes))
            .map_err(|_| AppError::bad("无法读取公司存货档案，请使用 Excel 97–2003 .xls 原文件"))?;
        let sheets = wb.sheet_names().to_vec();
        if sheets.len() != 1 {
            return Err(AppError::bad("请选择含一个存货档案工作表的公司导出文件"));
        }
        let range = wb
            .worksheet_range(&sheets[0])
            .map_err(|_| AppError::bad("无法读取工作表数据"))?;
        if range.height() == 0 || range.height() > MAX_ROWS + 1 {
            return Err(AppError::bad("缺少表头，或明细超过 20,000 行"));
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
                && code.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'));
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
                return Err(AppError::bad(format!("第 {} 行编码重复，或档案字段无效", idx + 2)));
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
    })
    .await
    .map_err(AppError::internal)??;

    let count = parsed.len();
    state
        .db
        .run(move |conn| {
            let mut tx = conn.transaction()?;
            tx.query("SELECT pg_advisory_xact_lock(74265, 1)", &[])?;
            tx.execute("DELETE FROM lab_purchase_catalog", &[])?;
            for (code, name, spec, unit, cat_code, cat_name, purch) in parsed {
                tx.execute(
                    "INSERT INTO lab_purchase_catalog(code, name, specification, unit, category_code, category_name, purchasable) \
                     VALUES($1, $2, $3, $4, $5, $6, $7)",
                    &[&code, &name, &spec, &unit, &cat_code, &cat_name, &purch],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;

    Ok(ajax_ok(json!({ "imported": count })))
}
