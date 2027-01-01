# dhtrawl

[English](./README.md) | 简体中文

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](#license)
[![Rust 2021](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)

`dhtrawl` 是高性能 Rust DHT 爬虫与原始数据核心：负责 DHT 发现、BEP 9 元数据抓取、PostgreSQL 原始数据存储、解耦的 HTTP API 与独立 Web UI。刮削与外围服务作为独立外部客户端，通过 HTTP API 或只读 PostgreSQL 视图消费数据。

> **Alpha 提示：** 本项目处于 **Alpha** 阶段，仅经过部分线上验证，协议、API 和配置仍可能变化。v1 架构与接口契约见 [docs/contracts](./docs/contracts/architecture.md)。

## 快速开始

```bash
docker compose up -d
```

打开 `http://localhost:3333/`。服务包括：

- `core`（`dhtrawl-core`）：DHT 爬虫、BEP 9 元数据抓取、PostgreSQL 原始数据写入、REST `/api/v1` 与认证；
- `postgres`：原始种子数据（`torrents`、`torrent_files`、`torrent_pieces`、`torrents_torrent_sources`、`torrent_sources`）；
- `web`：独立静态 SPA 与网关，将 `/api/*`、`/auth/*`、`/metrics`、`/healthz`、`/status` 反向代理到 core。

外部服务和刮削器可通过核心 HTTP API（支持静态 `API_TOKEN` 鉴权）或只读账号直接消费 PostgreSQL。部署与配置见 [deployment.md](./docs/deployment.md)，接口与数据契约见 [契约文档](./docs/contracts/architecture.md)。

使用 `dhtrawl worker run --start-paused` 或设置 `DHTRAWL_START_PAUSED=true` 可让爬虫以暂停状态启动。保留 `http_server` 和 `dht_crawler` 两个服务，通过 `POST /api/v1/crawler/resume` 开始抓取。默认仍自动抓取。

### 6.7 实验分支

在指定基准机上，`dhtrawl-bench crawl` 可单独开启两项试验。默认均关闭，服务端配置不变。

- `--allow-ipv6 --adaptive-yield` 每 15 秒根据发现来源的首次验证数与新哈希数调整双栈采样权重。保留每 20 次一次的探索，积压时恢复等权。
- `--recovery-trial` 对抽样哈希进行随机对照。首次失败至少 300 秒后，只有出现未试过的 Peer、队列空闲且机器负载允许时，处理组才可追加一次连接。按入组后 30 分钟的完整随访比较。120 秒短测只检查启动和调度。

## 契约

- [架构契约](./docs/contracts/architecture.md)
- [爬虫核心契约](./docs/contracts/crawler-core.md)
- [数据库契约](./docs/contracts/database.md)
- [Core API 契约](./docs/contracts/core-api.md)
- [OpenAPI v1](./docs/contracts/openapi.v1.yaml)

## 链接

- Core 仓库：https://github.com/dhtrawl/dhtrawl-core
- Web UI 仓库：https://github.com/dhtrawl/dhtrawl-web
- [文档首页（GitHub Pages）](https://zerokaze420.github.io/bitmagnet-rs/)
- [性能测试](./docs/benchmark.md)
- [优化历程](./docs/optimization-history.md)
- [优化路线图](./docs/roadmap.md)
- [数学建模与工程近似最优方法](./docs/math-model-and-optimization.md)
- [部署与配置](./docs/deployment.md)
- [贡献指南](./CONTRIBUTING.zh-CN.md)
- [License](#license)

## License

MIT。基于 [bitmagnet-ng](https://github.com/bitmagnet-ng/bitmagnet-ng) / 上游 [bitmagnet](https://github.com/bitmagnet-io/bitmagnet)。
