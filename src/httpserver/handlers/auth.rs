use crate::auth;
use crate::httpserver::error::{error_response, is_json_error};
use crate::httpserver::handlers::ops::frontend_redirect;
use crate::httpserver::middleware::session_from_headers;
use crate::httpserver::AppState;
use crate::oidc::{sign_session_with_secret, AuthSession};
use axum::body::Bytes;
use axum::extract::{RawQuery, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::env;

fn parse_credentials(body: &Bytes) -> Result<(String, String), Response> {
    let Ok(payload) = serde_json::from_slice::<Value>(body) else {
        return Err(is_json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Invalid JSON body",
        ));
    };
    let username = payload
        .get("username")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let password = payload
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if username.is_empty() || password.is_empty() {
        return Err(is_json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "username and password are required",
        ));
    }
    Ok((username, password))
}

fn session_response(state: &AppState, session: &AuthSession) -> Response {
    let token = match sign_session_with_secret(&state.session_secret, session) {
        Ok(token) => token,
        Err(err) => {
            tracing::error!(error = %err, "failed to sign session");
            return is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "session_error",
                "Session signing failed",
            );
        }
    };
    Json(json!({
        "token": token,
        "user": auth::user_json_from_session(session),
    }))
    .into_response()
}

pub async fn auth_login(State(state): State<AppState>, body: Bytes) -> Response {
    let (username, password) = match parse_credentials(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match auth::local_login(&state.pool, &username, &password).await {
        Ok(session) => session_response(&state, &session),
        Err(auth::AuthError::InvalidCredentials) | Err(auth::AuthError::InvalidInput(_)) => {
            is_json_error(
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "Invalid username or password",
            )
        }
        Err(err) => {
            tracing::warn!(error = %err, "login failed");
            is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Login failed",
            )
        }
    }
}

pub async fn auth_setup(State(state): State<AppState>, body: Bytes) -> Response {
    let (username, password) = match parse_credentials(&body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match auth::setup_initial_admin(&state.pool, &username, &password).await {
        Ok(session) => session_response(&state, &session),
        Err(auth::AuthError::Conflict) => is_json_error(
            StatusCode::CONFLICT,
            "conflict",
            "Initial admin already exists",
        ),
        Err(auth::AuthError::InvalidInput(message)) => {
            is_json_error(StatusCode::BAD_REQUEST, "invalid_request", &message)
        }
        Err(err) => {
            tracing::warn!(error = %err, "initial admin setup failed");
            is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Setup failed",
            )
        }
    }
}

pub async fn auth_providers(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "authEnabled": state.auth_required(),
        "oidcEnabled": state.oidc.is_some(),
        "localEnabled": state.local_auth_enabled || state.oidc.is_some(),
        "apiTokenEnabled": state.api_token.is_some(),
    }))
}

pub async fn auth_oidc_login(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(oidc) = state.oidc.as_ref() else {
        return is_json_error(StatusCode::NOT_FOUND, "not_found", "OIDC is not configured");
    };
    let base = redirect_base(&state, &headers);
    match oidc.start_login(&base) {
        Ok(url) => {
            let mut response = StatusCode::FOUND.into_response();
            match HeaderValue::from_str(&url) {
                Ok(location) => {
                    response.headers_mut().insert(header::LOCATION, location);
                    response
                }
                Err(_) => is_json_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Invalid redirect URL",
                ),
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "OIDC login start failed");
            is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "oidc_error",
                "OIDC login failed",
            )
        }
    }
}

pub async fn auth_oidc_callback(
    State(state): State<AppState>,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(oidc) = state.oidc.as_ref() else {
        return is_json_error(StatusCode::NOT_FOUND, "not_found", "OIDC is not configured");
    };
    let params: Vec<(String, String)> = query
        .as_deref()
        .map(|q| {
            url::form_urlencoded::parse(q.as_bytes())
                .into_owned()
                .collect()
        })
        .unwrap_or_default();
    let get = |name: &str| -> Option<String> {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    if let Some(error) = get("error") {
        let desc = get("error_description").unwrap_or_default();
        return error_response(
            StatusCode::BAD_REQUEST,
            "oidc_error",
            &format!("OIDC error: {error} {desc}"),
            json!({}),
        );
    }
    let Some(code) = get("code") else {
        return is_json_error(StatusCode::BAD_REQUEST, "invalid_request", "missing code");
    };
    let Some(state_value) = get("state") else {
        return is_json_error(StatusCode::BAD_REQUEST, "invalid_request", "missing state");
    };
    let session = match oidc.complete_login(&code, &state_value).await {
        Ok(session) => session,
        Err(err) => {
            tracing::warn!(error = %err, "OIDC callback failed");
            return is_json_error(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "OIDC login failed",
            );
        }
    };
    let token = match sign_session_with_secret(&state.session_secret, &session) {
        Ok(token) => token,
        Err(err) => {
            tracing::error!(error = %err, "failed to sign session");
            return is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "session_error",
                "Session signing failed",
            );
        }
    };
    let cookie =
        format!("bm_session={token}; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=604800");
    let redirect = frontend_redirect(&state);
    let mut response = StatusCode::FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(&redirect) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

pub async fn auth_me_json(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let session = session_from_headers(&state, &headers);
    let enabled = state.auth_required();
    let authenticated = session.is_some() || !enabled;
    let role = session.as_ref().map(|s| s.role.clone()).unwrap_or_else(|| {
        if enabled {
            "anonymous".to_string()
        } else {
            "admin".to_string()
        }
    });
    let auth_method = session
        .as_ref()
        .map(|s| s.auth_method.clone())
        .unwrap_or_else(|| {
            if enabled {
                "none".to_string()
            } else {
                "disabled".to_string()
            }
        });
    Json(json!({
        "authenticated": authenticated,
        "username": session.as_ref().map(|s| s.username.clone()).unwrap_or_default(),
        "role": role,
        "authMethod": auth_method,
    }))
}

pub async fn auth_logout_json() -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Ok(value) =
        HeaderValue::from_str("bm_session=; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=0")
    {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

fn redirect_base(state: &AppState, headers: &HeaderMap) -> String {
    if let Ok(domain) = env::var("LAZYCAT_APP_DOMAIN") {
        let domain = domain.trim();
        if !domain.is_empty() {
            return format!(
                "https://{}{}",
                domain.trim_end_matches('/'),
                state.base_path
            );
        }
    }
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("https");
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:3333");
    format!("{}://{}{}", proto, host, state.base_path)
}
