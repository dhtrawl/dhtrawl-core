use crate::httpserver::error::is_json_error;
use crate::httpserver::AppState;
use crate::oidc::{verify_session_with_secret, AuthSession};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("x-frame-options", HeaderValue::from_static("SAMEORIGIN"));
    headers.insert(
        "referrer-policy",
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("geolocation=(), microphone=(), camera=()"),
    );
    response
}

fn origin_authority(origin: &str) -> Option<&str> {
    origin
        .split_once("://")
        .map(|(_, rest)| rest.trim_end_matches('/'))
}

fn origin_allowed(origin: &str, host: Option<&str>, allowed: &[String]) -> bool {
    if allowed.iter().any(|item| item == origin) {
        return true;
    }
    match (origin_authority(origin), host) {
        (Some(authority), Some(host)) => authority.eq_ignore_ascii_case(host),
        _ => false,
    }
}

pub async fn cors_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if let Some(origin) = &origin {
        if !origin_allowed(origin, host.as_deref(), &state.allowed_origins) {
            return is_json_error(
                StatusCode::FORBIDDEN,
                "origin_not_allowed",
                "Origin not allowed",
            );
        }
    }
    if req.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Authorization, Content-Type"),
        );
        headers.append(header::VARY, HeaderValue::from_static("Origin"));
        headers.append(
            header::VARY,
            HeaderValue::from_static(
                "Access-Control-Request-Method, Access-Control-Request-Headers",
            ),
        );
        if let Some(origin) = &origin {
            if let Ok(value) = HeaderValue::from_str(origin) {
                headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
            }
        }
        return response;
    }
    let mut response = next.run(req).await;
    if let Some(origin) = &origin {
        if let Ok(value) = HeaderValue::from_str(origin) {
            response
                .headers_mut()
                .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
        response
            .headers_mut()
            .append(header::VARY, HeaderValue::from_static("Origin"));
    } else {
        response
            .headers_mut()
            .append(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}

fn relative_path(base_path: &str, path: &str) -> String {
    if base_path.is_empty() {
        return path.to_string();
    }
    if let Some(rest) = path.strip_prefix(base_path) {
        if rest.is_empty() {
            "/".to_string()
        } else if rest.starts_with('/') {
            rest.to_string()
        } else {
            path.to_string()
        }
    } else {
        path.to_string()
    }
}

pub async fn auth_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if !state.auth_required() {
        return next.run(req).await;
    }
    let relative = relative_path(&state.base_path, req.uri().path());
    let public = matches!(
        relative.as_str(),
        "/" | "/healthz"
            | "/status"
            | "/auth/providers"
            | "/auth/oidc/login"
            | "/auth/oidc/callback"
            | "/api/v1/auth/login"
            | "/api/v1/auth/setup-initial-admin"
            | "/api/v1/auth/me"
    );
    if public {
        return next.run(req).await;
    }
    let session = session_from_headers(&state, req.headers());
    if session.is_none() {
        return is_json_error(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Authentication required",
        );
    }
    if relative == "/metrics" && !session.as_ref().is_some_and(|s| s.is_admin()) {
        return is_json_error(StatusCode::FORBIDDEN, "forbidden", "Admin role required");
    }
    next.run(req).await
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    if auth_header.len() > 7 && auth_header[..7].eq_ignore_ascii_case("bearer ") {
        let token = auth_header[7..].trim();
        if !token.is_empty() {
            return Some(token.to_string());
        }
    }
    None
}

fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE).and_then(|v| v.to_str().ok())?;
    for part in cookie_header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("bm_session=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub fn session_from_headers(state: &AppState, headers: &HeaderMap) -> Option<AuthSession> {
    if let Some(bearer) = extract_bearer_token(headers) {
        if let Some(expected) = state.api_token.as_deref() {
            if !expected.is_empty() && constant_time_eq(bearer.as_bytes(), expected.as_bytes()) {
                return Some(AuthSession {
                    sub: "api-token".to_string(),
                    username: "api-token".to_string(),
                    role: "admin".to_string(),
                    auth_method: "api_token".to_string(),
                });
            }
        }
        if let Some(session) = verify_session_with_secret(&state.session_secret, &bearer) {
            return Some(session);
        }
    }
    if let Some(cookie) = extract_cookie_token(headers) {
        return verify_session_with_secret(&state.session_secret, &cookie);
    }
    None
}
