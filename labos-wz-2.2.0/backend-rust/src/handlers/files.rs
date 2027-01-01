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

const MAX_FILE_BYTES: usize = 5 * 1024 * 1024;

const VALID_FILE_MODULES: &[&str] = &[
    "archives", "templates", "finance", "assets", "materials", "quality", "people", "contracts",
];

fn require_file_perm(auth: &AuthUser, module: &str, action: &str) -> Result<(), AppError> {
    let key = format!("records:{module}:{action}");
    if auth.has_permi(&key) {
        Ok(())
    } else {
        Err(AppError::forbidden("没有该记录模块附件的操作权限"))
    }
}

fn require_any_file_perm(auth: &AuthUser, action: &str) -> Result<(), AppError> {
    if VALID_FILE_MODULES
        .iter()
        .any(|m| auth.has_permi(&format!("records:{m}:{action}")))
    {
        Ok(())
    } else {
        Err(AppError::forbidden("没有该记录模块附件的操作权限"))
    }
}

fn content_disposition_attachment(name: &str) -> Option<HeaderValue> {
    let ascii_fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && !matches!(c, '"' | '\\' | '\r' | '\n' | ';') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .as_bytes()
        .iter()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
                (*b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{ascii_fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .ok()
}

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
    auth: AuthUser,
    Query(q): Query<ListFilesQuery>,
) -> Result<Json<Value>, AppError> {
    if q.record_id <= 0 {
        return Err(AppError::bad("记录编号无效"));
    }
    require_any_file_perm(&auth, "read")?;
    let conn = state.db.get().await?;
    let parent = conn
        .query_opt_c(
            "SELECT module FROM lab_record WHERE id = $1 AND deleted_at IS NULL",
            &[&q.record_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在或已删除"))?;
    let module: String = parent.get(0);
    require_file_perm(&auth, &module, "read")?;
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
    require_any_file_perm(&auth, "write")?;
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
        return Err(AppError::bad("附件大小必须在 1 B 到 5 MiB 之间"));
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
            "SELECT module FROM lab_record WHERE id = $1 AND deleted_at IS NULL",
            &[&payload.record_id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("记录不存在或已删除"))?;
    let module: String = exists.get(0);
    require_file_perm(&auth, &module, "write")?;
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
    auth: AuthUser,
    headers_req: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    if id <= 0 {
        return Err(AppError::bad("附件编号无效"));
    }
    require_any_file_perm(&auth, "read")?;
    let inm = extract_if_none_match(&headers_req);
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT f.original_name, f.mime_type, \
                    ('rf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) AS etag, \
                    CASE WHEN ('rf-' || f.id::text || '-' || (extract(epoch from f.created_at) * 1000000)::bigint::text) = $2 \
                         THEN NULL ELSE f.content END, \
                    r.module \
             FROM lab_record_file f \
             JOIN lab_record r ON r.id = f.record_id \
             WHERE f.id = $1 AND r.deleted_at IS NULL",
            &[&id, &inm],
        )
        .await?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    let module: String = row.get(4);
    require_file_perm(&auth, &module, "read")?;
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
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );

    if content_opt.is_none() {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    }

    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    if let Some(disp) = content_disposition_attachment(&name) {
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
    require_any_file_perm(&auth, "delete")?;
    let uid = auth.user_id();
    let uname = auth.username().to_string();
    let conn = state.db.get().await?;
    let row = conn
        .query_opt_c(
            "SELECT r.module FROM lab_record_file f \
             JOIN lab_record r ON r.id = f.record_id \
             WHERE f.id = $1 AND r.deleted_at IS NULL",
            &[&id],
        )
        .await?
        .ok_or_else(|| AppError::not_found("附件不存在"))?;
    let module: String = row.get(0);
    require_file_perm(&auth, &module, "delete")?;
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
