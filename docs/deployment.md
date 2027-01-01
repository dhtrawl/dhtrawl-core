# 部署与配置

[简体中文](./deployment.md) | [English](./deployment.en.md)

本文说明 `dhtrawl` 的快速开始、Docker Compose、配置项、源码构建、LPK 打包和数据库消费方式。架构与接口细节见 [契约文档](./contracts/architecture.md)。

## 快速开始（Docker Compose）

```bash
docker compose up -d
```

默认配置见 [`docker-compose.yml`](../docker-compose.yml)：

| 项目 | 默认值 |
|---|---|
| Web UI / 网关入口 | `http://localhost:3333/` |
| HTTP 入口（web） | `3333/tcp` |
| DHT 入口（core） | `3334/udp` |
| PostgreSQL | Compose 内部服务 `postgres`，端口 `5432` |
| 数据持久化 | `postgres-data` Docker 卷 |

服务：

- `web`：静态 SPA + Caddy 反向代理，转发 `/api/*`、`/auth/*`、`/metrics`、`/healthz`、`/status` 到 `core:3333`；
- `core`：DHT 爬虫、原始数据写入、基础 REST API 与认证；
- `postgres`：核心原始数据。其他服务/插件使用只读角色直接消费。

停止服务：

```bash
docker compose down
```

只有需要删除 PostgreSQL 数据时才使用 `docker compose down -v`。

> **迁移提示：** `migrations/00031_pure_crawler_cleanup.sql` 会删除分类、刮削、队列等旧表与数据，属于破坏性迁移；升级前请自行备份需要保留的数据。

## 配置

### Core 环境变量

| 变量 | 默认值 / 示例 | 说明 |
|---|---|---|
| `DATABASE_URL` | `postgres://postgres:postgres@postgres:5432/bitmagnet?sslmode=disable` | PostgreSQL 读写连接串 |
| `RUST_LOG` | `info` | `tracing-subscriber` 日志过滤级别 |
| `API_TOKEN` / `--api-token` | 空 | 可选静态 API Token，供外部服务/脚本通过 `Authorization: Bearer <token>` 调用核心 HTTP API |
| `CORS_ALLOWED_ORIGINS` | 空 | 跨域前端的精确 Origin 白名单，逗号分隔 |
| `FRONTEND_BASE_URL` | 空 | OIDC 登录回调后的前端跳转地址 |
| `OIDC_REDIRECT_PATH` | `/auth/oidc/callback` | OIDC 回调路径 |
| `OIDC_CLIENT_ID` | `<client-id>` | OIDC 客户端 ID |
| `OIDC_CLIENT_SECRET` | `<client-secret>` | OIDC 客户端密钥 |
| `OIDC_ISSUER_URI` | `<issuer-url>` | OIDC Issuer 地址 |
| `OIDC_AUTH_URI` / `OIDC_TOKEN_URI` / `OIDC_USERINFO_URI` | 可选 | 手动覆盖 OIDC 端点 |
| `MALLOC_ARENA_MAX` | `2` | 限制 glibc allocator arena 数量 |
| `MALLOC_TRIM_THRESHOLD_` | `131072` | 促使 allocator 归还内存 |

### Worker 参数

| 参数 | 默认值 | 说明 |
|---|---|---|
| `--keys` | `http_server,dht_crawler` | 逗号分隔的 worker 列表 |
| `--all` | 关闭 | 运行全部内置 worker（`http_server`、`dht_crawler`） |
| `--database-url` | `DATABASE_URL` 或本地默认值 | PostgreSQL 连接串 |
| `--http-listen` | `:3333` | core HTTP 监听地址 |
| `--base-path` | 空 | URL 基础路径前缀 |
| `--api-token` | `API_TOKEN` 或空 | 可选静态 API Token |
| `--dht-listen` | `0.0.0.0:3334` | DHT UDP 监听地址 |
| `--scaling-factor` | `10` | 爬虫并发扩展系数 |
| `--allow-ipv6` | 关闭 | 启用 IPv6 节点/peer |
| `--bootstrap` | 内置列表 | 逗号分隔的 bootstrap 节点 |

### Phase 6 被动恢复观测

基准测试使用 `--observe-recovery` 开启 `CrawlerConfig.observe_recovery`（默认关闭）。探针约采样 1/1024 的 Hash，最多保留 32,768 个。首次失败至少 300 秒后开始统计去重拦截，不增加请求。JSONL 头和最终 JSON 记录开关状态，计数见 `crawl_stats.recovery_*`。

仅在空闲的 bench-host 上使用新输出目录复现。

```bash
TOKIO_WORKER_THREADS=1 dhtrawl-bench crawl --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --observe-recovery --duration-secs 86400 --report-interval-secs 60 --windows-jsonl 24h.jsonl --json > 24h.summary.json
```

[配置与测试数据](./data/phase6.json) · [Benchmark](./benchmark.md)

## 从源码构建

前置依赖：Rust（stable）、Bun；本地运行还需 Docker 或 PostgreSQL。

```bash
# 1) 构建 core 二进制
cargo build --release --bins

# 2) 构建独立 Web UI（单独仓库 https://github.com/dhtrawl/dhtrawl-web）
# cd dhtrawl-web && bun install --frozen-lockfile && bun run build
```

构建产物：

- `target/release/dhtrawl`：core 主程序（爬虫 + 原始存储 + REST API）；
- `target/release/dhtrawl-bench`：爬虫算法基准与观测 CLI。

直接运行 core：

```bash
cargo run --release -- worker run --all \
  --database-url "postgres://<user>:<password>@localhost:5432/bitmagnet?sslmode=disable"
```

运行测试：

```bash
cargo test --lib
cargo test
```

## 数据库与外部消费

其他外部服务/刮削器可通过核心 HTTP API（支持 `API_TOKEN` 鉴权）访问数据，或使用只读 PostgreSQL 角色直接读取核心库，优先读取版本化视图 `v_torrents_v1`、`v_torrent_files_v1`，并使用 `(created_at, info_hash)` / `(updated_at, info_hash)` 游标增量拉取。详细表结构、授权 SQL 和消费者约束见 [数据库契约](./contracts/database.md)。

## LPK（懒猫微服）

```bash
lzc-cli project release -f lzc-build.yml -o dist-lpk/application.lpk
lzc-cli lpk install dist-lpk/application.lpk --apk n
```

LPK 使用 [`lzc-manifest.yml`](../lzc-manifest.yml) 与 [`package.yml`](../package.yml)：

- 服务拆分为 `web`、`core`、`postgres`；
- `web` 为统一应用入口，保持单域名与 OIDC 回调路径；
- 数据持久化在 `/lzcapp/var/postgres`；
- 外部扩展服务可作为独立客户端通过核心 HTTP API 或只读数据库接入。

## API 与入口

| 路径 | 说明 |
|---|---|
| `/` | 独立静态 Web UI（由 `web` 服务提供） |
| `/healthz` | 健康检查（由 `web` 转发到 core） |
| `/status` | 部署兼容状态摘要 |
| `/metrics` | Prometheus 文本指标 |
| `/api/v1/*` | Core REST API（OpenAPI 见 [openapi.v1.yaml](./contracts/openapi.v1.yaml)） |
| `/auth/oidc/login`、`/auth/oidc/callback` | OIDC 登录与回调 |
| `/auth/providers` | 认证提供方能力 |

健康检查命令：

```bash
dhtrawl healthcheck
```

更多内容：

- [契约文档](./contracts/architecture.md)
- [性能测试与结果](./benchmark.md)
- [优化历程](./optimization-history.md)
- [贡献指南](../CONTRIBUTING.zh-CN.md)
