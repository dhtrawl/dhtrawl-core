# dhtrawl 架构契约

[简体中文](./architecture.md) | [English](./architecture.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** `dhtrawl` repository, core service, web UI, database schema, and external clients/consumers.

本文定义 `dhtrawl` 的长期架构边界。所有后续实现、数据库迁移、API、外部消费服务和前端改动 MUST 符合本契约；如需破坏兼容，MUST 先更新契约并提升版本。

## 1. 目标与非目标

### 1.1 目标

- 提供一个**高性能 Rust DHT 爬虫核心**，负责 DHT 发现、BEP 9 元数据抓取、去重、节点维护和原始 torrent 数据持久化。
- 核心服务（`dhtrawl-core`）定位为纯粹核心引擎，提供基础搜索、详情查询、爬虫运行控制、认证（含静态 API Token）、状态和指标 HTTP API。
- 核心数据库只保存**爬虫产生的原始数据**，供其他服务直接只读消费。
- 前端（`dhtrawl-web`）是独立静态 SPA，不嵌入 core 二进制。
- 刮削站点适配和外围业务作为**完全解耦的独立外部服务/客户端**运行，通过 core HTTP API 或只读 PostgreSQL 视图消费数据；core 不感知、不发现、不代理外部扩展服务。

### 1.2 非目标

- 核心不包含内容分类器、外部站点刮削（TMDB、TVDB、ThePornDB 等）。
- 核心不包含 RSS、Prowlarr、BitTorrent 客户端推送、保存的搜索、标签和导入批次等外围业务。
- 核心不提供插件宿主、插件清单扫描或插件 HTTP 反向代理；外部服务与 core 通过标准 HTTP API 或只读数据库解耦交互。
- 核心数据库不保存外部服务的刮削结果；外部服务 MUST 使用自己的数据库、schema 或存储。

## 2. 组件与职责

| 组件 | 职责 | 写入权限 |
|---|---|---|
| `dhtrawl-core` | DHT 爬虫算法、去重、BEP 9 元数据抓取、原始数据写入、基础搜索/详情/认证/状态 API | 写 `torrents` 等原始表 |
| `postgres` | 保存核心原始数据和 core 认证所需状态 | core 写；消费者只读 |
| `dhtrawl-web` | 静态 SPA 与统一网关入口；转发 `/api/v1`、`/auth`、`/metrics` 等请求到 core | 不直接访问数据库 |
| 外部服务/客户端 | 独立部署的刮削器、Torznab、RSS/Prowlarr、脚本或其他集成 | 通过 HTTP API 或只读核心库消费；写自己的存储 |
| `dhtrawl-bench` | 协议/算法微基准与真实 DHT 爬虫基准 | 不写生产数据库 |

## 3. 数据流与边界

```text
DHT 网络
  │
  ▼
dhtrawl-core: DHT crawler core (protocol + dhtcrawler)
  │  DiscoveredTorrent / 有界 mpsc channel
  ▼
dhtrawl-core: raw storage writer
  │  PostgreSQL
  ▼
PostgreSQL raw schema / versioned views
  │  read-only role
  ├──────────────► dhtrawl-core HTTP API (search/detail/control/metrics)
  └──────────────► external read-only consumers (scrapers / indexers)
                         │
                         ▼
                    dhtrawl-web / external clients
```

### 3.1 强制边界

- 爬虫算法核心 MUST NOT 依赖 `sqlx`、`axum` 或分类器代码。
- HTTP API 层 MUST 通过 trait/服务边界与爬虫核心和存储实现解耦，不直接侵入爬虫热路径。
- 爬虫输出 MUST 通过有界 `DiscoveredTorrent` 事件流交给持久化层；持久化层的问题通过背压或批处理解决，MUST NOT 反向侵入爬虫算法内部状态。
- 爬虫热路径 MUST NOT 对每个 info_hash 发起网络 HTTP 调用或逐行数据库查询；内存去重保持热路径低延迟。
- 搜索查询 MUST 使用只读、独立连接资源与超时限制，MUST NOT 进入爬虫热循环。
- 外部消费服务 MUST 以独立进程/容器运行；其崩溃、超时、限流 MUST NOT 阻塞或终止 core 爬虫。
- 外部消费服务访问核心库时 MUST 使用只读数据库角色，**MUST NOT** 写核心原始表。
- 前端浏览器 MUST NOT 直接连接 PostgreSQL；前端通过 core HTTP API 访问数据。

## 4. 性能与长期运行不变量

- 部署 MUST 允许只运行 `dhtrawl-core` + `postgres` 获得纯爬虫能力，无需前端或插件。
- `dhtrawl-core` 的纯爬算法基准 MUST 可以在没有数据库、HTTP 和插件的环境中独立运行。
- 核心写入路径 MUST 只写原始爬虫数据；不得再写分类、刮削、队列或导入批次表。
- 消费者/插件重查询 MUST 通过索引、分页、超时或只读副本隔离，避免影响主库写入与长期爬虫稳定性。
- 核心必须暴露足够计数器（采样、节点池、get_peers、metadata、队列丢弃、节点淘汰等）供算法优化验证。

## 5. 部署兼容性

为保持现有部署体验，`dhtrawl` 的基准部署 MUST 满足：

- 外部仍然只有一个应用域名和一个 HTTP 入口（默认 TCP `3333`）；
- DHT UDP 入口保持 `3334/udp`；
- OIDC 回调路径保持可配置，默认 `/auth/oidc/callback`；
- PostgreSQL 数据卷/数据目录保持兼容，可沿用现有数据库升级迁移；
- `dhtrawl-web` 作为统一入口，将 API/auth 请求反代到 `dhtrawl-core`，将静态资源指向 SPA；
- 插件是可选服务；未安装插件时基础部署仍可正常启动和访问。

目标部署形态：

```text
dhtrawl-web (public entry + gateway)
  ├─ static SPA
  └─ /api/v1/*, /auth/*, /metrics, /healthz, /status -> dhtrawl-core
dhtrawl-core (core daemon: HTTP API + UDP 3334)
postgres
optional: external clients / scrapers (consume core HTTP API or read-only postgres)
```

## 6. 契约管理与版本

- 所有对外契约（数据库视图/表、HTTP API、插件清单与接口）MUST 带版本或兼容说明。
- 不兼容修改 MUST 提升契约版本，并在中英文文档中同步记录。
- 任何性能优化在 bench-host 上验证时 MUST 遵守仓库 `AGENTS.md`：真实运行、不并发跑长测、结果写入双语 benchmark/optimization 文档，不编造或外推数据。
- 本契约与实现冲突时，先修正实现或显式更新契约，不允许实现静默偏离契约。

## 7. 关联契约

- [爬虫核心契约](./crawler-core.md)
- [数据库契约](./database.md)
- [Core API 契约](./core-api.md)
- [OpenAPI v1](./openapi.v1.yaml)
