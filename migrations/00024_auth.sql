-- +goose Up
-- +goose StatementBegin

CREATE TABLE IF NOT EXISTS auth_users (
  id text NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
  username text NOT NULL,
  password_hash text NOT NULL,
  role text NOT NULL DEFAULT 'read_only',
  enabled boolean NOT NULL DEFAULT true,
  created_at timestamp with time zone NOT NULL DEFAULT now(),
  updated_at timestamp with time zone NOT NULL DEFAULT now(),
  CONSTRAINT auth_users_role_check CHECK (role IN ('read_only', 'admin'))
);

CREATE UNIQUE INDEX IF NOT EXISTS auth_users_username_lower_idx ON auth_users (lower(username));

CREATE TABLE IF NOT EXISTS auth_api_keys (
  id text NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id text NOT NULL REFERENCES auth_users(id) ON DELETE CASCADE,
  name text NOT NULL,
  key_prefix text NOT NULL,
  secret_hash text NOT NULL,
  role text NOT NULL DEFAULT 'read_only',
  last_used_at timestamp with time zone,
  expires_at timestamp with time zone,
  created_at timestamp with time zone NOT NULL DEFAULT now(),
  CONSTRAINT auth_api_keys_role_check CHECK (role IN ('read_only', 'admin'))
);

CREATE INDEX IF NOT EXISTS auth_api_keys_user_id_idx ON auth_api_keys (user_id);

-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin

DROP TABLE IF EXISTS auth_api_keys;
DROP TABLE IF EXISTS auth_users;

-- +goose StatementEnd
