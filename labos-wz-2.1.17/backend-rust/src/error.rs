use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug)]
pub struct AppError {
    pub code: u16,
    pub msg: String,
    pub extra: Option<Value>,
}

impl AppError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self { code: 400, msg: msg.into(), extra: None }
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self { code: 401, msg: msg.into(), extra: None }
    }

    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self { code: 403, msg: msg.into(), extra: None }
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self { code: 404, msg: msg.into(), extra: None }
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self { code: 409, msg: msg.into(), extra: None }
    }

    pub fn custom(code: u16, msg: impl Into<String>) -> Self {
        Self { code, msg: msg.into(), extra: None }
    }

    pub fn internal(err: impl std::fmt::Display) -> Self {
        tracing::error!("Internal error: {}", err);
        Self { code: 500, msg: "服务器内部错误".into(), extra: None }
    }
}

impl From<tokio_postgres::Error> for AppError {
    fn from(err: tokio_postgres::Error) -> Self {
        Self::internal(err)
    }
}

impl From<deadpool_postgres::PoolError> for AppError {
    fn from(err: deadpool_postgres::PoolError) -> Self {
        Self::internal(err)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let http_status = StatusCode::from_u16(self.code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut body = json!({
            "code": self.code,
            "msg": self.msg,
        });
        if let (Some(Value::Object(extra_map)), Value::Object(ref mut map)) = (self.extra, &mut body) {
            for (k, v) in extra_map {
                map.insert(k, v);
            }
        }
        (http_status, Json(body)).into_response()
    }
}

#[derive(Serialize)]
pub struct AjaxOk<T: Serialize> {
    pub code: u16,
    pub msg: &'static str,
    pub data: T,
}

pub fn ajax_ok(data: Value) -> Json<Value> {
    Json(json!({
        "code": 200,
        "msg": "操作成功",
        "data": data
    }))
}

pub fn ajax_ok_typed<T: Serialize>(data: T) -> Json<AjaxOk<T>> {
    Json(AjaxOk {
        code: 200,
        msg: "操作成功",
        data,
    })
}

pub fn ajax_ok_typed_resp<T: Serialize>(data: T) -> Response {
    ajax_ok_typed(data).into_response()
}

pub fn json_bytes_response(bytes: Bytes) -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        bytes,
    )
        .into_response()
}

pub fn ajax_empty() -> Json<Value> {
    Json(json!({
        "code": 200,
        "msg": "操作成功"
    }))
}
