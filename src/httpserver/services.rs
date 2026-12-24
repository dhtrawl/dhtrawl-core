use crate::dhtcrawler::config::CrawlerConfig;
use crate::dhtcrawler::crawler::{Crawler, CrawlerCounters};
use crate::protocol::dht::ktable::KTable;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone)]
pub struct CrawlerRuntime {
    pub crawler: Crawler,
    pub counters: Arc<CrawlerCounters>,
    pub ktable: Arc<KTable>,
    pub config: CrawlerConfig,
}

#[derive(Debug, Clone)]
pub struct TorrentListParams {
    pub query: String,
    pub limit: i64,
    pub offset: i64,
    pub order_expr: &'static str,
    pub desc: bool,
}

#[derive(Debug, Clone)]
pub struct TorrentListPage {
    pub items: Vec<Value>,
    pub total_count: i64,
    pub has_next_page: bool,
}

#[derive(Debug)]
pub enum RepoError {
    NotFound,
    Database(String),
}

/// Serialized crawler statistics view consumed by the HTTP layer.
#[derive(Debug, Clone)]
pub struct CrawlerStatsView {
    pub counters: Value,
    pub ktable_nodes: usize,
    pub ktable_hashes: usize,
    /// Live observation payload (`null` when unavailable).
    pub observation: Value,
}

/// Decoupled control & observation boundary between the HTTP layer and the DHT crawler engine.
pub trait CrawlerController: Send + Sync {
    fn stats_view(&self) -> CrawlerStatsView;
    fn config_json(&self) -> Value;
    fn status_json(&self) -> Value;
    fn pause_json(&self) -> Value;
    fn resume_json(&self) -> Value;
    fn stop_json(&self) -> Value;
}

pub struct RuntimeCrawlerController {
    runtime: CrawlerRuntime,
}

impl RuntimeCrawlerController {
    pub fn new(runtime: CrawlerRuntime) -> Self {
        Self { runtime }
    }
}

impl CrawlerController for RuntimeCrawlerController {
    fn stats_view(&self) -> CrawlerStatsView {
        let snapshot = self.runtime.crawler.observation_snapshot();
        CrawlerStatsView {
            counters: serde_json::to_value(&snapshot.counters).unwrap_or(Value::Null),
            ktable_nodes: self.runtime.ktable.node_count(),
            ktable_hashes: self.runtime.ktable.hash_count(),
            observation: snapshot.live_json(),
        }
    }

    fn config_json(&self) -> Value {
        let config = &self.runtime.config;
        json!({
            "scalingFactor": config.scaling_factor,
            "allowIpv6": config.allow_ipv6,
            "startPaused": config.start_paused,
            "dhtListen": config.dht_server.addr.to_string(),
            "metadataTimeoutMs": config.metadata_requester_timeout.as_millis() as u64,
            "metaInfoTimeoutMs": config.meta_info_timeout.as_millis() as u64,
            "dhtQueryTimeoutMs": config.dht_server.query_timeout.as_millis() as u64,
        })
    }

    fn status_json(&self) -> Value {
        let (state, times) = self.runtime.crawler.status();
        let stamp = |t: Option<std::time::SystemTime>| {
            t.and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
        };
        let (hash, metadata, discovered) = self.runtime.crawler.queue_status();
        let observation = self.runtime.crawler.observation_snapshot();
        json!({
            "state": state.as_str(),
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
        })
    }

    fn pause_json(&self) -> Value {
        json!({
            "state": self.runtime.crawler.pause().as_str(),
            "reason": "pause requested"
        })
    }

    fn resume_json(&self) -> Value {
        json!({
            "state": self.runtime.crawler.resume().as_str(),
            "reason": "resume requested"
        })
    }

    fn stop_json(&self) -> Value {
        json!({
            "state": self.runtime.crawler.stop().as_str(),
            "reason": "stop requested"
        })
    }
}

/// Decoupled read-only storage boundary between the HTTP API and PostgreSQL.
pub trait TorrentRepository: Send + Sync {
    fn ping(&self) -> BoxFuture<'_, bool>;
    fn count_torrents(&self) -> BoxFuture<'_, i64>;
    fn count_torrent_files(&self) -> BoxFuture<'_, i64>;
    fn list_torrents(&self, params: TorrentListParams) -> BoxFuture<'_, Result<TorrentListPage, RepoError>>;
    fn torrent_detail(&self, raw_hash: Vec<u8>) -> BoxFuture<'_, Result<Value, RepoError>>;
}

#[derive(Clone)]
pub struct PgTorrentRepository {
    pool: PgPool,
}

impl PgTorrentRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl TorrentRepository for PgTorrentRepository {
    fn ping(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&self.pool)
                .await
                .is_ok()
        })
    }

    fn count_torrents(&self) -> BoxFuture<'_, i64> {
        Box::pin(async move {
            sqlx::query_scalar("SELECT count(*) FROM torrents")
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0)
        })
    }

    fn count_torrent_files(&self) -> BoxFuture<'_, i64> {
        Box::pin(async move {
            sqlx::query_scalar("SELECT count(*) FROM torrent_files")
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0)
        })
    }

    fn list_torrents(&self, params: TorrentListParams) -> BoxFuture<'_, Result<TorrentListPage, RepoError>> {
        Box::pin(async move {
            let dir = if params.desc { "DESC" } else { "ASC" };
            let where_sql = r#"($1 = '' OR v.name ILIKE '%' || $1 || '%' OR EXISTS (
                SELECT 1 FROM torrent_files f
                WHERE f.info_hash = v.info_hash AND f.path ILIKE '%' || $1 || '%'
            ))"#;
            let count_sql = format!("SELECT count(*) FROM v_torrents_v1 v WHERE {where_sql}");
            let total: i64 = sqlx::query_scalar(&count_sql)
                .bind(&params.query)
                .fetch_one(&self.pool)
                .await
                .map_err(|err| {
                    tracing::warn!(error = %err, "torrent count query failed");
                    RepoError::Database(err.to_string())
                })?;

            let sql = format!(
                r#"SELECT v.info_hash, v.info_hash_hex, v.name, v.size, v.private,
                          v.files_status, v.files_count, v.extension,
                          v.created_at, v.updated_at, v.seeders, v.leechers
                   FROM v_torrents_v1 v
                   WHERE {where_sql}
                   ORDER BY {} {dir}, v.info_hash ASC
                   LIMIT $2 OFFSET $3"#,
                params.order_expr
            );
            let rows = sqlx::query(&sql)
                .bind(&params.query)
                .bind(params.limit)
                .bind(params.offset)
                .fetch_all(&self.pool)
                .await
                .map_err(|err| {
                    tracing::warn!(error = %err, "torrent list query failed");
                    RepoError::Database(err.to_string())
                })?;

            let hashes: Vec<Vec<u8>> = rows
                .iter()
                .filter_map(|row| row.try_get::<Vec<u8>, _>("info_hash").ok())
                .collect();
            let sources = fetch_sources(&self.pool, &hashes).await;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let raw_hash: Vec<u8> = row.try_get("info_hash").unwrap_or_default();
                items.push(torrent_summary_json(
                    &row,
                    sources.get(&raw_hash).cloned().unwrap_or_default(),
                ));
            }
            Ok(TorrentListPage {
                items,
                total_count: total,
                has_next_page: params.offset + params.limit < total,
            })
        })
    }

    fn torrent_detail(&self, raw_hash: Vec<u8>) -> BoxFuture<'_, Result<Value, RepoError>> {
        Box::pin(async move {
            let row = sqlx::query(
                r#"SELECT info_hash, info_hash_hex, name, size, private, files_status,
                          files_count, extension, created_at, updated_at, seeders, leechers
                   FROM v_torrents_v1 WHERE info_hash = $1"#,
            )
            .bind(&raw_hash)
            .fetch_optional(&self.pool)
            .await
            .map_err(|err| RepoError::Database(err.to_string()))?
            .ok_or(RepoError::NotFound)?;

            let sources = fetch_sources(&self.pool, std::slice::from_ref(&raw_hash))
                .await
                .remove(&raw_hash)
                .unwrap_or_default();
            let mut detail = torrent_summary_json(&row, sources);

            let files_rows = sqlx::query(
                r#"SELECT "index", path, extension, size, created_at, updated_at
                   FROM torrent_files WHERE info_hash = $1 ORDER BY "index" ASC"#,
            )
            .bind(&raw_hash)
            .fetch_all(&self.pool)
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
            let pieces_available: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM torrent_pieces WHERE info_hash = $1)",
            )
            .bind(&raw_hash)
            .fetch_one(&self.pool)
            .await
            .unwrap_or(false);
            if let Some(obj) = detail.as_object_mut() {
                obj.insert("files".to_string(), Value::Array(files));
                obj.insert("piecesAvailable".to_string(), Value::Bool(pieces_available));
            }
            Ok(detail)
        })
    }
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
