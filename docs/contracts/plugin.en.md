# dhtrawl Plugin Contract

[简体中文](./plugin.md) | [English](./plugin.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Manifest schema:** [plugin-manifest.schema.json](./plugin-manifest.schema.json)

This document defines the manifest, loading, routing, data access, and API conventions for out-of-process `dhtrawl` plugins. Plugins extend scraping-site adapters and peripheral business APIs; they MUST NOT run inside the core crawler process and MUST NOT write the core database.

## 1. Positioning and Principles

- A plugin is an **independent process/container** and may use any language (Python, TypeScript, Go, Rust, etc.).
- Plugins expose their own HTTP API and obtain data through a read-only PostgreSQL role or the core read-only API.
- Plugin results, caches, job state, and auth data MUST be stored in their own database/schema or local storage.
- Plugins MUST NOT modify the core schema and MUST NOT write `torrents`, `torrent_files`, `torrent_pieces`, `torrents_torrent_sources`, `torrent_sources`, or `key_values`.
- Plugin failures, slow responses, rate limits, or crashes MUST NOT block or affect the `dhtrawl-core` crawler or basic search API.

## 2. Manifest Discovery and Lifecycle

### 2.1 Orchestrator-managed

In v1, plugin lifecycle MUST be managed by the deployment orchestrator:

- Docker Compose: one service per plugin;
- LazyCat LPK: one service per plugin;
- Bare metal: systemd or independent process management.

`dhtrawl-core` v1 **does not** spawn, restart, or force-kill plugin processes. An optional supervisor capability may be added later but MUST NOT change the plugin isolation principles.

### 2.2 Manifest directory

Plugin manifests live under `PLUGINS_DIR` (or the conventional `plugins/` directory):

```text
plugins/
  tmdb/
    plugin.json
  torznab/
    plugin.json
```

`dhtrawl-core` rescans manifests on startup, refresh signals, or every `GET /api/v1/plugins` request and returns a read-only list; scan failures log a warning and MUST NOT prevent core startup. Adding/removing/editing `plugin.json` (including `enabled`, version, and capabilities) is therefore **hot-reloadable** without restarting core. Plugin process lifecycle/upgrades remain orchestrator-managed, and gateway route changes from a path to a plugin upstream are applied by gateway reload or orchestrator configuration.

### 2.3 Manifest fields

| Field | Required | Description |
|---|---|---|
| `id` | yes | Lowercase letters/digits/hyphens, globally unique, e.g. `tmdb` |
| `name` | yes | Display name |
| `version` | yes | Plugin version (semantic version format) |
| `apiVersion` | yes | Plugin contract version; fixed to `1` for v1 |
| `routePrefix` | yes | Public route prefix, format `/plugins/<id>` |
| `healthPath` | no | Plugin health check path, default `/healthz` |
| `listen` | no | Internal listen address description (e.g. `0.0.0.0:7001`) for deployment |
| `upstream` | no | Internal HTTP base URL used by core dynamic proxy (e.g. `http://plugin-tmdb:7001`); when set, `/plugins/{id}/*` is hot-reload forwarded by core |
| `capabilities` | yes | Capability labels such as `scrape`, `torznab`, `search-api` |
| `enabled` | no | Whether enabled, default `true` |
| `config` | no | Declared environment/config requirements and whether secret |
| `dataAccess` | no | Declared core views and incremental-read needs |
| `auth` | no | Plugin API auth mode: `gateway` / `service-token` / `none` |
| `description` | no | Functional description |

The manifest MUST conform to `plugin-manifest.schema.json`. Example:

```json
{
  "id": "tmdb",
  "name": "TMDB Scraper",
  "version": "0.1.0",
  "apiVersion": 1,
  "description": "Scrape TMDB metadata for newly discovered torrents",
  "routePrefix": "/plugins/tmdb",
  "healthPath": "/healthz",
  "listen": "0.0.0.0:7001",
  "upstream": "http://plugin-tmdb:7001",
  "capabilities": ["scrape"],
  "enabled": true,
  "config": [
    { "name": "TMDB_API_KEY", "required": true, "secret": true },
    { "name": "CRAWLER_DATABASE_URL", "required": true, "secret": true }
  ],
  "dataAccess": {
    "views": ["v_torrents_v1", "v_torrent_files_v1"],
    "incrementalCursor": true,
    "writesCoreDatabase": false
  },
  "auth": {
    "mode": "gateway"
  }
}
```

## 3. Routing and Gateway

- By default the `dhtrawl-web` gateway forwards `/api/v1/*`, `/auth/*`, `/metrics`, `/healthz`, `/status`, and `/plugins/*` to `dhtrawl-core`;
- On every `/plugins/{id}/*` request, `dhtrawl-core` rescans `plugin.json` and dynamically forwards to the manifest `upstream` (preserving method, subpath, query string, and necessary headers). Editing a manifest, `upstream`, or enabled state is therefore **hot-reloadable** without restarting core or the gateway;
- A gateway may also route selected plugins directly to a static upstream, but that requires gateway reload support; core dynamic forwarding is the default recommendation for hot reload;
- The gateway MUST preserve public Host/Forwarded headers so plugin/core absolute URLs and callback addresses are correct; externally there MUST remain one domain/port.
- Plugins MUST expose a side-effect-free health endpoint (default `/healthz`) returning `200` and JSON `{ "status": "ok" }` or equivalent.
- Plugin ports SHOULD be exposed only on the internal network, never directly to the public internet.

## 4. Data Access Contract

### 4.1 Read-only core database

- Plugins MUST use a read-only PostgreSQL role (such as `bitmagnet_reader`) for the core database;
- Prefer versioned views `v_torrents_v1` and `v_torrent_files_v1` instead of relying on internal tables;
- Incremental consumption SHOULD use the `(created_at, info_hash)` cursor (new torrents) or `(updated_at, info_hash)` cursor (updates), idempotently by `info_hash`;
- Plugin queries MUST set pagination limits and `statement_timeout` and MUST NOT run unindexed full-table scans or large aggregations;
- Heavy search/full-text workloads SHOULD live in the plugin's own database or a read replica to avoid affecting primary writes.

Incremental read example:

```sql
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (created_at, info_hash) > ($1, $2)
ORDER BY created_at ASC, info_hash ASC
LIMIT 100;
```

### 4.2 Plugin-owned storage

- Scraping results, external ID mappings, caches, and job progress MUST be stored in the plugin's own database/schema/directory;
- Plugins MUST NOT require the core to add scraping tables or fields;
- Plugin data APIs are responsible for their own schema versioning and compatibility.

### 4.3 Calling the core API

- Plugins MAY call core read-only API (such as `GET /api/v1/torrents`) as an alternative consumption path;
- Internal calls use a service token/internal network and MUST NOT use a user password;
- Plugins MUST NOT depend on undocumented core internal endpoints.

## 5. Plugin HTTP Contract

- Default response content type is `application/json` (except dedicated protocols such as Torznab);
- Error responses SHOULD match the core format:

```json
{
  "error": {
    "code": "provider_unavailable",
    "message": "Provider temporarily unavailable",
    "details": {}
  }
}
```

- Plugins own their timeouts, retries, rate limits, and caches; these policies MUST NOT occupy core crawler threads.
- When exposing plugin APIs externally, auth modes:
  - `gateway`: the unified gateway validates the core-issued Bearer/Cookie or gateway policy before forwarding to the plugin;
  - `service-token`: the plugin validates a service token/JWT supplied via environment;
  - `none`: internal-network-only or public read-only endpoint; the deployment owns the risk.
- Plugins MUST NOT return database credentials or upstream site API keys to clients or write them to logs.

## 6. Examples

A minimal runnable example lives at [`examples/plugins/hello`](../../examples/plugins/hello): `plugin.json` plus a Python standard-library HTTP server showing `healthPath` and the `/plugins/hello/api/hello` route. Copy it into `PLUGINS_DIR/hello/` and run it as service `plugin-hello` in compose/LPK.

### 6.1 Scraping plugin

```text
plugin-scrape-tmdb
  ├─ read-only v_torrents_v1 cursor by created_at for new torrents
  ├─ call TMDB API (site rate limits/cache/retries managed by the plugin)
  ├─ store results in its own database (e.g. plugin_tmdb)
  └─ expose /plugins/tmdb/api/v1/metadata/{info_hash} and similar result APIs
```

### 6.2 Torznab API plugin

```text
plugin-torznab
  ├─ read-only v_torrents_v1 / v_torrent_files_v1 (or call core search API)
  ├─ emit Torznab RSS/XML
  ├─ no classification fields; basic keyword/raw-field search only
  └─ route /plugins/torznab/api forwarded by the gateway
```

## 7. Versioning, Isolation, and Prohibitions

- If a manifest `apiVersion` is incompatible with core, core MAY mark it incompatible/disabled in `/api/v1/plugins` and log a warning; it MUST NOT affect the crawler.
- Plugin upgrades/rollbacks are performed by the orchestrator; plugins MUST maintain migration compatibility for their own data.
- Prohibited:
  - Loading plugin dynamic libraries or sharing global state inside the core process;
  - Plugins writing the core database;
  - Requiring core to add hard-coded fields/tables for a specific site;
  - Blocking calls into core crawler internals;
  - Leaking secrets/credentials to clients.
