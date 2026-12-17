# dhtrawl

[English](./README.md) | 简体中文

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](#license)
[![Rust 2021](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)

`dhtrawl` 是高性能 Rust DHT 爬虫与原始数据核心：负责 DHT 发现、BEP 9 元数据抓取、PostgreSQL 原始数据存储、基础 REST API 与独立 Web UI。刮削和外围 API 以进程外插件方式扩展。

> **Alpha 提示：** 本项目处于 **Alpha** 阶段，仅经过部分线上验证，协议、API 和配置仍可能变化。v1 架构与接口契约见 [docs/contracts](./docs/contracts/architecture.md)。

## 快速开始

```bash
docker compose up -d
```

打开 `http://localhost:3333/`。服务包括：

- `core`（`dhtrawl-core`）：DHT 爬虫、BEP 9 元数据抓取、PostgreSQL 原始数据写入、REST `/api/v1` 与认证；
- `postgres`：原始种子数据（`torrents`、`torrent_files`、`torrent_pieces`、`torrents_torrent_sources`、`torrent_sources`）；
- `web`：独立静态 SPA 与网关，将 `/api/*`、`/auth/*`、`/metrics`、`/healthz`、`/status` 反向代理到 core。

其他服务和刮削插件通过只读账号直接消费 PostgreSQL。部署与配置见 [deployment.md](./docs/deployment.md)，接口与数据契约见 [契约文档](./docs/contracts/architecture.md)。

## 契约

- [架构契约](./docs/contracts/architecture.md)
- [爬虫核心契约](./docs/contracts/crawler-core.md)
- [数据库契约](./docs/contracts/database.md)
- [Core API 契约](./docs/contracts/core-api.md)
- [插件契约](./docs/contracts/plugin.md)
- [OpenAPI v1](./docs/contracts/openapi.v1.yaml)

## 链接

- Core 仓库：https://github.com/dhtrawl/dhtrawl-core
- Web UI 仓库：https://github.com/dhtrawl/dhtrawl-web
- [文档首页（GitHub Pages）](https://zerokaze420.github.io/bitmagnet-rs/)
- [性能测试](./docs/benchmark.md)
- [优化历程](./docs/optimization-history.md)
- [部署与配置](./docs/deployment.md)
- [贡献指南](./CONTRIBUTING.zh-CN.md)
- [License](#license)

## License

MIT。基于 [bitmagnet-ng](https://github.com/bitmagnet-ng/bitmagnet-ng) / 上游 [bitmagnet](https://github.com/bitmagnet-io/bitmagnet)。
