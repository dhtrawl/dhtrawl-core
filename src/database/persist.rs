use crate::dhtcrawler::crawler::DiscoveredTorrent;
use crate::protocol::id::Id;
use crate::protocol::metainfo::{is_padding_file, Info};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesStatus {
    NoInfo,
    Single,
    Multi,
    OverThreshold,
}

impl FilesStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            FilesStatus::NoInfo => "no_info",
            FilesStatus::Single => "single",
            FilesStatus::Multi => "multi",
            FilesStatus::OverThreshold => "over_threshold",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TorrentFileRecord {
    pub info_hash: Id,
    pub index: i32,
    pub path: String,
    pub size: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct TorrentPiecesRecord {
    pub info_hash: Id,
    pub piece_length: i64,
    pub pieces: Vec<u8>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct TorrentSourceRecord {
    pub source: String,
    pub info_hash: Id,
    pub seeders: Option<i32>,
    pub leechers: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct TorrentModel {
    pub info_hash: Id,
    pub name: String,
    pub size: i64,
    pub private: bool,
    pub files_status: FilesStatus,
    pub files_count: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub files: Vec<TorrentFileRecord>,
    pub pieces: Option<TorrentPiecesRecord>,
    pub source: TorrentSourceRecord,
}

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("invalid metadata: {0}")]
    InvalidMetadata(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

pub fn create_torrent_model(
    info_hash: Id,
    info: &Info,
    save_pieces: bool,
    save_files_threshold: usize,
) -> Result<TorrentModel, PersistError> {
    if info.length < 0 {
        return Err(PersistError::InvalidMetadata(
            "negative torrent length".to_string(),
        ));
    }
    for file in &info.files {
        if file.length < 0 {
            return Err(PersistError::InvalidMetadata(
                "negative file length".to_string(),
            ));
        }
    }
    let total_len = info.total_length();
    if total_len < 0 {
        return Err(PersistError::InvalidMetadata(
            "negative total torrent length".to_string(),
        ));
    }

    let now = Utc::now();
    let name = info.best_name().to_string();
    let private = info.private.unwrap_or(false);
    let mut files_status = FilesStatus::Single;
    let mut files_count = None;
    let mut files = Vec::new();

    if !info.files.is_empty() {
        files_status = FilesStatus::Multi;
        let mut non_padding_files = 0usize;
        let mut seen_paths = HashSet::new();
        for (i, file) in info.files.iter().enumerate() {
            if is_padding_file(file, info) {
                continue;
            }
            if non_padding_files >= save_files_threshold {
                files_status = FilesStatus::OverThreshold;
            } else {
                let path = file.display_path(info);
                if seen_paths.insert(path.clone()) {
                    files.push(TorrentFileRecord {
                        info_hash,
                        index: i as i32,
                        path,
                        size: file.length,
                        created_at: now,
                        updated_at: now,
                    });
                }
            }
            non_padding_files += 1;
        }
        files_count = Some(non_padding_files as i32);
    }

    let pieces = if save_pieces {
        Some(TorrentPiecesRecord {
            info_hash,
            piece_length: info.piece_length,
            pieces: info.pieces.clone(),
            created_at: now,
        })
    } else {
        None
    };

    Ok(TorrentModel {
        info_hash,
        name,
        size: total_len,
        private,
        files_status,
        files_count,
        created_at: now,
        updated_at: now,
        files,
        pieces,
        source: TorrentSourceRecord {
            source: "dht".to_string(),
            info_hash,
            seeders: None,
            leechers: None,
            created_at: now,
            updated_at: now,
        },
    })
}

pub fn create_torrent_model_from_discovered(
    torrent: &DiscoveredTorrent,
    save_pieces: bool,
    save_files_threshold: usize,
) -> Result<TorrentModel, PersistError> {
    let mut model = create_torrent_model(
        torrent.info_hash,
        &torrent.meta_info,
        save_pieces,
        save_files_threshold,
    )?;
    if let Some(scrape) = &torrent.scrape {
        let clamp = |v: u32| v.min(i32::MAX as u32) as i32;
        model.source.seeders = Some(clamp(scrape.seeders));
        model.source.leechers = Some(clamp(scrape.leechers));
    }
    Ok(model)
}

pub async fn persist_torrents(
    pool: &PgPool,
    models: &[TorrentModel],
) -> Result<usize, PersistError> {
    if models.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;

    let mut info_hashes: Vec<Vec<u8>> = Vec::with_capacity(models.len());
    let mut names: Vec<String> = Vec::with_capacity(models.len());
    let mut sizes: Vec<i64> = Vec::with_capacity(models.len());
    let mut privates: Vec<bool> = Vec::with_capacity(models.len());
    let mut statuses: Vec<String> = Vec::with_capacity(models.len());
    let mut files_counts: Vec<Option<i32>> = Vec::with_capacity(models.len());
    let mut created_ats: Vec<DateTime<Utc>> = Vec::with_capacity(models.len());
    let mut updated_ats: Vec<DateTime<Utc>> = Vec::with_capacity(models.len());

    for m in models {
        info_hashes.push(m.info_hash.0.to_vec());
        names.push(m.name.clone());
        sizes.push(m.size);
        privates.push(m.private);
        statuses.push(m.files_status.as_str().to_string());
        files_counts.push(m.files_count);
        created_ats.push(m.created_at);
        updated_ats.push(m.updated_at);
    }

    sqlx::query(
        r#"INSERT INTO torrents (info_hash, name, size, private, files_status, files_count, created_at, updated_at)
           SELECT info_hash, name, size, private, files_status::"FilesStatus", files_count, created_at, updated_at
           FROM UNNEST($1::bytea[], $2::text[], $3::bigint[], $4::boolean[], $5::text[], $6::int4[], $7::timestamptz[], $8::timestamptz[])
             AS t(info_hash, name, size, private, files_status, files_count, created_at, updated_at)
           ON CONFLICT (info_hash) DO UPDATE SET
             name = EXCLUDED.name,
             files_status = EXCLUDED.files_status,
             files_count = EXCLUDED.files_count,
             updated_at = EXCLUDED.updated_at"#,
    )
    .bind(&info_hashes)
    .bind(&names)
    .bind(&sizes)
    .bind(&privates)
    .bind(&statuses)
    .bind(&files_counts)
    .bind(&created_ats)
    .bind(&updated_ats)
    .execute(&mut *tx)
    .await?;

    let mut file_hashes = Vec::new();
    let mut file_indices = Vec::new();
    let mut file_paths = Vec::new();
    let mut file_sizes = Vec::new();
    let mut file_created = Vec::new();
    let mut file_updated = Vec::new();
    for m in models {
        for f in &m.files {
            file_hashes.push(f.info_hash.0.to_vec());
            file_indices.push(f.index);
            file_paths.push(f.path.clone());
            file_sizes.push(f.size);
            file_created.push(f.created_at);
            file_updated.push(f.updated_at);
        }
    }
    if !file_hashes.is_empty() {
        sqlx::query(
            r#"INSERT INTO torrent_files (info_hash, "index", path, size, created_at, updated_at)
               SELECT info_hash, "index", path, size, created_at, updated_at
               FROM UNNEST($1::bytea[], $2::int4[], $3::text[], $4::bigint[], $5::timestamptz[], $6::timestamptz[])
                 AS t(info_hash, "index", path, size, created_at, updated_at)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(&file_hashes)
        .bind(&file_indices)
        .bind(&file_paths)
        .bind(&file_sizes)
        .bind(&file_created)
        .bind(&file_updated)
        .execute(&mut *tx)
        .await?;
    }

    let mut src_sources = Vec::new();
    let mut src_hashes = Vec::new();
    let mut src_seeders: Vec<Option<i32>> = Vec::new();
    let mut src_leechers: Vec<Option<i32>> = Vec::new();
    let mut src_created = Vec::new();
    let mut src_updated = Vec::new();
    for m in models {
        src_sources.push(m.source.source.clone());
        src_hashes.push(m.source.info_hash.0.to_vec());
        src_seeders.push(m.source.seeders);
        src_leechers.push(m.source.leechers);
        src_created.push(m.source.created_at);
        src_updated.push(m.source.updated_at);
    }
    sqlx::query(
        r#"INSERT INTO torrents_torrent_sources (source, info_hash, seeders, leechers, created_at, updated_at)
           SELECT source, info_hash, seeders, leechers, created_at, updated_at
           FROM UNNEST($1::text[], $2::bytea[], $3::int4[], $4::int4[], $5::timestamptz[], $6::timestamptz[])
             AS t(source, info_hash, seeders, leechers, created_at, updated_at)
           ON CONFLICT (source, info_hash) DO UPDATE SET
             seeders = COALESCE(EXCLUDED.seeders, torrents_torrent_sources.seeders),
             leechers = COALESCE(EXCLUDED.leechers, torrents_torrent_sources.leechers),
             updated_at = CASE
               WHEN EXCLUDED.seeders IS NULL AND EXCLUDED.leechers IS NULL
                 THEN torrents_torrent_sources.updated_at
               ELSE EXCLUDED.updated_at
             END"#,
    )
    .bind(&src_sources)
    .bind(&src_hashes)
    .bind(&src_seeders)
    .bind(&src_leechers)
    .bind(&src_created)
    .bind(&src_updated)
    .execute(&mut *tx)
    .await?;

    let mut piece_hashes = Vec::new();
    let mut piece_lengths = Vec::new();
    let mut pieces = Vec::new();
    let mut piece_created = Vec::new();
    for m in models {
        if let Some(p) = &m.pieces {
            piece_hashes.push(p.info_hash.0.to_vec());
            piece_lengths.push(p.piece_length);
            pieces.push(p.pieces.clone());
            piece_created.push(p.created_at);
        }
    }
    if !piece_hashes.is_empty() {
        sqlx::query(
            r#"INSERT INTO torrent_pieces (info_hash, piece_length, pieces, created_at)
               SELECT info_hash, piece_length, pieces, created_at
               FROM UNNEST($1::bytea[], $2::bigint[], $3::bytea[], $4::timestamptz[])
                 AS t(info_hash, piece_length, pieces, created_at)
               ON CONFLICT (info_hash) DO NOTHING"#,
        )
        .bind(&piece_hashes)
        .bind(&piece_lengths)
        .bind(&pieces)
        .bind(&piece_created)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(models.len())
}

pub async fn persist_discovered_torrents(
    pool: &PgPool,
    torrents: &[DiscoveredTorrent],
    save_pieces: bool,
    save_files_threshold: usize,
) -> Result<usize, PersistError> {
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for torrent in torrents {
        if !seen.insert(torrent.info_hash) {
            continue;
        }
        match create_torrent_model_from_discovered(torrent, save_pieces, save_files_threshold) {
            Ok(model) => models.push(model),
            Err(err) => {
                tracing::warn!(info_hash = %torrent.info_hash, error = %err, "skipping invalid torrent metadata");
            }
        }
    }
    models.sort_by_key(|m| m.info_hash);
    let count = persist_torrents(pool, &models).await?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::metainfo::FileInfo;

    fn info(name: &str, length: i64) -> Info {
        Info {
            name: name.to_string(),
            length,
            ..Default::default()
        }
    }

    #[test]
    fn creates_single_file_model_without_files_rows() {
        let id = Id([1; 20]);
        let model =
            create_torrent_model(id, &info("Movie.2024.mkv", 4_000_000_000), false, 100).unwrap();
        assert_eq!(model.name, "Movie.2024.mkv");
        assert_eq!(model.size, 4_000_000_000);
        assert_eq!(model.files_status, FilesStatus::Single);
        assert!(model.files.is_empty());
        assert_eq!(model.files_count, None);
        assert!(model.pieces.is_none());
    }

    #[test]
    fn creates_multi_file_model_over_threshold_dedups_and_skips_padding() {
        let id = Id([2; 20]);
        let mut torrent_info = Info {
            name: "Release".to_string(),
            files: vec![
                FileInfo {
                    path: vec![".pad".to_string(), "10".to_string()],
                    length: 10,
                    attr: None,
                },
                FileInfo {
                    path: vec!["a.mkv".to_string()],
                    length: 100,
                    attr: None,
                },
                FileInfo {
                    path: vec!["a.mkv".to_string()],
                    length: 200,
                    attr: None,
                },
                FileInfo {
                    path: vec!["b.txt".to_string()],
                    length: 50,
                    attr: None,
                },
                FileInfo {
                    path: vec!["c.txt".to_string()],
                    length: 75,
                    attr: None,
                },
            ],
            piece_length: 16384,
            pieces: vec![1, 2, 3],
            ..Default::default()
        };
        torrent_info.length = 0;
        let model = create_torrent_model(id, &torrent_info, true, 2).unwrap();
        assert_eq!(model.files_status, FilesStatus::OverThreshold);
        assert_eq!(model.files_count, Some(4));
        assert_eq!(model.files.len(), 1);
        assert_eq!(model.files[0].path, "Release/a.mkv");
        assert_eq!(model.files[0].index, 1);
        assert!(model.pieces.is_some());

        let small = create_torrent_model(id, &torrent_info, false, 10).unwrap();
        assert_eq!(small.files_status, FilesStatus::Multi);
        assert_eq!(small.files.len(), 3);
        assert_eq!(small.files_count, Some(4));
    }

    #[test]
    fn rejects_negative_sizes() {
        let id = Id([3; 20]);
        assert!(create_torrent_model(id, &info("bad", -1), false, 100).is_err());
        let mut bad_file = info("bad", 0);
        bad_file.files.push(FileInfo {
            path: vec!["a".into()],
            length: -1,
            attr: None,
        });
        assert!(create_torrent_model(id, &bad_file, false, 100).is_err());
    }

    #[tokio::test]
    async fn persist_and_migrate_against_test_database() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            return;
        };
        let db = crate::database::Database::connect(&crate::database::DatabaseConfig {
            url,
            max_connections: 4,
            min_connections: 1,
        })
        .await
        .unwrap();
        let applied = db.migrate().await.unwrap();
        assert!(applied <= 31);
        let id = Id([0x42; 20]);
        let info = info("Integration.Test.Torrent.2026.mkv", 1_000_000);
        let discovered = DiscoveredTorrent {
            info_hash: id,
            meta_info: info,
            metadata_size: 0,
            node: None,
            scrape: Some(crate::dhtcrawler::crawler::ScrapeStats {
                seeders: 5,
                leechers: 7,
            }),
        };
        persist_discovered_torrents(db.pool(), &[discovered.clone()], false, 100)
            .await
            .unwrap();
        persist_discovered_torrents(db.pool(), &[discovered], false, 100)
            .await
            .unwrap();
        let name: String = sqlx::query_scalar("SELECT name FROM torrents WHERE info_hash = $1")
            .bind(&id.0[..])
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(name, "Integration.Test.Torrent.2026.mkv");
        let seeders: Option<i32> = sqlx::query_scalar(
            "SELECT seeders FROM torrents_torrent_sources WHERE info_hash = $1 AND source = 'dht'",
        )
        .bind(&id.0[..])
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(seeders, Some(5));
        sqlx::query("DELETE FROM torrents WHERE info_hash = $1")
            .bind(&id.0[..])
            .execute(db.pool())
            .await
            .unwrap();
    }
}
