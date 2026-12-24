use crate::dhtcrawler::crawler::CrawlerStats;
use crate::httpserver::AppState;
use axum::extract::State;
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};

pub async fn crawler_stats(State(state): State<AppState>) -> Json<Value> {
    let (counters, ktable_nodes, ktable_hashes, observation) = if let Some(crawler) = &state.crawler
    {
        let view = crawler.stats_view();
        (
            view.counters,
            view.ktable_nodes,
            view.ktable_hashes,
            view.observation,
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

pub async fn crawler_config(State(state): State<AppState>) -> Json<Value> {
    let Some(crawler) = &state.crawler else {
        return Json(json!({}));
    };
    Json(crawler.config_json())
}

pub async fn crawler_status(State(state): State<AppState>) -> Json<Value> {
    let Some(crawler) = &state.crawler else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(crawler.status_json())
}

pub async fn crawler_pause(State(state): State<AppState>) -> Json<Value> {
    let Some(crawler) = &state.crawler else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(crawler.pause_json())
}

pub async fn crawler_resume(State(state): State<AppState>) -> Json<Value> {
    let Some(crawler) = &state.crawler else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(crawler.resume_json())
}

pub async fn crawler_stop(State(state): State<AppState>) -> Json<Value> {
    let Some(crawler) = &state.crawler else {
        return Json(json!({"state":"stopped","reason":"crawler unavailable"}));
    };
    Json(crawler.stop_json())
}
