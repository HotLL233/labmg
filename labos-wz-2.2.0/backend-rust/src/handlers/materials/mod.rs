pub mod arrivals;
pub mod backup_engine;
pub mod batch4;
pub mod batch5;
pub mod batch6;
pub mod catalog;
pub mod dict;
pub mod exports;
pub mod extras;
pub mod issues;
pub mod material_images;
pub mod opening_counts;
pub mod purchase_catalog;
pub mod requests;
pub mod stock;
pub mod storage_recommend;

use crate::db::PgCached;
use crate::error::AppError;

pub fn like_contains_lower(q: &str) -> String {
    let lower = q.trim().to_lowercase();
    let mut out = String::with_capacity(lower.len() + 2);
    out.push('%');
    for ch in lower.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

pub fn keyword_order_expr(kw_param: &str, name_expr: &str, code_expr: &str) -> String {
    format!(
        "CASE WHEN {kw} = '' THEN 0 \
         WHEN lower(btrim({name})) = lower(btrim({kw})) OR lower(btrim({code})) = lower(btrim({kw})) THEN 0 \
         WHEN strpos(lower(btrim({name})), lower(btrim({kw}))) = 1 OR strpos(lower(btrim({code})), lower(btrim({kw}))) = 1 THEN 1 \
         WHEN strpos(lower({name}), lower(btrim({kw}))) > 0 THEN 2 \
         ELSE 3 END ASC, \
         CASE WHEN {kw} = '' THEN 0 ELSE length(btrim({name})) END ASC",
        kw = kw_param,
        name = name_expr,
        code = code_expr,
    )
}

pub fn require_positive_id(raw: &str, name: &str) -> Result<i64, AppError> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad(format!("{name}无效")))
}

pub fn parse_page_params(
    page_raw: Option<&str>,
    size_raw: Option<&str>,
    default_size: i64,
    max_size: i64,
) -> Result<(i64, i64), AppError> {
    let page = match page_raw {
        Some(s) if !s.trim().is_empty() => s
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 1 && *v <= 1_000_000)
            .ok_or_else(|| AppError::bad("页码无效"))?,
        _ => 1,
    };
    let size = match size_raw {
        Some(s) if !s.trim().is_empty() => s
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|v| *v >= 1 && *v <= max_size)
            .ok_or_else(|| AppError::bad("分页大小无效"))?,
        _ => default_size,
    };
    Ok((page, size))
}

pub fn extract_if_none_match(headers: &axum::http::HeaderMap) -> String {
    let raw = headers
        .get(axum::http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim();
    if raw.is_empty() {
        return String::new();
    }
    raw.split(',')
        .next()
        .unwrap_or("")
        .trim()
        .trim_start_matches("W/")
        .trim_matches('"')
        .to_string()
}

fn format_seq_number(template: &str, padding: i32, yyyy: &str, mm: &str, dd: &str, seq: i64) -> String {
    let seq_str = format!("{:0width$}", seq, width = padding as usize);
    template
        .replace("{YYYY}", yyyy)
        .replace("{MM}", mm)
        .replace("{DD}", dd)
        .replace("{SEQ}", &seq_str)
}

pub async fn next_number<C: PgCached + Sync>(conn: &C, kind: &str, date_str: &str) -> Result<String, AppError> {
    let row = conn
        .query_one_c(
            "UPDATE lab_number_rule SET last_seq = last_seq + 1 WHERE kind = $1 RETURNING template, padding, last_seq",
            &[&kind],
        )
        .await
        .map_err(|_| AppError::bad("编号规则不存在"))?;
    let template: String = row.get(0);
    let padding: i32 = row.get(1);
    let next_seq: i64 = row.get(2);

    let mut parts = date_str.split('-');
    let yyyy = parts.next().unwrap_or("2026");
    let mm = parts.next().unwrap_or("01");
    let dd = parts.next().unwrap_or("01");

    Ok(format_seq_number(&template, padding, yyyy, mm, dd, next_seq))
}

pub async fn next_number_batch<C: PgCached + Sync>(
    conn: &C,
    kind: &str,
    date_str: &str,
    count: i64,
) -> Result<Vec<String>, AppError> {
    if count <= 0 {
        return Ok(Vec::new());
    }
    let row = conn
        .query_one_c(
            "UPDATE lab_number_rule SET last_seq = last_seq + $2 WHERE kind = $1 RETURNING template, padding, last_seq",
            &[&kind, &count],
        )
        .await
        .map_err(|_| AppError::bad("编号规则不存在"))?;
    let template: String = row.get(0);
    let padding: i32 = row.get(1);
    let end_seq: i64 = row.get(2);
    let start_seq = end_seq - count + 1;

    let mut parts = date_str.split('-');
    let yyyy = parts.next().unwrap_or("2026");
    let mm = parts.next().unwrap_or("01");
    let dd = parts.next().unwrap_or("01");

    let mut out = Vec::with_capacity(count as usize);
    for seq in start_seq..=end_seq {
        out.push(format_seq_number(&template, padding, yyyy, mm, dd, seq));
    }
    Ok(out)
}
