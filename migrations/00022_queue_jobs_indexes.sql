-- +goose NO TRANSACTION
-- +goose Up

-- queue_jobs is polled by queue, status, priority, and run_after, and deduplicated by
-- the unique fingerprint index. No query filters or orders by payload, so this GIN
-- index is never used and only adds write amplification and disk usage.
DROP INDEX CONCURRENTLY IF EXISTS queue_jobs_queue_payload_idx;

-- Partial expression index matching the exact ORDER BY of queue job claiming
-- (pending before retry, then priority, run_after, id) so Postgres performs an
-- ordered index scan instead of sorting all pending/retry rows in memory.
CREATE INDEX CONCURRENTLY IF NOT EXISTS queue_jobs_fetch_order_idx
    ON queue_jobs (queue, (status = 'retry'), priority, run_after, id)
    WHERE status IN ('pending', 'retry');

-- +goose Down

DROP INDEX CONCURRENTLY IF EXISTS queue_jobs_fetch_order_idx;

CREATE INDEX CONCURRENTLY IF NOT EXISTS queue_jobs_queue_payload_idx
    ON queue_jobs USING gin (queue, payload);
