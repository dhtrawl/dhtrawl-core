-- +goose Up
-- +goose StatementBegin

CREATE TABLE IF NOT EXISTS saved_searches (
  id text NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  slug text NOT NULL,
  query_params jsonb NOT NULL DEFAULT '{}'::jsonb,
  feed_enabled boolean NOT NULL DEFAULT false,
  feed_limit integer NOT NULL DEFAULT 50,
  created_at timestamp with time zone NOT NULL DEFAULT now(),
  updated_at timestamp with time zone NOT NULL DEFAULT now(),
  CONSTRAINT saved_searches_slug_unique UNIQUE (slug),
  CONSTRAINT saved_searches_feed_limit_range CHECK (feed_limit > 0 AND feed_limit <= 200)
);

CREATE INDEX IF NOT EXISTS saved_searches_created_at_idx ON saved_searches (created_at DESC);

-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin

DROP TABLE IF EXISTS saved_searches;

-- +goose StatementEnd
