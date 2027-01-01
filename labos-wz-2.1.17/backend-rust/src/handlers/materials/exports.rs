use crate::auth::AuthUser;
use crate::db::PgCached;
use crate::error::{ajax_ok, json_bytes_response, AppError};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;

fn fmt_scaled(m: i64, places: u32) -> f64 {
    m as f64 / 10_f64.powi(places as i32)
}

fn request_state_label(status: &str, req_at: bool, app_at: bool, ret_at: bool) -> &'static str {
    if status != "draft" {
        return match status {
            "submitted" | "partial" | "completed" => "已提交",
            "cancelled" => "已取消",
            _ => "其他",
        };
    }
    if app_at {
        "审核通过 · 待提交"
    } else if req_at {
        "待复核"
    } else if ret_at {
        "已退回"
    } else {
        "草稿"
    }
}

pub async fn export_stock_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<impl IntoResponse, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有导出物资报表权限"));
    }
    let report_type = q.get("type").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "stock".to_string());
    let show_amount = auth.has_permi("materials:amount:read");

    match report_type.as_str() {
        "requests" => {
            let req_id: Option<i64> = q.get("requestId").filter(|s| !s.is_empty()).and_then(|s| s.parse().ok());
            let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
            let status = q.get("status").map(|s| s.trim().to_string()).unwrap_or_default();
            let from_dt = q.get("from").map(|s| s.trim().to_string()).unwrap_or_default();
            let to_dt = q.get("to").map(|s| s.trim().to_string()).unwrap_or_default();
            let (orders, lines, events) = {
                let conn = state.db.get().await?;
                let has_kw = !kw.is_empty();
                let kw_like = if has_kw {
                    crate::handlers::materials::like_contains_lower(&kw)
                } else {
                    String::new()
                };
                let id_rows = if has_kw {
                    conn.query_c(
                        "SELECT r.id FROM lab_request r \
                         WHERE ($1::bigint IS NULL OR r.id = $1) \
                           AND lower(COALESCE(r.no, '') || ' ' || COALESCE(r.title, '') || ' ' || COALESCE(r.purpose, '')) LIKE $2 ESCAPE '\\' \
                           AND ($3 = '' OR ($3 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $3) \
                           AND ($4 = '' OR r.created_at >= NULLIF($4::text, '')::date) \
                           AND ($5 = '' OR r.created_at < (NULLIF($5::text, '')::date + 1)) \
                         ORDER BY r.id DESC LIMIT 1000",
                        &[&req_id, &kw_like, &status, &from_dt, &to_dt],
                    )
                    .await?
                } else {
                    conn.query_c(
                        "SELECT r.id FROM lab_request r \
                         WHERE ($1::bigint IS NULL OR r.id = $1) \
                           AND ($2 = '' OR ($2 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $2) \
                           AND ($3 = '' OR r.created_at >= NULLIF($3::text, '')::date) \
                           AND ($4 = '' OR r.created_at < (NULLIF($4::text, '')::date + 1)) \
                         ORDER BY r.id DESC LIMIT 1000",
                        &[&req_id, &status, &from_dt, &to_dt],
                    )
                    .await?
                };
                let matched_ids: Vec<i64> = id_rows.into_iter().map(|r| r.get(0)).collect();
                let (ord_rows, line_rows, ev_rows) = if matched_ids.is_empty() {
                    (Vec::new(), Vec::new(), Vec::new())
                } else {
                    let ord_rows = conn
                        .query_c(
                            "SELECT r.id, r.no, r.title, r.purpose, r.status, r.revision, \
                                    COALESCE(u.nick_name, u.user_name, ''), COALESCE(to_char(r.submitted_at, 'YYYY-MM-DD HH24:MI'), ''), \
                                    r.review_requested_at IS NOT NULL, r.review_approved_at IS NOT NULL, r.review_returned_at IS NOT NULL \
                             FROM lab_request r LEFT JOIN sys_user u ON u.user_id = r.created_by \
                             WHERE r.id = ANY($1) \
                             ORDER BY r.id DESC",
                            &[&matched_ids],
                        )
                        .await?;
                    let line_rows = conn
                        .query_c(
                            "SELECT r.no, COALESCE(l.snapshot->>'code', COALESCE(m.code, '')), \
                                    COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), COALESCE(c.name, ''), \
                                    COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
                                    COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
                                    COALESCE(g.name, ''), l.warehouse, l.qty_m, COALESCE(l.purpose, ''), \
                                    COALESCE(lu.nick_name, lu.user_name, ''), COALESCE(l.manufacturer, ''), \
                                    CASE WHEN l.material_id IS NULL THEN '待关联' ELSE '已关联' END \
                             FROM lab_request_line l \
                             JOIN lab_request r ON r.id = l.request_id \
                             LEFT JOIN lab_material m ON m.id = l.material_id \
                             LEFT JOIN lab_material_category c ON c.id = l.category_id \
                             LEFT JOIN lab_material_region g ON g.id = l.region_id \
                             LEFT JOIN sys_user lu ON lu.user_id = COALESCE(l.author_id, r.created_by) \
                             WHERE r.id = ANY($1) \
                             ORDER BY r.id DESC, l.id ASC LIMIT 5000",
                            &[&matched_ids],
                        )
                        .await?;
                    let ev_rows = conn
                        .query_c(
                            "SELECT e.id, e.type, e.request_revision, \
                                    COALESCE(l.snapshot->>'code', COALESCE(m.code, '')), \
                                    COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), \
                                    COALESCE(c.name, ''), COALESCE(g.name, ''), COALESCE(s.warehouse, l.warehouse), \
                                    e.qty_m, e.rejected_m, e.closed_m, e.amount_cents, COALESCE(e.reason, ''), \
                                    COALESCE(e.event_date::text, to_char(e.created_at, 'YYYY-MM-DD')), \
                                    COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
                                    COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
                                    COALESCE(l.manufacturer, ''), COALESCE(s.batch, ''), \
                                    COALESCE(s.expiry_date::text, ''), COALESCE(u.nick_name, u.user_name, ''), \
                                    to_char(e.created_at, 'YYYY-MM-DD HH24:MI'), e.arrival_id \
                             FROM lab_receipt e \
                             JOIN lab_request_line l ON l.id = e.line_id \
                             JOIN lab_request r ON r.id = l.request_id \
                             LEFT JOIN lab_material m ON m.id = l.material_id \
                             LEFT JOIN lab_material_category c ON c.id = l.category_id \
                             LEFT JOIN lab_material_region g ON g.id = l.region_id \
                             LEFT JOIN lab_stock s ON s.id = e.stock_id \
                             LEFT JOIN sys_user u ON u.user_id = e.created_by \
                             WHERE r.id = ANY($1) \
                             ORDER BY e.id DESC LIMIT 5000",
                            &[&matched_ids],
                        )
                        .await?;
                    (ord_rows, line_rows, ev_rows)
                };
                drop(conn);
                let orders_v: Vec<_> = ord_rows
                    .into_iter()
                    .map(|r| {
                        let st: String = r.get(4);
                        (
                            r.get::<_, String>(1),
                            r.get::<_, String>(2),
                            r.get::<_, String>(3),
                            request_state_label(&st, r.get(8), r.get(9), r.get(10)).to_string(),
                            r.get::<_, i32>(5),
                            r.get::<_, String>(6),
                            r.get::<_, String>(7),
                        )
                    })
                    .collect();
                let lines_v: Vec<_> = line_rows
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
                            crate::handlers::materials::dict::warehouse_name(&r.get::<_, String>(7)).to_string(),
                            r.get::<_, i64>(8),
                            r.get::<_, String>(9),
                            r.get::<_, String>(10),
                            r.get::<_, String>(11),
                            r.get::<_, String>(12),
                        )
                    })
                    .collect();
                let ev_v: Vec<_> = ev_rows
                    .into_iter()
                    .map(|r| {
                        (
                            r.get::<_, i64>(0),
                            r.get::<_, String>(1),
                            r.get::<_, i32>(2),
                            r.get::<_, String>(3),
                            r.get::<_, String>(4),
                            r.get::<_, String>(5),
                            r.get::<_, String>(6),
                            crate::handlers::materials::dict::warehouse_name(&r.get::<_, String>(7)).to_string(),
                            r.get::<_, i64>(8),
                            r.get::<_, i64>(9),
                            r.get::<_, i64>(10),
                            r.get::<_, i64>(11),
                            r.get::<_, String>(12),
                            r.get::<_, String>(13),
                            r.get::<_, String>(14),
                            r.get::<_, String>(15),
                            r.get::<_, String>(16),
                            r.get::<_, String>(17),
                            r.get::<_, String>(18),
                            r.get::<_, String>(19),
                            r.get::<_, String>(20),
                            r.get::<_, Option<i64>>(21),
                        )
                    })
                    .collect();
                (orders_v, lines_v, ev_v)
            };
            let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
                let mut wb = Workbook::new();
                let header_fmt = Format::new().set_bold();
                let s1 = wb.add_worksheet();
                s1.set_name("申报单信息").map_err(AppError::internal)?;
                for (c, h) in ["单号", "主题", "说明", "状态", "修订版", "创建人", "提交时间"].iter().enumerate() {
                    s1.write_string_with_format(0, c as u16, *h, &header_fmt).map_err(AppError::internal)?;
                }
                for (i, o) in orders.into_iter().enumerate() {
                    let r = (i + 1) as u32;
                    s1.write_string(r, 0, &o.0).map_err(AppError::internal)?;
                    s1.write_string(r, 1, &o.1).map_err(AppError::internal)?;
                    s1.write_string(r, 2, &o.2).map_err(AppError::internal)?;
                    s1.write_string(r, 3, &o.3).map_err(AppError::internal)?;
                    s1.write_number(r, 4, o.4 as f64).map_err(AppError::internal)?;
                    s1.write_string(r, 5, &o.5).map_err(AppError::internal)?;
                    s1.write_string(r, 6, &o.6).map_err(AppError::internal)?;
                }
                let s2 = wb.add_worksheet();
                s2.set_name("申报明细").map_err(AppError::internal)?;
                for (c, h) in ["单号", "物资编码", "名称", "分类", "规格", "单位", "归属区域", "仓库", "申报数量", "用途", "填报人", "厂家", "物资信息状态"].iter().enumerate() {
                    s2.write_string_with_format(0, c as u16, *h, &header_fmt).map_err(AppError::internal)?;
                }
                for (i, l) in lines.into_iter().enumerate() {
                    let r = (i + 1) as u32;
                    s2.write_string(r, 0, &l.0).map_err(AppError::internal)?;
                    s2.write_string(r, 1, &l.1).map_err(AppError::internal)?;
                    s2.write_string(r, 2, &l.2).map_err(AppError::internal)?;
                    s2.write_string(r, 3, &l.3).map_err(AppError::internal)?;
                    s2.write_string(r, 4, &l.4).map_err(AppError::internal)?;
                    s2.write_string(r, 5, &l.5).map_err(AppError::internal)?;
                    s2.write_string(r, 6, &l.6).map_err(AppError::internal)?;
                    s2.write_string(r, 7, &l.7).map_err(AppError::internal)?;
                    s2.write_number(r, 8, fmt_scaled(l.8, 3)).map_err(AppError::internal)?;
                    s2.write_string(r, 9, &l.9).map_err(AppError::internal)?;
                    s2.write_string(r, 10, &l.10).map_err(AppError::internal)?;
                    s2.write_string(r, 11, &l.11).map_err(AppError::internal)?;
                    s2.write_string(r, 12, &l.12).map_err(AppError::internal)?;
                }
                let s3 = wb.add_worksheet();
                s3.set_name("验收流水").map_err(AppError::internal)?;
                let mut ev_heads = vec!["事件ID", "类型", "申报修订版", "物资编码", "名称", "分类", "区域", "仓库", "合格数量", "拒收数量", "结案数量"];
                if show_amount {
                    ev_heads.push("合格总金额（元）");
                }
                ev_heads.extend_from_slice(&["原因", "日期", "规格", "单位", "厂家", "批号", "有效期", "验收人", "验收时间", "到货登记ID"]);
                for (c, h) in ev_heads.iter().enumerate() {
                    s3.write_string_with_format(0, c as u16, *h, &header_fmt).map_err(AppError::internal)?;
                }
                for (i, e) in events.into_iter().enumerate() {
                    let r = (i + 1) as u32;
                    s3.write_number(r, 0, e.0 as f64).map_err(AppError::internal)?;
                    s3.write_string(r, 1, &e.1).map_err(AppError::internal)?;
                    s3.write_number(r, 2, e.2 as f64).map_err(AppError::internal)?;
                    s3.write_string(r, 3, &e.3).map_err(AppError::internal)?;
                    s3.write_string(r, 4, &e.4).map_err(AppError::internal)?;
                    s3.write_string(r, 5, &e.5).map_err(AppError::internal)?;
                    s3.write_string(r, 6, &e.6).map_err(AppError::internal)?;
                    s3.write_string(r, 7, &e.7).map_err(AppError::internal)?;
                    s3.write_number(r, 8, fmt_scaled(e.8, 3)).map_err(AppError::internal)?;
                    s3.write_number(r, 9, fmt_scaled(e.9, 3)).map_err(AppError::internal)?;
                    s3.write_number(r, 10, fmt_scaled(e.10, 3)).map_err(AppError::internal)?;
                    let mut col = 11u16;
                    if show_amount {
                        s3.write_number(r, col, fmt_scaled(e.11, 2)).map_err(AppError::internal)?;
                        col += 1;
                    }
                    s3.write_string(r, col, &e.12).map_err(AppError::internal)?;
                    s3.write_string(r, col + 1, &e.13).map_err(AppError::internal)?;
                    s3.write_string(r, col + 2, &e.14).map_err(AppError::internal)?;
                    s3.write_string(r, col + 3, &e.15).map_err(AppError::internal)?;
                    s3.write_string(r, col + 4, &e.16).map_err(AppError::internal)?;
                    s3.write_string(r, col + 5, &e.17).map_err(AppError::internal)?;
                    s3.write_string(r, col + 6, &e.18).map_err(AppError::internal)?;
                    s3.write_string(r, col + 7, &e.19).map_err(AppError::internal)?;
                    s3.write_string(r, col + 8, &e.20).map_err(AppError::internal)?;
                    if let Some(aid) = e.21 {
                        s3.write_number(r, col + 9, aid as f64).map_err(AppError::internal)?;
                    }
                }
                wb.save_to_buffer().map_err(AppError::internal)
            })
            .await
            .map_err(AppError::internal)??;
            return Ok((
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-requests-report.xlsx\""),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                bytes,
            ));
        }
        "issues" => {
            let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
            let status = q.get("status").map(|s| s.trim().to_string()).unwrap_or_default();
            let from_dt = q.get("from").map(|s| s.trim().to_string()).unwrap_or_default();
            let to_dt = q.get("to").map(|s| s.trim().to_string()).unwrap_or_default();
            let rows_data = {
                let has_kw = !kw.is_empty();
                let kw_like = if has_kw {
                    crate::handlers::materials::like_contains_lower(&kw)
                } else {
                    String::new()
                };
                let (amt_expr, mv_join) = if show_amount {
                    (
                        "COALESCE(-mv.amt, 0)::bigint",
                        "LEFT JOIN LATERAL (SELECT sum(m0.amount_cents) AS amt FROM lab_movement m0 WHERE i.status = 'issued' AND m0.stock_id = i.stock_id AND m0.source = 'issue:' || i.id) mv ON true",
                    )
                } else {
                    ("0::bigint", "")
                };
                let conn = state.db.get().await?;
                let rows = if has_kw {
                    conn.query_c(
                        &format!(
                            "SELECT i.id, i.status, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                                    COALESCE(g.name, ''), s.warehouse, COALESCE(s.batch, ''), COALESCE(s.expiry_date::text, ''), \
                                    i.qty_m, {amt_expr}, COALESCE(i.purpose, ''), \
                                    COALESCE(cu.nick_name, cu.user_name, ''), COALESCE(pu.nick_name, pu.user_name, ''), \
                                    COALESCE(i.recipient_name, ''), COALESCE(i.reason, ''), \
                                    to_char(i.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(to_char(i.processed_at, 'YYYY-MM-DD HH24:MI'), '') \
                             FROM lab_issue i \
                             JOIN lab_stock s ON s.id = i.stock_id \
                             JOIN lab_material m ON m.id = s.material_id \
                             LEFT JOIN lab_material_region g ON g.id = s.region_id \
                             LEFT JOIN sys_user cu ON cu.user_id = i.created_by \
                             LEFT JOIN sys_user pu ON pu.user_id = i.processed_by \
                             {mv_join} \
                             WHERE lower(concat_ws(' ', m.code, m.name, m.specification, i.purpose, COALESCE(cu.nick_name,''))) LIKE $1 ESCAPE '\\' \
                               AND ($2 = '' OR i.status = $2) \
                               AND ($3 = '' OR i.created_at >= NULLIF($3::text, '')::date) \
                               AND ($4 = '' OR i.created_at < (NULLIF($4::text, '')::date + 1)) \
                             ORDER BY i.id DESC LIMIT 5000"
                        ),
                        &[&kw_like, &status, &from_dt, &to_dt],
                    )
                    .await?
                } else {
                    conn.query_c(
                        &format!(
                            "SELECT i.id, i.status, m.code, m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), \
                                    COALESCE(g.name, ''), s.warehouse, COALESCE(s.batch, ''), COALESCE(s.expiry_date::text, ''), \
                                    i.qty_m, {amt_expr}, COALESCE(i.purpose, ''), \
                                    COALESCE(cu.nick_name, cu.user_name, ''), COALESCE(pu.nick_name, pu.user_name, ''), \
                                    COALESCE(i.recipient_name, ''), COALESCE(i.reason, ''), \
                                    to_char(i.created_at, 'YYYY-MM-DD HH24:MI'), COALESCE(to_char(i.processed_at, 'YYYY-MM-DD HH24:MI'), '') \
                             FROM lab_issue i \
                             JOIN lab_stock s ON s.id = i.stock_id \
                             JOIN lab_material m ON m.id = s.material_id \
                             LEFT JOIN lab_material_region g ON g.id = s.region_id \
                             LEFT JOIN sys_user cu ON cu.user_id = i.created_by \
                             LEFT JOIN sys_user pu ON pu.user_id = i.processed_by \
                             {mv_join} \
                             WHERE ($1 = '' OR i.status = $1) \
                               AND ($2 = '' OR i.created_at >= NULLIF($2::text, '')::date) \
                               AND ($3 = '' OR i.created_at < (NULLIF($3::text, '')::date + 1)) \
                             ORDER BY i.id DESC LIMIT 5000"
                        ),
                        &[&status, &from_dt, &to_dt],
                    )
                    .await?
                };
                drop(conn);
                rows.into_iter()
                    .map(|r| {
                        let st: String = r.get(1);
                        let label = match st.as_str() {
                            "pending" => "待发放",
                            "pending_review" => "待复核",
                            "issued" => "已发放",
                            "rejected" => "已驳回",
                            "cancelled" => "已取消",
                            _ => "其他",
                        }
                        .to_string();
                        (
                            r.get::<_, i64>(0),
                            label,
                            st == "issued",
                            r.get::<_, String>(2),
                            r.get::<_, String>(3),
                            r.get::<_, String>(4),
                            r.get::<_, String>(5),
                            r.get::<_, String>(6),
                            crate::handlers::materials::dict::warehouse_name(&r.get::<_, String>(7)).to_string(),
                            r.get::<_, String>(8),
                            r.get::<_, String>(9),
                            r.get::<_, i64>(10),
                            r.get::<_, i64>(11),
                            r.get::<_, String>(12),
                            r.get::<_, String>(13),
                            r.get::<_, String>(14),
                            r.get::<_, String>(15),
                            r.get::<_, String>(16),
                            r.get::<_, String>(17),
                            r.get::<_, String>(18),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
                let mut wb = Workbook::new();
                let sheet = wb.add_worksheet();
                sheet.set_name("领用记录").map_err(AppError::internal)?;
                let header_fmt = Format::new().set_bold();
                let mut headers = vec!["领用ID", "状态", "物资编码", "名称", "规格", "单位", "区域", "仓库", "批号", "有效期", "申请数量"];
                if show_amount {
                    headers.push("发放金额（元）");
                }
                headers.extend_from_slice(&["用途", "申请人", "办理人", "实际收领人", "处理原因", "申请时间", "处理时间"]);
                for (c, h) in headers.iter().enumerate() {
                    sheet.write_string_with_format(0, c as u16, *h, &header_fmt).map_err(AppError::internal)?;
                }
                for (idx, r) in rows_data.into_iter().enumerate() {
                    let row_idx = (idx + 1) as u32;
                    sheet.write_number(row_idx, 0, r.0 as f64).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 1, &r.1).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 2, &r.3).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 3, &r.4).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 4, &r.5).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 5, &r.6).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 6, &r.7).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 7, &r.8).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 8, &r.9).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, 9, &r.10).map_err(AppError::internal)?;
                    sheet.write_number(row_idx, 10, fmt_scaled(r.11, 3)).map_err(AppError::internal)?;
                    let mut col = 11u16;
                    if show_amount {
                        if r.2 {
                            sheet.write_number(row_idx, col, fmt_scaled(r.12, 2)).map_err(AppError::internal)?;
                        }
                        col += 1;
                    }
                    sheet.write_string(row_idx, col, &r.13).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 1, &r.14).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 2, &r.15).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 3, &r.16).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 4, &r.17).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 5, &r.18).map_err(AppError::internal)?;
                    sheet.write_string(row_idx, col + 6, &r.19).map_err(AppError::internal)?;
                }
                wb.save_to_buffer().map_err(AppError::internal)
            })
            .await
            .map_err(AppError::internal)??;
            return Ok((
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-issues-report.xlsx\""),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                bytes,
            ));
        }
        _ => {}
    }

    let warehouse = q.get("warehouse").map(|s| s.trim().to_string()).unwrap_or_default();
    let rows_data = {
        let conn = state.db.get().await?;
        let rows = conn
            .query_c(
                "SELECT m.code, m.name, m.specification, m.unit, s.warehouse, COALESCE(g.name,''), \
                 s.batch, COALESCE(s.expiry_date::text,''), s.qty_m, s.amount_cents, s.location \
                 FROM lab_stock s \
                 JOIN lab_material m ON m.id = s.material_id \
                 LEFT JOIN lab_material_category cat ON cat.id = m.category_id \
                 LEFT JOIN lab_material_region g ON g.id = s.region_id \
                 WHERE ($1 = '' OR ($1 = 'REAGENT_CONSUMABLE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'reagent_consumable') OR ($1 = 'OFFICE' AND COALESCE(cat.ledger_type, 'reagent_consumable') = 'office') OR s.warehouse = $1) \
                 ORDER BY s.warehouse, m.code, s.id",
                &[&warehouse],
            )
            .await?;
        drop(conn);
        rows.into_iter()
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
            .collect::<Vec<_>>()
    };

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

async fn build_catalog_workbook(state: &AppState, template: bool, kw: String) -> Result<Vec<u8>, AppError> {
    let (rows_data, categories) = {
        let conn = state.db.get().await?;
        let cats: Vec<String> = conn
            .query_c("SELECT name FROM lab_material_category WHERE active ORDER BY id LIMIT 5000", &[])
            .await?
            .into_iter()
            .map(|r| r.get(0))
            .collect();
        let items = if template {
            vec![]
        } else {
            let has_kw = !kw.is_empty();
            let kw_like = if has_kw {
                crate::handlers::materials::like_contains_lower(&kw)
            } else {
                String::new()
            };
            if has_kw {
                conn.query_c(
                    "SELECT m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), COALESCE(c.name, ''), \
                            m.tracking_mode, COALESCE(m.remark, ''), COALESCE(m.cas_number, ''), \
                            COALESCE(m.purity, ''), COALESCE(m.storage_conditions, ''), COALESCE(m.sds_url, ''), \
                            COALESCE(m.certificate_no, ''), COALESCE(m.standard_value, ''), \
                            COALESCE(m.standard_value_unit, ''), COALESCE(m.uncertainty, ''), COALESCE(m.traceability, '') \
                     FROM lab_material m LEFT JOIN lab_material_category c ON c.id = m.category_id \
                     WHERE lower(concat_ws(' ', m.code, m.name, m.specification)) LIKE $1 ESCAPE '\\' \
                     ORDER BY m.id DESC LIMIT 5000",
                    &[&kw_like],
                )
                .await?
            } else {
                conn.query_c(
                    "SELECT m.name, COALESCE(m.specification, ''), COALESCE(m.unit, ''), COALESCE(c.name, ''), \
                            m.tracking_mode, COALESCE(m.remark, ''), COALESCE(m.cas_number, ''), \
                            COALESCE(m.purity, ''), COALESCE(m.storage_conditions, ''), COALESCE(m.sds_url, ''), \
                            COALESCE(m.certificate_no, ''), COALESCE(m.standard_value, ''), \
                            COALESCE(m.standard_value_unit, ''), COALESCE(m.uncertainty, ''), COALESCE(m.traceability, '') \
                     FROM lab_material m LEFT JOIN lab_material_category c ON c.id = m.category_id \
                     ORDER BY m.id DESC LIMIT 5000",
                    &[],
                )
                .await?
            }
            .into_iter()
            .map(|r| {
                let tm: String = r.get(4);
                vec![
                    r.get::<_, String>(0),
                    r.get::<_, String>(1),
                    r.get::<_, String>(2),
                    r.get::<_, String>(3),
                    if tm == "unit" { "逐件".to_string() } else { "数量".to_string() },
                    r.get::<_, String>(5),
                    r.get::<_, String>(6),
                    r.get::<_, String>(7),
                    r.get::<_, String>(8),
                    r.get::<_, String>(9),
                    r.get::<_, String>(10),
                    r.get::<_, String>(11),
                    r.get::<_, String>(12),
                    r.get::<_, String>(13),
                    r.get::<_, String>(14),
                ]
            })
            .collect()
        };
        drop(conn);
        (items, cats)
    };

    tokio::task::spawn_blocking(move || -> Result<Vec<u8>, AppError> {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("物资信息").map_err(AppError::internal)?;
        let header_fmt = Format::new().set_bold();
        let headers = [
            "物资名称", "规格", "单位", "物资分类", "管理方式", "物资备注",
            "CAS号", "纯度／浓度", "储存条件", "SDS链接", "证书编号",
            "标准值", "标准值单位", "不确定度", "溯源信息",
        ];
        for (c, h) in headers.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, *h, &header_fmt).map_err(AppError::internal)?;
        }
        for (idx, row) in rows_data.into_iter().enumerate() {
            let r = (idx + 1) as u32;
            for (c, val) in row.iter().enumerate() {
                if !val.is_empty() {
                    ws.write_string(r, c as u16, val).map_err(AppError::internal)?;
                }
            }
        }
        let cat_ws = wb.add_worksheet();
        cat_ws.set_name("分类参考").map_err(AppError::internal)?;
        cat_ws.write_string_with_format(0, 0, "物资分类", &header_fmt).map_err(AppError::internal)?;
        for (idx, name) in categories.into_iter().enumerate() {
            cat_ws.write_string((idx + 1) as u32, 0, &name).map_err(AppError::internal)?;
        }
        wb.save_to_buffer().map_err(AppError::internal)
    })
    .await
    .map_err(AppError::internal)?
}

pub async fn catalog_template_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<impl IntoResponse, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有下载物资档案模板权限"));
    }
    let bytes = if let Some(b) = state.read_cache.get_catalog_template_xlsx() {
        b
    } else {
        let raw = build_catalog_workbook(&state, true, String::new()).await?;
        let b = Bytes::from(raw);
        state.read_cache.put_catalog_template_xlsx(b.clone());
        b
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-catalog-template.xlsx\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    ))
}

pub async fn catalog_export_xlsx(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<impl IntoResponse, AppError> {
    if !(auth.has_permi("materials:read") && auth.has_permi("materials:export")) {
        return Err(AppError::forbidden("没有导出物资档案权限"));
    }
    let kw = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let bytes = build_catalog_workbook(&state, false, kw).await?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"labos-catalog-export.xlsx\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    ))
}

pub async fn integration_manifest(State(state): State<AppState>) -> Response {
    let bytes = state
        .read_cache
        .integration_manifest
        .get_or_init(|| {
            let payload = json!({
                "code": 200,
                "msg": "操作成功",
                "data": {
                    "appId": "labos-wz",
                    "name": "LabOS 物资管理",
                    "apiVersion": 1,
                    "roles": ["admin", "LAB_MANAGER", "MATERIAL", "common", "INVENTORY_VIEWER"],
                    "inventoryPath": "/api/lab/integration/v1/inventory",
                    "materialExpensesPath": "/api/lab/integration/v1/material-expenses",
                    "materialOutboundPath": "/api/lab/integration/v1/material-outbound",
                    "materialLedgerPath": "/api/lab/integration/v1/material-ledger",
                    "datasets": ["material-ledger", "material-expenses", "material-outbound"],
                }
            });
            Bytes::from(serde_json::to_vec(&payload).unwrap_or_default())
        })
        .clone();
    json_bytes_response(bytes)
}

pub async fn list_connections(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    let rows = conn
        .query_c(
            "SELECT id, name, enabled, version, COALESCE(business_data, false) FROM lab_material_integration ORDER BY id",
            &[],
        )
        .await?;
    let items: Vec<Value> = rows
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
        .collect();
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

    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    let hash_hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();

    let conn = state.db.get().await?;
    let id: i64 = conn
        .query_one_c(
            "INSERT INTO lab_material_integration(name, sha256, enabled, business_data) \
             VALUES($1, $2, $3, $4) RETURNING id",
            &[&name, &hash_hex, &enabled, &business_data],
        )
        .await?
        .get(0);
    drop(conn);
    state.read_cache.invalidate_integration_tokens();
    Ok(ajax_ok(json!({
        "connection": {
            "id": id.to_string(),
            "name": name,
            "enabled": enabled,
            "version": 1,
            "businessData": business_data,
        },
        "token": raw_token,
    })))
}

pub async fn delete_connection(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_admin()?;
    let conn = state.db.get().await?;
    conn.execute_c("DELETE FROM lab_material_integration WHERE id = $1", &[&id])
        .await?;
    drop(conn);
    state.read_cache.invalidate_integration_tokens();
    Ok(ajax_ok(json!({ "deleted": true })))
}
