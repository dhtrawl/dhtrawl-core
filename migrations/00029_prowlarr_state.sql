-- +goose Up
CREATE TABLE IF NOT EXISTS prowlarr_indexer_state
(
  indexer_id      INTEGER PRIMARY KEY,
  name            TEXT                     NOT NULL,
  slug            TEXT                     NOT NULL,
  last_guid       TEXT,
  last_pub_date   TIMESTAMP WITH TIME ZONE,
  last_synced_at  TIMESTAMP WITH TIME ZONE,
  last_error      TEXT,
  last_item_count INTEGER                  NOT NULL DEFAULT 0,
  total_imported  INTEGER                  NOT NULL DEFAULT 0,
  updated_at      TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now()
);

-- +goose Down
DROP TABLE IF EXISTS prowlarr_indexer_state;
