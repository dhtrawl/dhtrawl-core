# dhtrawl 插件契约

[简体中文](./plugin.md) | [English](./plugin.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Manifest schema:** [plugin-manifest.schema.json](./plugin-manifest.schema.json)

本文定义 `dhtrawl` 进程外插件的清单、加载、路由、数据访问和接口约定。插件用于扩展刮削站点适配和外围业务 API，MUST NOT 进入 core 爬虫进程，也 MUST NOT 写核心数据库。

## 1. 定位与原则

- 插件是**独立进程/容器**，语言不限（Python、TypeScript、Go、Rust 等均可）。
- 插件通过 HTTP 提供自己的 API，通过只读 PostgreSQL 角色或 core 只读 API 获取数据。
- 插件自己的结果、缓存、任务状态、认证信息 MUST 存放在自己的数据库/schema 或本地存储。
- 插件 MUST NOT 修改核心库 schema，MUST NOT 写入 `torrents`/`torrent_files`/`torrent_pieces`/`torrents_torrent_sources`/`torrent_sources`/`key_values`。
- 插件故障、慢响应、限流、崩溃 MUST NOT 阻塞或影响 `dhtrawl-core` 爬虫和基础搜索 API。

## 2. 清单发现与生命周期

### 2.1 编排器管理

v1 中插件生命周期 MUST 由部署编排器管理：

- Docker Compose 每个插件一个 service；
- 懒猫 LPK 每个插件一个 service；
- 裸机由 systemd 或独立进程管理。

`dhtrawl-core` v1 **不负责** spawn、重启或强杀插件进程。后续可增加可选的 supervisor 能力，但不得改变插件隔离原则。

### 2.2 清单目录

插件清单放在 `PLUGINS_DIR`（或约定目录 `plugins/`）下：

```text
plugins/
  tmdb/
    plugin.json
  torznab/
    plugin.json
```

`dhtrawl-core` 在启动时、刷新信号或每次处理 `GET /api/v1/plugins` 时重新扫描清单，并返回只读列表；清单扫描失败记录告警但不阻止 core 启动。因此新增/删除/修改 `plugin.json`（包括 `enabled`、版本、capabilities）属于**热加载**，无需重启 core。插件进程本身的启停/升级仍由编排器负责，网关上由静态路径到插件 upstream 的路由变更由网关重载或编排器配置完成。

### 2.3 清单字段

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | 是 | 小写字母/数字/连字符，全局唯一，例如 `tmdb` |
| `name` | 是 | 展示名称 |
| `version` | 是 | 插件版本（语义化版本格式） |
| `apiVersion` | 是 | 插件契约版本，v1 固定为 `1` |
| `routePrefix` | 是 | 对外路由前缀，格式 `/plugins/<id>` |
| `healthPath` | 否 | 插件健康检查路径，默认 `/healthz` |
| `listen` | 否 | 插件内部监听地址描述（如 `0.0.0.0:7001`），供部署参考 |
| `upstream` | 否 | core 动态代理使用的插件内部 HTTP 基址（如 `http://plugin-tmdb:7001`）；配置后 `/plugins/{id}/*` 可由 core 热加载转发 |
| `capabilities` | 是 | 能力标签数组，如 `scrape`、`torznab`、`search-api` |
| `enabled` | 否 | 是否启用，默认 `true` |
| `config` | 否 | 声明所需环境变量/配置项及是否敏感 |
| `dataAccess` | 否 | 声明使用的核心库视图和增量读取需求 |
| `auth` | 否 | 插件 API 认证模式：`gateway` / `service-token` / `none` |
| `description` | 否 | 功能说明 |

清单 MUST 符合 `plugin-manifest.schema.json`。示例：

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

## 3. 路由与网关

- 默认由 `dhtrawl-web` 网关把 `/api/v1/*`、`/auth/*`、`/metrics`、`/healthz`、`/status`、`/plugins/*` 转到 `dhtrawl-core`；
- `dhtrawl-core` 每次收到 `/plugins/{id}/*` 请求时重新扫描 `plugin.json`，按清单 `upstream` 动态转发到插件服务（保留方法、子路径、查询串和必要请求头）。这样修改插件清单、`upstream`、启停状态属于**热加载**，不需要重启 core 或网关；
- 网关也可以对某些插件做静态路径直连，但需要网关自身支持重载；默认推荐走 core 动态转发，便于热加载；
- 网关 MUST 正确保留公开 Host/Forwarded 头，使插件与 core 生成的绝对 URL/回调地址正确；对外 MUST 保持同一域名/端口。
- 插件 MUST 暴露一个无副作用的健康检查端点（默认 `/healthz`），返回 `200` 和 JSON `{ "status": "ok" }` 或等价状态。
- 插件端口默认只在内部网络暴露，不接受公网直连。

## 4. 数据访问契约

### 4.1 只读核心库

- 插件 MUST 使用只读 PostgreSQL 角色（如 `bitmagnet_reader`）访问核心库；
- 推荐只读版本化视图 `v_torrents_v1`、`v_torrent_files_v1`，不要直接依赖内部表；
- 增量消费 SHOULD 使用 `(created_at, info_hash)` 游标（新种子）或 `(updated_at, info_hash)` 游标（更新），并按 `info_hash` 幂等处理；
- 插件查询 MUST 设置分页上限和 `statement_timeout`，不得执行无索引全表扫描或大聚合；
- 重查询/全文搜索建议放到插件自己的数据库或只读副本，避免影响主库写入。

增量读取示例：

```sql
SELECT info_hash_hex, name, size, created_at, updated_at
FROM v_torrents_v1
WHERE (created_at, info_hash) > ($1, $2)
ORDER BY created_at ASC, info_hash ASC
LIMIT 100;
```

### 4.2 插件自有存储

- 刮削结果、外部 ID 映射、缓存、任务进度 MUST 存于插件自己的数据库/ schema/目录；
- 插件不得要求 core 增加刮削相关表或字段；
- 插件数据 API 返回结果时自行负责 schema 版本与兼容。

### 4.3 调用 core API

- 插件可以调用 core 只读 API（如 `GET /api/v1/torrents`）作为另一种消费方式；
- 内部调用使用 service token/内网访问，不得使用用户密码；
- 插件不得依赖 core 内部未写入契约的接口。

## 5. 插件 HTTP 接口约定

- 响应内容类型默认 `application/json`（Torznab 等专用协议除外）；
- 错误响应 SHOULD 使用与 core 一致的格式：

```json
{
  "error": {
    "code": "provider_unavailable",
    "message": "Provider temporarily unavailable",
    "details": {}
  }
}
```

- 插件可为自身 API 设置超时、重试、限流和缓存；这些策略由插件自行负责，不得占用 core 爬虫线程。
- 对外暴露插件 API 时，认证模式：
  - `gateway`：由统一网关校验 core 签发的 Bearer/Cookie 或网关策略，再把请求转发给插件；
  - `service-token`：插件校验环境变量提供的服务 token / JWT；
  - `none`：仅限内部网络或公开只读接口，部署方自行承担风险。
- 插件 MUST NOT 将数据库凭据、上游站点 API key 返回给客户端或写入日志。

## 6. 示例

仓库中的最小可运行示例见 [`examples/plugins/hello`](../../examples/plugins/hello)：`plugin.json` + Python 标准库 HTTP 服务，展示 `healthPath` 和 `/plugins/hello/api/hello` 路由。将它放到 `PLUGINS_DIR/hello/`，并在 compose/LPK 中以服务名 `plugin-hello` 运行即可。

### 6.1 刮削插件

```text
plugin-scrape-tmdb
  ├─ 只读 v_torrents_v1 按 created_at 游标拉取新种子
  ├─ 调 TMDB API（站点限流/缓存/重试由插件管理）
  ├─ 结果写入自己的数据库（如 plugin_tmdb）
  └─ 提供 /plugins/tmdb/api/v1/metadata/{info_hash} 等结果接口
```

### 6.2 Torznab API 插件

```text
plugin-torznab
  ├─ 只读 v_torrents_v1 / v_torrent_files_v1（或调用 core 搜索 API）
  ├─ 按 Torznab 协议输出 RSS/XML
  ├─ 不依赖分类字段；只提供基础关键词/原始字段搜索
  └─ 路由 /plugins/torznab/api 由网关转发
```

## 7. 版本、隔离与禁止事项

- 插件清单 `apiVersion` 与 core 不兼容时，core MAY 在 `/api/v1/plugins` 标记为不兼容/禁用，并记录告警；不得影响爬虫。
- 插件升级/回滚由编排器完成，插件自身 MUST 对自有数据做迁移兼容。
- 禁止：
  - 在 core 进程内加载插件动态库或共享全局状态；
  - 插件写核心数据库；
  - 插件要求 core 为某个站点增加硬编码字段/表；
  - 插件阻塞式调用 core 爬虫内部接口；
  - 插件向客户端泄露密钥/凭据。
