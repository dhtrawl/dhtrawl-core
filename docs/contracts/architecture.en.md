# dhtrawl Architecture Contract

[简体中文](./architecture.md) | [English](./architecture.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** the `dhtrawl` repository, core service, web UI, database schema, and external plugins.

This document defines the long-term architectural boundaries of `dhtrawl`. All subsequent implementations, database migrations, APIs, plugins, and frontend changes MUST comply with this contract. Breaking changes MUST update this contract and bump its version first.

## 1. Goals and Non-goals

### 1.1 Goals

- Provide a **high-performance Rust DHT crawler core** responsible for DHT discovery, BEP 9 metadata fetching, deduplication, node maintenance, and raw torrent data persistence.
- Keep core service (`dhtrawl-core`) capabilities for basic search/detail queries, authentication, status, and metrics.
- Keep the core database limited to **raw crawler-produced data** that other services consume directly in read-only mode.
- Serve the frontend (`dhtrawl-web`) as an independent static SPA, not embedded in the core binary.
- Extend scraping-site adapters and peripheral business APIs as **out-of-process plugins** that can be enabled, upgraded, and resource-limited independently.

### 1.2 Non-goals

- The core MUST NOT contain a content classifier or external-site scraping (TMDB, TVDB, ThePornDB, etc.).
- The core MUST NOT contain RSS, Prowlarr, BitTorrent client push, saved searches, tags, import batches, or other peripheral business features.
- The core MUST NOT load plugin code into its own process and MUST NOT require plugins to use the same language as the core.
- The core database MUST NOT store scraping results; plugins MUST use their own database, schema, or storage.

## 2. Components and Responsibilities

| Component | Responsibilities | Write Access |
|---|---|---|
| `dhtrawl-core` | DHT crawler algorithm, dedup, BEP 9 metadata fetching, raw data persistence, basic search/detail/auth/status APIs | Writes raw tables such as `torrents` |
| `postgres` | Stores core raw data and core auth state | Core writes; consumers read-only |
| `dhtrawl-web` | Static SPA and unified gateway entry; proxies `/api/v1`, `/auth`, `/metrics` etc. to core | No direct database access |
| `dhtrawl-plugin-*` | Optional plugins: scraping-site adapters, Torznab, RSS/Prowlarr, external integrations, etc. | Reads core DB read-only; writes own storage |
| `dhtrawl-bench` | Protocol/algorithm microbenchmarks and real-DHT crawl benchmarks | Never writes the production database |

## 3. Data Flow and Boundaries

```text
DHT network
  │
  ▼
dhtrawl-core: DHT crawler core (protocol + dhtcrawler)
  │  DiscoveredTorrent / bounded mpsc channel
  ▼
dhtrawl-core: raw storage writer
  │  PostgreSQL
  ▼
PostgreSQL raw schema / versioned views
  │  read-only role
  ├──────────────► dhtrawl-core search/query API
  ├──────────────► dhtrawl-plugin-* (scraping / peripheral API)
  └──────────────► other read-only consumers
                         │
                         ▼
                    dhtrawl-web / external clients
```

### 3.1 Mandatory Boundaries

- The crawler algorithm core MUST NOT depend on `sqlx`, `axum`, the classifier, or plugin code.
- Crawler output MUST be delivered to the persistence layer via a bounded `DiscoveredTorrent` event stream. Persistence issues MUST be solved with backpressure or batching and MUST NOT reach into crawler algorithm internals.
- The crawler hot path MUST NOT make network HTTP calls per info_hash or issue per-row database queries; in-memory dedup MUST remain low-latency on the hot path.
- Search queries MUST use read-only dedicated connection resources and timeout limits and MUST NOT enter the crawler hot loop.
- Plugins MUST run as separate processes/containers. Plugin crashes, timeouts, or rate limits MUST NOT block or terminate the core crawler.
- Plugins MUST use a read-only database role for the core database and **MUST NOT** write core raw tables.
- Browser frontends MUST NOT connect directly to PostgreSQL; they access data through the core API or controlled API plugins.

## 4. Performance and Long-Run Invariants

- Deployment MUST allow running only `dhtrawl-core` + `postgres` for pure crawler capability without frontend or plugins.
- The pure-crawl algorithm benchmark of `dhtrawl-core` MUST be runnable independently without database, HTTP, or plugins.
- The core write path MUST only write raw crawler data; it MUST NOT write classification, scraping, queue, or import-batch tables.
- Heavy consumer/plugin queries MUST be isolated through indexes, pagination, timeouts, or a read replica to avoid hurting primary-database writes and long-running crawler stability.
- The core MUST expose sufficient counters (sampling, node pool, get_peers, metadata, queue drops, node eviction, etc.) for algorithm optimization validation.

## 5. Deployment Compatibility

To preserve the existing deployment experience, the baseline deployment of `dhtrawl` MUST satisfy:

- Externally there is still one application domain and one HTTP entry (default TCP `3333`);
- The DHT UDP entry remains `3334/udp`;
- The OIDC callback path remains configurable, defaulting to `/auth/oidc/callback`;
- The PostgreSQL volume/data directory remains compatible so existing databases can migrate in place;
- `dhtrawl-web` is the unified entry, reverse-proxying API/auth requests to `dhtrawl-core` and serving the static SPA;
- Plugins are optional services; the base deployment still starts and serves normally without any plugin.

Target deployment shape:

```text
dhtrawl-web (public entry + gateway)
  ├─ static SPA
  ├─ /api/v1/*, /auth/*, /metrics, /healthz -> dhtrawl-core
  └─ /plugins/{id}/* -> optional plugin service
dhtrawl-core (internal HTTP + UDP 3334)
postgres
optional: dhtrawl-plugin-*
```

## 6. Contract Management and Versioning

- All external contracts (database views/tables, HTTP API, plugin manifest/interface) MUST carry a version or compatibility statement.
- Incompatible changes MUST bump the contract version and be recorded in both Chinese and English docs.
- Any performance optimization validated on `bench-host` MUST follow repository `AGENTS.md`: real runs only, no concurrent long runs, results written to bilingual benchmark/optimization docs, and no fabricated or extrapolated data.
- If the implementation conflicts with this contract, fix the implementation or explicitly update the contract; the implementation MUST NOT silently deviate.

## 7. Related Contracts

- [Crawler Core Contract](./crawler-core.en.md)
- [Database Contract](./database.en.md)
- [Core API Contract](./core-api.en.md)
- [Plugin Contract](./plugin.en.md)
- [OpenAPI v1](./openapi.v1.yaml)
- [Plugin Manifest JSON Schema](./plugin-manifest.schema.json)
