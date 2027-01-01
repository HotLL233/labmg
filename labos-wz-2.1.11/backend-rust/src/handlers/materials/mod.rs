pub mod arrivals;
pub mod batch4;
pub mod batch5;
pub mod batch6;
pub mod catalog;
pub mod dict;
pub mod exports;
pub mod extras;
pub mod issues;
pub mod opening_counts;
pub mod purchase_catalog;
pub mod requests;
pub mod stock;

use crate::error::AppError;
use postgres::GenericClient;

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

pub fn next_number<C: GenericClient>(conn: &mut C, kind: &str, date_str: &str) -> Result<String, AppError> {
    let row = conn
        .query_one(
            "SELECT template, padding, last_seq FROM lab_number_rule WHERE kind = $1 FOR UPDATE",
            &[&kind],
        )
        .map_err(|_| AppError::bad("编号规则不存在"))?;
    let template: String = row.get(0);
    let padding: i32 = row.get(1);
    let last_seq: i64 = row.get(2);
    let next_seq = last_seq + 1;
    conn.execute(
        "UPDATE lab_number_rule SET last_seq = $1 WHERE kind = $2",
        &[&next_seq, &kind],
    )?;

    let parts: Vec<&str> = date_str.split('-').collect();
    let yyyy = parts.first().copied().unwrap_or("2026");
    let mm = parts.get(1).copied().unwrap_or("01");
    let dd = parts.get(2).copied().unwrap_or("01");
    let seq_str = format!("{:0width$}", next_seq, width = padding as usize);

    Ok(template
        .replace("{YYYY}", yyyy)
        .replace("{MM}", mm)
        .replace("{DD}", dd)
        .replace("{SEQ}", &seq_str))
}
