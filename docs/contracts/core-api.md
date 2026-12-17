# dhtrawl Core API 契约

[简体中文](./core-api.md) | [English](./core-api.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Machine-readable spec:** [openapi.v1.yaml](./openapi.v1.yaml)

本文定义 `dhtrawl-core` 对外 HTTP API 的稳定契约。所有对外接口以 REST `/api/v1` 为主；机器可读定义以 OpenAPI v1 为准。实现细节不得与该契约冲突。

## 1. 基础约定

- API 基础路径：`/api/v1`；运维接口 `/healthz`、`/status`、`/metrics` 不带版本前缀，保持部署兼容。
- 默认入口：由 `dhtrawl-web` 统一反代到 `dhtrawl-core`；对外保持单域名/单端口。
- 内容类型：除 `/metrics` 外，请求和响应均为 `application/json`（OIDC 重定向除外）。
- 字符编码：UTF-8；时间使用 RFC 3339 / ISO 8601 UTC 字符串。
- info_hash 在 API 响应中统一使用 40 位小写十六进制字符串。
- 分页参数 `limit` 上限 500，默认 100；`offset` 默认 0。
- 所有列表查询 MUST 使用分页和索引，MUST NOT 返回无界结果。

## 2. 认证与授权

### 2.1 认证方式

Core 支持：

1. **Bearer token**：`Authorization: Bearer <token>`；通过 `POST /api/v1/auth/login` 或 `setup-initial-admin` 获取；
2. **同源 Cookie**：OIDC 登录回调和本地登录可设置 `HttpOnly`、`SameSite=Lax`、`Secure` 会话 Cookie（默认名 `bm_session`）；同源网关部署下浏览器自动携带；
3. **OIDC**：`GET /auth/oidc/login` 发起跳转；`GET /auth/oidc/callback` 完成登录并跳回前端；
4. **认证关闭**：部署未启用认证时，所有接口按匿名/管理员默认权限访问；由部署显式配置。

### 2.2 访问规则

- `GET /healthz`：始终允许匿名访问（健康检查）。
- `GET /status`：默认允许匿名访问，仅返回版本、健康状态和总数等非敏感信息。
- `GET /metrics`：默认要求管理员/已认证访问；内网部署可限制为内部网络访问。
- `/api/v1/*`：认证启用时 MUST 要求有效会话；认证关闭时按部署默认权限放行。
- `GET /auth/providers`：公开返回认证提供方能力（用于登录页）。
- `GET /auth/oidc/login`、`GET /auth/oidc/callback`：按 OIDC 流程公开访问。
- 所有授权失败返回 `401 Unauthorized`（未认证）或 `403 Forbidden`（已认证权限不足）。

### 2.3 CORS / Origin

- 同源反向代理是默认部署方式，不需要跨域 Cookie。
- 独立域名前端/插件访问时，core MUST 通过配置项（如 `CORS_ALLOWED_ORIGINS`）配置**精确 Origin 白名单**，处理 `OPTIONS` 预检，并返回：
  - `Access-Control-Allow-Origin: <allowed-origin>`（不得使用 `*` 配合凭据）；
  - `Access-Control-Allow-Headers: Authorization, Content-Type`；
  - `Vary: Origin`。
- 未列入白名单的 Origin MUST 拒绝（403）。

## 3. 通用响应与错误

错误响应格式：

```json
{
  "error": {
    "code": "invalid_request",
    "message": "Human readable message",
    "details": {}
  }
}
```

- `code` 为稳定机器可读字符串；
- HTTP 状态码使用：`200`、`201`、`204`、`400`、`401`、`403`、`404`、`409`、`422`、`429`、`500`、`503`；
- 不得在错误中泄露内部密钥、数据库连接串或 OIDC secret。

## 4. 运维与爬虫接口

### 4.1 `GET /healthz`

返回：

```json
{ "status": "ok" }
```

数据库不可用时返回 `503` 或 `{ "status": "degraded" }`（由实现定义，但 MUST 让健康检查能区分）。

### 4.2 `GET /status`

部署兼容接口，返回核心版本、健康状态、种子总数等摘要：

- `version`：core 版本；
- `status`：`ok` / `degraded`；
- `health.status`：`up` / `down`；
- `torrents`：`torrents` 行数估计或精确计数；
- `torrentsUpdatedAt`：可选，最近统计时间。

### 4.3 `GET /metrics`

- 返回 Prometheus 文本格式指标，`Content-Type: text/plain; version=0.0.4`；
- 至少包含爬虫核心计数器、进程 RSS/CPU、torrents/files 数量等；
- 指标名称稳定；新增指标不得改变旧指标含义。

### 4.4 `GET /api/v1/crawler/stats`

返回当前爬虫观测快照：

```json
{
  "timestamp": "2026-12-17T12:00:00Z",
  "counters": { "sample_ok": 0, "get_peers_ok": 0 },
  "ktableNodes": 0,
  "ktableHashes": 0
}
```

- `counters` 字段语义 MUST 符合 [爬虫核心契约](./crawler-core.md) 的指标契约；
- 不暴露未脱敏配置或密钥。

### 4.5 `GET /api/v1/crawler/config`

只读返回非敏感运行配置子集（如 `scalingFactor`、`allowIpv6`、`dhtListen`、超时参数等）。v1 不提供运行时修改爬虫算法参数的 HTTP 接口；参数调整通过部署配置/重启完成。

## 5. 种子搜索与详情接口

Core 只返回**原始爬虫数据**；响应中 MUST NOT 包含内容分类、刮削、海报、简介、评分、外链、合集等字段。

### 5.1 `GET /api/v1/torrents`

查询参数：

| 参数 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `q` | string | 空 | 按 `name` 或 `torrent_files.path` 匹配的查询文本 |
| `limit` | integer | 100 | 1–500 |
| `offset` | integer | 0 | 分页偏移 |
| `order` | enum | `created_at` | `created_at`、`updated_at`、`size`、`seeders`、`leechers` |
| `desc` | boolean | true | 是否降序 |

响应 `TorrentList`：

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

约束：

- `seeders`/`leechers` 未知时为 `null`；
- `sources` 最多聚合来源统计，不包含分类；
- 搜索查询 MUST 限制超时，避免阻塞爬虫写入。

### 5.2 `GET /api/v1/torrents/{infoHash}`

路径参数 `infoHash` 为 40 位十六进制字符串；非法格式返回 `400`，不存在返回 `404`。

响应 `TorrentDetail` 在列表项字段基础上增加：

- `files`：文件数组，元素包含 `index`、`path`、`extension`、`size`、`createdAt`、`updatedAt`；
- `piecesAvailable`：是否保存了 pieces（boolean），不默认返回 pieces 二进制内容。

## 6. 插件发现接口

### 6.1 `GET /api/v1/plugins`

返回由 `PLUGINS_DIR` 清单发现的可选插件列表：

```json
{
  "plugins": [
    {
      "id": "tmdb",
      "name": "TMDB Scraper",
      "version": "0.1.0",
      "apiVersion": 1,
      "routePrefix": "/plugins/tmdb",
      "healthPath": "/healthz",
      "capabilities": ["scrape"],
      "enabled": true,
      "health": "unknown"
    }
  ]
}
```

- 插件进程生命周期由编排器管理，core 只做清单发现；清单在每次请求时重新扫描以支持热加载；
- `health` 可为 `unknown`/`healthy`/`unhealthy`，core 不阻塞在该检查上。

## 7. 认证接口

- `GET /auth/providers` → `{ authEnabled, oidcEnabled, localEnabled }`；
- `GET /auth/oidc/login` → `302` 跳转到 OIDC 提供方；
- `GET /auth/oidc/callback?code=&state=` → 完成 OIDC 登录，设置会话 Cookie/重定向前端；错误时返回 `400/401`；
- `POST /api/v1/auth/setup-initial-admin` → `{ username, password }` → `{ token, user }`（仅首次初始化）；
- `POST /api/v1/auth/login` → `{ username, password }` → `{ token, user }`；
- `GET /api/v1/auth/me` → 当前会话状态（`authenticated`、`username`、`role`、`authMethod`）；
- `POST /api/v1/auth/logout` → `204` 并清除 Cookie/会话。

本地登录返回的 `token` 为 Bearer token，前端可存于 localStorage；OIDC 登录依赖同源 Cookie，跨域独立部署时需要网关或后续 token handoff 方案。

## 8. 版本与兼容

- `/api/v1` 内向后兼容：只新增可选字段，不删除/重命名字段，不改变字段含义；
- 响应中新增字段时，客户端 MUST 忽略未知字段；
- 破坏性变更 MUST 引入 `/api/v2` 并在本契约中记录迁移说明；
- `openapi.v1.yaml` 是机器可读契约源；文档与 YAML 不一致时 MUST 同步修正。
