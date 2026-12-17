# dhtrawl Database Contract

[简体中文](./database.md) | [English](./database.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** the PostgreSQL raw database `bitmagnet` written by `dhtrawl-core`, and all read-only consumers/plugins.

This document defines the core database tables, write ownership, versioned read-only views, incremental consumption, and consumer constraints. The database is the primary contract surface between `dhtrawl` and other services.

## 1. Ownership and Permissions

- `dhtrawl-core` is the **only writer** of the core database (default database name `bitmagnet`).
- All other services (search consumers, plugins, analytical jobs, frontend backend containers) MUST use a read-only role such as `bitmagnet_reader`.
- Plugin/consumer results, caches, scraping metadata, and auth sessions MUST be stored in their own database or schema and MUST NOT write core raw tables.
- Plugins and consumers MUST NOT request schema changes in the core database; schema changes are made only through `dhtrawl-core` migrations.

Read-only grant example:

```sql
CREATE ROLE bitmagnet_reader LOGIN PASSWORD 'replace-me';
GRANT CONNECT ON DATABASE bitmagnet TO bitmagnet_reader;
GRANT USAGE ON SCHEMA public TO bitmagnet_reader;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO bitmagnet_reader;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
  GRANT SELECT ON TABLES TO bitmagnet_reader;
```

In production, grant only the required tables/views and never grant `INSERT/UPDATE/DELETE`.

## 2. Core Tables (v1)

### 2.1 `torrents`

Stores raw torrent metadata per info_hash:

| Column | Type | Description |
|---|---|---|
| `info_hash` | `bytea` PK | 20-byte info hash |
| `name` | `text` | Torrent name (meta info name/best name) |
| `size` | `bigint` | Total size in bytes |
| `private` | `boolean` | Whether the torrent is private |
| `files_status` | `"FilesStatus"` enum | `no_info` / `single` / `multi` / `over_threshold` |
| `files_count` | `integer` | File count when metadata is known |
| `extension` | generated `text` | Single-file extension derived from `name` |
| `created_at` | `timestamptz` | First insert time |
| `updated_at` | `timestamptz` | Most recent upsert time |

### 2.2 `torrent_files`

Stores file paths and sizes within the configured non-padding file threshold:

- `info_hash`, `index`, `path`, `extension` (generated), `size`, `created_at`, `updated_at`;
- Primary key `(info_hash, path)` and unique constraint `(info_hash, index)`;
- Consumers join `torrents` by `info_hash` to query file lists.

### 2.3 `torrent_pieces`

Written only when `save_pieces` is enabled:

- `info_hash` PK, `piece_length`, `pieces`, `created_at`;
- No rows are written when disabled; consumers MUST handle an empty table.

### 2.4 Sources and swarm stats

- `torrent_sources`: `key`, `name`, `created_at`, `updated_at`;
- `torrents_torrent_sources`:
  - `source`, `info_hash`, `seeders`, `leechers`, `created_at`, `updated_at`;
  - Primary key `(source, info_hash)`;
  - DHT crawler `scrape` results are written to `seeders`/`leechers` (`NULL` when unknown).

After cleanup migrations, non-crawler source fields such as `import_id` and `published_at` are no longer part of the core contract; external consumers handle imports themselves.

### 2.5 `key_values`

Stores internal crawler key/value state, for example:

- `blocked_torrents`: blocking list;
- `auth.session_secret`: local session signing secret if core keeps local sessions.

Consumers MUST NOT rely on internal `key_values` keys unless explicitly listed in this document.

### 2.6 Migration table

- `goose_db_version` is maintained by `dhtrawl-core` and records applied migration versions.

## 3. Removed from the Core Schema (v1 Cleanup)

The new migration (planned as `00031`, exact number at implementation time) MUST remove the following classification/scraping/non-crawler tables and fields:

- Classification/content tables: `torrent_contents`, `torrent_hints`, `content`, `content_attributes`, `content_collections`, `content_collections_content`, `metadata_sources`;
- Queue/jobs: `queue_jobs`;
- Peripheral business: `torrent_tags`, `saved_searches`, `rss_feeds`, `prowlarr_indexer_state`, `import_batches`;
- Unused `bloom_filters` if implementation confirms no references;
- `auth_users`/`auth_api_keys` remain if core API keeps authentication; otherwise move auth out of the core schema and drop them;
- Generated columns and all content/classification indexes on `torrent_contents`.

This migration is **destructive**: old classification/scraping/queue data cannot be recovered. Operationally, the migration notes and deployment docs MUST warn about this; operators should back up or archive needed data before upgrading.

## 4. Versioned Read-only Views

External consumers SHOULD read versioned views instead of depending directly on internal tables. v1 provides:

### 4.1 `v_torrents_v1`

Stable view for search/list consumers, containing at least:

- `info_hash` (raw `bytea`) and `info_hash_hex` (`encode(info_hash, 'hex')`);
- `name`, `size`, `private`, `files_status` (text), `files_count`, `extension`;
- `created_at`, `updated_at`;
- `seeders`, `leechers` (maximum across `torrents_torrent_sources`, `NULL` when unknown).

The view MUST NOT contain classification, scraping, or content metadata fields.

### 4.2 `v_torrent_files_v1`

Stable view for file-level consumers, containing at least:

- `info_hash` (raw `bytea`), `info_hash_hex`;
- `index`, `path`, `extension`, `size`, `created_at`, `updated_at`.

## 5. Incremental Consumption Contract

Consumers connecting directly to PostgreSQL SHOULD use cursor-based incremental reads rather than full-table scans:

```sql
-- Newly inserted torrents
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (created_at, info_hash) > ($1, $2)
ORDER BY created_at ASC, info_hash ASC
LIMIT $3;
```

```sql
-- Updated torrents (idempotent upsert keyed by info_hash)
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (updated_at, info_hash) > ($1, $2)
ORDER BY updated_at ASC, info_hash ASC
LIMIT $3;
```

Constraints:

- `created_at` is the first insert time; repeated discoveries/upserts MUST NOT change `created_at`;
- `updated_at` changes when torrent metadata or source seeders/leechers change;
- Consumers MUST be idempotent by `info_hash` and tolerate repeated reads at cursor boundaries;
- The core provides or requires `(created_at, info_hash)` and `(updated_at, info_hash)` indexes to support cursor scans;
- Every consumer query MUST set `statement_timeout`/pagination limits and MUST NOT run large unindexed aggregations on the primary database;
- Heavy search/full-text indexes SHOULD be owned by consumers or served from a read replica; the core primary keeps only low-overhead raw indexes.

## 6. Index Policy

The core primary database keeps:

- Existing primary/unique constraints and basic lookup indexes (`name`, `size`, `created_at`, info_hash joins, etc.);
- Incremental-consumption indexes: `torrents (created_at, info_hash)` and `torrents (updated_at, info_hash)`;
- Whether to add `pg_trgm`/FTS indexes MUST be decided by real write benchmarks; if added, write overhead MUST be documented in benchmark/optimization docs; consumers MUST NOT unilaterally require heavy indexes on the core database.

## 7. Retention and Schema Evolution

- Core data is retained long-term by default; purging low-activity/orphan torrents is decided by deployment configuration and future contract revisions and MUST NOT silently delete data without informing consumers.
- Core table/view changes MUST be applied via migrations and update this contract's version, compatibility notes, and migration guidance.
- Consumers/plugins MUST support the old view version before migrating to a new one; removing an old view MUST follow at least one compatibility window or an explicit version upgrade note.
