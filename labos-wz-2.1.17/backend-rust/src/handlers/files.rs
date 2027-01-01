use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    auth::AuthUser,
    db::{self, PgCached},
    error::AppError,
    handlers::materials::extract_if_none_match,
    state::AppState,
};

const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;

#[derive(Deserialize)]
pub struct ListFilesQuery {
    pub record_id: i64,
}

#[derive(Deserialize)]
pub struct UploadFilePayload {
    pub record_id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub mime_type: Option<String>,
    pub content: String,
}

pub async fn list_files(
    State(state): State<AppState>,
    _auth: AuthUser,
    Query(q): Query<ListFilesQuery>,
) -> Result<Json<Value>, AppError> {
    if q.record_id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    let conn = state.db.get().await?;
    let list = conn
        .query_c(
            "SELECT id, original_name, mime_type, COALESCE(size_bytes, octet_length(content))::bigint AS size, \
             to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS') AS created_at \
             FROM lab_record_file WHERE record_id = $1 ORDER BY id DESC",
            &[&q.record_id],
        )
        .await?;
    let rows = list
        .into_iter()
        .map(|r| {
            json!({
                "id": r.get::<_, i64>(0),
                "original_name": r.get::<_, String>(1),
                "mime_type": r.get::<_, String>(2),
                "size": r.get::<_, i64>(3),
                "created_at": r.get::<_, String>(4),
            })
        })
        .collect::<Vec<_>>();
    Ok(Json(Value::Array(rows)))
}

pub async fn upload_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<UploadFilePayload>,
) -> Result<Json<Value>, AppError> {
    if payload.record_id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::bad("文件名不能为空"));
    }
    let raw_b64 = payload.content;
    let bytes = tokio::task::spawn_blocking(move || {
        STANDARD
            .decode(raw_b64.trim())
            .map_err(|_| AppError::bad("文件内容 Base64 格式无效"))
    })
    .await
    .map_err(AppError::internal)??;
    if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
        return Err(AppError::bad("附件大小必须在 1 B 到 20 MiB 之间"));
    }
    let mime = payload
        .mime_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let size_bytes = bytes.len() as i64;

    let conn = state.db.get().await?;
    let exists = conn
        .query_opt_c(
            "SELECT id FROM lab_record WHERE id = $1 AND deleted_at IS NULL",
            &[&payload.record_id],
        )
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("记录不存在或已删除"));
    }
    let row = conn
        .query_one_c(
            "INSERT INTO lab_record_file (record_id, original_name, mime_type, content, size_bytes, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             RETURNING id, to_char(created_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI:SS')",
            &[&payload.record_id, &name, &mime, &bytes, &size_bytes, &uid],
        )
        .await?;
    let id: i64 = row.get(0);
    db::audit_event(
        &conn,
        "upload_file",
        "lab_record_file",
        &id.to_string(),
        uid,
        &uname,
        &format!("record_id={} name={}", payload.record_id, name),
    )
    .await?;
    Ok(Json(json!({
        "id": id,
        "original_name": name,
        "mime_type": mime,
        "size": size_bytes,
        "created_at": row.get::<_, String>(1),
    })))
}

pub async fn download_file(
    State(state): State<AppState>,
    _auth: AuthUser,
    headers_req: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if id <= 0 {
        return Err(AppError::bad("附件编号无效"));
    }
    let inm = extract_if_none_match(&headers_req);
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT f.original_name, f.mime_type, \
                    ('rf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) AS etag, \
                    CASE WHEN ('rf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) = $2 \
                         THEN NULL ELSE f.content END \
             FROM lab_record_file f \
             JOIN lab_record r ON r.id = f.record_id \
             WHERE f.id = $1 AND r.deleted_at IS NULL",
            &[&id, &inm],
        )
        .await?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    let name: String = row.get(0);
    let mime: String = row.get(1);
    let etag: String = row.get(2);
    let content_opt: Option<Vec<u8>> = row.get(3);

    let mut headers = HeaderMap::new();
    if let Ok(hv) = HeaderValue::from_str(&format!("\"{etag}\"")) {
        headers.insert(header::ETAG, hv);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600, immutable"),
    );

    if content_opt.is_none() {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }

    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    let safe_name = name.replace('"', "_");
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{safe_name}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, disp);
    }
    Ok((StatusCode::OK, headers, content_opt.unwrap_or_default()).into_response())
}

pub async fn delete_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    if id <= 0 {
        return Err(AppError::bad("附件编号无效"));
    }
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let affected = conn
        .execute_c("DELETE FROM lab_record_file WHERE id = $1", &[&id])
        .await?;
    if affected == 0 {
        return Err(AppError::not_found("附件不存在"));
    }
    db::audit_event(
        &conn,
        "delete_file",
        "lab_record_file",
        &id.to_string(),
        uid,
        &uname,
        "deleted record file",
    )
    .await?;
    Ok(Json(json!({ "deleted": true })))
}
