# AGENTS.md — Agent 工作准则

> Run benchmarks only on `bench-host` and build on `build-host`. Never run concurrent benchmarks. Protect ongoing runs unless the early-stop rule in §3.1 applies. Once continued deterioration is confirmed, stop promptly, preserve partial results and record the lesson in both languages. Document all runs and revert optimizations that fail the 30-minute baseline.

## 1. 测试与构建环境

- **性能测试只允许在远端机 `<bench-host>` 上运行。**
  - 规格：1 vCPU / 512 MiB / Debian 12（Proxmox 虚拟机）。
  - 纯 crawl bench 环境：无数据库、无 HTTP/WebUI、无分类器；真实公网 DHT，`scaling_factor=10`。
  - 不要在本地、跳板或其他机器（包括 build-host）运行 crawler/bench。
- **构建在 `build-host`（`<build-host>`）上进行**，编译完成后将 bench 二进制 scp 到 `bench-host:/tmp/bitmagnet-benchN`（按序号递增，例如 `bitmagnet-bench3`、`bitmagnet-bench4`）。
  - 不要覆盖正在运行的二进制文件。
  - 不要并发运行两个 bench；同一时间只允许一个性能测试占用 `bench-host`。
  - 保护正在运行的 30 分钟、5 小时和 24 小时测试。达到第 3.1 节提前停止条件时按该节执行。停完整实例前先确认没有长测在运行。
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

### 3.1 明确持续退化时尽快停测并记录经验

- **一旦有明确、可复核的证据确认继续运行或延长测试只会使目标指标进一步下降，立即停止本轮，取消同一方案尚未启动的更长测试。** 本条也适用于 30 分钟、5 小时和 24 小时测试，无需等到计划结束。
- **判断依据**应包含本轮目标、相同条件和已运行时长的基线或同期对照、连续等长窗口的实测差值，以及为何后续无法恢复的证据，例如已确认的不可恢复故障或可证明的剩余产出上限。单个低谷、累计均速自然下降、短时网络波动、尚未到达恢复窗口或随访不足，均不能单独作为依据。证据不足时继续观测，注明下次检查点，禁止用趋势外推代替实测。
- **停止范围**限于已核对主机、运行编号、二进制路径和 PID 的目标测试。先阻止该方案自动进入下一档，再优先使用支持落盘的正常终止方式，例如启用 JSONL 时向目标进程发送 SIGINT。确认进程退出并保留原始 JSONL、汇总和日志。若缺少最终记录，标明最后一个完整窗口。禁止批量杀进程、覆盖文件或影响其他任务。
- **复盘与发布**按第 4 节同步中英文记录和图表，标注“提前停止 / stopped early”，写明版本、配置、计划与实际时长、停止时间、原始路径、实测指标、对照差值、停测依据、已知原因与待验证假设、经验和下一步改法。未完成轮次单列，不计入完整时长排名、稳定性结论或通过验收的记录。已触发回归门槛时仍按第 5 节回退。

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
- 禁止覆盖运行中的二进制文件，禁止在第 3.1 节规定之外擅自中断测试。
- 禁止并发运行多个 bench 或对 `bench-host` 施加额外压测任务。
- 禁止修改无关代码、线上容器或其他主机。
- 禁止使用未经实测的数据、外推数据或把待验证结果写成已确认结论。
--