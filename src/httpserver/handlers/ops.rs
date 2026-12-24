use crate::httpserver::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use serde_json::{json, Value};
use std::env;

pub async fn root_redirect(State(state): State<AppState>) -> Redirect {
    Redirect::to(&frontend_redirect(&state))
}

pub fn frontend_redirect(state: &AppState) -> String {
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

pub async fn healthz(State(state): State<AppState>) -> Response {
    let ok = state.torrents.ping().await;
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

pub async fn status(State(state): State<AppState>) -> Json<Value> {
    let db_ok = state.torrents.ping().await;
    let torrents = state.torrents.count_torrents().await;
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "status": if db_ok { "ok" } else { "degraded" },
        "health": { "status": if db_ok { "up" } else { "down" } },
        "torrents": torrents,
    }))
}

pub async fn metrics(State(state): State<AppState>) -> String {
    let torrents = state.torrents.count_torrents().await;
    let files = state.torrents.count_torrent_files().await;
    let mut out = format!(
        "# HELP dhtrawl_torrents_total Total torrents indexed\n# TYPE dhtrawl_torrents_total gauge\ndhtrawl_torrents_total {torrents}\n# HELP dhtrawl_torrent_files_total Total torrent files indexed\n# TYPE dhtrawl_torrent_files_total gauge\ndhtrawl_torrent_files_total {files}\n"
    );
    if let Some(crawler) = &state.crawler {
        let view = crawler.stats_view();
        let (ktable_nodes, ktable_hashes) = (view.ktable_nodes, view.ktable_hashes);
        if let Value::Object(map) = view.counters {
            for (key, value) in map {
                if let Some(number) = value.as_u64() {
                    out.push_str(&format!("dhtrawl_crawler_{key} {number}\n"));
                }
            }
        }
        out.push_str(&format!(
            "dhtrawl_ktable_nodes {ktable_nodes}\ndhtrawl_ktable_hashes {ktable_hashes}\n",
        ));
    }
    out
}
