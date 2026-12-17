-- +goose NO TRANSACTION
-- +goose Up
CREATE INDEX CONCURRENTLY IF NOT EXISTS torrents_updated_at_info_hash_idx
    ON torrents (updated_at, info_hash);

CREATE INDEX CONCURRENTLY IF NOT EXISTS torrent_contents_updated_at_id_idx
    ON torrent_contents (updated_at, id);

CREATE INDEX CONCURRENTLY IF NOT EXISTS content_updated_at_pk_idx
    ON content (updated_at, type, source, id);

CREATE INDEX CONCURRENTLY IF NOT EXISTS torrents_torrent_sources_updated_at_pk_idx
    ON torrents_torrent_sources (updated_at, source, info_hash);

-- +goose Down
DROP INDEX CONCURRENTLY IF EXISTS torrents_torrent_sources_updated_at_pk_idx;

DROP INDEX CONCURRENTLY IF EXISTS content_updated_at_pk_idx;

DROP INDEX CONCURRENTLY IF EXISTS torrent_contents_updated_at_id_idx;

DROP INDEX CONCURRENTLY IF EXISTS torrents_updated_at_info_hash_idx;
