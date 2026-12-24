pub mod error;
pub mod handlers;
pub mod middleware;
pub mod services;

pub use services::{
    CrawlerController, CrawlerRuntime, CrawlerStatsView, PgTorrentRepository, RepoError, RuntimeCrawlerController,
    TorrentListPage, TorrentListParams, TorrentRepository,
};

use crate::auth;
use crate::httpserver::handlers::auth::{
    auth_login, auth_logout_json, auth_me_json, auth_oidc_callback, auth_oidc_login,
    auth_providers, auth_setup,
};
use crate::httpserver::handlers::crawler::{
    crawler_config, crawler_pause, crawler_resume, crawler_stats, crawler_status, crawler_stop,
};
use crate::httpserver::handlers::ops::{healthz, metrics, root_redirect, status};
use crate::httpserver::handlers::torrents::{list_torrents, torrent_detail};
use crate::httpserver::middleware::{auth_middleware, cors_middleware, security_headers};
use crate::oidc::OidcClient;
use axum::middleware as axum_middleware;
use axum::routing::{get, post};
use axum::Router;
use sqlx::PgPool;
use std::env;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tower_http::compression::CompressionLayer;

#[derive(Clone)]
pub struct HttpConfig {
    pub local_address: String,
    pub base_path: String,
    pub api_token: Option<String>,
    pub runtime: Option<CrawlerRuntime>,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            local_address: ":3333".to_string(),
            base_path: String::new(),
            api_token: None,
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
    pub torrents: Arc<dyn TorrentRepository>,
    pub crawler: Option<Arc<dyn CrawlerController>>,
    pub base_path: String,
    pub oidc: Option<Arc<OidcClient>>,
    pub session_secret: Vec<u8>,
    pub local_auth_enabled: bool,
    pub api_token: Option<String>,
    pub allowed_origins: Vec<String>,
}

impl AppState {
    pub fn auth_required(&self) -> bool {
        self.oidc.is_some() || self.local_auth_enabled || self.api_token.is_some()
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
        .route("/api/v1/auth/login", post(auth_login))
        .route("/api/v1/auth/setup-initial-admin", post(auth_setup))
        .route("/api/v1/auth/me", get(auth_me_json))
        .route("/api/v1/auth/logout", post(auth_logout_json))
        .route("/auth/providers", get(auth_providers))
        .route("/auth/oidc/login", get(auth_oidc_login))
        .route("/auth/oidc/callback", get(auth_oidc_callback))
        .layer(axum_middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(axum_middleware::from_fn_with_state(
            state.clone(),
            cors_middleware,
        ))
        .layer(axum_middleware::from_fn(security_headers))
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
    let base_path = config.normalized_base_path();
    let api_token = config
        .api_token
        .or_else(|| env::var("API_TOKEN").ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if api_token.is_some() {
        tracing::info!("static API token authentication enabled");
    }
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
    let torrents: Arc<dyn TorrentRepository> = Arc::new(PgTorrentRepository::new(pool.clone()));
    let crawler: Option<Arc<dyn CrawlerController>> = config
        .runtime
        .map(|rt| Arc::new(RuntimeCrawlerController::new(rt)) as Arc<dyn CrawlerController>);
    let state = AppState {
        pool,
        torrents,
        crawler,
        base_path,
        oidc: oidc.map(Arc::new),
        session_secret,
        local_auth_enabled,
        api_token,
        allowed_origins,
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
    use crate::dhtcrawler::crawler::CrawlerStats;
    use crate::httpserver::services::BoxFuture;
    use crate::oidc::{sign_session_with_secret, AuthSession};
    use axum::body::Body;
    use axum::http::{header, Method, Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    struct StubTorrentRepo;

    impl TorrentRepository for StubTorrentRepo {
        fn ping(&self) -> BoxFuture<'_, bool> {
            Box::pin(async { true })
        }

        fn count_torrents(&self) -> BoxFuture<'_, i64> {
            Box::pin(async { 42 })
        }

        fn count_torrent_files(&self) -> BoxFuture<'_, i64> {
            Box::pin(async { 100 })
        }

        fn list_torrents(
            &self,
            _params: TorrentListParams,
        ) -> BoxFuture<'_, Result<TorrentListPage, RepoError>> {
            Box::pin(async {
                Ok(TorrentListPage {
                    items: vec![],
                    total_count: 0,
                    has_next_page: false,
                })
            })
        }

        fn torrent_detail(&self, _raw_hash: Vec<u8>) -> BoxFuture<'_, Result<Value, RepoError>> {
            Box::pin(async { Err(RepoError::NotFound) })
        }
    }

    struct StubCrawlerController;

    impl CrawlerController for StubCrawlerController {
        fn stats_view(&self) -> CrawlerStatsView {
            CrawlerStatsView {
                counters: serde_json::to_value(CrawlerStats::default()).unwrap(),
                ktable_nodes: 12,
                ktable_hashes: 34,
                observation: json!({ "paused": false }),
            }
        }

        fn config_json(&self) -> Value {
            json!({ "scalingFactor": 10 })
        }

        fn status_json(&self) -> Value {
            json!({ "state": "running", "reason": "started" })
        }

        fn pause_json(&self) -> Value {
            json!({ "state": "pausing", "reason": "pause requested" })
        }

        fn resume_json(&self) -> Value {
            json!({ "state": "resuming", "reason": "resume requested" })
        }

        fn stop_json(&self) -> Value {
            json!({ "state": "stopping", "reason": "stop requested" })
        }
    }

    fn test_state(
        local_auth_enabled: bool,
        api_token: Option<String>,
        allowed_origins: Vec<String>,
    ) -> AppState {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://localhost/none")
            .unwrap();
        AppState {
            pool,
            torrents: Arc::new(StubTorrentRepo),
            crawler: Some(Arc::new(StubCrawlerController)),
            base_path: String::new(),
            oidc: None,
            session_secret: b"test-secret".to_vec(),
            local_auth_enabled,
            api_token,
            allowed_origins,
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
    async fn status_route_works_via_decoupled_repository() {
        let app = build_router(test_state(false, None, Vec::new()));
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
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["torrents"], 42);
    }

    #[tokio::test]
    async fn plugin_routes_are_removed() {
        let app = build_router(test_state(false, None, Vec::new()));
        for uri in ["/api/v1/plugins", "/plugins/demo", "/plugins/demo/healthz"] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header("host", "localhost:3333")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn auth_middleware_supports_static_api_token_and_session_jwt() {
        let state = test_state(false, Some("secret-core-token".to_string()), Vec::new());
        let session = AuthSession {
            sub: "u1".to_string(),
            username: "admin".to_string(),
            role: "admin".to_string(),
            auth_method: "password".to_string(),
        };
        let jwt = sign_session_with_secret(&state.session_secret, &session).unwrap();
        let app = build_router(state);

        // Unauthenticated request to protected endpoint is rejected
        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/crawler/stats")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        // Wrong static token is rejected
        let wrong_token = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/crawler/stats")
                    .header("host", "localhost:3333")
                    .header("authorization", "Bearer wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong_token.status(), StatusCode::UNAUTHORIZED);

        // Valid static API token succeeds on /api/v1/* and /metrics
        let ok_api = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/crawler/stats")
                    .header("host", "localhost:3333")
                    .header("authorization", "Bearer secret-core-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_api.status(), StatusCode::OK);
        let body = ok_api.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["ktableNodes"], 12);
        assert_eq!(json["ktableHashes"], 34);
        assert_eq!(json["observation"]["paused"], false);

        let ok_metrics = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .header("host", "localhost:3333")
                    .header("authorization", "Bearer secret-core-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_metrics.status(), StatusCode::OK);

        // /api/v1/auth/me reports api_token auth method
        let me = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/auth/me")
                    .header("host", "localhost:3333")
                    .header("authorization", "Bearer secret-core-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(me.status(), StatusCode::OK);
        let me_body = me.into_body().collect().await.unwrap().to_bytes();
        let me_json: Value = serde_json::from_slice(&me_body).unwrap();
        assert_eq!(me_json["authenticated"], true);
        assert_eq!(me_json["authMethod"], "api_token");
        assert_eq!(me_json["role"], "admin");

        // /auth/providers reports apiTokenEnabled
        let providers = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/providers")
                    .header("host", "localhost:3333")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(providers.status(), StatusCode::OK);
        let providers_body = providers.into_body().collect().await.unwrap().to_bytes();
        let providers_json: Value = serde_json::from_slice(&providers_body).unwrap();
        assert_eq!(providers_json["authEnabled"], true);
        assert_eq!(providers_json["apiTokenEnabled"], true);
        assert_eq!(providers_json["localEnabled"], false);

        // Session JWT still works alongside static API token
        let ok_jwt = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/crawler/status")
                    .header("host", "localhost:3333")
                    .header("authorization", format!("Bearer {jwt}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_jwt.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn cors_preflight_uses_configured_origin_allowlist() {
        let app = build_router(test_state(
            false,
            None,
            vec!["https://panel.example".to_string()],
        ));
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
    async fn torrent_list_rejects_invalid_order_before_querying_database() {
        let app = build_router(test_state(false, None, Vec::new()));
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
