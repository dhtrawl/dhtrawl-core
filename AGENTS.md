# AGENTS.md — Agent 工作准则

> Key rule (English): Benchmark runs only on `bench-host`; builds happen on `build-host`; never run concurrent benches or kill a running 5h/24h bench; write every result into bilingual docs and charts; a new optimization must not regress the 30-minute benchmark below the current baseline, otherwise revert it.

## 1. 测试与构建环境

- **性能测试只允许在远端机 `<bench-host>` 上运行。**
  - 规格：1 vCPU / 512 MiB / Debian 12（Proxmox 虚拟机）。
  - 纯 crawl bench 环境：无数据库、无 HTTP/WebUI、无分类器；真实公网 DHT，`scaling_factor=10`。
  - 不要在本地、跳板或其他机器（包括 build-host）运行 crawler/bench。
- **构建在 `build-host`（`<build-host>`）上进行**，编译完成后将 bench 二进制 scp 到 `bench-host:/tmp/bitmagnet-benchN`（按序号递增，例如 `bitmagnet-bench3`、`bitmagnet-bench4`）。
  - 不要覆盖正在运行的二进制文件。
  - 不要并发运行两个 bench；同一时间只允许一个性能测试占用 `bench-host`。
  - 不要 kill 正在运行的 5 小时 / 24 小时 / 30 分钟 bench；如必须停完整实例，先确认没有正在跑的长测。
- 不要使用 root 跑无限制并发；不要操作其他主机、线上容器或无关服务。
- 完整应用端到端测试如需临时启动，必须按 README/docker-compose 环境记录命令，并明确端口和清理方式。

## 2. 标准测试命令

```bash
bitmagnet-bench crawl \
  --duration-secs <dur> \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

- 常规短测或长测使用 `--report-interval-secs 30` 或 `60`；结果保存为 JSON，并保留原始文件路径。
- bench 二进制通过 `cargo build --release --bin bitmagnet-bench` 构建。

## 3. 时长分层与验收

- **120s**：连续两次达标才算稳定（每次单独记录；不能凭单次结果宣称稳定）。
- **长跑递进**：660s → 30 分钟（1800s）→ 5 小时（18000s）→ 24 小时（86400s）。
- 每轮测试必须至少记录：
  - `torrents/s`（及总量、unique 数）
  - CPU（平均 / 峰值）
  - RSS（当前 / 峰值）
  - `ktable_nodes`（及 `ktable_hashes`）
  - `sample_ok`、`sample_hashes_new`、`sample_hashes_ignored`
  - `get_peers_ok`
  - `metadata_success`
  - 如有必要补充 `sample_fail`、`metadata_processed`、队列丢弃、`nodes_evicted` 等计数器。
- 所有结果必须来自真实运行；**不得编造、估算或外推未实测数据**。尚未验证的结论必须标注“待验证 / pending validation”。

## 4. 文档、图表与发布

- **每一次测试结果都必须写入文档**：
  - `docs/benchmark.md` 和 `docs/benchmark.en.md`（中英文同步）
  - `docs/optimization-history.md` 和 `docs/optimization-history.en.md`（中英文同步）
  - 涉及图表时使用现有 Chart.js + 内嵌原始 HTML/`<script>` 模式，并更新 `docs/index.md` 总览。
- 文档改动必须 commit 并 push 到 `origin/main`，并确认 GitHub Pages workflow 成功部署，保证性能历史可追溯、防止退化。
- 根目录 `README.md` 与 `README.zh-CN.md` 必须保持同步；`docs/*.md` 与 `docs/*.en.md` 必须保持同步。
- 在 benchmark 文档的「测试记录 / Benchmark history」总表中追加新行。

## 5. Commit、测试与回归门槛

- 每次优化必须独立 commit，commit message 写清改动点和 **before/after 实测数据**。
- 提交前必须通过：
  ```bash
  cargo test --lib
  cargo build --release
  ```
- **回归门槛**：任何新优化在 30 分钟长跑（1800s）上必须不低于当前最佳基准 **bench3 / commit `b57dc31` 的 22.12 条/s（均速）**；低于该基线则 revert。
  - 当前基准：`b57dc31`，30 分钟均速 **22.12 条/s**。
- 被 revert 的尝试必须记录在文档中（例如 `f3fd18e` 节点池激进换血：bench4 30 分钟 14.48 条/s，已 revert）。
- 单次运行不能称为“稳定”；只有按约定重复或连续测试均达标后才可下结论。

## 6. 禁止事项

- 禁止在非 `bench-host` 主机上运行 crawler/bench 性能测试。
- 禁止覆盖或 kill 正在运行的 bench 二进制/进程（尤其是 5h/24h 长测）。
- 禁止并发运行多个 bench 或对 `bench-host` 施加额外压测任务。
- 禁止修改无关代码、线上容器或其他主机。
- 禁止使用未经实测的数据、外推数据或把待验证结果写成已确认结论。
--