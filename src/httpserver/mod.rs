use crate::auth;
use crate::dhtcrawler::config::CrawlerConfig;
use crate::dhtcrawler::crawler::{Crawler, CrawlerCounters, CrawlerStats};
use crate::oidc::{sign_session_with_secret, verify_session_with_secret, AuthSession, OidcClient};
use crate::protocol::dht::ktable::KTable;
use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Path, Query, RawQuery, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tower_http::compression::CompressionLayer;

#[derive(Clone)]
pub struct CrawlerRuntime {
    pub crawler: Crawler,
    pub counters: Arc<CrawlerCounters>,
    pub ktable: Arc<KTable>,
    pub config: CrawlerConfig,
}

#[derive(Clone)]
pub struct HttpConfig {
    pub local_address: String,
    pub base_path: String,
    pub plugins_dir: Option<PathBuf>,
    pub runtime: Option<CrawlerRuntime>,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            local_address: ":3333".to_string(),
            base_path: String::new(),
            plugins_dir: None,
            runtime: None,
        }
    }
}

impl HttpConfig {
    pub fn normalized_base_path(&self) -> String {
        normalize_base_path(&self.base_path)
    }
}

pub fn normalize_base_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub base_path: String,
    pub plugins_dir: Option<PathBuf>,
    pub oidc: Option<Arc<OidcClient>>,
    pub session_secret: Vec<u8>,
    pub local_auth_enabled: bool,
    pub allowed_origins: Vec<String>,
    pub runtime: Option<CrawlerRuntime>,
    pub plugin_http: reqwest::Client,
}

impl AppState {
    fn auth_required(&self) -> bool {
        self.oidc.is_some() || self.local_auth_enabled
    }
}

pub fn build_router(state: AppState) -> Router {
    let core = Router::new()
        .route("/", get(root_redirect))
        .route("/healthz", get(healthz))
        .route("/status", get(status))
        .route("/metrics", get(metrics))
        .route("/api/v1/crawler/stats", get(crawler_stats))
        .route("/api/v1/crawler/config", get(crawler_config))
        .route("/api/v1/crawler/status", get(crawler_status))
        .route("/api/v1/crawler/pause", post(crawler_pause))
        .route("/api/v1/crawler/resume", post(crawler_resume))
        .route("/api/v1/crawler/stop", post(crawler_stop))
        .route("/api/v1/torrents", get(list_torrents))
        .route("/api/v1/torrents/{info_hash}", get(torrent_detail))
        .route("/api/v1/plugins", get(list_plugins))
        .route("/plugins/{plugin_id}", any(plugin_proxy_root))
        .route("/plugins/{plugin_id}/{*path}", any(plugin_proxy_path))
        .route("/api/v1/auth/login", post(auth_login))
        .route("/api/v1/auth/setup-initial-admin", post(auth_setup))
        .route("/api/v1/auth/me", get(auth_me_json))
        .route("/api/v1/auth/logout", post(auth_logout_json))
        .route("/auth/providers", get(auth_providers))
        .route("/auth/oidc/login", get(auth_oidc_login))
        .route("/auth/oidc/callback", get(auth_oidc_callback))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            cors_middleware,
        ))
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .with_state(state.clone());
    if state.base_path.is_empty() {
        core
    } else {
        Router::new()
            .merge(core.clone())
            .nest(&state.base_path, core)
    }
}

fn error_response(status: StatusCode, code: &str, message: &str, details: Value) -> Response {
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

fn is_json_error(status: StatusCode, code: &str, message: &str) -> Response {
    error_response(status, code, message, json!({}))
}

async fn security_headers(req: Request, next: Next) -> Response {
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

async fn cors_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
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

async fn auth_middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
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

async fn root_redirect(State(state): State<AppState>) -> Redirect {
    Redirect::to(&frontend_redirect(&state))
}

fn frontend_redirect(state: &AppState) -> String {
    if let Ok(url) = env::var("FRONTEND_BASE_URL") {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if state.base_path.is_empty() {
        "/webui/".to_string()
    } else {
        format!("{}/webui/", state.base_path)
    }
}

async fn healthz(State(state): State<AppState>) -> Response {
    let ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({ "status": if ok { "ok" } else { "degraded" } })),
    )
        .into_response()
}

async fn status(State(state): State<AppState>) -> Json<Value> {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let torrents: i64 = sqlx::query_scalar("SELECT count(*) FROM torrents")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "status": if db_ok { "ok" } else { "degraded" },
        "health": { "status": if db_ok { "up" } else { "down" } },
        "torrents": torrents,
    }))
}

async fn metrics(State(state): State<AppState>) -> String {
    let torrents: i64 = sqlx::query_scalar("SELECT count(*) FROM torrents")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let files: i64 = sqlx::query_scalar("SELECT count(*) FROM torrent_files")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let mut out = format!(
        "# HELP dhtrawl_torrents_total Total torrents indexed\n# TYPE dhtrawl_torrents_total gauge\ndhtrawl_torrents_total {torrents}\n# HELP dhtrawl_torrent_files_total Total torrent files indexed\n# TYPE dhtrawl_torrent_files_total gauge\ndhtrawl_torrent_files_total {files}\n"
    );
    if let Some(runtime) = &state.runtime {
        let stats = runtime.counters.snapshot();
        if let Ok(Value::Object(map)) = serde_json::to_value(stats) {
            for (key, value) in map {
                if let Some(number) = value.as_u64() {
                    out.push_str(&format!("dhtrawl_crawler_{key} {number}\n"));
                }
            }
        }
        out.push_str(&format!(
            "dhtrawl_ktable_nodes {}\ndhtrawl_ktable_hashes {}\n",
            runtime.ktable.node_count(),
            runtime.ktable.hash_count()
        ));
    }
    out
}

async fn crawler_stats(State(state): State<AppState>) -> Json<Value> {
    let (counters, ktable_nodes, ktable_hashes, observation) = if let Some(runtime) = &state.runtime {
        let snapshot = runtime.crawler.observation_snapshot();
        (
            serde_json::to_value(&snapshot.counters).unwrap_or(Value::Null),
            runtime.ktable.node_count(),
            runtime.ktable.hash_count(),
            snapshot.live_json(),
        )
    } else {
        (
            serde_json::to_value(CrawlerStats::default()).unwrap_or(Value::Null),
            0,
            0,
            Value::Null,
        )
    };
    Json(json!({
        "timestamp": Utc::now().to_rfc3339(),
        "counters": counters,
        "ktableNodes": ktable_nodes,
        "ktableHashes": ktable_hashes,
        "observation": observation,
    }))
}

async fn crawler_config(State(state): State<AppState>) -> Json<Value> {
    let Some(runtime) = &state.runtime else {
        return Json(json!({}));
    };
    let config = &runtime.config;
    Json(json!({
        "scalingFactor": config.scaling_factor,
        "allowIpv6": config.allow_ipv6,
        "dhtListen": config.dht_server.addr.to_string(),
        "metadataTimeoutMs": config.metadata_requester_timeout.as_millis() as u64,
        "metaInfoTimeoutMs": config.meta_info_timeout.as_millis() as u64,
        "dhtQueryTimeoutMs": config.dht_server.query_timeout.as_millis() as u64,
    }))
}

async fn crawler_status(State(state): State<AppState>) -> Json<Value> {
    let Some(runtime) = &state.runtime else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    let times = runtime.crawler.lifecycle_times();
    let stamp = |t: Option<std::time::SystemTime>| {
        t.and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
    };
    let (hash, metadata, discovered) = runtime.crawler.queue_status();
    let observation = runtime.crawler.observation_snapshot();
    Json(json!({
        "state": runtime.crawler.state().as_str(),
        "reason": Value::Null,
        "started_at": stamp(times.started_at),
        "paused_at": stamp(times.paused_at),
        "stopped_at": stamp(times.stopped_at),
        "inflight": observation.active_work(),
        "queue": {
            "get_peers_available": hash,
            "metadata_available": metadata,
            "discovered_available": discovered
        },
        "observation": observation.live_json()
    }))
}
async fn crawler_pause(State(state): State<AppState>) -> Json<Value> {
    let Some(r) = &state.runtime else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(json!({"state":r.crawler.pause().as_str(),"reason":"pause requested"}))
}
async fn crawler_resume(State(state): State<AppState>) -> Json<Value> {
    let Some(r) = &state.runtime else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(json!({"state":r.crawler.resume().as_str(),"reason":"resume requested"}))
}
async fn crawler_stop(State(state): State<AppState>) -> Json<Value> {
    let Some(r) = &state.runtime else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(json!({"state":r.crawler.stop().as_str(),"reason":"stop requested"}))
}

#[derive(Default, Deserialize)]
struct TorrentListQuery {
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
    order: Option<String>,
    desc: Option<bool>,
}

async fn list_torrents(
    State(state): State<AppState>,
    Query(query): Query<TorrentListQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return is_json_error(
            StatusCode::BAD_REQUEST,
            "invalid_parameter",
            "limit must be between 1 and 500",
        );
    }
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return is_json_error(
            StatusCode::BAD_REQUEST,
            "invalid_parameter",
            "offset must be >= 0",
        );
    }
    let order = query.order.unwrap_or_else(|| "created_at".to_string());
    let order_expr = match order.as_str() {
        "created_at" => "v.created_at",
        "updated_at" => "v.updated_at",
        "size" => "v.size",
        "seeders" => "v.seeders",
        "leechers" => "v.leechers",
        _ => {
            return is_json_error(
                StatusCode::BAD_REQUEST,
                "invalid_parameter",
                "order must be created_at, updated_at, size, seeders, or leechers",
            )
        }
    };
    let dir = if query.desc.unwrap_or(true) {
        "DESC"
    } else {
        "ASC"
    };
    let q = query.q.unwrap_or_default();

    let where_sql = r#"($1 = '' OR v.name ILIKE '%' || $1 || '%' OR EXISTS (
        SELECT 1 FROM torrent_files f
        WHERE f.info_hash = v.info_hash AND f.path ILIKE '%' || $1 || '%'
    ))"#;
    let count_sql = format!("SELECT count(*) FROM v_torrents_v1 v WHERE {where_sql}");
    let total: i64 = match sqlx::query_scalar(&count_sql)
        .bind(&q)
        .fetch_one(&state.pool)
        .await
    {
        Ok(value) => value,
        Err(err) => {
            tracing::warn!(error = %err, "torrent count query failed");
            return is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Search query failed",
            );
        }
    };
    let sql = format!(
        r#"SELECT v.info_hash, v.info_hash_hex, v.name, v.size, v.private,
                  v.files_status, v.files_count, v.extension,
                  v.created_at, v.updated_at, v.seeders, v.leechers
           FROM v_torrents_v1 v
           WHERE {where_sql}
           ORDER BY {order_expr} {dir}, v.info_hash ASC
           LIMIT $2 OFFSET $3"#
    );
    let rows = match sqlx::query(&sql)
        .bind(&q)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await
    {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(error = %err, "torrent list query failed");
            return is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Search query failed",
            );
        }
    };
    let hashes: Vec<Vec<u8>> = rows
        .iter()
        .filter_map(|row| row.try_get::<Vec<u8>, _>("info_hash").ok())
        .collect();
    let sources = fetch_sources(&state.pool, &hashes).await;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let raw_hash: Vec<u8> = row.try_get("info_hash").unwrap_or_default();
        items.push(torrent_summary_json(
            &row,
            sources.get(&raw_hash).cloned().unwrap_or_default(),
        ));
    }
    Json(json!({
        "items": items,
        "totalCount": total,
        "hasNextPage": offset + limit < total,
    }))
    .into_response()
}

fn torrent_summary_json(row: &sqlx::postgres::PgRow, sources: Vec<Value>) -> Value {
    let raw_hash: Vec<u8> = row.try_get("info_hash").unwrap_or_default();
    let info_hash: String = row
        .try_get("info_hash_hex")
        .unwrap_or_else(|_| hex::encode(&raw_hash));
    let name: String = row.try_get("name").unwrap_or_default();
    let size: i64 = row.try_get("size").unwrap_or(0);
    let private: bool = row.try_get("private").unwrap_or(false);
    let files_status: String = row
        .try_get("files_status")
        .unwrap_or_else(|_| "no_info".to_string());
    let files_count: Option<i32> = row.try_get("files_count").ok().flatten();
    let extension: Option<String> = row.try_get("extension").ok().flatten();
    let created_at: DateTime<Utc> = row.try_get("created_at").unwrap_or_else(|_| Utc::now());
    let updated_at: DateTime<Utc> = row.try_get("updated_at").unwrap_or_else(|_| Utc::now());
    let seeders: Option<i32> = row.try_get("seeders").ok().flatten();
    let leechers: Option<i32> = row.try_get("leechers").ok().flatten();
    json!({
        "infoHash": info_hash,
        "name": name,
        "size": size,
        "private": private,
        "filesStatus": files_status,
        "filesCount": files_count,
        "extension": extension,
        "createdAt": created_at.to_rfc3339(),
        "updatedAt": updated_at.to_rfc3339(),
        "seeders": seeders,
        "leechers": leechers,
        "sources": sources,
    })
}

async fn fetch_sources(pool: &PgPool, hashes: &[Vec<u8>]) -> HashMap<Vec<u8>, Vec<Value>> {
    let mut out: HashMap<Vec<u8>, Vec<Value>> = HashMap::new();
    if hashes.is_empty() {
        return out;
    }
    let Ok(rows) = sqlx::query(
        r#"SELECT tts.info_hash, tts.source, COALESCE(ts.name, tts.source) AS name,
                  tts.seeders, tts.leechers
           FROM torrents_torrent_sources tts
           LEFT JOIN torrent_sources ts ON ts.key = tts.source
           WHERE tts.info_hash = ANY($1)
           ORDER BY tts.source"#,
    )
    .bind(hashes)
    .fetch_all(pool)
    .await
    else {
        return out;
    };
    for row in rows {
        let Ok(hash) = row.try_get::<Vec<u8>, _>("info_hash") else {
            continue;
        };
        let source: String = row.try_get("source").unwrap_or_default();
        let name: String = row.try_get("name").unwrap_or_else(|_| source.clone());
        let seeders: Option<i32> = row.try_get("seeders").ok().flatten();
        let leechers: Option<i32> = row.try_get("leechers").ok().flatten();
        out.entry(hash).or_default().push(json!({
            "key": source,
            "name": name,
            "seeders": seeders,
            "leechers": leechers,
        }));
    }
    out
}

async fn torrent_detail(State(state): State<AppState>, Path(info_hash): Path<String>) -> Response {
    let raw = match hex::decode(&info_hash) {
        Ok(raw) if raw.len() == 20 => raw,
        _ => {
            return is_json_error(
                StatusCode::BAD_REQUEST,
                "invalid_parameter",
                "infoHash must be 40 hex characters",
            )
        }
    };
    let row = match sqlx::query(
        r#"SELECT info_hash, info_hash_hex, name, size, private, files_status,
                  files_count, extension, created_at, updated_at, seeders, leechers
           FROM v_torrents_v1 WHERE info_hash = $1"#,
    )
    .bind(&raw)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return is_json_error(StatusCode::NOT_FOUND, "not_found", "Torrent not found"),
        Err(_) => {
            return is_json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database_error",
                "Torrent query failed",
            )
        }
    };
    let sources = fetch_sources(&state.pool, std::slice::from_ref(&raw))
        .await
        .remove(&raw)
        .unwrap_or_default();
    let mut detail = torrent_summary_json(&row, sources);
    let files_rows = sqlx::query(
        r#"SELECT "index", path, extension, size, created_at, updated_at
           FROM torrent_files WHERE info_hash = $1 ORDER BY "index" ASC"#,
    )
    .bind(&raw)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let files: Vec<Value> = files_rows
        .into_iter()
        .map(|file| {
            let index: i32 = file.try_get("index").unwrap_or(0);
            let path: String = file.try_get("path").unwrap_or_default();
            let extension: Option<String> = file.try_get("extension").ok().flatten();
            let size: i64 = file.try_get("size").unwrap_or(0);
            let created_at: DateTime<Utc> =
                file.try_get("created_at").unwrap_or_else(|_| Utc::now());
            let updated_at: DateTime<Utc> =
                file.try_get("updated_at").unwrap_or_else(|_| Utc::now());
            json!({
                "index": index,
                "path": path,
                "extension": extension,
                "size": size,
                "createdAt": created_at.to_rfc3339(),
                "updatedAt": updated_at.to_rfc3339(),
            })
        })
        .collect();
    let pieces_available: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM torrent_pieces WHERE info_hash = $1)")
            .bind(&raw)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(false);
    if let Some(obj) = detail.as_object_mut() {
        obj.insert("files".to_string(), Value::Array(files));
        obj.insert("piecesAvailable".to_string(), Value::Bool(pieces_available));
    }
    Json(detail).into_response()
}

fn valid_plugin_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

struct DiscoveredPlugin {
    id: String,
    value: Value,
    upstream: Option<String>,
    enabled: bool,
}

fn scan_plugins(plugins_dir: Option<&PathBuf>) -> Vec<DiscoveredPlugin> {
    let Some(dir) = plugins_dir else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut plugins: Vec<DiscoveredPlugin> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join("plugin.json");
        let Ok(text) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&text) else {
            tracing::warn!(path = %manifest_path.display(), "invalid plugin manifest JSON");
            continue;
        };
        let Some(obj) = manifest.as_object() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        if !valid_plugin_id(id) {
            tracing::warn!(plugin_id = id, "invalid plugin id");
            continue;
        }
        let api_version = obj.get("apiVersion").and_then(Value::as_i64).unwrap_or(0);
        if api_version != 1 {
            tracing::warn!(plugin_id = id, api_version, "unsupported plugin apiVersion");
            continue;
        }
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_string();
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.0.0")
            .to_string();
        let expected_prefix = format!("/plugins/{id}");
        let route_prefix = obj
            .get("routePrefix")
            .and_then(Value::as_str)
            .unwrap_or(&expected_prefix);
        if route_prefix != expected_prefix {
            tracing::warn!(
                plugin_id = id,
                route_prefix,
                "plugin routePrefix must be /plugins/<id>"
            );
            continue;
        }
        let health_path = obj
            .get("healthPath")
            .and_then(Value::as_str)
            .unwrap_or("/healthz");
        let upstream = obj
            .get("upstream")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(value) = &upstream {
            let valid = url::Url::parse(value)
                .map(|url| matches!(url.scheme(), "http" | "https"))
                .unwrap_or(false);
            if !valid {
                tracing::warn!(
                    plugin_id = id,
                    upstream = value,
                    "invalid plugin upstream URL"
                );
                continue;
            }
        }
        let capabilities: Vec<Value> = obj
            .get("capabilities")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(|s| Value::String(s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        plugins.push(DiscoveredPlugin {
            id: id.to_string(),
            value: json!({
                "id": id,
                "name": name,
                "version": version,
                "apiVersion": api_version,
                "routePrefix": route_prefix,
                "healthPath": health_path,
                "capabilities": capabilities,
                "enabled": enabled,
                "health": "unknown",
            }),
            upstream,
            enabled,
        });
    }
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    plugins
}

fn discover_plugins(plugins_dir: Option<&PathBuf>) -> Vec<Value> {
    scan_plugins(plugins_dir)
        .into_iter()
        .map(|plugin| plugin.value)
        .collect()
}

fn find_plugin_upstream(plugins_dir: Option<&PathBuf>, id: &str) -> Option<String> {
    scan_plugins(plugins_dir)
        .into_iter()
        .find(|plugin| plugin.id == id && plugin.enabled)
        .and_then(|plugin| plugin.upstream)
}

async fn list_plugins(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "plugins": discover_plugins(state.plugins_dir.as_ref()) }))
}

fn should_skip_proxy_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "content-length"
            | "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

async fn plugin_proxy_root(
    State(state): State<AppState>,
    Path(plugin_id): Path<String>,
    req: Request,
) -> Response {
    proxy_plugin(state, plugin_id, String::new(), req).await
}

async fn plugin_proxy_path(
    State(state): State<AppState>,
    Path((plugin_id, path)): Path<(String, String)>,
    req: Request,
) -> Response {
    proxy_plugin(state, plugin_id, path, req).await
}

async fn proxy_plugin(state: AppState, plugin_id: String, rest: String, req: Request) -> Response {
    let Some(upstream) = find_plugin_upstream(state.plugins_dir.as_ref(), &plugin_id) else {
        return is_json_error(
            StatusCode::NOT_FOUND,
            "plugin_not_found",
            "Plugin not found or disabled",
        );
    };
    let (parts, body) = req.into_parts();
    let method = match reqwest::Method::from_bytes(parts.method.as_str().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            return is_json_error(
                StatusCode::BAD_REQUEST,
                "invalid_method",
                "Invalid request method",
            )
        }
    };
    let body = match to_bytes(body, 10 * 1024 * 1024).await {
        Ok(body) => body,
        Err(_) => {
            return is_json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "Plugin request body is too large",
            )
        }
    };
    let trimmed = rest.trim_start_matches('/');
    let upstream_path = if trimmed.is_empty() {
        "/".to_string()
    } else {
        format!("/{trimmed}")
    };
    let query = parts
        .uri
        .query()
        .map(|value| format!("?{value}"))
        .unwrap_or_default();
    let url = format!(
        "{}{}{}",
        upstream.trim_end_matches('/'),
        upstream_path,
        query
    );
    let mut request = state.plugin_http.request(method, &url);
    for (name, value) in &parts.headers {
        if should_skip_proxy_header(name.as_str()) {
            continue;
        }
        if let Ok(value) = value.to_str() {
            request = request.header(name.as_str(), value);
        }
    }
    if !body.is_empty() {
        request = request.body(body);
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(err) => {
            tracing::warn!(plugin_id = %plugin_id, error = %err, "plugin upstream request failed");
            return is_json_error(
                StatusCode::BAD_GATEWAY,
                "plugin_upstream_error",
                "Plugin upstream request failed",
            );
        }
    };
    let status =
        StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let upstream_headers = response.headers().clone();
    let response_body = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(plugin_id = %plugin_id, error = %err, "plugin upstream body read failed");
            return is_json_error(
                StatusCode::BAD_GATEWAY,
                "plugin_upstream_error",
                "Plugin upstream response failed",
            );
        }
    };
    let mut builder = Response::builder().status(status);
    for (name, value) in &upstream_headers {
        if should_skip_proxy_header(name.as_str()) {
            continue;
        }
        if let Ok(value) = value.to_str() {
            builder = builder.header(name.as_str(), value);
        }
    }
    builder.body(Body::from(response_body)).unwrap_or_else(|_| {
        is_json_error(
            StatusCode::BAD_GATEWAY,
            "plugin_upstream_error",
            "Invalid upstream response",
        )
    })
}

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

async fn auth_login(State(state): State<AppState>, body: Bytes) -> Response {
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

async fn auth_setup(State(state): State<AppState>, body: Bytes) -> Response {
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

async fn auth_providers(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "authEnabled": state.auth_required(),
        "oidcEnabled": state.oidc.is_some(),
        "localEnabled": state.auth_required(),
    }))
}

async fn auth_oidc_login(State(state): State<AppState>, headers: HeaderMap) -> Response {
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

async fn auth_oidc_callback(State(state): State<AppState>, RawQuery(query): RawQuery) -> Response {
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

async fn auth_me_json(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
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

async fn auth_logout_json() -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Ok(value) =
        HeaderValue::from_str("bm_session=; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=0")
    {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

fn session_from_headers(state: &AppState, headers: &HeaderMap) -> Option<AuthSession> {
    let mut token = None;
    if let Some(cookie_header) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_header.split(';') {
            let part = part.trim();
            if let Some(value) = part.strip_prefix("bm_session=") {
                if !value.is_empty() {
                    token = Some(value.to_string());
                    break;
                }
            }
        }
    }
    if token.is_none() {
        if let Some(auth_header) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if auth_header.len() > 7 && auth_header[..7].eq_ignore_ascii_case("bearer ") {
                token = Some(auth_header[7..].trim().to_string());
            }
        }
    }
    token.and_then(|t| verify_session_with_secret(&state.session_secret, &t))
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

pub async fn serve(
    config: HttpConfig,
    pool: PgPool,
    shutdown: CancellationToken,
) -> std::io::Result<()> {
    let oidc = OidcClient::from_env()
        .await
        .map_err(|err| std::io::Error::other(format!("OIDC configuration error: {err}")))?;
    if oidc.is_some() {
        tracing::info!("OIDC authentication enabled");
    }
    let _ = auth::ensure_initial_admin(&pool).await;
    let session_secret =
        auth::load_or_create_session_secret(&pool, oidc.as_ref().map(|o| o.session_secret())).await;
    let local_auth_enabled = auth::env_flag("AUTH_ENABLED")
        || env::var("AUTH_INITIAL_ADMIN_USERNAME")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
    let allowed_origins = env::var("CORS_ALLOWED_ORIGINS")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let base_path = config.normalized_base_path();
    let plugins_dir = config
        .plugins_dir
        .or_else(|| env::var_os("PLUGINS_DIR").map(PathBuf::from));
    let plugin_http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let state = AppState {
        pool,
        base_path,
        plugins_dir,
        oidc: oidc.map(Arc::new),
        session_secret,
        local_auth_enabled,
        allowed_origins,
        runtime: config.runtime,
        plugin_http,
    };
    let router = build_router(state);
    let bind_addr = if config.local_address.starts_with(':') {
        format!("0.0.0.0{}", config.local_address)
    } else {
        config.local_address.clone()
    };
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!(addr = %listener.local_addr().unwrap_or_else(|_| "unknown".parse().unwrap()), "HTTP server listening");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            shutdown.cancelled().await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state(local_auth_enabled: bool, allowed_origins: Vec<String>) -> AppState {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://localhost/none")
            .unwrap();
        AppState {
            pool,
            base_path: String::new(),
            plugins_dir: None,
            oidc: None,
            session_secret: b"test-secret".to_vec(),
            local_auth_enabled,
            allowed_origins,
            runtime: None,
            plugin_http: reqwest::Client::new(),
        }
    }

    #[test]
    fn base_path_normalization_matches_go() {
        let cases = [
            ("", ""),
            ("   ", ""),
            ("/", ""),
            ("///", ""),
            ("bitmagnet", "/bitmagnet"),
            ("/bitmagnet", "/bitmagnet"),
            ("/bitmagnet/", "/bitmagnet"),
            (" /apps/bitmagnet/// ", "/apps/bitmagnet"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_base_path(input), expected, "input={input:?}");
        }
    }

    #[tokio::test]
    async fn status_route_works_without_database() {
        let app = build_router(test_state(false, Vec::new()));
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/status")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn auth_middleware_protects_plugins_with_bearer_or_cookie() {
        let mut state = test_state(true, Vec::new());
        let dir = env::temp_dir().join(format!("dhtrawl-plugins-test-{}", std::process::id()));
        let plugin_dir = dir.join("demo");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(
            plugin_dir.join("plugin.json"),
            r#"{"id":"demo","name":"Demo","version":"0.1.0","apiVersion":1,"routePrefix":"/plugins/demo","capabilities":["scrape"]}"#,
        )
        .unwrap();
        state.plugins_dir = Some(dir.clone());
        let session = AuthSession {
            sub: "u1".to_string(),
            username: "admin".to_string(),
            role: "admin".to_string(),
            auth_method: "password".to_string(),
        };
        let token = sign_session_with_secret(&state.session_secret, &session).unwrap();
        let app = build_router(state);
        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/plugins")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
        let authorized = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/plugins")
                    .header("host", "localhost:3333")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(authorized.status(), StatusCode::OK);
        let body = authorized.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["plugins"][0]["id"], "demo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cors_preflight_uses_configured_origin_allowlist() {
        let app = build_router(test_state(false, vec!["https://panel.example".to_string()]));
        let ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/v1/torrents")
                    .header("host", "localhost:3333")
                    .header("origin", "https://panel.example")
                    .header("access-control-request-method", "GET")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            ok.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .unwrap(),
            "https://panel.example"
        );
        let bad = app
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/api/v1/torrents")
                    .header("host", "localhost:3333")
                    .header("origin", "https://evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn plugin_manifest_discovery_is_hot_reloadable() {
        let dir = env::temp_dir().join(format!("dhtrawl-hot-reload-{}", std::process::id()));
        let plugin_dir = dir.join("tmdb");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        let manifest = plugin_dir.join("plugin.json");
        std::fs::write(
            &manifest,
            r#"{"id":"tmdb","name":"TMDB","version":"0.1.0","apiVersion":1,"routePrefix":"/plugins/tmdb","capabilities":["scrape"]}"#,
        )
        .unwrap();
        let first = discover_plugins(Some(&dir));
        assert_eq!(first[0]["version"], "0.1.0");
        std::fs::write(
            &manifest,
            r#"{"id":"tmdb","name":"TMDB","version":"0.2.0","apiVersion":1,"routePrefix":"/plugins/tmdb","capabilities":["scrape"],"enabled":false}"#,
        )
        .unwrap();
        let second = discover_plugins(Some(&dir));
        assert_eq!(second[0]["version"], "0.2.0");
        assert_eq!(second[0]["enabled"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn plugin_proxy_hot_reloads_manifest_upstream() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let plugin_app = Router::new().route(
            "/echo/{*rest}",
            get(
                |Path(rest): Path<String>, Query(query): Query<HashMap<String, String>>| async move {
                    Json(json!({ "rest": rest, "x": query.get("x") }))
                },
            ),
        );
        tokio::spawn(async move {
            let _ = axum::serve(listener, plugin_app).await;
        });
        let dir = env::temp_dir().join(format!("dhtrawl-plugin-proxy-{}", std::process::id()));
        let plugin_dir = dir.join("demo");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        let manifest = plugin_dir.join("plugin.json");
        std::fs::write(
            &manifest,
            format!(
                r#"{{"id":"demo","name":"Demo","version":"0.1.0","apiVersion":1,"routePrefix":"/plugins/demo","upstream":"http://{}","capabilities":["api"]}}"#,
                addr
            ),
        )
        .unwrap();
        let mut state = test_state(false, Vec::new());
        state.plugins_dir = Some(dir.clone());
        let app = build_router(state);
        let ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/plugins/demo/echo/hi?x=1")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let body = ok.into_body().collect().await.unwrap().to_bytes();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(payload["x"], "1");
        assert!(payload["rest"].as_str().unwrap().contains("hi"));

        std::fs::write(
            &manifest,
            r#"{"id":"demo","name":"Demo","version":"0.1.1","apiVersion":1,"routePrefix":"/plugins/demo","upstream":"http://127.0.0.1:1","capabilities":["api"]}"#,
        )
        .unwrap();
        let failed = app
            .oneshot(
                Request::builder()
                    .uri("/plugins/demo/echo/hi")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(failed.status(), StatusCode::BAD_GATEWAY);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn torrent_list_rejects_invalid_order_before_querying_database() {
        let app = build_router(test_state(false, Vec::new()));
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/torrents?order=bad")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
