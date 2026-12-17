-- +goose NO TRANSACTION
-- +goose Up
CREATE INDEX CONCURRENTLY IF NOT EXISTS content_release_year_idx
    ON content (release_year);

CREATE INDEX CONCURRENTLY IF NOT EXISTS content_attributes_source_value_idx
    ON content_attributes (source, value);

CREATE INDEX CONCURRENTLY IF NOT EXISTS torrent_contents_content_type_published_at_idx
    ON torrent_contents (content_type, published_at DESC, info_hash DESC);

CREATE INDEX CONCURRENTLY IF NOT EXISTS queue_jobs_gc_ran_at_idx
    ON queue_jobs (ran_at)
    WHERE status IN ('processed', 'failed');

DROP INDEX CONCURRENTLY IF EXISTS queue_jobs_id_queue_status_priority_run_after_idx;

DROP INDEX CONCURRENTLY IF EXISTS torrent_contents_episodes_idx;

CREATE INDEX CONCURRENTLY IF NOT EXISTS torrent_contents_episodes_gin_idx
    ON torrent_contents USING GIN (episodes);

-- +goose Down
DROP INDEX CONCURRENTLY IF EXISTS torrent_contents_episodes_gin_idx;

CREATE INDEX CONCURRENTLY IF NOT EXISTS torrent_contents_episodes_idx
    ON torrent_contents (episodes);

CREATE INDEX CONCURRENTLY IF NOT EXISTS queue_jobs_id_queue_status_priority_run_after_idx
    ON queue_jobs (id, queue, status, priority, run_after);

DROP INDEX CONCURRENTLY IF EXISTS queue_jobs_gc_ran_at_idx;

DROP INDEX CONCURRENTLY IF EXISTS torrent_contents_content_type_published_at_idx;

DROP INDEX CONCURRENTLY IF EXISTS content_attributes_source_value_idx;

DROP INDEX CONCURRENTLY IF EXISTS content_release_year_idx;
