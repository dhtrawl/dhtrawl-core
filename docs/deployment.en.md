# Deployment & Configuration

[简体中文](./deployment.md) | [English](./deployment.en.md)

This page covers quick start, Docker Compose, configuration, source build, LPK packaging, and database consumption for `dhtrawl`. See the [contracts](./contracts/architecture.en.md) for architecture and interface details.

## Quick Start (Docker Compose)

```bash
docker compose up -d
```

Default configuration lives in [`docker-compose.yml`](../docker-compose.yml):

| Item | Default |
|---|---|
| Web UI / gateway entry | `http://localhost:3333/` |
| HTTP entry (web) | `3333/tcp` |
| DHT entry (core) | `3334/udp` |
| PostgreSQL | Compose internal service `postgres`, port `5432` |
| Persistence | `postgres-data` Docker volume |

Services:

- `web`: static SPA + Caddy reverse proxy, forwarding `/api/*`, `/auth/*`, `/metrics`, `/healthz`, `/status` to `core:3333`;
- `core`: DHT crawler, raw data persistence, basic REST API, and auth;
- `postgres`: core raw data. Other services/plugins consume it directly through a read-only role.

Stop the stack:

```bash
docker compose down
```

Use `docker compose down -v` only when you want to delete the PostgreSQL data volume.

> **Migration warning:** `migrations/00031_pure_crawler_cleanup.sql` drops classification, scraping, queue, and other legacy tables/data. It is destructive; back up anything you need before upgrading.

## Configuration

### Core environment variables

| Variable | Default / example | Description |
|---|---|---|
| `DATABASE_URL` | `postgres://postgres:postgres@postgres:5432/bitmagnet?sslmode=disable` | PostgreSQL read/write connection string |
| `RUST_LOG` | `info` | `tracing-subscriber` log filter |
| `API_TOKEN` / `--api-token` | empty | Optional static API token for external services/scripts via `Authorization: Bearer <token>` |
| `CORS_ALLOWED_ORIGINS` | empty | Exact Origin allowlist for cross-origin frontends, comma-separated |
| `FRONTEND_BASE_URL` | empty | Frontend redirect URL after OIDC callback |
| `OIDC_REDIRECT_PATH` | `/auth/oidc/callback` | OIDC callback path |
| `OIDC_CLIENT_ID` | `<client-id>` | OIDC client ID |
| `OIDC_CLIENT_SECRET` | `<client-secret>` | OIDC client secret |
| `OIDC_ISSUER_URI` | `<issuer-url>` | OIDC issuer URL |
| `OIDC_AUTH_URI` / `OIDC_TOKEN_URI` / `OIDC_USERINFO_URI` | optional | Override OIDC endpoints |
| `MALLOC_ARENA_MAX` | `2` | Limit glibc allocator arenas |
| `MALLOC_TRIM_THRESHOLD_` | `131072` | Encourage allocator memory trimming |

### Worker arguments

| Argument | Default | Description |
|---|---|---|
| `--keys` | `http_server,dht_crawler` | Comma-separated worker keys |
| `--all` | off | Run all built-in workers (`http_server`, `dht_crawler`) |
| `--database-url` | `DATABASE_URL` or local default | PostgreSQL connection string |
| `--http-listen` | `:3333` | Core HTTP listen address |
| `--base-path` | empty | URL base path prefix |
| `--api-token` | `API_TOKEN` or empty | Optional static API token |
| `--dht-listen` | `0.0.0.0:3334` | DHT UDP listen address |
| `--scaling-factor` | `10` | Crawler concurrency scaling factor |
| `--allow-ipv6` | off | Enable IPv6 nodes/peers |
| `--bootstrap` | built-in list | Comma-separated bootstrap nodes overriding defaults |

### Phase 6 passive recovery observations

The benchmark flag `--observe-recovery` enables `CrawlerConfig.observe_recovery` (off by default). The probe samples about 1 in 1,024 hashes, retaining up to 32,768. It counts blocks at least 300 seconds after first failure without issuing extra requests. The JSONL header and final JSON record the flag. See `crawl_stats.recovery_*` for counters.

Use a fresh output directory on an idle bench-host.

```bash
TOKIO_WORKER_THREADS=1 dhtrawl-bench crawl --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --observe-recovery --duration-secs 86400 --report-interval-secs 60 --windows-jsonl 24h.jsonl --json > 24h.summary.json
```

[Configuration and results](./data/phase6.json) · [Benchmark](./benchmark.en.md)

## Build from Source

Prerequisites: Rust stable, Bun, and optionally Docker or PostgreSQL for local runs.

```bash
# 1) Build core binaries
cargo build --release --bins

# 2) Build standalone Web UI (separate repository https://github.com/dhtrawl/dhtrawl-web)
# cd dhtrawl-web && bun install --frozen-lockfile && bun run build
```

Artifacts:

- `target/release/dhtrawl`: core binary (crawler + raw store + REST API);
- `target/release/dhtrawl-bench`: crawler algorithm benchmark and observation CLI.

Run core directly:

```bash
cargo run --release -- worker run --all \
  --database-url "postgres://<user>:<password>@localhost:5432/bitmagnet?sslmode=disable"
```

Run tests:

```bash
cargo test --lib
cargo test
```

## Database and External Consumers

External services and scrapers can consume data via the core HTTP API (with optional `API_TOKEN` auth) or use a read-only PostgreSQL role directly against the core database, preferably reading versioned views `v_torrents_v1` and `v_torrent_files_v1`, and pulling incrementally with `(created_at, info_hash)` / `(updated_at, info_hash)` cursors. See the [Database Contract](./contracts/database.en.md) for schema, grant SQL, and consumer constraints.

## LPK (LazyCat)

```bash
lzc-cli project release -f lzc-build.yml -o dist-lpk/application.lpk
lzc-cli lpk install dist-lpk/application.lpk --apk n
```

LPK uses [`lzc-manifest.yml`](../lzc-manifest.yml) and [`package.yml`](../package.yml):

- Services are split into `web`, `core`, and `postgres`;
- `web` is the unified application entry, preserving the single domain and OIDC callback path;
- Data persists in `/lzcapp/var/postgres`;
- External extension services connect independently via the core HTTP API or read-only database access.

## API and Endpoints

| Path | Description |
|---|---|
| `/` | Standalone static Web UI (served by `web`) |
| `/healthz` | Health check (proxied by `web` to core) |
| `/status` | Deployment-compatible status summary |
| `/metrics` | Prometheus text metrics |
| `/api/v1/*` | Core REST API (see [openapi.v1.yaml](./contracts/openapi.v1.yaml)) |
| `/auth/oidc/login`, `/auth/oidc/callback` | OIDC login and callback |
| `/auth/providers` | Auth provider capability discovery |

Health check command:

```bash
dhtrawl healthcheck
```

More:

- [Contracts](./contracts/architecture.en.md)
- [Performance testing](./benchmark.en.md)
- [Optimization history](./optimization-history.en.md)
- [Contributing](../CONTRIBUTING.md)
