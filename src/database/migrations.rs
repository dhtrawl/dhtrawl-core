use sqlx::PgPool;

const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../../migrations/00001_init.sql")),
    (2, include_str!("../../migrations/00002_files_status.sql")),
    (3, include_str!("../../migrations/00003_tags.sql")),
    (4, include_str!("../../migrations/00004_indexes.sql")),
    (5, include_str!("../../migrations/00005_bloom_filters.sql")),
    (6, include_str!("../../migrations/00006_tsv.sql")),
    (7, include_str!("../../migrations/00007_torrent_hints.sql")),
    (8, include_str!("../../migrations/00008_fix_adult.sql")),
    (9, include_str!("../../migrations/00009_key_values.sql")),
    (
        10,
        include_str!("../../migrations/00010_budgeted_count.sql"),
    ),
    (11, include_str!("../../migrations/00011_indexes.sql")),
    (12, include_str!("../../migrations/00012_queue.sql")),
    (
        13,
        include_str!("../../migrations/00013_torrent_pieces.sql"),
    ),
    (14, include_str!("../../migrations/00014_content_types.sql")),
    (
        15,
        include_str!("../../migrations/00015_queue_priority.sql"),
    ),
    (16, include_str!("../../migrations/00016_files.sql")),
    (
        17,
        include_str!("../../migrations/00017_ordering_fields.sql"),
    ),
    (
        18,
        include_str!("../../migrations/00018_ordering_fields.sql"),
    ),
    (
        19,
        include_str!("../../migrations/00019_queue_fix_duplicate_key.sql"),
    ),
    (
        20,
        include_str!("../../migrations/00020_bloom_filters_large_object.sql"),
    ),
    (
        21,
        include_str!("../../migrations/00021_torrent_files_key.sql"),
    ),
    (
        22,
        include_str!("../../migrations/00022_queue_jobs_indexes.sql"),
    ),
    (
        23,
        include_str!("../../migrations/00023_saved_searches.sql"),
    ),
    (24, include_str!("../../migrations/00024_auth.sql")),
    (
        25,
        include_str!("../../migrations/00025_stability_perf_indexes.sql"),
    ),
    (
        26,
        include_str!("../../migrations/00026_metadata_sources.sql"),
    ),
    (
        27,
        include_str!("../../migrations/00027_import_batches.sql"),
    ),
    (28, include_str!("../../migrations/00028_rss_feeds.sql")),
    (
        29,
        include_str!("../../migrations/00029_prowlarr_state.sql"),
    ),
    (
        30,
        include_str!("../../migrations/00030_export_indexes.sql"),
    ),
    (
        31,
        include_str!("../../migrations/00031_pure_crawler_cleanup.sql"),
    ),
];

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("invalid migration {version}: {reason}")]
    Invalid { version: i64, reason: String },
}

pub async fn migrate(pool: &PgPool) -> Result<u64, MigrationError> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS goose_db_version (
            id serial PRIMARY KEY,
            version_id bigint NOT NULL,
            is_applied boolean NOT NULL,
            tstamp timestamp DEFAULT now()
        )",
    )
    .execute(pool)
    .await?;

    let current: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version_id), 0) FROM goose_db_version WHERE is_applied = true",
    )
    .fetch_one(pool)
    .await?;

    let mut applied = 0u64;
    for &(version, raw_sql) in MIGRATIONS {
        if version <= current {
            continue;
        }
        let up = extract_up_sql(raw_sql).ok_or_else(|| MigrationError::Invalid {
            version,
            reason: "missing -- +goose Up section".to_string(),
        })?;
        let no_transaction = raw_sql.contains("-- +goose NO TRANSACTION");
        let statements = split_sql_statements(&up)
            .map_err(|reason| MigrationError::Invalid { version, reason })?;
        if statements.is_empty() {
            continue;
        }
        if no_transaction {
            let mut conn = pool.acquire().await?;
            for stmt in &statements {
                sqlx::raw_sql(stmt).execute(&mut *conn).await?;
            }
            sqlx::query(
                "INSERT INTO goose_db_version (version_id, is_applied, tstamp) VALUES ($1, true, now())",
            )
            .bind(version)
            .execute(&mut *conn)
            .await?;
        } else {
            let mut tx = pool.begin().await?;
            for stmt in &statements {
                sqlx::raw_sql(stmt).execute(&mut *tx).await?;
            }
            sqlx::query(
                "INSERT INTO goose_db_version (version_id, is_applied, tstamp) VALUES ($1, true, now())",
            )
            .bind(version)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        applied += 1;
    }
    Ok(applied)
}

fn extract_up_sql(sql: &str) -> Option<String> {
    let mut in_up = false;
    let mut saw_up = false;
    let mut out = String::new();
    for line in sql.lines() {
        let trimmed = line.trim();
        if trimmed == "-- +goose Up" {
            in_up = true;
            saw_up = true;
            continue;
        }
        if trimmed == "-- +goose Down" {
            if in_up {
                break;
            }
            continue;
        }
        if in_up {
            out.push_str(line);
            out.push('\n');
        }
    }
    if saw_up {
        Some(out)
    } else if sql.trim().is_empty() {
        None
    } else {
        Some(sql.to_string())
    }
}

fn split_sql_statements(sql: &str) -> Result<Vec<String>, String> {
    let bytes = sql.as_bytes();
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut i = 0usize;
    let mut state = ParseState::Normal;
    let mut dollar_tag: Vec<u8> = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        match state {
            ParseState::Normal => {
                if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                        i += 1;
                    }
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if b == b'\'' {
                    current.push('\'');
                    state = ParseState::Single;
                    i += 1;
                    continue;
                }
                if b == b'"' {
                    current.push('"');
                    state = ParseState::Double;
                    i += 1;
                    continue;
                }
                if b == b'$' {
                    if let Some((tag, end)) = parse_dollar_tag(bytes, i) {
                        let tag_str = std::str::from_utf8(&tag).map_err(|e| e.to_string())?;
                        current.push_str(tag_str);
                        state = ParseState::Dollar;
                        dollar_tag = tag;
                        i = end;
                        continue;
                    }
                }
                if b == b';' {
                    let trimmed = current.trim();
                    if !trimmed.is_empty() {
                        statements.push(trimmed.to_string());
                    }
                    current.clear();
                    i += 1;
                    continue;
                }
                let ch = sql[i..]
                    .chars()
                    .next()
                    .ok_or_else(|| "invalid utf8".to_string())?;
                current.push(ch);
                i += ch.len_utf8();
            }
            ParseState::Single => {
                let ch = sql[i..]
                    .chars()
                    .next()
                    .ok_or_else(|| "invalid utf8".to_string())?;
                current.push(ch);
                i += ch.len_utf8();
                if ch == '\'' {
                    if bytes.get(i) == Some(&b'\'') {
                        current.push('\'');
                        i += 1;
                    } else {
                        state = ParseState::Normal;
                    }
                }
            }
            ParseState::Double => {
                let ch = sql[i..]
                    .chars()
                    .next()
                    .ok_or_else(|| "invalid utf8".to_string())?;
                current.push(ch);
                i += ch.len_utf8();
                if ch == '"' {
                    if bytes.get(i) == Some(&b'"') {
                        current.push('"');
                        i += 1;
                    } else {
                        state = ParseState::Normal;
                    }
                }
            }
            ParseState::Dollar => {
                if bytes[i] == b'$' && bytes[i..].starts_with(&dollar_tag) {
                    let tag_str = std::str::from_utf8(&dollar_tag).map_err(|e| e.to_string())?;
                    current.push_str(tag_str);
                    i += dollar_tag.len();
                    state = ParseState::Normal;
                } else {
                    let ch = sql[i..]
                        .chars()
                        .next()
                        .ok_or_else(|| "invalid utf8".to_string())?;
                    current.push(ch);
                    i += ch.len_utf8();
                }
            }
        }
    }
    if state != ParseState::Normal {
        return Err("unterminated SQL quote or comment".to_string());
    }
    if !current.trim().is_empty() {
        statements.push(current.trim().to_string());
    }
    Ok(statements)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Normal,
    Single,
    Double,
    Dollar,
}

fn parse_dollar_tag(bytes: &[u8], start: usize) -> Option<(Vec<u8>, usize)> {
    debug_assert_eq!(bytes[start], b'$');
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'$' {
            let end = i + 1;
            return Some((bytes[start..end].to_vec(), end));
        }
        if !(b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_statements_with_functions_and_dollar_quotes() {
        let sql = r#"
CREATE FUNCTION foo() RETURNS void LANGUAGE plpgsql AS $do$
BEGIN
  PERFORM 1;
  PERFORM 2;
END;
$do$;
create table x (a text default ';');
-- comment ;
create index concurrently if not exists idx on x(a);
"#;
        let stmts = split_sql_statements(sql).unwrap();
        assert_eq!(stmts.len(), 3);
        assert!(stmts[0].contains("PERFORM 1"));
        assert!(stmts[1].starts_with("create table x"));
        assert!(stmts[2].starts_with("create index concurrently"));
    }

    #[test]
    fn extracts_up_section_only() {
        let sql = "-- +goose Up\ncreate table a();\n-- +goose Down\ndrop table a();\n";
        let up = extract_up_sql(sql).unwrap();
        assert!(up.contains("create table a()"));
        assert!(!up.contains("drop table a()"));
    }
}
