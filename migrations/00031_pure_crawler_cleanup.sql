-- +goose Up
-- +goose StatementBegin

DROP TABLE IF EXISTS torrent_contents CASCADE;
DROP TABLE IF EXISTS torrent_hints CASCADE;
DROP TABLE IF EXISTS content_collections_content CASCADE;
DROP TABLE IF EXISTS content_attributes CASCADE;
DROP TABLE IF EXISTS content_collections CASCADE;
DROP TABLE IF EXISTS content CASCADE;
DROP TABLE IF EXISTS metadata_sources CASCADE;
DROP TABLE IF EXISTS queue_jobs CASCADE;
DROP TABLE IF EXISTS torrent_tags CASCADE;
DROP TABLE IF EXISTS saved_searches CASCADE;
DROP TABLE IF EXISTS rss_feeds CASCADE;
DROP TABLE IF EXISTS prowlarr_indexer_state CASCADE;
DROP TABLE IF EXISTS import_batches CASCADE;
DROP TABLE IF EXISTS bloom_filters CASCADE;

ALTER TABLE torrents_torrent_sources
  DROP COLUMN IF EXISTS import_id,
  DROP COLUMN IF EXISTS published_at;

CREATE INDEX IF NOT EXISTS torrents_created_at_info_hash_idx
  ON torrents (created_at, info_hash);
CREATE INDEX IF NOT EXISTS torrents_updated_at_info_hash_idx
  ON torrents (updated_at, info_hash);
CREATE INDEX IF NOT EXISTS torrents_name_trgm_idx
  ON torrents USING GIN (name gin_trgm_ops);
CREATE INDEX IF NOT EXISTS torrent_files_path_trgm_idx
  ON torrent_files USING GIN (path gin_trgm_ops);

CREATE OR REPLACE VIEW v_torrents_v1 AS
SELECT
  t.info_hash,
  encode(t.info_hash, 'hex') AS info_hash_hex,
  t.name,
  t.size,
  t.private,
  t.files_status::text AS files_status,
  t.files_count,
  t.extension,
  t.created_at,
  t.updated_at,
  src.seeders,
  src.leechers
FROM torrents t
LEFT JOIN LATERAL (
  SELECT max(s.seeders) AS seeders, max(s.leechers) AS leechers
  FROM torrents_torrent_sources s
  WHERE s.info_hash = t.info_hash
) src ON true;

CREATE OR REPLACE VIEW v_torrent_files_v1 AS
SELECT
  f.info_hash,
  encode(f.info_hash, 'hex') AS info_hash_hex,
  f."index",
  f.path,
  f.extension,
  f.size,
  f.created_at,
  f.updated_at
FROM torrent_files f;

-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
-- Destructive cleanup migration: dropped scraping/classification/queue data is not restored.
DROP VIEW IF EXISTS v_torrent_files_v1;
DROP VIEW IF EXISTS v_torrents_v1;
DROP INDEX IF EXISTS torrent_files_path_trgm_idx;
DROP INDEX IF EXISTS torrents_name_trgm_idx;
DROP INDEX IF EXISTS torrents_updated_at_info_hash_idx;
DROP INDEX IF EXISTS torrents_created_at_info_hash_idx;

ALTER TABLE torrents_torrent_sources
  ADD COLUMN IF NOT EXISTS import_id text,
  ADD COLUMN IF NOT EXISTS published_at timestamp with time zone;
-- +goose StatementEnd
