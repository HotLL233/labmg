use crate::auth::AuthUser;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, ajax_ok_typed, AjaxOk, AppError};
use crate::handlers::materials::{next_number, parse_page_params};
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const HEADER_SQL: &str = "SELECT r.id, r.no, r.title, r.purpose, \
    CASE WHEN r.status IN ('partial','completed') THEN 'submitted' ELSE r.status END, \
    r.version, r.revision, r.created_by, u.nick_name, r.collaborative_department_id, \
    COALESCE(cd.dept_name, ''), r.created_at::text, \
    r.collaborative_deadline::text, \
    COALESCE(r.collaborative_open, false) OR COALESCE(r.collaborative_deadline > clock_timestamp(), r.collaborative_department_id IS NOT NULL), \
    r.submitted_by, su.nick_name, r.submitted_at::text, \
    r.cancelled_by, r.cancelled_at::text, r.cancel_reason, \
    r.review_required, r.review_requested_by, r.review_requested_at::text, COALESCE(ru.nick_name,''), \
    r.review_returned_by, r.review_returned_at::text, COALESCE(vu.nick_name,''), r.review_return_reason, \
    r.review_approved_by, r.review_approved_at::text, COALESCE(au.nick_name,''), \
    COALESCE(r.scope, '') \
    FROM lab_request r JOIN sys_user u ON u.user_id = r.created_by \
    LEFT JOIN sys_user su ON su.user_id = r.submitted_by \
    LEFT JOIN sys_dept cd ON cd.dept_id = r.collaborative_department_id \
    LEFT JOIN sys_user ru ON ru.user_id = r.review_requested_by \
    LEFT JOIN sys_user vu ON vu.user_id = r.review_returned_by \
    LEFT JOIN sys_user au ON au.user_id = r.review_approved_by";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestProgressDto {
    pub total_items: i64,
    pub pending_items: i64,
    pub received_items: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestListItemDto {
    pub id: i64,
    pub no: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub version: i32,
    pub revision: i32,
    pub created_by: i64,
    pub creator_name: String,
    pub collaborative_department_id: Option<i64>,
    pub collaborative_department_name: String,
    pub created_at: String,
    pub collaborative_deadline: Option<String>,
    pub collaborative_open: bool,
    pub submitted_by: Option<i64>,
    pub submitted_name: Option<String>,
    pub submitted_at: Option<String>,
    pub cancelled_by: Option<i64>,
    pub cancelled_at: Option<String>,
    pub cancel_reason: Option<String>,
    pub review_required: bool,
    pub review_requested_by: Option<i64>,
    pub review_requested_at: Option<String>,
    pub review_requested_name: String,
    pub review_returned_by: Option<i64>,
    pub review_returned_at: Option<String>,
    pub review_returned_name: String,
    pub review_return_reason: Option<String>,
    pub review_approved_by: Option<i64>,
    pub review_approved_at: Option<String>,
    pub review_approved_name: String,
    pub scope: String,
    pub review_state: String,
    pub item_count: i64,
    pub can_add_item: bool,
    pub can_delete: bool,
    pub can_request_review: bool,
    pub can_withdraw_review: bool,
    pub can_approve_review: bool,
    pub can_return_review: bool,
    pub can_submit: bool,
    pub can_cancel: bool,
    pub progress: RequestProgressDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestListOut {
    pub items: Vec<RequestListItemDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

fn map_header(r: &tokio_postgres::Row) -> Value {
    json!({
        "id": r.get::<_, i64>(0),
        "no": r.get::<_, String>(1),
        "title": r.get::<_, String>(2),
        "description": r.get::<_, String>(3),
        "status": r.get::<_, String>(4),
        "version": r.get::<_, i32>(5),
        "revision": r.get::<_, i32>(6),
        "createdBy": r.get::<_, i64>(7),
        "creatorName": r.get::<_, String>(8),
        "collaborativeDepartmentId": r.get::<_, Option<i64>>(9),
        "collaborativeDepartmentName": r.get::<_, String>(10),
        "createdAt": r.get::<_, String>(11),
        "collaborativeDeadline": r.get::<_, Option<String>>(12),
        "collaborativeOpen": r.get::<_, bool>(13),
        "submittedBy": r.get::<_, Option<i64>>(14),
        "submittedName": r.get::<_, Option<String>>(15),
        "submittedAt": r.get::<_, Option<String>>(16),
        "cancelledBy": r.get::<_, Option<i64>>(17),
        "cancelledAt": r.get::<_, Option<String>>(18),
        "cancelReason": r.get::<_, Option<String>>(19),
        "reviewRequired": r.get::<_, bool>(20),
        "reviewRequestedBy": r.get::<_, Option<i64>>(21),
        "reviewRequestedAt": r.get::<_, Option<String>>(22),
        "reviewRequestedName": r.get::<_, String>(23),
        "reviewReturnedBy": r.get::<_, Option<i64>>(24),
        "reviewReturnedAt": r.get::<_, Option<String>>(25),
        "reviewReturnedName": r.get::<_, String>(26),
        "reviewReturnReason": r.get::<_, Option<String>>(27),
        "reviewApprovedBy": r.get::<_, Option<i64>>(28),
        "reviewApprovedAt": r.get::<_, Option<String>>(29),
        "reviewApprovedName": r.get::<_, String>(30),
        "scope": r.get::<_, String>(31),
    })
}

fn with_request_flags(mut hdr: Value, uid: i64, is_admin: bool, is_lab_mgr: bool, can_review: bool, can_submit_perm: bool, can_cancel_perm: bool, can_basic: bool, item_count: i64) -> Value {
    let status = hdr["status"].as_str().unwrap_or("").to_string();
    let created_by = hdr["createdBy"].as_i64().unwrap_or(0);
    let is_owner = created_by == uid || is_admin;
    let review_required = hdr["reviewRequired"].as_bool().unwrap_or(true);
    let review_requested = !hdr["reviewRequestedAt"].is_null();
    let review_approved = !hdr["reviewApprovedAt"].is_null();
    let review_returned = !hdr["reviewReturnedAt"].is_null();

    let review_state = if status != "draft" {
        status.clone()
    } else if review_approved {
        "review_approved".to_string()
    } else if review_requested {
        "pending_review".to_string()
    } else if review_returned {
        "returned".to_string()
    } else {
        "draft".to_string()
    };

    let can_add_item = status == "draft" && !review_requested && (is_owner || can_basic);
    let can_edit_header = status == "draft" && !review_requested && is_owner;
    let can_delete = status == "draft" && !review_requested && is_owner;
    let can_request_review = status == "draft" && review_required && !review_requested && !review_approved && item_count > 0 && is_owner;
    let can_withdraw_review = status == "draft" && review_requested && !review_approved && is_owner;
    let can_approve_review = status == "draft" && review_requested && !review_approved && (is_admin || (is_lab_mgr && can_review));
    let can_return_review = can_approve_review;
    let can_submit = status == "draft" && item_count > 0 && (!review_required || review_approved || is_admin) && (is_admin || can_submit_perm || can_basic);
    let can_cancel = status == "submitted" && (is_owner || can_cancel_perm || is_admin);

    if let Some(map) = hdr.as_object_mut() {
        map.insert("reviewState".into(), json!(review_state));
        map.insert("itemCount".into(), json!(item_count));
        map.insert("canAddItem".into(), json!(can_add_item));
        map.insert("canEditHeader".into(), json!(can_edit_header));
        map.insert("canDelete".into(), json!(can_delete));
        map.insert("canRequestReview".into(), json!(can_request_review));
        map.insert("canWithdrawReview".into(), json!(can_withdraw_review));
        map.insert("canApproveReview".into(), json!(can_approve_review));
        map.insert("canReturnReview".into(), json!(can_return_review));
        map.insert("canSubmit".into(), json!(can_submit));
        map.insert("canCancel".into(), json!(can_cancel));
    }
    hdr
}

async fn load_lines<C: PgCached + Sync>(conn: &C, request_id: i64) -> Result<Vec<Value>, tokio_postgres::Error> {
    let rows = conn
        .query_c(
            "SELECT l.id, l.material_id, \
             COALESCE(l.snapshot->>'code', COALESCE(m.code, '')), \
             COALESCE(l.snapshot->>'name', COALESCE(m.name, '')), \
             COALESCE(l.snapshot->>'spec', COALESCE(m.specification, '')), \
             COALESCE(l.snapshot->>'unit', COALESCE(m.unit, '')), \
             l.category_id, COALESCE(c.name, ''), l.region_id, COALESCE(g.name, ''), COALESCE(l.warehouse, 'MAIN'), \
             l.qty_m, COALESCE(l.received_m, 0), 0::bigint, COALESCE(l.closed_m, 0), \
             COALESCE(l.purpose, ''), COALESCE(l.manufacturer, ''), COALESCE(l.snapshot::text, '{}'), \
             COALESCE(l.author_id, r.created_by), COALESCE(u.nick_name, '') \
             FROM lab_request_line l \
             JOIN lab_request r ON r.id = l.request_id \
             LEFT JOIN lab_material m ON m.id = l.material_id \
             LEFT JOIN sys_user u ON u.user_id = COALESCE(l.author_id, r.created_by) \
             LEFT JOIN lab_material_category c ON c.id = l.category_id \
             LEFT JOIN lab_material_region g ON g.id = l.region_id \
             WHERE l.request_id = $1 ORDER BY l.id",
            &[&request_id],
        )
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let snap: Value = serde_json::from_str(&r.get::<_, String>(17)).unwrap_or_else(|_| json!({}));
            let qty_m: i64 = r.get(11);
            let received_m: i64 = r.get(12);
            let rejected_m: i64 = r.get(13);
            let closed_m: i64 = r.get(14);
            let remaining_m = (qty_m - received_m - closed_m).max(0);
            let purchase_code = snap.get("purchaseCode").and_then(|v| v.as_str()).unwrap_or("").to_string();
            json!({
                "id": r.get::<_, i64>(0),
                "catalogId": r.get::<_, Option<i64>>(1),
                "code": r.get::<_, String>(2),
                "purchaseCode": purchase_code,
                "name": r.get::<_, String>(3),
                "spec": r.get::<_, String>(4),
                "unit": r.get::<_, String>(5),
                "categoryId": r.get::<_, Option<i64>>(6),
                "categoryName": r.get::<_, String>(7),
                "regionId": r.get::<_, Option<i64>>(8),
                "regionName": r.get::<_, String>(9),
                "warehouse": r.get::<_, String>(10),
                "qtyM": qty_m,
                "receivedM": received_m,
                "acceptedQtyM": received_m,
                "rejectedM": rejected_m,
                "closedM": closed_m,
                "remainingQtyM": remaining_m,
                "purpose": r.get::<_, String>(15),
                "manufacturer": r.get::<_, String>(16),
                "snapshot": snap,
                "authorId": r.get::<_, i64>(18),
                "authorName": r.get::<_, String>(19),
            })
        })
        .collect())
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<AjaxOk<RequestListOut>>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let status = q.get("status").map(String::as_str).unwrap_or("").trim().to_string();
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let across = auth.is_admin() || auth.has_permi("materials:read");
    let uid = auth.user_id();
    let dept_id = auth.dept_id();
    let is_admin = auth.is_admin();
    let is_lab_mgr = auth.has_role("LAB_MANAGER");
    let can_review = auth.has_permi("materials:request:review");
    let can_submit_perm = auth.has_permi("materials:request:submit");
    let can_cancel_perm = auth.has_permi("materials:request:cancel");
    let can_basic = auth.has_permi("materials:basic");

    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let (total, rows) = if has_search {
        let search_cond = "lower(COALESCE(r.no, '') || ' ' || COALESCE(r.title, '') || ' ' || COALESCE(r.purpose, '')) LIKE $1 ESCAPE '\\'";
        let count_sql = format!(
            "SELECT count(*) FROM lab_request r \
            WHERE {search_cond} \
            AND ($2::boolean OR r.created_by = $3 OR COALESCE(r.collaborative_open, false) OR ($4::bigint IS NOT NULL AND r.collaborative_department_id = $4)) \
            AND ($5 = '' OR ($5 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $5)"
        );
        let total: i64 = conn
            .query_one_c(&count_sql, &[&search_like, &across, &uid, &dept_id, &status])
            .await?
            .get(0);
        let req_order = crate::handlers::materials::keyword_order_expr("$8", "r.title", "r.no");
        let list_sql = format!(
            "{HEADER_SQL} WHERE {search_cond} \
             AND ($2::boolean OR r.created_by = $3 OR COALESCE(r.collaborative_open, false) OR ($4::bigint IS NOT NULL AND r.collaborative_department_id = $4)) \
             AND ($5 = '' OR ($5 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $5) \
             ORDER BY {req_order}, r.id DESC LIMIT $6 OFFSET $7"
        );
        let rows = conn.query_c(&list_sql, &[&search_like, &across, &uid, &dept_id, &status, &size, &offset, &search]).await?;
        (total, rows)
    } else {
        let count_sql = "SELECT count(*) FROM lab_request r \
            WHERE ($1::boolean OR r.created_by = $2 OR COALESCE(r.collaborative_open, false) OR ($3::bigint IS NOT NULL AND r.collaborative_department_id = $3)) \
            AND ($4 = '' OR ($4 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $4)";
        let total: i64 = conn
            .query_one_c(count_sql, &[&across, &uid, &dept_id, &status])
            .await?
            .get(0);
        let list_sql = format!(
            "{HEADER_SQL} WHERE ($1::boolean OR r.created_by = $2 OR COALESCE(r.collaborative_open, false) OR ($3::bigint IS NOT NULL AND r.collaborative_department_id = $3)) \
             AND ($4 = '' OR ($4 = 'submitted' AND r.status IN ('submitted','partial','completed')) OR r.status = $4) \
             ORDER BY r.id DESC LIMIT $5 OFFSET $6"
        );
        let rows = conn.query_c(&list_sql, &[&across, &uid, &dept_id, &status, &size, &offset]).await?;
        (total, rows)
    };
    let ids: Vec<i64> = rows.iter().map(|r| r.get::<_, i64>(0)).collect();
    let mut counts: HashMap<i64, (i64, i64)> = HashMap::new();
    if !ids.is_empty() {
        for cr in conn
            .query_c(
                "SELECT request_id, count(*), count(*) FILTER (WHERE qty_m - COALESCE(received_m, 0) - COALESCE(closed_m, 0) > 0) \
                 FROM lab_request_line WHERE request_id = ANY($1) GROUP BY request_id",
                &[&ids],
            )
            .await?
        {
            counts.insert(cr.get(0), (cr.get(1), cr.get(2)));
        }
    }
    let items: Vec<RequestListItemDto> = rows
        .into_iter()
        .map(|r| {
            let rid: i64 = r.get(0);
            let status_s: String = r.get(4);
            let created_by: i64 = r.get(7);
            let review_required: bool = r.get(20);
            let review_requested_at: Option<String> = r.get(22);
            let review_returned_at: Option<String> = r.get(25);
            let review_approved_at: Option<String> = r.get(29);
            let (cnt, pending) = *counts.get(&rid).unwrap_or(&(0, 0));

            let is_owner = created_by == uid || is_admin;
            let review_requested = review_requested_at.is_some();
            let review_approved = review_approved_at.is_some();
            let review_returned = review_returned_at.is_some();

            let review_state = if status_s != "draft" {
                status_s.clone()
            } else if review_approved {
                "review_approved".to_string()
            } else if review_requested {
                "pending_review".to_string()
            } else if review_returned {
                "returned".to_string()
            } else {
                "draft".to_string()
            };
            let can_approve_review = status_s == "draft" && review_requested && !review_approved && (is_admin || (is_lab_mgr && can_review));

            RequestListItemDto {
                id: rid,
                no: r.get(1),
                title: r.get(2),
                description: r.get(3),
                can_add_item: status_s == "draft" && !review_requested && (is_owner || can_basic),
                can_delete: status_s == "draft" && !review_requested && is_owner,
                can_request_review: status_s == "draft" && review_required && !review_requested && !review_approved && cnt > 0 && is_owner,
                can_withdraw_review: status_s == "draft" && review_requested && !review_approved && is_owner,
                can_approve_review,
                can_return_review: can_approve_review,
                can_submit: status_s == "draft" && cnt > 0 && (!review_required || review_approved || is_admin) && (is_admin || can_submit_perm || can_basic),
                can_cancel: status_s == "submitted" && (is_owner || can_cancel_perm || is_admin),
                status: status_s,
                version: r.get(5),
                revision: r.get(6),
                created_by,
                creator_name: r.get(8),
                collaborative_department_id: r.get(9),
                collaborative_department_name: r.get(10),
                created_at: r.get(11),
                collaborative_deadline: r.get(12),
                collaborative_open: r.get(13),
                submitted_by: r.get(14),
                submitted_name: r.get(15),
                submitted_at: r.get(16),
                cancelled_by: r.get(17),
                cancelled_at: r.get(18),
                cancel_reason: r.get(19),
                review_required,
                review_requested_by: r.get(21),
                review_requested_at,
                review_requested_name: r.get(23),
                review_returned_by: r.get(24),
                review_returned_at,
                review_returned_name: r.get(26),
                review_return_reason: r.get(27),
                review_approved_by: r.get(28),
                review_approved_at,
                review_approved_name: r.get(30),
                scope: r.get(31),
                review_state,
                item_count: cnt,
                progress: RequestProgressDto {
                    total_items: cnt,
                    pending_items: pending,
                    received_items: cnt - pending,
                },
            }
        })
        .collect();
    Ok(ajax_ok_typed(RequestListOut {
        items,
        total,
        page,
        page_size: size,
    }))
}

pub async fn detail(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let across = auth.is_admin() || auth.has_permi("materials:read");
    let uid = auth.user_id();
    let is_admin = auth.is_admin();
    let is_lab_mgr = auth.has_role("LAB_MANAGER");
    let can_review = auth.has_permi("materials:request:review");
    let can_submit_perm = auth.has_permi("materials:request:submit");
    let can_cancel_perm = auth.has_permi("materials:request:cancel");
    let can_basic = auth.has_permi("materials:basic");

    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(&format!("{HEADER_SQL} WHERE r.id = $1"), &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let created_by: i64 = row.get(7);
    let collab_dept: Option<i64> = row.get(9);
    let collab_open: bool = row.get(13);
    if !across && created_by != uid && !collab_open && collab_dept.is_none() {
        return Err(AppError::forbidden("没有查看该申报单的权限"));
    }
    let mut lines = load_lines(&conn, id).await?;
    let status_s: String = row.get(4);
    let review_requested = row.get::<_, Option<String>>(22).is_some();
    for line in &mut lines {
        if let Some(m) = line.as_object_mut() {
            let author_id = m.get("authorId").and_then(|v| v.as_i64()).unwrap_or(created_by);
            let editable = status_s == "draft" && !review_requested && (is_admin || created_by == uid || author_id == uid);
            m.insert("canEdit".into(), json!(editable));
            m.insert("canDelete".into(), json!(editable));
        }
    }
    let mut req_val = with_request_flags(
        map_header(&row),
        uid,
        is_admin,
        is_lab_mgr,
        can_review,
        can_submit_perm,
        can_cancel_perm,
        can_basic,
        lines.len() as i64,
    );
    let mut out = req_val.as_object().cloned().unwrap_or_default();
    let lines_val = Value::Array(lines);
    req_val["items"] = lines_val.clone();
    out.insert("items".into(), lines_val);
    out.insert("request".into(), req_val);
    Ok(ajax_ok(Value::Object(out)))
}

pub async fn create_draft(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let title = body
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 100)
        .ok_or_else(|| AppError::bad("申报标题不能为空且不超过100字符"))?
        .to_string();
    let purpose = body
        .get("description")
        .or_else(|| body.get("purpose"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let review_required = body.get("reviewRequired").and_then(|v| v.as_bool()).unwrap_or(true);
    let scope = body.get("scope").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let collaborative_open = body.get("collaborativeOpen").and_then(|v| v.as_bool()).unwrap_or(false);
    let send_notice = body.get("sendNotice").and_then(|v| v.as_bool()).unwrap_or(false);
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let no = next_number(&tx, "request", &today).await?;
    let new_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_request(no, title, purpose, status, version, revision, review_required, scope, created_by, collaborative_open) \
             VALUES($1, $2, $3, 'draft', 1, 0, $4, $5, $6, $7) RETURNING id",
            &[&no, &title, &purpose, &review_required, &scope, &uid, &collaborative_open],
        )
        .await?
        .get(0);
    let _ = audit_event(&tx, "CREATE", "requests", &new_id.to_string(), uid, &uname, &format!("{no} {title}")).await;
    if collaborative_open && send_notice {
        let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
            &tx,
            "request_collaborative_open",
            "request",
            &new_id.to_string(),
            &format!("req_collab_open_{new_id}"),
            &json!({
                "requestId": new_id,
                "no": no,
                "title": title,
                "creator": uname,
                "message": format!("【物资申报开启】{}（{}）已开放全员协同填报", title, no),
                "link": format!("/materials/workflow?requestId={new_id}")
            }),
        )
        .await;
    }
    tx.commit().await?;
    let row = conn
        .query_one_c(&format!("{HEADER_SQL} WHERE r.id = $1"), &[&new_id])
        .await?;
    let hdr = map_header(&row);
    Ok(ajax_ok(json!({ "id": new_id, "request": hdr })))
}

pub async fn add_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(request_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let catalog_id = body.get("catalogId").and_then(|v| v.as_i64());
    let qty_m = body
        .get("qtyM")
        .and_then(|v| v.as_i64())
        .or_else(|| {
            body.get("quantity").and_then(|v| match v {
                Value::Number(n) => n.as_f64().map(|f| (f * 1000.0).round() as i64),
                Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 1000.0).round() as i64),
                _ => None,
            })
        })
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad("申报数量必须大于 0"))?;
    let region_id = body.get("regionId").and_then(|v| v.as_i64());
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").to_string();
    let purpose = body.get("purpose").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let purchase_code = body.get("purchaseCode").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let req_row = tx
        .query_opt_c("SELECT status, created_by FROM lab_request WHERE id = $1 FOR UPDATE", &[&request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = req_row.get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可新增明细"));
    }

    let (cat_id, mut snap_val) = if let Some(cid) = catalog_id {
        let m = tx
            .query_opt_c(
                "SELECT code, name, specification, unit, category_id, tracking_mode FROM lab_material WHERE id = $1",
                &[&cid],
            )
            .await?
            .ok_or_else(|| AppError::bad("物资档案不存在"))?;
        let tracking: String = m.get(5);
        (
            m.get::<_, Option<i64>>(4),
            json!({
                "code": m.get::<_, String>(0),
                "name": m.get::<_, String>(1),
                "spec": m.get::<_, String>(2),
                "unit": m.get::<_, String>(3),
                "trackingMode": tracking,
            }),
        )
    } else {
        let c = body.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let n = body.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| AppError::bad("物资名称不能为空"))?.to_string();
        let sp = body.get("spec").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let un = body.get("unit").and_then(|v| v.as_str()).unwrap_or("个").to_string();
        let cid = body.get("categoryId").and_then(|v| v.as_i64());
        (cid, json!({ "code": c, "name": n, "spec": sp, "unit": un, "trackingMode": "quantity" }))
    };
    if !purchase_code.is_empty() {
        snap_val["purchaseCode"] = json!(purchase_code);
    }

    let line_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_request_line(request_id, material_id, category_id, region_id, warehouse, qty_m, purpose, manufacturer, snapshot, author_id) \
             VALUES($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
            &[&request_id, &catalog_id, &cat_id, &region_id, &warehouse, &qty_m, &purpose, &manufacturer, &snap_val, &uid],
        )
        .await?
        .get(0);
    tx.execute_c("UPDATE lab_request SET version = version + 1 WHERE id = $1", &[&request_id]).await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "id": line_id })))
}

async fn build_request_detail<C: PgCached + Sync>(conn: &C, id: i64, auth: &AuthUser) -> Result<Value, AppError> {
    let row = conn
        .query_opt_c(&format!("{HEADER_SQL} WHERE r.id = $1"), &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let lines = load_lines(conn, id).await?;
    let mut req_val = with_request_flags(
        map_header(&row),
        auth.user_id(),
        auth.is_admin(),
        auth.has_role("LAB_MANAGER"),
        auth.has_permi("materials:request:review"),
        auth.has_permi("materials:request:submit"),
        auth.has_permi("materials:request:cancel"),
        auth.has_permi("materials:basic"),
        lines.len() as i64,
    );
    let mut out = req_val.as_object().cloned().unwrap_or_default();
    let lines_val = Value::Array(lines);
    req_val["items"] = lines_val.clone();
    out.insert("items".into(), lines_val);
    out.insert("request".into(), req_val);
    Ok(Value::Object(out))
}

pub async fn submit(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    let is_admin = auth.is_admin();
    let is_mat_submitter = auth.has_role("MATERIAL") && auth.has_permi("materials:request:submit");
    let can_basic = auth.has_permi("materials:basic");
    if !is_admin && !is_mat_submitter && !can_basic {
        return Err(AppError::forbidden("没有提交申报权限"));
    }
    let uname = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let req_row = tx
        .query_opt_c(
            "SELECT status, created_by, review_required, review_approved_at FROM lab_request WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = req_row.get(0);
    let created_by: i64 = req_row.get(1);
    let review_required: bool = req_row.get(2);
    let review_approved_at: Option<chrono::DateTime<chrono::Utc>> = req_row.get(3);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可以提交"));
    }
    if !is_admin && !is_mat_submitter && created_by != uid {
        return Err(AppError::forbidden("仅申报人本人或物资管理员可提交该草稿"));
    }
    if review_required && review_approved_at.is_none() && !is_admin {
        return Err(AppError::forbidden("该申报单需先经实验室主任审核通过后方可提交"));
    }
    let line_cnt: i64 = tx
        .query_one_c("SELECT count(*) FROM lab_request_line WHERE request_id = $1", &[&id])
        .await?
        .get(0);
    if line_cnt == 0 {
        return Err(AppError::bad("申报单至少需要一条明细"));
    }
    let updated = tx
        .execute_c(
            "UPDATE lab_request SET status = 'submitted', revision = GREATEST(revision, 1), \
             review_requested_at = NULL, review_requested_by = NULL, \
             submitted_by = $1, submitted_at = now(), version = version + 1 \
             WHERE id = $2 AND status = 'draft'",
            &[&uid, &id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::bad("仅草稿状态可以提交"));
    }
    tx.execute_c(
        "INSERT INTO lab_request_revision(request_id, revision, snapshot, reason, actor_id) \
         SELECT $1, r.revision, lab_request_paper($1)::text, '初次提交', $2 \
         FROM lab_request r WHERE r.id = $1 \
         ON CONFLICT (request_id, revision) DO NOTHING",
        &[&id, &uid],
    )
    .await?;
    let _ = audit_event(&tx, "SUBMIT", "requests", &id.to_string(), uid, &uname, "提交物资申报").await;
    if let Ok(Some(rinfo)) = tx
        .query_opt_c(
            "SELECT no, title, revision, scope, created_by FROM lab_request WHERE id = $1",
            &[&id],
        )
        .await
    {
        let no: String = rinfo.get(0);
        let title: String = rinfo.get(1);
        let rev: i32 = rinfo.get(2);
        let scope: String = rinfo.get(3);
        let creator_id: i64 = rinfo.get(4);
        let payload = json!({
            "no": no,
            "title": title,
            "creatorName": uname,
            "creatorUserId": creator_id,
            "scope": scope,
            "targetUrl": format!("/materials/requests/{id}/workbench")
        });
        let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
            &tx,
            "request_submitted",
            "lab_request",
            &id.to_string(),
            &format!("request_submitted:{id}:r{rev}"),
            &payload,
        )
        .await;
    }
    tx.commit().await?;
    let res = build_request_detail(&conn, id, &auth).await?;
    drop(conn);
    let st_notify = state.clone();
    tokio::spawn(async move {
        let _ = crate::handlers::notifications_center::process_pending(&st_notify, 20).await;
    });
    Ok(ajax_ok(res))
}

pub async fn review_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, action)): Path<(i64, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();

    if matches!(action.as_str(), "approve" | "return") {
        if !auth.is_admin() && (!auth.has_role("LAB_MANAGER") || !auth.has_permi("materials:request:review")) {
            return Err(AppError::forbidden("仅实验室主任可审核或退回申报"));
        }
    } else {
        auth.require_any_permi(&["materials:basic"])?;
    }

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let req_row = tx
        .query_opt_c(
            "SELECT status, created_by, review_required, review_requested_at, review_approved_at \
             FROM lab_request WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = req_row.get(0);
    let created_by: i64 = req_row.get(1);
    let review_required: bool = req_row.get(2);
    let review_requested_at: Option<chrono::DateTime<chrono::Utc>> = req_row.get(3);
    let review_approved_at: Option<chrono::DateTime<chrono::Utc>> = req_row.get(4);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可执行审核流操作"));
    }
    match action.as_str() {
        "request" => {
            if !auth.is_admin() && created_by != uid {
                return Err(AppError::forbidden("仅申报人本人可申请审核"));
            }
            if !review_required {
                return Err(AppError::bad("该申报单未开启审核流程"));
            }
            if review_requested_at.is_some() || review_approved_at.is_some() {
                return Err(AppError::bad("当前已在审核中或已审核通过"));
            }
            let line_cnt: i64 = tx
                .query_one_c("SELECT count(*) FROM lab_request_line WHERE request_id = $1", &[&id])
                .await?
                .get(0);
            if line_cnt == 0 {
                return Err(AppError::bad("申报单至少需要一条明细后方可申请审核"));
            }
            tx.execute_c(
                "UPDATE lab_request SET review_requested_by = $1, review_requested_at = now(), review_returned_by = NULL, review_returned_at = NULL, review_return_reason = '', version = version + 1 WHERE id = $2",
                &[&uid, &id],
            )
            .await?;
        }
        "withdraw" => {
            if !auth.is_admin() && created_by != uid {
                return Err(AppError::forbidden("仅申报人本人可撤回审核申请"));
            }
            if review_requested_at.is_none() || review_approved_at.is_some() {
                return Err(AppError::bad("当前状态无法撤回审核申请"));
            }
            tx.execute_c(
                "UPDATE lab_request SET review_requested_by = NULL, review_requested_at = NULL, version = version + 1 WHERE id = $1",
                &[&id],
            )
            .await?;
        }
        "approve" => {
            if review_requested_at.is_none() || review_approved_at.is_some() {
                return Err(AppError::bad("仅待审核申报可批准"));
            }
            tx.execute_c(
                "UPDATE lab_request SET review_approved_by = $1, review_approved_at = now(), version = version + 1 WHERE id = $2",
                &[&uid, &id],
            )
            .await?;
        }
        "return" => {
            if reason.is_empty() {
                return Err(AppError::bad("请填写退回原因"));
            }
            if review_requested_at.is_none() {
                return Err(AppError::bad("仅待审核申报可退回"));
            }
            tx.execute_c(
                "UPDATE lab_request SET status = 'draft', review_requested_by = NULL, review_requested_at = NULL, review_approved_by = NULL, review_approved_at = NULL, review_returned_by = $1, review_returned_at = now(), review_return_reason = $2, version = version + 1 WHERE id = $3",
                &[&uid, &reason, &id],
            )
            .await?;
        }
        _ => return Err(AppError::bad("审核动作无效")),
    }
    let _ = audit_event(&tx, "REVIEW", "requests", &id.to_string(), uid, &uname, &format!("申报审核动作：{action}")).await;
    if matches!(action.as_str(), "approve" | "return") {
        if let Ok(Some(rinfo)) = tx
            .query_opt_c(
                "SELECT no, title, revision, created_by FROM lab_request WHERE id = $1",
                &[&id],
            )
            .await
        {
            let no: String = rinfo.get(0);
            let title: String = rinfo.get(1);
            let rev: i32 = rinfo.get(2);
            let creator_id: i64 = rinfo.get(3);
            let ev_type = if action == "approve" { "request_approved" } else { "request_rejected" };
            let payload = json!({
                "no": no,
                "title": title,
                "actorName": uname,
                "creatorUserId": creator_id,
                "reason": reason,
                "targetUrl": format!("/materials/requests/{id}/workbench")
            });
            let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
                &tx,
                ev_type,
                "lab_request",
                &id.to_string(),
                &format!("{ev_type}:{id}:r{rev}:{action}"),
                &payload,
            )
            .await;
        }
    }
    tx.commit().await?;
    let res = build_request_detail(&conn, id, &auth).await?;
    drop(conn);
    let st_notify = state.clone();
    tokio::spawn(async move {
        let _ = crate::handlers::notifications_center::process_pending(&st_notify, 20).await;
    });
    Ok(ajax_ok(res))
}

pub async fn cancel_request(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic", "materials:request:edit_submitted"])?;
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let can_edit_submitted = auth.is_admin() || auth.has_permi("materials:request:edit_submitted");
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c("SELECT status, created_by, revision FROM lab_request WHERE id = $1 FOR UPDATE", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = row.get(0);
    let created_by: i64 = row.get(1);
    if status == "cancelled" {
        return Err(AppError::bad("申报单已作废"));
    }
    if matches!(status.as_str(), "partial" | "completed") {
        return Err(AppError::bad("已有验收记录的申报单不能作废"));
    }
    if status == "draft" {
        if !auth.is_admin() && created_by != uid {
            return Err(AppError::forbidden("仅申报人本人或管理员可作废草稿"));
        }
    } else if !can_edit_submitted && created_by != uid {
        return Err(AppError::forbidden("没有作废已提交申报的权限"));
    }
    let has_receipt: bool = tx
        .query_one_c(
            "SELECT EXISTS(SELECT 1 FROM lab_receipt rc JOIN lab_request_line l ON l.id = rc.line_id WHERE l.request_id = $1)",
            &[&id],
        )
        .await?
        .get(0);
    if has_receipt {
        return Err(AppError::bad("申报单已有验收记录，无法直接作废"));
    }
    tx.execute_c(
        "UPDATE lab_request SET status = 'cancelled', review_requested_by = NULL, review_requested_at = NULL, \
         cancelled_by = $1, cancelled_at = now(), cancel_reason = $2, version = version + 1 WHERE id = $3",
        &[&uid, &reason, &id],
    )
    .await?;
    let _ = audit_event(&tx, "CANCEL", "requests", &id.to_string(), uid, &uname, &reason).await;
    tx.commit().await?;
    let detail = build_request_detail(&conn, id, &auth).await?;
    Ok(ajax_ok(detail))
}

pub async fn delete_request(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let uid = auth.user_id();
    let is_admin = auth.is_admin();
    let uname = auth.username().to_string();
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c(
            "SELECT status, created_by, review_requested_at IS NOT NULL FROM lab_request WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = row.get(0);
    let created_by: i64 = row.get(1);
    let review_requested: bool = row.get(2);
    if status != "draft" || review_requested {
        return Err(AppError::bad("仅未送审的草稿申报单可删除"));
    }
    if !is_admin && created_by != uid {
        return Err(AppError::forbidden("仅创建人或管理员可删除草稿"));
    }
    tx.execute_c("DELETE FROM lab_material_attachment WHERE request_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_request_line WHERE request_id = $1", &[&id]).await?;
    tx.execute_c("DELETE FROM lab_request WHERE id = $1", &[&id]).await?;
    let _ = audit_event(&tx, "DELETE_DRAFT", "requests", &id.to_string(), uid, &uname, "删除申报草稿").await;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

pub async fn update_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((request_id, item_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let qty_m = body
        .get("qtyM")
        .and_then(|v| v.as_i64())
        .or_else(|| {
            body.get("quantity").and_then(|v| match v {
                Value::Number(n) => n.as_f64().map(|f| (f * 1000.0).round() as i64),
                Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 1000.0).round() as i64),
                _ => None,
            })
        })
        .filter(|v| *v > 0)
        .ok_or_else(|| AppError::bad("申报数量必须大于 0"))?;
    let region_id = body.get("regionId").and_then(|v| v.as_i64());
    let warehouse = body.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").to_string();
    let purpose = body.get("purpose").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let manufacturer = body.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let uid = auth.user_id();
    let is_admin = auth.is_admin() || auth.has_permi("materials:request:review");

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let req_row = tx
        .query_opt_c("SELECT status, created_by FROM lab_request WHERE id = $1 FOR UPDATE", &[&request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = req_row.get(0);
    let created_by: i64 = req_row.get(1);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可修改明细"));
    }
    let line_row = tx
        .query_opt_c("SELECT author_id FROM lab_request_line WHERE id = $1 AND request_id = $2", &[&item_id, &request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报明细不存在"))?;
    let author_id: i64 = line_row.get::<_, Option<i64>>(0).unwrap_or(created_by);
    if !is_admin && created_by != uid && author_id != uid {
        return Err(AppError::forbidden("仅可修改自己填报的明细行"));
    }
    let updated = tx
        .execute_c(
            "UPDATE lab_request_line SET region_id = COALESCE($1, region_id), warehouse = $2, qty_m = $3, purpose = $4, manufacturer = $5 \
             WHERE id = $6 AND request_id = $7",
            &[&region_id, &warehouse, &qty_m, &purpose, &manufacturer, &item_id, &request_id],
        )
        .await?;
    if updated == 0 {
        return Err(AppError::not_found("申报明细不存在"));
    }
    tx.execute_c("UPDATE lab_request SET version = version + 1 WHERE id = $1", &[&request_id]).await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true, "id": item_id })))
}

pub async fn delete_item(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((request_id, item_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let uid = auth.user_id();
    let is_admin = auth.is_admin() || auth.has_permi("materials:request:review");
    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let req_row = tx
        .query_opt_c("SELECT status, created_by FROM lab_request WHERE id = $1 FOR UPDATE", &[&request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?;
    let status: String = req_row.get(0);
    let created_by: i64 = req_row.get(1);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可删除明细"));
    }
    let line_row = tx
        .query_opt_c("SELECT author_id FROM lab_request_line WHERE id = $1 AND request_id = $2", &[&item_id, &request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报明细不存在"))?;
    let author_id: i64 = line_row.get::<_, Option<i64>>(0).unwrap_or(created_by);
    if !is_admin && created_by != uid && author_id != uid {
        return Err(AppError::forbidden("仅可删除自己填报的明细行"));
    }
    let deleted = tx
        .execute_c(
            "DELETE FROM lab_request_line WHERE id = $1 AND request_id = $2",
            &[&item_id, &request_id],
        )
        .await?;
    if deleted == 0 {
        return Err(AppError::not_found("申报明细不存在"));
    }
    tx.execute_c("UPDATE lab_request SET version = version + 1 WHERE id = $1", &[&request_id]).await?;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "ok": true })))
}

/// POST /api/lab/materials/requests/batch-draft
pub async fn batch_draft(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let title = body
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 100)
        .ok_or_else(|| AppError::bad("申报标题不能为空且不超过100字符"))?
        .to_string();
    let purpose = body
        .get("description")
        .or_else(|| body.get("purpose"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let scope = body.get("scope").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let review_required = body.get("reviewRequired").and_then(|v| v.as_bool()).unwrap_or(true);
    let request_review = body.get("requestReview").and_then(|v| v.as_bool()).unwrap_or(false);
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    if items.is_empty() {
        return Err(AppError::bad("请至少添加一项申报物资"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    // Parse & validate all items BEFORE acquiring lab_number_rule lock
    struct DraftLine {
        catalog_id: Option<i64>,
        qty_m: i64,
        region_id: Option<i64>,
        warehouse: String,
        purpose: String,
        manufacturer: String,
        purchase_code: String,
        raw_code: String,
        raw_name: String,
        raw_spec: String,
        raw_unit: String,
        raw_cat_id: Option<i64>,
    }
    let mut parsed_lines: Vec<DraftLine> = Vec::with_capacity(items.len());
    let mut catalog_ids: Vec<i64> = Vec::new();
    for item in &items {
        let catalog_id = item.get("catalogId").and_then(|v| v.as_i64());
        let qty_m = item
            .get("qtyM")
            .and_then(|v| v.as_i64())
            .or_else(|| {
                item.get("quantity").and_then(|v| match v {
                    Value::Number(n) => n.as_f64().map(|f| (f * 1000.0).round() as i64),
                    Value::String(s) => s.trim().parse::<f64>().ok().map(|f| (f * 1000.0).round() as i64),
                    _ => None,
                })
            })
            .filter(|v| *v > 0)
            .ok_or_else(|| AppError::bad("申报数量必须大于 0"))?;
        let region_id = item.get("regionId").and_then(|v| v.as_i64());
        let warehouse = item.get("warehouse").and_then(|v| v.as_str()).unwrap_or("MAIN").to_string();
        let l_purpose = item.get("purpose").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let manufacturer = item.get("manufacturer").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let purchase_code = item.get("purchaseCode").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let (raw_code, raw_name, raw_spec, raw_unit, raw_cat_id) = if let Some(cid) = catalog_id {
            catalog_ids.push(cid);
            (String::new(), String::new(), String::new(), String::new(), None)
        } else {
            let c = item.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let n = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::bad("物资名称不能为空"))?
                .to_string();
            let sp = item.get("spec").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let un = item.get("unit").and_then(|v| v.as_str()).unwrap_or("个").to_string();
            let cid = item.get("categoryId").and_then(|v| v.as_i64());
            (c, n, sp, un, cid)
        };
        parsed_lines.push(DraftLine {
            catalog_id,
            qty_m,
            region_id,
            warehouse,
            purpose: l_purpose,
            manufacturer,
            purchase_code,
            raw_code,
            raw_name,
            raw_spec,
            raw_unit,
            raw_cat_id,
        });
    }

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let mut mat_map: HashMap<i64, (Option<i64>, Value)> = HashMap::new();
    if !catalog_ids.is_empty() {
        catalog_ids.sort_unstable();
        catalog_ids.dedup();
        let mrows = tx
            .query_c(
                "SELECT id, code, name, specification, unit, category_id, tracking_mode FROM lab_material WHERE id = ANY($1)",
                &[&catalog_ids],
            )
            .await?;
        for m in mrows {
            let id: i64 = m.get(0);
            let cat_id: Option<i64> = m.get(5);
            let snap = json!({
                "code": m.get::<_, String>(1),
                "name": m.get::<_, String>(2),
                "spec": m.get::<_, String>(3),
                "unit": m.get::<_, String>(4),
                "trackingMode": m.get::<_, String>(6),
            });
            mat_map.insert(id, (cat_id, snap));
        }
    }

    let n = parsed_lines.len();
    let mut l_mat: Vec<Option<i64>> = Vec::with_capacity(n);
    let mut l_cat: Vec<Option<i64>> = Vec::with_capacity(n);
    let mut l_reg: Vec<Option<i64>> = Vec::with_capacity(n);
    let mut l_wh: Vec<&str> = Vec::with_capacity(n);
    let mut l_qty: Vec<i64> = Vec::with_capacity(n);
    let mut l_purp: Vec<&str> = Vec::with_capacity(n);
    let mut l_mfr: Vec<&str> = Vec::with_capacity(n);
    let mut l_snap: Vec<Value> = Vec::with_capacity(n);
    for dl in &parsed_lines {
        let (cat_id, mut snap_val) = if let Some(cid) = dl.catalog_id {
            let (mc, ms) = mat_map
                .get(&cid)
                .ok_or_else(|| AppError::bad("物资档案不存在"))?;
            (*mc, ms.clone())
        } else {
            (
                dl.raw_cat_id,
                json!({ "code": dl.raw_code, "name": dl.raw_name, "spec": dl.raw_spec, "unit": dl.raw_unit, "trackingMode": "quantity" }),
            )
        };
        if !dl.purchase_code.is_empty() {
            snap_val["purchaseCode"] = json!(dl.purchase_code);
        }
        l_mat.push(dl.catalog_id);
        l_cat.push(cat_id);
        l_reg.push(dl.region_id);
        l_wh.push(dl.warehouse.as_str());
        l_qty.push(dl.qty_m);
        l_purp.push(dl.purpose.as_str());
        l_mfr.push(dl.manufacturer.as_str());
        l_snap.push(snap_val);
    }

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let no = next_number(&tx, "request", &today).await?;
    let new_id: i64 = if request_review {
        tx.query_one_c(
            "INSERT INTO lab_request(no, title, purpose, status, version, revision, review_required, scope, created_by, review_requested_by, review_requested_at) \
             VALUES($1, $2, $3, 'draft', 2, 0, $4, $5, $6, $6, now()) RETURNING id",
            &[&no, &title, &purpose, &review_required, &scope, &uid],
        )
        .await?
        .get(0)
    } else {
        tx.query_one_c(
            "INSERT INTO lab_request(no, title, purpose, status, version, revision, review_required, scope, created_by) \
             VALUES($1, $2, $3, 'draft', 1, 0, $4, $5, $6) RETURNING id",
            &[&no, &title, &purpose, &review_required, &scope, &uid],
        )
        .await?
        .get(0)
    };
    tx.execute_c(
        "INSERT INTO lab_request_line(request_id, material_id, category_id, region_id, warehouse, qty_m, purpose, manufacturer, snapshot, author_id) \
         SELECT $1, u.mat, u.cat, u.reg, u.wh, u.qty, u.purp, u.mfr, u.snap, $10 \
         FROM UNNEST($2::bigint[], $3::bigint[], $4::bigint[], $5::text[], $6::bigint[], $7::text[], $8::text[], $9::jsonb[]) \
              WITH ORDINALITY AS u(mat, cat, reg, wh, qty, purp, mfr, snap, ord) \
         ORDER BY u.ord",
        &[&new_id, &l_mat, &l_cat, &l_reg, &l_wh, &l_qty, &l_purp, &l_mfr, &l_snap, &uid],
    )
    .await?;
    let _ = audit_event(&tx, "CREATE", "requests", &new_id.to_string(), uid, &uname, &format!("{no} {title}")).await;
    tx.commit().await?;
    let res = build_request_detail(&conn, new_id, &auth).await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/requests/:id/reopen
pub async fn reopen_request(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(request_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:request:submit", "materials:basic"])?;
    let deadline_raw = body.get("collaborativeDeadline").and_then(|v| v.as_str()).map(str::trim).map(str::to_string);

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let status: String = tx
        .query_opt_c("SELECT status FROM lab_request WHERE id = $1 FOR UPDATE", &[&request_id])
        .await?
        .ok_or_else(|| AppError::not_found("申报单不存在"))?
        .get(0);
    if status != "draft" {
        return Err(AppError::bad("仅草稿状态可重开协作填报"));
    }
    if let Some(dl) = deadline_raw.filter(|s| !s.is_empty()) {
        use chrono::TimeZone as _;
        let shanghai = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        let parsed_dl = chrono::DateTime::parse_from_rfc3339(&dl)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .ok()
            .or_else(|| {
                chrono::NaiveDateTime::parse_from_str(&dl, "%Y-%m-%d %H:%M:%S")
                    .or_else(|_| chrono::NaiveDateTime::parse_from_str(&dl, "%Y-%m-%d %H:%M"))
                    .ok()
                    .and_then(|ndt| shanghai.from_local_datetime(&ndt).single())
                    .map(|dt| dt.with_timezone(&chrono::Utc))
            })
            .or_else(|| {
                chrono::NaiveDate::parse_from_str(&dl, "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.and_hms_opt(23, 59, 59))
                    .and_then(|ndt| shanghai.from_local_datetime(&ndt).single())
                    .map(|dt| dt.with_timezone(&chrono::Utc))
            })
            .ok_or_else(|| AppError::bad("截止时间格式无效，请使用 ISO 时间或 YYYY-MM-DD"))?;
        let dl_str = parsed_dl.to_rfc3339();
        tx.execute_c(
            "UPDATE lab_request SET collaborative_deadline = $1::text::timestamptz, version = version + 1 WHERE id = $2",
            &[&dl_str, &request_id],
        )
        .await?;
    } else {
        tx.execute_c(
            "UPDATE lab_request SET collaborative_deadline = now() + interval '7 days', version = version + 1 WHERE id = $1",
            &[&request_id],
        )
        .await?;
    }
    tx.commit().await?;
    let res = build_request_detail(&conn, request_id, &auth).await?;
    Ok(ajax_ok(res))
}

/// POST /api/lab/materials/requests/:id/items/:item/catalog
pub async fn link_item_catalog(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((request_id, item_id)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:catalog", "materials:receive"])?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let spec = body.get("spec").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let unit = body.get("unit").and_then(|v| v.as_str()).unwrap_or("个").trim().to_string();
    let category_id = body.get("categoryId").and_then(|v| v.as_i64());
    let tracking_mode = body.get("trackingMode").and_then(|v| v.as_str()).unwrap_or("quantity").to_string();
    let uid = auth.user_id();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let line = tx
        .query_opt_c(
            "SELECT material_id, snapshot FROM lab_request_line WHERE id = $1 AND request_id = $2 FOR UPDATE",
            &[&item_id, &request_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("申报明细不存在"))?;
    let existing_cat: Option<i64> = line.get(0);
    let old_snap: Value = line.get(1);
    let final_name = if name.is_empty() { old_snap["name"].as_str().unwrap_or("未命名物资").to_string() } else { name };
    let final_spec = if spec.is_empty() { old_snap["spec"].as_str().unwrap_or("").to_string() } else { spec };
    let final_unit = if unit.is_empty() { old_snap["unit"].as_str().unwrap_or("个").to_string() } else { unit };

    let mut created_catalog = false;
    let catalog_id = if let Some(cid) = existing_cat {
        cid
    } else {
        created_catalog = true;
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let code = match body
            .get("code")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(c) => c.to_string(),
            None => next_number(&tx, "catalog", &today).await?,
        };
        tx.query_one_c(
            "INSERT INTO lab_material(code, name, specification, unit, category_id, tracking_mode, created_by) \
             VALUES($1, $2, $3, $4, $5, $6, $7) RETURNING id",
            &[&code, &final_name, &final_spec, &final_unit, &category_id, &tracking_mode, &uid],
        )
        .await?
        .get(0)
    };
    let code: String = tx.query_one_c("SELECT code FROM lab_material WHERE id = $1", &[&catalog_id]).await?.get(0);
    let mut new_snap = json!({
        "code": code,
        "name": final_name,
        "spec": final_spec,
        "unit": final_unit,
        "trackingMode": tracking_mode,
    });
    if let Some(pc) = old_snap.get("purchaseCode").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        new_snap["purchaseCode"] = json!(pc);
    }
    tx.execute_c(
        "UPDATE lab_request_line SET material_id = $1, category_id = COALESCE($2, category_id), snapshot = $3 WHERE id = $4",
        &[&catalog_id, &category_id, &new_snap, &item_id],
    )
    .await?;
    tx.commit().await?;
    if created_catalog {
        state.read_cache.invalidate_meta_and_dicts();
    }
    let res = build_request_detail(&conn, request_id, &auth).await?;
    Ok(ajax_ok(res))
}
