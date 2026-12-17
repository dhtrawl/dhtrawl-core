-- +goose Up
CREATE TABLE IF NOT EXISTS rss_feeds
(
  id                    TEXT PRIMARY KEY,
  name                  TEXT                     NOT NULL,
  url                   TEXT                     NOT NULL,
  source_key            TEXT                     NOT NULL,
  enabled               BOOLEAN                  NOT NULL DEFAULT true,
  poll_interval_seconds INTEGER                  NOT NULL DEFAULT 900,
  fetch_metadata        BOOLEAN                  NOT NULL DEFAULT true,
  default_content_type  TEXT,
  default_tags          JSONB                    NOT NULL DEFAULT '[]'::jsonb,
  headers               JSONB                    NOT NULL DEFAULT '{}'::jsonb,
  last_polled_at        TIMESTAMP WITH TIME ZONE,
  last_error            TEXT,
  last_item_count       INTEGER                  NOT NULL DEFAULT 0,
  total_imported        INTEGER                  NOT NULL DEFAULT 0,
  created_at            TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
  updated_at            TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS rss_feeds_enabled_last_polled_at_idx
  ON rss_feeds (enabled, last_polled_at);

-- +goose Down
DROP TABLE IF EXISTS rss_feeds;
