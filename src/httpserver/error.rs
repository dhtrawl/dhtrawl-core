use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

pub fn error_response(status: StatusCode, code: &str, message: &str, details: Value) -> Response {
    (
        status,
        Json(json!({
            "error": {
                "code": code,
                "message": message,
                "details": details
            }
        })),
    )
        .into_response()
}

pub fn is_json_error(status: StatusCode, code: &str, message: &str) -> Response {
    error_response(status, code, message, json!({}))
}
