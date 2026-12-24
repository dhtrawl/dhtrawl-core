use crate::httpserver::error::is_json_error;
use crate::httpserver::services::{RepoError, TorrentListParams};
use crate::httpserver::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

#[derive(Default, Deserialize)]
pub struct TorrentListQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub order: Option<String>,
    pub desc: Option<bool>,
}

pub async fn list_torrents(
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
    let params = TorrentListParams {
        query: query.q.unwrap_or_default(),
        limit,
        offset,
        order_expr,
        desc: query.desc.unwrap_or(true),
    };
    match state.torrents.list_torrents(params).await {
        Ok(page) => Json(json!({
            "items": page.items,
            "totalCount": page.total_count,
            "hasNextPage": page.has_next_page,
        }))
        .into_response(),
        Err(_) => is_json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database_error",
            "Search query failed",
        ),
    }
}

pub async fn torrent_detail(
    State(state): State<AppState>,
    Path(info_hash): Path<String>,
) -> Response {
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
    match state.torrents.torrent_detail(raw).await {
        Ok(detail) => Json(detail).into_response(),
        Err(RepoError::NotFound) => {
            is_json_error(StatusCode::NOT_FOUND, "not_found", "Torrent not found")
        }
        Err(RepoError::Database(_)) => is_json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "database_error",
            "Torrent query failed",
        ),
    }
}
