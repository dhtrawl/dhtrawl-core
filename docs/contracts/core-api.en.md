# dhtrawl Core API Contract

[简体中文](./core-api.md) | [English](./core-api.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Machine-readable spec:** [openapi.v1.yaml](./openapi.v1.yaml)

This document defines the stable HTTP API contract of `dhtrawl-core`. External APIs are primarily REST `/api/v1`; the OpenAPI v1 file is the machine-readable source of truth. Implementations MUST NOT conflict with this contract.

## 1. Conventions

- API base path: `/api/v1`; operational endpoints `/healthz`, `/status`, `/metrics` are unversioned for deployment compatibility.
- Default entry: `dhtrawl-web` reverse-proxies to `dhtrawl-core`; externally there remains one domain/port.
- Content type: JSON (`application/json`) for requests/responses except `/metrics` (and OIDC redirects).
- Encoding: UTF-8; timestamps use RFC 3339 / ISO 8601 UTC strings.
- info_hash in API responses is always a 40-character lowercase hex string.
- Pagination: `limit` max 500, default 100; `offset` default 0.
- All list queries MUST be paginated and indexed and MUST NOT return unbounded results.

## 2. Authentication and Authorization

### 2.1 Authentication Methods

Core supports:

1. **Bearer token**: `Authorization: Bearer <token>`, supporting two forms:
   - Session JWT obtained from `POST /api/v1/auth/login` or `setup-initial-admin`;
   - Static API token configured via `API_TOKEN` / `--api-token` for external services and scripts calling the core HTTP API directly (admin role, `authMethod: "api_token"`);
2. **Same-origin cookie**: OIDC callback and local login may set an `HttpOnly`, `SameSite=Lax`, `Secure` session cookie (default name `bm_session`); automatically sent by browsers in same-origin gateway deployments;
3. **OIDC**: `GET /auth/oidc/login` starts the redirect; `GET /auth/oidc/callback` completes login and redirects back to the frontend;
4. **Auth disabled**: when local auth, OIDC, and `API_TOKEN` are all disabled/unset, endpoints use anonymous/default-admin permissions explicitly configured by deployment.

### 2.2 Access Rules

- `GET /healthz`: always anonymous (health checks).
- `GET /status`: anonymous by default, returning only version, health, and non-sensitive totals.
- `GET /metrics`: admin/authenticated by default; internal-deployment may restrict to the internal network.
- `/api/v1/*`: MUST require a valid session when auth is enabled; when disabled, follow deployment defaults.
- `GET /auth/providers`: public capability discovery for the login page.
- `GET /auth/oidc/login` and `GET /auth/oidc/callback`: public OIDC flow endpoints.
- Authorization failures return `401 Unauthorized` (unauthenticated) or `403 Forbidden` (insufficient role).

### 2.3 CORS / Origin

- Same-origin reverse proxy is the default deployment and needs no cross-origin cookies.
- For standalone-domain frontends/plugins, core MUST configure an **exact Origin allowlist** (e.g. `CORS_ALLOWED_ORIGINS`), handle `OPTIONS` preflight, and return:
  - `Access-Control-Allow-Origin: <allowed-origin>` (never `*` with credentials);
  - `Access-Control-Allow-Headers: Authorization, Content-Type`;
  - `Vary: Origin`.
- Origins outside the allowlist MUST be rejected (403).

## 3. Responses and Errors

Error response format:

```json
{
  "error": {
    "code": "invalid_request",
    "message": "Human readable message",
    "details": {}
  }
}
```

- `code` is a stable machine-readable string;
- HTTP status codes: `200`, `201`, `204`, `400`, `401`, `403`, `404`, `409`, `422`, `429`, `500`, `503`;
- Errors MUST NOT leak internal secrets, database URLs, or OIDC secrets.

## 4. Operational and Crawler Endpoints

### 4.1 `GET /healthz`

Returns:

```json
{ "status": "ok" }
```

When the database is unavailable it returns `503` or `{ "status": "degraded" }` (implementation-defined, but health checks MUST be able to distinguish).

### 4.2 `GET /status`

Deployment-compatibility endpoint returning core version, health, and torrent totals:

- `version`: core version;
- `status`: `ok` / `degraded`;
- `health.status`: `up` / `down`;
- `torrents`: estimate or exact count of `torrents` rows;
- `torrentsUpdatedAt`: optional, last statistics time.

### 4.3 `GET /metrics`

- Returns Prometheus text format with `Content-Type: text/plain; version=0.0.4`;
- Includes at least crawler counters, process RSS/CPU, and torrent/files counts;
- Metric names are stable; new metrics MUST NOT change the meaning of old metrics.

### 4.4 `GET /api/v1/crawler/stats`

Returns the current crawler observation snapshot:

```json
{
  "timestamp": "2026-12-17T12:00:00Z",
  "counters": { "sample_ok": 0, "get_peers_ok": 0 },
  "ktableNodes": 0,
  "ktableHashes": 0
}
```

- `counters` semantics MUST follow the metrics contract in the [Crawler Core Contract](./crawler-core.en.md);
- Sensitive configuration and secrets MUST NOT be exposed.

### 4.5 `GET /api/v1/crawler/config`

Read-only subset of non-sensitive runtime configuration (e.g. `scalingFactor`, `allowIpv6`, `dhtListen`, timeout parameters). v1 provides no HTTP endpoint to mutate crawler algorithm parameters at runtime; configuration changes happen via deployment config/restart.

The boolean `startPaused` records the startup option. Its default is false. Read `GET /api/v1/crawler/status` for the current state. With `--start-paused` or `DHTRAWL_START_PAUSED=true`, the worker binds UDP sockets and serves HTTP. Crawling begins after `POST /api/v1/crawler/resume`. Pausing keeps bound ports, queues and routing state, cancels active metadata connections and pending DHT requests, and suppresses UDP replies. Work already in flight may be discarded. Only stop releases the ports.

## 5. Runtime control / 运行控制

This section defines crawler process lifecycle controls. These `/api/v1/*` endpoints use the instance's existing Bearer or cookie authentication unless deployment explicitly disables authentication. Examples use placeholders and contain no real token.

### 5.1 States and transitions

The crawler follows these transitions:

```text
running  -> pausing  -> paused
paused   -> resuming -> running
running  -> stopping -> stopped
paused   -> stopping -> stopped
```

- `pausing`, `resuming`, and `stopping` are transitional states. Operations should confirm the final state through the status endpoint.
- `pause` is a soft pause. It retains the process and runtime context, pauses new crawl work, and then reaches `paused`.
- `stop` is a graceful stop. The request returns `stopping` immediately. The service reaches `stopped` only after workers, the DHT server, and output persistence have drained. Once `stopped`, the instance must be started again before crawling can resume.

### 5.2 `GET /api/v1/crawler/status`

Returns the current lifecycle status:

```json
{
  "state": "running",
  "reason": "started",
  "started_at": "2026-12-22T08:00:00Z",
  "paused_at": null,
  "stopped_at": null,
  "inflight": 12,
  "queue": 48
}
```

Fields are `state` for the current state, `reason` for the latest state reason, `started_at`, `paused_at`, and `stopped_at` for RFC 3339 UTC timestamps (`null` when not yet applicable), `inflight` for active work, and `queue` for queued work.

Live `inflight` totals non-nested active work. The legacy `queue` object retains the remaining-slot fields `get_peers_available`, `metadata_available` and `discovered_available`. Status and stats additionally expose `observation` with actual queue occupancy, stage in-flight counts, cumulative stage events by address family, cumulative sample application-latency histograms by family, fixed node buckets, bounded anonymous individual-node samples and bounded metadata hash-source labels (including ambiguous/unknown). Labels represent sample request target families in the retained episode. See [Observability math](../observability-math.en.md) for field semantics and time boundaries.

```bash
curl -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/status
```

### 5.3 `POST /api/v1/crawler/pause`

Requests a soft pause. Repeated calls and calls while `pausing` or `paused` are idempotent. They create no additional operation and return or preserve the `pausing`/`paused` state.

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/pause
```

### 5.4 `POST /api/v1/crawler/resume`

Resumes crawling from `paused`. Repeated calls and calls while `resuming` or `running` are idempotent. They return or preserve the `resuming`/`running` state.

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/resume
```

### 5.5 `POST /api/v1/crawler/stop`

Requests a graceful stop. The first request returns `stopping`, and subsequent requests return the current state. The HTTP API remains available for status polling during and after the stop. Status reaches `stopped` after crawler tasks exit, DHT UDP ports are released, peer TCP connections are closed, and queued results are persisted. Restart the worker process to crawl again. SIGINT and SIGTERM shut down the worker process, including its HTTP service.

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/stop
```

### 5.6 Operations sequence and verification checklist

Use this sequence for operations:

1. Call `GET /api/v1/crawler/status` and record the current `state`, counters, and timestamps.
2. To release resources temporarily, call `POST /pause`, poll status until `paused`, and confirm that the process remains present.
3. To resume, call `POST /resume`, poll until `running`, and confirm that `inflight` or `queue` resumes as expected.
4. To take the instance offline, call `POST /stop`, record the returned `stopping`, and continue polling status.
5. Finish only after `state` is `stopped` and `stopped_at` is set. The instance must then be started again before crawling resumes.

Verification checklist:

- [ ] Each request uses the instance's existing Bearer or cookie authentication.
- [ ] Transitional states were observed and were not treated as final states.
- [ ] After pause, the process remains present and eventually reaches `paused`.
- [ ] After stop, workers, the DHT server, and output persistence have drained, and the final state is `stopped`.
- [ ] `reason`, timestamps, `inflight`, and `queue` were checked.

## 6. Torrent Search and Detail Endpoints

Core returns **raw crawler data only**; responses MUST NOT contain content classification, scraping, poster, overview, rating, external link, collection, or similar fields.

### 6.1 `GET /api/v1/torrents`

Query parameters:

| Parameter | Type | Default | Description |
|---|---|---|---|
| `q` | string | empty | Text matched against `name` or `torrent_files.path` |
| `limit` | integer | 100 | 1–500 |
| `offset` | integer | 0 | Pagination offset |
| `order` | enum | `created_at` | `created_at`, `updated_at`, `size`, `seeders`, `leechers` |
| `desc` | boolean | true | Descending order |

Response `TorrentList`:

```json
{
  "items": [
    {
      "infoHash": "0123456789abcdef0123456789abcdef01234567",
      "name": "example.mkv",
      "size": 123456789,
      "private": false,
      "filesStatus": "single",
      "filesCount": null,
      "extension": "mkv",
      "createdAt": "2026-12-17T12:00:00Z",
      "updatedAt": "2026-12-17T12:00:00Z",
      "seeders": 12,
      "leechers": 3,
      "sources": [
        { "key": "dht", "name": "DHT", "seeders": 12, "leechers": 3 }
      ]
    }
  ],
  "totalCount": 1,
  "hasNextPage": false
}
```

Constraints:

- `seeders`/`leechers` are `null` when unknown;
- `sources` aggregates source stats only and contains no classification;
- Search queries MUST enforce timeouts to avoid blocking crawler writes.

### 6.2 `GET /api/v1/torrents/{infoHash}`

Path parameter `infoHash` is a 40-character hex string; invalid format returns `400`, unknown hash returns `404`.

Response `TorrentDetail` adds to the list item fields:

- `files`: array of `{ index, path, extension, size, createdAt, updatedAt }`;
- `piecesAvailable`: whether pieces were saved (boolean); binary pieces are not returned by default.

## 7. Auth Endpoints

- `GET /auth/providers` → `{ authEnabled, oidcEnabled, localEnabled, apiTokenEnabled }`;
- `GET /auth/oidc/login` → `302` redirect to the OIDC provider;
- `GET /auth/oidc/callback?code=&state=` → completes OIDC login, sets session cookie/redirects to frontend; errors return `400/401`;
- `POST /api/v1/auth/setup-initial-admin` → `{ username, password }` → `{ token, user }` (first-time setup only);
- `POST /api/v1/auth/login` → `{ username, password }` → `{ token, user }`;
- `GET /api/v1/auth/me` → current session status (`authenticated`, `username`, `role`, `authMethod`);
- `POST /api/v1/auth/logout` → `204`, clears cookie/session.

The `token` returned by local login is a Bearer token and may be stored in localStorage by the frontend. A configured static `API_TOKEN` is also accepted via `Authorization: Bearer <token>` for external services and scripts. OIDC login depends on same-origin cookies; cross-origin standalone deployments require a gateway or a future token-handoff flow.

## 8. Versioning and Compatibility

- Within `/api/v1`, changes are backward compatible: only optional fields may be added; fields MUST NOT be removed/renamed or have their meaning changed;
- Clients MUST ignore unknown response fields;
- Breaking changes MUST introduce `/api/v2` and document migration in this contract;
- `openapi.v1.yaml` is the machine-readable contract source; docs and YAML MUST be kept in sync.
