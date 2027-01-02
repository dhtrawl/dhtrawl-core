# dhtrawl

English | [简体中文](./README.zh-CN.md)

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](#license)
[![Rust 2021](https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)

`dhtrawl` is a high-performance Rust DHT crawler and raw data core: DHT discovery, BEP 9 metadata fetching, PostgreSQL raw data storage, a decoupled HTTP API, and a standalone Web UI. Scraping and peripheral services run as independent external clients consuming the HTTP API or read-only PostgreSQL views.

> **Alpha notice:** This project is in **Alpha** and only partially validated in production. Protocols, APIs, and configuration may still change. See [docs/contracts](./docs/contracts/architecture.md) for the v1 architecture and interface contracts.

## Quick start

```bash
docker compose up -d
```

Open `http://localhost:3333/`. The stack consists of:

- `core` (`dhtrawl-core`): DHT crawler, BEP 9 metadata fetching, raw PostgreSQL writes, REST `/api/v1` and auth;
- `postgres`: raw torrent data (`torrents`, `torrent_files`, `torrent_pieces`, `torrents_torrent_sources`, `torrent_sources`);
- `web`: static SPA and gateway, reverse-proxying `/api/*`, `/auth/*`, `/metrics`, `/healthz`, `/status` to core.

External services and scrapers consume the core HTTP API (with optional static `API_TOKEN` auth) or PostgreSQL directly through a read-only role. See [deployment.md](./docs/deployment.md) and the [contracts](./docs/contracts/architecture.md).

Run `dhtrawl worker run --start-paused` or set `DHTRAWL_START_PAUSED=true` to start with the crawler idle. Keep both `http_server` and `dht_crawler` enabled. Use `POST /api/v1/crawler/resume` to start crawling. The default remains automatic startup.

## Contracts

- [Architecture Contract](./docs/contracts/architecture.en.md)
- [Crawler Core Contract](./docs/contracts/crawler-core.en.md)
- [Database Contract](./docs/contracts/database.en.md)
- [Core API Contract](./docs/contracts/core-api.en.md)
- [OpenAPI v1](./docs/contracts/openapi.v1.yaml)

## Links

- Core repository: https://github.com/dhtrawl/dhtrawl-core
- Web UI repository: https://github.com/dhtrawl/dhtrawl-web
- [Unattended benchmark runner](./scripts/continuous/README.en.md)
- [Documentation home](https://zerokaze420.github.io/bitmagnet-rs/)
- [Performance testing](./docs/benchmark.en.md)
- [Optimization history](./docs/optimization-history.en.md)
- [Optimization roadmap](./docs/roadmap.en.md)
- [Mathematical formulation & near-optimal control](./docs/math-model-and-optimization.en.md)
- [Deployment & configuration](./docs/deployment.en.md)
- [Contributing](./CONTRIBUTING.md)
- [License](#license)

## License

MIT. Based on [bitmagnet-ng](https://github.com/bitmagnet-ng/bitmagnet-ng) / upstream [bitmagnet](https://github.com/bitmagnet-io/bitmagnet).
