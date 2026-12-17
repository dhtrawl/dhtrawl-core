-- +goose Up
CREATE TABLE IF NOT EXISTS import_batches
(
  id               TEXT PRIMARY KEY,
  status           TEXT                     NOT NULL,
  total_items      INTEGER                  NOT NULL DEFAULT 0,
  imported_items   INTEGER                  NOT NULL DEFAULT 0,
  failed_items     INTEGER                  NOT NULL DEFAULT 0,
  metadata_pending INTEGER                  NOT NULL DEFAULT 0,
  errors           JSONB                    NOT NULL DEFAULT '[]'::jsonb,
  created_at       TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
  updated_at       TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
  completed_at     TIMESTAMP WITH TIME ZONE
);

CREATE INDEX IF NOT EXISTS import_batches_created_at_idx
  ON import_batches (created_at DESC);

-- +goose Down
DROP TABLE IF EXISTS import_batches;
