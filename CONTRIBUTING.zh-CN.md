# 贡献 bitmagnet-rs

[English](./CONTRIBUTING.md) | 简体中文

感谢你有兴趣为 `bitmagnet-rs` 做贡献！本项目采用 Vibe Coding 方式开发（以 AI 辅助实现为主，人类负责审查、测试与发布）。所有贡献都会经过审查，并按仓库测试与性能基准进行验证。

## 开始之前

- 先阅读 [README.zh-CN.md](./README.zh-CN.md) 和 [`docs/`](./docs/index.md) 中的文档。
- 较大的改动建议先开 issue 或 discussion 对齐方案，再开始实现。
- 保持改动聚焦，不要在同一个 PR 中混入无关重构。

## 所有 PR 必须通过的检查

提交和发起 pull request 前请运行：

```bash
cargo test --lib
cargo test
cargo build --release --bins
```

所有测试和构建都必须通过。如果改动了构建脚本、依赖、数据库迁移或 feature gating，请确认 `cargo build --release --bins` 能同时构建 `bitmagnet` 和 `bitmagnet-bench`。

## 提交前必须做性能测试

**任何可能影响爬虫或协议行为的改动，都必须附带真实基准数据。** 不要仅凭单元测试或主观判断提交爬虫/性能改动。

### 标准短测

在指定基准机 `<bench-host>` 上运行文档中的标准命令：

```bash
bitmagnet-bench crawl \
  --duration-secs 120 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

- 短测必须**连续两次达标**才算稳定。
- 每轮测试都要记录并汇报实测数字。

### 优化类改动必须做 30 分钟验证

优化类改动还需要用相同配置运行 30 分钟验证：

```bash
bitmagnet-bench crawl \
  --duration-secs 1800 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

请给出 120s 与 30 分钟的清晰 **before/after 对比**。30 分钟结果不得低于当前 30 分钟基线（当前为均速 **22.12 条/s**；最新基线见 [docs/benchmark.md](./docs/benchmark.md)）。如果低于当前基线，必须 revert 该优化。

### PR 描述要求

在 PR 描述中贴出真实实测数据，至少包括：

- torrents/s（以及总量 / unique 数）
- CPU 与 RSS
- `ktable_nodes`
- `sample_ok`、`sample_hashes_new`、`sample_hashes_ignored`
- `get_peers_ok`、`metadata_success`
- 优化类改动的 before/after 对比

不得编造、估算或外推基准结果；未验证的结果必须标注“待验证”；单次结果不能称为“稳定”。

### 性能测试运行环境

- 性能测试**只允许在 `<bench-host>`** 上运行。
- 在 `<build-host>` 上构建产物，然后把 bench 二进制复制到 `<bench-host>:/tmp/bitmagnet-benchN`（使用新的编号文件名）。
- 不要覆盖正在运行的二进制。
- 不要并发运行两个 benchmark。
- 不要 kill 正在运行的长时间 benchmark（30 分钟、5 小时、24 小时）。
- 不要在本地、跳板机或 `<build-host>` 上运行 crawler benchmark。
- 不要以 root 身份运行无限制并发。

完整测试方法、长跑分层（120s → 660s → 30min → 5h → 24h）、计数器、图表和历史结果见 [docs/benchmark.md](./docs/benchmark.md)；测试脚本位于 [`scripts/`](./scripts/)：

- [`scripts/dht-bench.sh`](./scripts/dht-bench.sh) — 标准真实 DHT crawl 基准
- [`scripts/dht-bench-observe.sh`](./scripts/dht-bench-observe.sh) — 从 `/proc` 观测 CPU/RSS/fd/网络

## 文档改动

- 文档要求中英文同步，请同时更新对应版本：
  - `README.md` ↔ `README.zh-CN.md`
  - `CONTRIBUTING.md` ↔ `CONTRIBUTING.zh-CN.md`
  - `docs/*.md` ↔ `docs/*.en.md`
- 每次基准测试结果都必须写入 `docs/benchmark.md` 和 `docs/benchmark.en.md`（包括测试记录总表），并同步图表；必要时更新 `optimization-history`。
- 更新 `docs/` 下的 GitHub Pages 文档，并确认 Pages workflow 构建成功。
- 公开文档不得包含敏感信息：不要提交真实的内部主机名、内部域名、IP 地址、私有端口、账号、token、密钥或凭据；统一使用 `<bench-host>`、`<build-host>` 等占位符。

## Commit 与 PR 规范

- 每个逻辑改动独立 commit。
- 使用简洁清晰的 commit message，并带类型前缀：
  - `feat: ...`、`fix: ...`、`perf: ...`、`docs: ...`、`ci: ...`、`refactor: ...`、`test: ...`
- 性能改动的 commit message 或 PR 描述中写清 before/after 实测数据。
- 被回退的实验必须记录在 optimization history 中（例如 30 分钟基准回归）。
- 不要提交生成二进制、本地测试结果文件、密钥或无关格式化改动。

## 安全与公开仓库卫生

- 绝不提交密钥、token、私钥、凭据或内部基础设施信息。
- 文档和示例中只使用占位符。
- 如发现安全问题，请私下联系仓库所有者，不要在公开 issue 中披露利用细节。

## License

贡献即表示你同意以 MIT License 授权你的贡献，与本项目保持一致。
