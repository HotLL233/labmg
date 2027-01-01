use crate::auth::AuthUser;
use crate::db::{audit_event, PgCached};
use crate::error::{ajax_ok, ajax_ok_typed, AjaxOk, AppError};
use crate::handlers::materials::parse_page_params;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueSnapshotDto {
    pub code: String,
    pub name: String,
    pub spec: String,
    pub unit: String,
    pub warehouse: String,
    pub batch: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueListItemDto {
    pub id: i64,
    pub no: String,
    pub title: String,
    pub stock_id: i64,
    pub catalog_id: i64,
    pub code: String,
    pub name: String,
    pub spec: String,
    pub unit: String,
    pub warehouse: String,
    pub batch: String,
    pub snapshot: IssueSnapshotDto,
    pub qty_m: i64,
    pub purpose: String,
    pub status: String,
    pub version: i32,
    pub created_by: i64,
    pub creator_name: String,
    pub created_at: String,
    pub processed_by: Option<i64>,
    pub processed_name: Option<String>,
    pub processed_at: Option<String>,
    pub reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueListOut {
    pub items: Vec<IssueListItemDto>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

async fn fetch_issue_json<C: PgCached + Sync>(
    conn: &C,
    id: i64,
    uid: i64,
    can_issue_perm: bool,
    across: bool,
) -> Result<Value, AppError> {
    let row = conn
        .query_opt_c(
            "SELECT i.id, i.stock_id, m.id, m.code, m.name, m.specification, m.unit, \
             s.warehouse, s.batch, COALESCE(s.location, ''), s.region_id, COALESCE(g.name, ''), \
             s.qty_m, i.qty_m, i.purpose, i.status, i.version, \
             i.created_by, u.nick_name, i.created_at::text, \
             i.processed_by, pu.nick_name, i.processed_at::text, COALESCE(i.reason, ''), \
             COALESCE(m.tracking_mode, 'quantity'), COALESCE(s.manufacturer, ''), COALESCE(s.expiry_date::text, '') \
             FROM lab_issue i \
             JOIN lab_stock s ON s.id = i.stock_id \
             JOIN lab_material m ON m.id = s.material_id \
             JOIN sys_user u ON u.user_id = i.created_by \
             LEFT JOIN sys_user pu ON pu.user_id = i.processed_by \
             LEFT JOIN lab_material_region g ON g.id = s.region_id \
             WHERE i.id = $1 AND ($2::boolean OR i.created_by = $3)",
            &[&id, &across, &uid],
        )
        .await?
        .ok_or_else(|| AppError::not_found("领用单不存在"))?;
    let iid: i64 = row.get(0);
    let status: String = row.get(15);
    let created_by: i64 = row.get(17);
    let code: String = row.get(3);
    let name: String = row.get(4);
    let spec: String = row.get(5);
    let unit: String = row.get(6);
    let warehouse: String = row.get(7);
    let batch: String = row.get(8);
    let location: String = row.get(9);
    let region_name: String = row.get(11);
    let creator_name: String = row.get(18);
    let proc_name: Option<String> = row.get(21);
    let snapshot = json!({
        "code": code,
        "name": name,
        "spec": spec,
        "unit": unit,
        "warehouse": warehouse,
        "batch": batch,
        "location": location,
        "regionName": region_name,
    });
    let mut map = serde_json::Map::new();
    map.insert("id".into(), json!(iid));
    map.insert("no".into(), json!(format!("ISS-{iid:06}")));
    map.insert("stockId".into(), json!(row.get::<_, i64>(1)));
    map.insert("catalogId".into(), json!(row.get::<_, i64>(2)));
    map.insert("code".into(), json!(code));
    map.insert("name".into(), json!(name));
    map.insert("spec".into(), json!(spec));
    map.insert("unit".into(), json!(unit));
    map.insert("warehouse".into(), json!(warehouse));
    map.insert("batch".into(), json!(batch));
    map.insert("location".into(), json!(location));
    map.insert("regionId".into(), json!(row.get::<_, Option<i64>>(10)));
    map.insert("regionName".into(), json!(region_name));
    map.insert("manufacturer".into(), json!(row.get::<_, String>(25)));
    map.insert("expiryDate".into(), json!(row.get::<_, String>(26)));
    map.insert("availableQtyM".into(), json!(row.get::<_, i64>(12)));
    map.insert("qtyM".into(), json!(row.get::<_, i64>(13)));
    map.insert("purpose".into(), json!(row.get::<_, String>(14)));
    map.insert("status".into(), json!(status));
    map.insert("version".into(), json!(row.get::<_, i32>(16)));
    map.insert("createdBy".into(), json!(created_by));
    map.insert("creatorName".into(), json!(creator_name));
    map.insert("createdAt".into(), json!(row.get::<_, String>(19)));
    map.insert("processedBy".into(), json!(row.get::<_, Option<i64>>(20)));
    map.insert("processedName".into(), json!(proc_name));
    map.insert("operatorName".into(), json!(proc_name.clone().unwrap_or_default()));
    map.insert("recipientName".into(), json!(if status == "issued" { creator_name } else { String::new() }));
    map.insert("reviewerName".into(), json!(proc_name.unwrap_or_default()));
    map.insert("processedAt".into(), json!(row.get::<_, Option<String>>(22)));
    map.insert("reason".into(), json!(row.get::<_, String>(23)));
    map.insert("trackingMode".into(), json!(row.get::<_, String>(24)));
    map.insert("canIssue".into(), json!(status == "pending" && can_issue_perm));
    map.insert("canReject".into(), json!(status == "pending" && can_issue_perm));
    map.insert("canReview".into(), json!(false));
    map.insert("canCancel".into(), json!(status == "pending" && (created_by == uid || can_issue_perm)));
    map.insert("borrow".into(), json!(false));
    let ret_rows = conn
        .query_c(
            "SELECT l.id, to_char(l.created_at, 'YYYY-MM-DD'), l.returned_qty_m, to_char(l.opened_date, 'YYYY-MM-DD'), \
             COALESCE(u.nick_name, ''), s.warehouse, COALESCE(s.batch, '') \
             FROM lab_material_opening_log l \
             JOIN lab_stock s ON s.id = l.stock_id \
             LEFT JOIN sys_user u ON u.user_id = l.actor_id \
             WHERE l.issue_id = $1 ORDER BY l.id DESC",
            &[&iid],
        )
        .await?;
    let ret_hist: Vec<Value> = ret_rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "date": r.get::<_, String>(1),
                "qtyM": r.get::<_, i64>(2),
                "openedDate": r.get::<_, String>(3),
                "actorName": r.get::<_, String>(4),
                "warehouse": r.get::<_, String>(5),
                "batch": r.get::<_, String>(6),
            })
        })
        .collect();
    map.insert("returnLots".into(), json!([]));
    map.insert("returnHistory".into(), json!(ret_hist));
    map.insert("snapshot".into(), snapshot);
    Ok(Value::Object(map))
}

pub async fn list_issues(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<AjaxOk<IssueListOut>>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let (page, size) = parse_page_params(q.get("page").map(String::as_str), q.get("pageSize").map(String::as_str), 20, 200)?;
    let status = q.get("status").map(String::as_str).unwrap_or("").trim().to_string();
    let search = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    let across = auth.is_admin() || auth.has_permi("materials:read");
    let uid = auth.user_id();

    let has_search = !search.is_empty();
    let search_like = if has_search {
        crate::handlers::materials::like_contains_lower(&search)
    } else {
        String::new()
    };
    let conn = state.db.get().await?;
    let offset = (page - 1) * size;
    let (total, rows) = if has_search {
        let from_sql = " FROM lab_issue i \
            JOIN lab_stock s ON s.id = i.stock_id \
            JOIN lab_material m ON m.id = s.material_id \
            JOIN sys_user u ON u.user_id = i.created_by \
            LEFT JOIN sys_user pu ON pu.user_id = i.processed_by \
            WHERE ($1::boolean OR i.created_by = $2) \
            AND ($3 = '' OR i.status = $3) \
            AND lower(concat_ws(' ', m.code, m.name, m.specification, i.purpose, u.nick_name)) LIKE $4 ESCAPE '\\'";
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}"), &[&across, &uid, &status, &search_like])
            .await?
            .get(0);
        let issue_order = crate::handlers::materials::keyword_order_expr("$7", "m.name", "m.code");
        let rows = conn
            .query_c(
                &format!(
                    "SELECT i.id, i.stock_id, m.id, m.code, m.name, m.specification, m.unit, \
                     s.warehouse, s.batch, i.qty_m, i.purpose, i.status, i.version, \
                     i.created_by, u.nick_name, i.created_at::text, \
                     i.processed_by, pu.nick_name, i.processed_at::text, i.reason \
                     {from_sql} ORDER BY {issue_order}, i.id DESC LIMIT $5 OFFSET $6"
                ),
                &[&across, &uid, &status, &search_like, &size, &offset, &search],
            )
            .await?;
        (total, rows)
    } else {
        let from_sql = " FROM lab_issue i \
            JOIN lab_stock s ON s.id = i.stock_id \
            JOIN lab_material m ON m.id = s.material_id \
            JOIN sys_user u ON u.user_id = i.created_by \
            LEFT JOIN sys_user pu ON pu.user_id = i.processed_by \
            WHERE ($1::boolean OR i.created_by = $2) \
            AND ($3 = '' OR i.status = $3)";
        let total: i64 = conn
            .query_one_c(&format!("SELECT count(*){from_sql}"), &[&across, &uid, &status])
            .await?
            .get(0);
        let rows = conn
            .query_c(
                &format!(
                    "SELECT i.id, i.stock_id, m.id, m.code, m.name, m.specification, m.unit, \
                     s.warehouse, s.batch, i.qty_m, i.purpose, i.status, i.version, \
                     i.created_by, u.nick_name, i.created_at::text, \
                     i.processed_by, pu.nick_name, i.processed_at::text, i.reason \
                     {from_sql} ORDER BY i.id DESC LIMIT $4 OFFSET $5"
                ),
                &[&across, &uid, &status, &size, &offset],
            )
            .await?;
        (total, rows)
    };
    let items = rows
        .into_iter()
        .map(|r| {
            let iid: i64 = r.get(0);
            let code: String = r.get(3);
            let name: String = r.get(4);
            let spec: String = r.get(5);
            let unit: String = r.get(6);
            let warehouse: String = r.get(7);
            let batch: String = r.get(8);
            IssueListItemDto {
                id: iid,
                no: format!("ISS-{iid:06}"),
                title: name.clone(),
                stock_id: r.get(1),
                catalog_id: r.get(2),
                snapshot: IssueSnapshotDto {
                    code: code.clone(),
                    name: name.clone(),
                    spec: spec.clone(),
                    unit: unit.clone(),
                    warehouse: warehouse.clone(),
                    batch: batch.clone(),
                },
                code,
                name,
                spec,
                unit,
                warehouse,
                batch,
                qty_m: r.get(9),
                purpose: r.get(10),
                status: r.get(11),
                version: r.get(12),
                created_by: r.get(13),
                creator_name: r.get(14),
                created_at: r.get(15),
                processed_by: r.get(16),
                processed_name: r.get(17),
                processed_at: r.get(18),
                reason: r.get(19),
            }
        })
        .collect();
    Ok(ajax_ok_typed(IssueListOut {
        items,
        total,
        page,
        page_size: size,
    }))
}

pub async fn create_issue(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let stock_id = body.get("stockId").and_then(|v| v.as_i64()).filter(|v| *v > 0).ok_or_else(|| AppError::bad("请选择库存批次"))?;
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
        .ok_or_else(|| AppError::bad("领用数量必须大于 0"))?;
    let purpose = body.get("purpose").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if purpose.is_empty() || purpose.chars().count() > 500 {
        return Err(AppError::bad("领用用途不能为空且不超过500字符"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let can_issue_perm = auth.is_admin() || auth.has_permi("materials:issue");
    let across = auth.is_admin() || auth.has_permi("materials:read");

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let srow = tx
        .query_opt_c("SELECT qty_m FROM lab_stock WHERE id = $1 FOR SHARE", &[&stock_id])
        .await?
        .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
    let avail: i64 = srow.get(0);
    if qty_m > avail {
        return Err(AppError::bad("领用数量超过当前可用库存"));
    }
    let new_id: i64 = tx
        .query_one_c(
            "INSERT INTO lab_issue(stock_id, qty_m, purpose, status, created_by) \
             VALUES($1, $2, $3, 'pending', $4) RETURNING id",
            &[&stock_id, &qty_m, &purpose, &uid],
        )
        .await?
        .get(0);
    let _ = audit_event(&tx, "CREATE", "issues", &new_id.to_string(), uid, &uname, &purpose).await;
    if let Ok(Some(minfo)) = tx
        .query_opt_c(
            "SELECT m.name, s.warehouse, s.region_id FROM lab_stock s JOIN lab_material m ON m.id = s.material_id WHERE s.id = $1",
            &[&stock_id],
        )
        .await
    {
        let mname: String = minfo.get(0);
        let wh: String = minfo.get(1);
        let rid: i64 = minfo.get(2);
        let payload = json!({
            "materialName": mname,
            "qty": format!("{:.3}", qty_m as f64 / 1000.0),
            "creatorName": uname,
            "creatorUserId": uid,
            "purpose": purpose,
            "warehouse": wh,
            "regionId": rid,
            "targetUrl": format!("/materials/issues/{new_id}/workbench")
        });
        let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
            &tx,
            "issue_submitted",
            "lab_issue",
            &new_id.to_string(),
            &format!("issue_submitted:{new_id}"),
            &payload,
        )
        .await;
    }
    tx.commit().await?;
    let issue_obj = fetch_issue_json(&conn, new_id, uid, can_issue_perm, across).await?;
    drop(conn);
    let st_notify = state.clone();
    tokio::spawn(async move {
        let _ = crate::handlers::notifications_center::process_pending(&st_notify, 20).await;
    });
    Ok(ajax_ok(json!({ "id": new_id, "issue": issue_obj })))
}

pub async fn issue_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, action)): Path<(i64, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let can_issue_perm = auth.is_admin() || auth.has_permi("materials:issue");
    let across = auth.is_admin() || auth.has_permi("materials:read");

    if matches!(action.as_str(), "dispatch" | "issue" | "reject" | "approve" | "review-reject") {
        if !can_issue_perm {
            return Err(AppError::forbidden("没有领用发放办理权限"));
        }
    } else {
        auth.require_any_permi(&["materials:basic"])?;
    }

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c("SELECT stock_id, qty_m, status, created_by FROM lab_issue WHERE id = $1 FOR UPDATE", &[&id])
        .await?
        .ok_or_else(|| AppError::not_found("领用单不存在"))?;
    let stock_id: i64 = row.get(0);
    let qty_m: i64 = row.get(1);
    let status: String = row.get(2);
    let created_by: i64 = row.get(3);

    match action.as_str() {
        "cancel" => {
            if created_by != uid && !auth.has_permi("materials:issue") {
                return Err(AppError::forbidden("仅本人或物资管理员可撤回"));
            }
            if status != "pending" {
                return Err(AppError::bad("仅待办理状态可取消"));
            }
            tx.execute_c("UPDATE lab_issue SET status = 'cancelled', reason = $1, version = version + 1 WHERE id = $2", &[&reason, &id]).await?;
        }
        "reject" | "review-reject" => {
            if status != "pending" {
                return Err(AppError::bad("仅待办理状态可驳回"));
            }
            tx.execute_c("UPDATE lab_issue SET status = 'rejected', processed_by = $1, processed_at = now(), reason = $2, version = version + 1 WHERE id = $3", &[&uid, &reason, &id]).await?;
        }
        "dispatch" | "issue" | "approve" => {
            if status != "pending" {
                return Err(AppError::bad("仅待办理状态可发放"));
            }
            let srow = tx.query_one_c("SELECT qty_m, amount_cents FROM lab_stock WHERE id = $1 FOR UPDATE", &[&stock_id]).await?;
            let cur_qty: i64 = srow.get(0);
            let cur_amt: i64 = srow.get(1);
            if qty_m > cur_qty {
                return Err(AppError::bad("当前可用库存不足"));
            }
            let deduct_amt = if cur_qty > 0 { (cur_amt * qty_m) / cur_qty } else { 0 };
            tx.execute_c(
                "UPDATE lab_stock SET qty_m = qty_m - $1, amount_cents = amount_cents - $2, version = version + 1 WHERE id = $3",
                &[&qty_m, &deduct_amt, &stock_id],
            )
            .await?;
            let neg_qty = -qty_m;
            let neg_amt = -deduct_amt;
            tx.execute_c(
                "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) \
                 VALUES($1, $2, $3, $4, $5)",
                &[&stock_id, &neg_qty, &neg_amt, &format!("issue:{id}"), &uid],
            )
            .await?;
            tx.execute_c("UPDATE lab_issue SET status = 'issued', processed_by = $1, processed_at = now(), version = version + 1 WHERE id = $2", &[&uid, &id]).await?;
        }
        _ => return Err(AppError::bad("领用动作无效")),
    }

    let _ = audit_event(&tx, "ISSUE", "issues", &id.to_string(), uid, &uname, &format!("动作={action}")).await;
    if let Ok(Some(iinfo)) = tx
        .query_opt_c(
            "SELECT m.name, i.qty_m, i.created_by, s.warehouse, s.region_id
             FROM lab_issue i
             JOIN lab_stock s ON s.id = i.stock_id
             JOIN lab_material m ON m.id = s.material_id
             WHERE i.id = $1",
            &[&id],
        )
        .await
    {
        let mname: String = iinfo.get(0);
        let qm: i64 = iinfo.get(1);
        let creator_id: i64 = iinfo.get(2);
        let wh: String = iinfo.get(3);
        let rid: i64 = iinfo.get(4);
        let st_label = if action == "issue" { "已发放" } else if action == "reject" { "已拒绝" } else { "已取消" };
        let payload = json!({
            "materialName": mname,
            "qty": format!("{:.3}", qm as f64 / 1000.0),
            "statusLabel": st_label,
            "actorName": uname,
            "creatorUserId": creator_id,
            "warehouse": wh,
            "regionId": rid,
            "targetUrl": format!("/materials/issues/{id}/workbench")
        });
        let _ = crate::handlers::notifications_center::enqueue_event_on_conn(
            &tx,
            "issue_processed",
            "lab_issue",
            &id.to_string(),
            &format!("issue_processed:{id}:{action}"),
            &payload,
        )
        .await;
    }
    tx.commit().await?;
    let issue_obj = fetch_issue_json(&conn, id, uid, can_issue_perm, across).await?;
    drop(conn);
    let st_notify = state.clone();
    tokio::spawn(async move {
        let _ = crate::handlers::notifications_center::process_pending(&st_notify, 20).await;
    });
    Ok(ajax_ok(json!({ "id": id, "action": action, "issue": issue_obj })))
}

pub async fn scan_resolve(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let code = body
        .get("code")
        .or_else(|| body.get("payload"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad("请扫描或输入条码/二维码内容"))?
        .to_string();

    if let Some(rest) = code.strip_prefix("LABOS-STOCK:1:") {
        if let Ok(v) = serde_json::from_str::<Value>(rest) {
            return Ok(ajax_ok(json!({ "kind": "stock", "identity": v })));
        }
    }
    let conn = state.db.get().await?;
    if let Some(bc) = conn
        .query_opt_c(
            "SELECT m.id, m.code, m.name, m.specification, m.unit FROM lab_material_barcode b JOIN lab_material m ON m.id = b.material_id WHERE b.code = $1",
            &[&code],
        )
        .await?
    {
        return Ok(ajax_ok(json!({
            "kind": "catalog",
            "catalog": {
                "id": bc.get::<_, i64>(0),
                "code": bc.get::<_, String>(1),
                "name": bc.get::<_, String>(2),
                "spec": bc.get::<_, String>(3),
                "unit": bc.get::<_, String>(4),
            }
        })));
    }
    if let Some(m) = conn
        .query_opt_c(
            "SELECT id, code, name, specification, unit FROM lab_material WHERE code = $1",
            &[&code],
        )
        .await?
    {
        return Ok(ajax_ok(json!({
            "kind": "catalog",
            "catalog": {
                "id": m.get::<_, i64>(0),
                "code": m.get::<_, String>(1),
                "name": m.get::<_, String>(2),
                "spec": m.get::<_, String>(3),
                "unit": m.get::<_, String>(4),
            }
        })));
    }
    Err(AppError::not_found("未识别到匹配的物资或库存编码"))
}

pub async fn get_issue(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    if id <= 0 {
        return Err(AppError::bad("领用单编号无效"));
    }
    let across = auth.is_admin() || auth.has_permi("materials:read");
    let can_issue_perm = auth.is_admin() || auth.has_permi("materials:issue");
    let uid = auth.user_id();
    let conn = state.db.get().await?;
    let issue_obj = fetch_issue_json(&conn, id, uid, can_issue_perm, across).await?;
    Ok(ajax_ok(json!({ "issue": issue_obj })))
}

pub async fn return_issue(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue", "materials:basic"])?;
    let ret_qty_m = body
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
        .ok_or_else(|| AppError::bad("归还数量必须大于 0"))?;
    let note = body.get("note").or_else(|| body.get("reason")).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let return_type = body.get("returnType").and_then(|v| v.as_str()).unwrap_or("unopened").to_string();
    let remaining_note = body.get("remainingNote").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let row = tx
        .query_opt_c(
            "SELECT stock_id, qty_m, status, COALESCE(processed_at::date, created_at::date)::text FROM lab_issue WHERE id = $1 FOR UPDATE",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("领用单不存在"))?;
    let stock_id: i64 = row.get(0);
    let issued_m: i64 = row.get(1);
    let status: String = row.get(2);
    let opened_date: String = row.get(3);
    if status != "issued" {
        return Err(AppError::bad("仅已发放的领用单可归还"));
    }
    if ret_qty_m > issued_m {
        return Err(AppError::bad("归还数量不能超过领用数量"));
    }
    if return_type == "opened_partial" {
        let rnote = if remaining_note.is_empty() {
            format!("已开封 · 余量 {:.3}", ret_qty_m as f64 / 1000.0)
        } else {
            remaining_note.clone()
        };
        tx.execute_c(
            "INSERT INTO lab_material_opening_log(issue_id, stock_id, opened_date, returned_qty_m, actor_id, note, remaining_note) \
             VALUES($1, $2, NULLIF($3::text, '')::date, $4, $5, $6, $7)",
            &[&id, &stock_id, &opened_date, &ret_qty_m, &uid, &note, &rnote],
        )
        .await?;
        let _ = audit_event(&tx, "RETURN_OPENED", "issues", &id.to_string(), uid, &uname, &rnote).await;
    } else {
        tx.execute_c("UPDATE lab_stock SET qty_m = qty_m + $1, version = version + 1 WHERE id = $2", &[&ret_qty_m, &stock_id]).await?;
        let src = format!("return:{id}:{}", chrono::Utc::now().timestamp_millis());
        tx.execute_c(
            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) \
             VALUES($1, $2, 0, $3, $4)",
            &[&stock_id, &ret_qty_m, &src, &uid],
        )
        .await?;
        let _ = audit_event(&tx, "RETURN_UNOPENED", "issues", &id.to_string(), uid, &uname, &format!("未拆封退库={ret_qty_m}")).await;
    }
    tx.commit().await?;
    Ok(ajax_ok(json!({ "id": id, "returnedQtyM": ret_qty_m, "openedDate": opened_date, "returnType": return_type })))
}

pub async fn create_issue_batch(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:basic"])?;
    let items = body
        .get("items")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .ok_or_else(|| AppError::bad("领用清单不能为空"))?
        .clone();
    let purpose = body.get("purpose").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if purpose.is_empty() || purpose.chars().count() > 500 {
        return Err(AppError::bad("领用用途不能为空且不超过500字符"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut parsed_items: Vec<(i64, i64)> = Vec::with_capacity(items.len());
    for item in &items {
        let stock_id = item
            .get("stockId")
            .and_then(|v| v.as_i64())
            .filter(|v| *v > 0)
            .ok_or_else(|| AppError::bad("请选择库存批次"))?;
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
            .ok_or_else(|| AppError::bad("领用数量必须大于 0"))?;
        parsed_items.push((stock_id, qty_m));
    }

    let mut unique_stock_ids: Vec<i64> = parsed_items.iter().map(|&(sid, _)| sid).collect();
    unique_stock_ids.sort_unstable();
    unique_stock_ids.dedup();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let srows = tx
        .query_c(
            "SELECT id, qty_m FROM lab_stock WHERE id = ANY($1) ORDER BY id FOR SHARE",
            &[&unique_stock_ids],
        )
        .await?;
    let mut avail_map: HashMap<i64, i64> = HashMap::with_capacity(srows.len());
    for sr in srows {
        avail_map.insert(sr.get(0), sr.get(1));
    }
    let mut ins_sids: Vec<i64> = Vec::with_capacity(parsed_items.len());
    let mut ins_qtys: Vec<i64> = Vec::with_capacity(parsed_items.len());
    for &(stock_id, qty_m) in &parsed_items {
        let avail = avail_map
            .get(&stock_id)
            .copied()
            .ok_or_else(|| AppError::not_found("库存批次不存在"))?;
        if qty_m > avail {
            return Err(AppError::bad("领用数量超过当前可用库存"));
        }
        ins_sids.push(stock_id);
        ins_qtys.push(qty_m);
    }

    let batch_no = format!("ISS-{}", chrono::Utc::now().format("%Y%m%d-%H%M%S"));
    let id_rows = tx
        .query_c(
            "INSERT INTO lab_issue(stock_id, qty_m, purpose, status, created_by, batch_no) \
             SELECT u.sid, u.qty, $3, 'pending', $4, $5 \
             FROM UNNEST($1::bigint[], $2::bigint[]) WITH ORDINALITY AS u(sid, qty, ord) \
             ORDER BY u.ord \
             RETURNING id",
            &[&ins_sids, &ins_qtys, &purpose, &uid, &batch_no],
        )
        .await?;
    let ids: Vec<i64> = id_rows.into_iter().map(|r| r.get(0)).collect();
    let _ = audit_event(&tx, "CREATE_BATCH", "issues", &batch_no, uid, &uname, &format!("{} ({}项)", purpose, ids.len())).await;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "batchNo": batch_no, "ids": ids, "count": ids.len() })))
}

pub async fn batch_issue_action(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((batch_no, action)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    auth.require_any_permi(&["materials:issue"])?;
    if action != "issue" && action != "reject" {
        return Err(AppError::bad("不支持的批量操作"));
    }
    let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let uid = auth.user_id();
    let uname = auth.username().to_string();

    let mut conn = state.db.get().await?;
    let tx = conn.transaction().await?;
    let rows = tx
        .query_c(
            "SELECT id, stock_id, qty_m FROM lab_issue WHERE batch_no = $1 AND status = 'pending' FOR UPDATE",
            &[&batch_no],
        )
        .await?;
    if rows.is_empty() {
        return Err(AppError::bad("该合并单下没有待发放的领用记录"));
    }
    let count = rows.len();
    let issue_ids: Vec<i64> = rows.iter().map(|r| r.get(0)).collect();
    if action == "reject" {
        tx.execute_c(
            "UPDATE lab_issue SET status = 'rejected', processed_by = $1, processed_at = clock_timestamp(), reject_reason = $2 WHERE id = ANY($3)",
            &[&uid, &reason, &issue_ids],
        )
        .await?;
    } else {
        let mut unique_stock_ids: Vec<i64> = rows.iter().map(|r| r.get(1)).collect();
        unique_stock_ids.sort_unstable();
        unique_stock_ids.dedup();

        let srows = tx
            .query_c(
                "SELECT id, qty_m FROM lab_stock WHERE id = ANY($1) ORDER BY id FOR UPDATE",
                &[&unique_stock_ids],
            )
            .await?;
        let mut avail_map: HashMap<i64, i64> = HashMap::with_capacity(srows.len());
        for sr in srows {
            avail_map.insert(sr.get(0), sr.get(1));
        }

        let mut deduct_map: std::collections::BTreeMap<i64, (i64, i32)> = std::collections::BTreeMap::new();
        let mut mv_sids: Vec<i64> = Vec::with_capacity(count);
        let mut mv_qtys: Vec<i64> = Vec::with_capacity(count);
        let mut mv_srcs: Vec<String> = Vec::with_capacity(count);
        for row in &rows {
            let id: i64 = row.get(0);
            let stock_id: i64 = row.get(1);
            let qty_m: i64 = row.get(2);
            let avail = avail_map
                .get_mut(&stock_id)
                .ok_or_else(|| AppError::bad("库存不足，无法整单发放"))?;
            if qty_m > *avail {
                return Err(AppError::bad("库存不足，无法整单发放"));
            }
            *avail -= qty_m;
            let e = deduct_map.entry(stock_id).or_insert((0, 0));
            e.0 += qty_m;
            e.1 += 1;
            mv_sids.push(stock_id);
            mv_qtys.push(-qty_m);
            mv_srcs.push(format!("issue:{id}"));
        }

        let mut upd_sids: Vec<i64> = Vec::with_capacity(deduct_map.len());
        let mut upd_qtys: Vec<i64> = Vec::with_capacity(deduct_map.len());
        let mut upd_vers: Vec<i32> = Vec::with_capacity(deduct_map.len());
        for (sid, (q, c)) in deduct_map {
            upd_sids.push(sid);
            upd_qtys.push(q);
            upd_vers.push(c);
        }
        tx.execute_c(
            "UPDATE lab_stock s SET qty_m = s.qty_m - u.qty, version = s.version + u.cnt \
             FROM UNNEST($1::bigint[], $2::bigint[], $3::int[]) AS u(sid, qty, cnt) \
             WHERE s.id = u.sid",
            &[&upd_sids, &upd_qtys, &upd_vers],
        )
        .await?;
        tx.execute_c(
            "INSERT INTO lab_movement(stock_id, qty_m, amount_cents, source, actor_id) \
             SELECT u.sid, u.qty, 0, u.src, $4 \
             FROM UNNEST($1::bigint[], $2::bigint[], $3::text[]) AS u(sid, qty, src)",
            &[&mv_sids, &mv_qtys, &mv_srcs, &uid],
        )
        .await?;
        tx.execute_c(
            "UPDATE lab_issue SET status = 'issued', processed_by = $1, processed_at = clock_timestamp() WHERE id = ANY($2)",
            &[&uid, &issue_ids],
        )
        .await?;
    }
    let _ = audit_event(&tx, "BATCH_ACTION", "issues", &batch_no, uid, &uname, &format!("{action} ({count}项)")).await;
    tx.commit().await?;
    Ok(ajax_ok(json!({ "batchNo": batch_no, "action": action, "count": count })))
}
