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

1. **Bearer token**：`Authorization: Bearer <token>`；支持两种形式：
   - 会话 JWT：通过 `POST /api/v1/auth/login` 或 `setup-initial-admin` 获取；
   - 静态 API Token：通过环境变量 `API_TOKEN` 或 `--api-token` 配置，适用于外部服务/脚本直接调用核心 HTTP API（具备管理员权限，`authMethod` 为 `api_token`）；
2. **同源 Cookie**：OIDC 登录回调和本地登录可设置 `HttpOnly`、`SameSite=Lax`、`Secure` 会话 Cookie（默认名 `bm_session`）；同源网关部署下浏览器自动携带；
3. **OIDC**：`GET /auth/oidc/login` 发起跳转；`GET /auth/oidc/callback` 完成登录并跳回前端；
4. **认证关闭**：部署未启用本地认证、OIDC 且未配置 `API_TOKEN` 时，所有接口按匿名/管理员默认权限访问；由部署显式配置。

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

布尔字段 `startPaused` 记录启动选项，默认值为 false。当前状态见 `GET /api/v1/crawler/status`。启用 `--start-paused` 或 `DHTRAWL_START_PAUSED=true` 后，worker 绑定 UDP 端口并提供 HTTP 服务，收到 `POST /api/v1/crawler/resume` 后开始抓取。暂停时保留端口、队列和路由状态，取消活动的元数据连接和待处理 DHT 请求，停止 UDP 回复。已在执行的任务可能被丢弃。只有停止才释放端口。

## 5. 运行控制 / Runtime control

本节定义爬虫进程的生命周期控制接口。除部署明确关闭认证的情况外，这些 `/api/v1/*` 接口沿用实例已有的 Bearer 或 Cookie 认证。示例使用占位符，不包含真实 token。

### 5.1 状态与状态转换

爬虫状态按以下路径转换：

```text
running  -> pausing  -> paused
paused   -> resuming -> running
running  -> stopping -> stopped
paused   -> stopping -> stopped
```

- `pausing`、`resuming`、`stopping` 是过渡状态，运维程序应通过 status 接口确认最终状态。
- `pause` 是软暂停。它保留进程和运行上下文，暂停新的爬取工作，完成后进入 `paused`。
- `stop` 是优雅停止。请求立即返回 `stopping`，服务会等待 worker、DHT server 和输出持久化排空完成后进入 `stopped`。进入 `stopped` 后必须重新启动实例才能恢复爬取。

### 5.2 `GET /api/v1/crawler/status`

返回当前生命周期状态：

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

字段说明：`state` 为当前状态，`reason` 为最近一次状态原因，`started_at`、`paused_at`、`stopped_at` 为 RFC 3339 UTC 时间戳（尚未发生时为 `null`），`inflight` 为正在处理的工作数，`queue` 为等待处理的工作数。

实时 `inflight` 为互不嵌套的活跃工作总数。兼容 `queue` 对象保留 `get_peers_available`、`metadata_available`、`discovered_available` 剩余槽位字段。新增 `observation` 对象同时出现在 status 和 stats API，包括实际队列占用、分阶段 in-flight、按地址族分类的累计阶段计数、分地址族 sample 应用层延迟直方图摘要、固定节点桶、有界匿名单节点样本及有界 metadata hash 来源标签（含 ambiguous/unknown）。来源标签只能表示留存期内 sample 请求目标族。字段及时间边界见 [可观测性数学定义](../observability-math.md)。

```bash
curl -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/status
```

### 5.3 `POST /api/v1/crawler/pause`

请求软暂停。重复调用以及在 `pausing` 或 `paused` 状态调用均幂等，不会创建额外操作，响应保持或反映 `pausing`/`paused` 状态。

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/pause
```

### 5.4 `POST /api/v1/crawler/resume`

从 `paused` 恢复爬取。重复调用以及在 `resuming` 或 `running` 状态调用均幂等，响应保持或反映 `resuming`/`running` 状态。

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/resume
```

### 5.5 `POST /api/v1/crawler/stop`

请求优雅停止。重复调用以及在 `stopping` 或 `stopped` 状态调用均幂等。请求接受后返回当前状态 `stopping`，不会把排空尚未完成误报为 `stopped`。只有 worker、DHT server 和输出持久化全部排空完成后，status 才返回 `stopped`。 停止过程中和停止后，HTTP 服务继续提供状态查询。确认 `stopped` 时，DHT 已释放 UDP 端口，爬虫已关闭对等端 TCP 连接，已产出的结果也已持久化。通过重启 worker 重新开始爬取。SIGINT 或 SIGTERM 会关闭整个 worker 进程，包括 HTTP 服务。

```bash
curl -X POST -H 'Authorization: Bearer <token>' \
  https://example.invalid/api/v1/crawler/stop
```

### 5.6 运维操作顺序与验证清单

建议按以下顺序操作：

1. 调用 `GET /api/v1/crawler/status`，记录当前 `state`、计数和时间戳。
2. 需要临时让出资源时调用 `POST /pause`，轮询 status 直到 `paused`，确认进程仍在。
3. 恢复时调用 `POST /resume`，轮询直到 `running`，确认 `inflight` 或 `queue` 按预期恢复。
4. 需要下线时调用 `POST /stop`，记录返回的 `stopping`，继续轮询 status。
5. 仅在 `state` 为 `stopped` 且 `stopped_at` 已设置后结束操作；之后必须重新启动实例才能恢复。

验证清单：

- [ ] 每次请求使用实例现有的 Bearer 或 Cookie 认证。
- [ ] 过渡状态已被观察，未把 `pausing`、`resuming` 或 `stopping` 当作最终状态。
- [ ] pause 后进程保留且最终为 `paused`。
- [ ] stop 后已确认 worker、DHT server、输出持久化排空，最终为 `stopped`。
- [ ] 已核对 `reason`、时间戳、`inflight` 和 `queue`。

## 6. 种子搜索与详情接口

Core 只返回**原始爬虫数据**；响应中 MUST NOT 包含内容分类、刮削、海报、简介、评分、外链、合集等字段。

### 6.1 `GET /api/v1/torrents`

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

### 6.2 `GET /api/v1/torrents/{infoHash}`

路径参数 `infoHash` 为 40 位十六进制字符串；非法格式返回 `400`，不存在返回 `404`。

响应 `TorrentDetail` 在列表项字段基础上增加：

- `files`：文件数组，元素包含 `index`、`path`、`extension`、`size`、`createdAt`、`updatedAt`；
- `piecesAvailable`：是否保存了 pieces（boolean），不默认返回 pieces 二进制内容。

## 7. 认证接口

- `GET /auth/providers` → `{ authEnabled, oidcEnabled, localEnabled, apiTokenEnabled }`；
- `GET /auth/oidc/login` → `302` 跳转到 OIDC 提供方；
- `GET /auth/oidc/callback?code=&state=` → 完成 OIDC 登录，设置会话 Cookie/重定向前端；错误时返回 `400/401`；
- `POST /api/v1/auth/setup-initial-admin` → `{ username, password }` → `{ token, user }`（仅首次初始化）；
- `POST /api/v1/auth/login` → `{ username, password }` → `{ token, user }`；
- `GET /api/v1/auth/me` → 当前会话状态（`authenticated`、`username`、`role`、`authMethod`）；
- `POST /api/v1/auth/logout` → `204` 并清除 Cookie/会话。

本地登录返回的 `token` 为 Bearer token，前端可存于 localStorage；静态 `API_TOKEN` 同样通过 `Authorization: Bearer <token>` 传递，供外部服务或运维脚本调用；OIDC 登录依赖同源 Cookie，跨域独立部署时需要网关或后续 token handoff 方案。

## 8. 版本与兼容

- `/api/v1` 内向后兼容：只新增可选字段，不删除/重命名字段，不改变字段含义；
- 响应中新增字段时，客户端 MUST 忽略未知字段；
- 破坏性变更 MUST 引入 `/api/v2` 并在本契约中记录迁移说明；
- `openapi.v1.yaml` 是机器可读契约源；文档与 YAML 不一致时 MUST 同步修正。
