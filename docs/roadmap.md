# DHT 爬虫优化路线图（Roadmap）

简体中文 | [English](./roadmap.en.md)

本文档基于真实公网 DHT 运行数据（12 小时运行记录及 Phase 0–Phase 3 Step 1 实测基准，详见 [benchmark.md](./benchmark.md) 与 [optimization-history.md](./optimization-history.md)）和源码级定量审计，给出下一阶段（Phase 3.5 / Phase 4）的**四层近似最优工程模型**与**分阶段实施路线图**。完整数学建模、定理证明与 POMDP 核查见 [math-model-and-optimization.md](./math-model-and-optimization.md)。

> [!IMPORTANT]
> 本文档严格区分**已实测/可由守恒律证明的事实**与**待验证假设（pending validation）**。所有优化项均需遵循 `AGENTS.md` 的单变量 A/B 验收流程，在 `bench-host`（1 vCPU / 512 MiB）实测通过回归门槛后方可保留，否则回退并记录。

---

## 1. 背景、约束与当前基线

- **目标函数**：在固定期限 $T$ 与硬件硬约束下，最大化输出端按 `info_hash` 精确去重的有效 metadata 总量 $\mathbb{E}[|S_T \setminus S_0|]$（等价于最大化 `unique_torrents_per_sec`）。
- **目标硬件与安全护栏**：
  - 1 vCPU / 512 MiB RAM（`bench-host`），`scaling_factor=10`，纯 crawl 模式；
  - 硬约束：进程峰值 RSS 有界（$< 0.85\,M_{\max}$）、FD 不耗尽、主机 `udp_rcvbuf_errors_delta` 趋零、遵守 BEP-51 重访间隔与礼貌限速、不破坏入站正常 DHT 服务。
- **当前已验证里程碑**：
  - 30 分钟回归门槛基准：`b57dc31`（bench3）**22.12 条/s**（所有新优化不得低于此门槛）；
  - Phase 2.5（2s 采样超时 + 4096 LIFO Frontier + 16M Bloom）：4h **50.91 条/s**（733,125 unique）；
  - Phase 3 Step 1（双栈 IPv4/IPv6 + 入站 `announce_peer` + 2s `get_peers`）：4h **55.31 条/s**（796,483 unique）；
  - 12 小时单次运行记录（`allow_ipv6=true`, `get_peers_timeout_ms=2000`）：**33.07 条/s**（1,428,699 unique，平均 CPU **19.0%**，峰值 RSS **296.3 MiB**）。

---

## 2. 源码与 12h 实测数据的定量瓶颈诊断（已核验事实）

结合 12h 运行计数与当前源码（`src/dhtcrawler/crawler.rs`、`src/dhtcrawler/frontier.rs`、`src/protocol/metainfo/requester.rs`），无需平稳假设即可通过样本路径守恒与 Little 定律确认以下结构性瓶颈：

### 2.1 上游 `sample_sem` 被 2s 超时重度锁死（91.2%+ 槽秒浪费）
- 源码上限：`sample_sem` = `clamp(20 * scaling, 32, 200)` = **200**，`frontier_sample_timeout` $\tau_S = 2.0\text{ s}$。
- 12h 实测：`sample_dispatched_total = 5,808,768`（134.5/s），`sample_fail_timeout = 3,939,771`（67.82%），`sample_ok = 1,813,469`（42.0/s）。
- **样本路径 Little 定律下界**：仅超时请求占用的平均槽位即达：

  $$\bar{I}_{S,\text{timeout}} \ge \frac{3{,}939{,}771 \times 2.0}{43{,}200.0015} = \mathbf{182.40\text{ / }200\text{（91.20\%）}}$$

  加上 $43.26\text{ /s}$ 的响应请求（按常规 RTT 0.15–0.35s 计占 6.5–15.1 槽），`sample_sem` 实际利用率达 **94.4%–98.8%**（终止瞬时在途残差 187/200 亦印证此点）。
- **对比下游余量**：
  - `get_peers`（850 workers）：总速率 586.4/s，失败 74.1/s（按 2s 计 $\le 148$ 槽）+ 成功 512.3/s（按 0.25s 计 $\approx 128$ 槽），利用率仅约 **32.5%**；
  - `backpressure_pause` 12h 仅触发 **89 次**，说明下游极少顶回上游；
  - 整程平均 CPU 仅 **19.0%**，存在显著算力余量未被上游利用。

### 2.2 `SampleFrontier` 的“尾丢弃 + LIFO”栈底饿死问题
- 12h 候选到达速率 $\approx 4{,}740\text{ /s}$，而采样排出率仅 $134.5\text{ /s}$（**35:1 供需失衡**），导致满队拒绝率达 **96.67%**。
- 源码 `SampleFrontier::push_discovered` 在 `queue.len() >= 4096` 时直接丢弃新候选，而 `pop_batch`（默认 `lifo = true`）每 250ms 从队尾最多弹出 64 个节点。
- **结构性退化**：队列长度长期锁定在 `[4032, 4096]` 区间，队首的 **~4,032 个节点长期无法出队**（成为滞留数小时的死木），有效活跃深度退化为 64；每个 250ms 周期仅前 ~15ms 接收新候选，其余 **~94% 时间新发现节点被全部盲丢**。

### 2.3 长跑新颖度衰减导致静态并发下游饥饿
- 去重抓取遵循带 churn 的物种发现衰减规律（Good–Turing / Gamma-Poisson）：随着累计已见 hash 数 $M_t$ 增长，新 hash 比率 $\nu(M_t)$ 单调下降（12h 全程均值 45.24%，长跑末段更低）。
- 由于 `sample_sem = 200` 固定不变，上游有效新 hash 供给随 $\nu(M_t)$ 萎缩，导致长跑后期 `get_peers`、`metadata` 与 CPU 利用率同步下滑。

### 2.4 Metadata 层并发错配、同步 Scrape 占坑与 86% 失败损耗
- **信号量 4:1 错配**：`metadata_workers = 850` 与 `requester.semaphore = 850` 数值相等，但每个 worker 初始并行 race **4 个 peer**，峰值争抢可达 `3400 : 850`，造成内部排队与 `Busy`；
- **同步 `get_peers_scrape` 占坑**：`fetch_metadata_request` 拿到有效 metadata 后仍在关键路径同步执行 `get_peers_scrape` RPC，拉长 worker 占用；
- **无止损尝试死种**：12h `metadata_failed = 8,874,327`（**86.13%**），产生 `peer_timeout = 11,783,539` + `peer_io = 3,269,979`（>1,500 万次失败 peer 尝试），缺少基于后验概率的提前停止规则。

### 2.5 地址族采样效率差异显著
- 12h 实测中，IPv6 `sample_ok` 率为 `248,573 / 1,179,865 = 21.07%`，IPv4 为 `1,564,896 / 4,628,903 = 33.81%`。两者共用相同超时 $\tau_S=2\text{ s}$ 且缺乏单位槽秒性价比调度。

---

## 3. 四层近似最优工程模型

用**时间尺度分解 + 拉格朗日松弛**替代不可求解的全局 POMDP，将控制拆分为 4 个可在 1 vCPU / 512 MiB 上以 $O(1)$ 开销在线运行的层次：

```mermaid
flowchart TD
    L0["Layer 0: 宏观流体瓶颈模型 + Kanban 动态并发配平<br/>(每 5s 按下游队列/CPU/UDP 护栏调节 L_S)"]
    L1["Layer 1: 截断更新回报定理（Marginal Value Theorem）<br/>(每 60s 按分族 sample_rtt 直方图在线求最优 tau_S*)"]
    L2["Layer 2: Drop-Oldest Ring-LIFO + 96 桶 Knapsack-Bandit<br/>(弹出写 visited + 单位槽秒 UCB + Revisit 机会成本门槛)"]
    L3["Layer 3: Metadata 交错对冲 + 贝叶斯最优停止<br/>(信号量对齐 + K0=2 延迟对冲 + 队列感知 f_max(q_M))"]

    L0 --> L1 --> L2 --> L3
    L3 -. "队列水位 / 成功率 / 来源归因反馈" .-> L0
    L3 -. "延迟归因奖励 (verified unique)" .-> L2
```

1. **Layer 0（宏观流体与 Kanban 配平）**：
   以物种耗尽模型 $\nu(M_t) = \nu_\infty + (1 - \nu_\infty)(1 + M_t/\kappa)^{-\alpha}$ 刻画上游供给衰减；通过需求拉动控制器动态调整 `sample` 并发上限 $L_S$，在下行队列饥饿且 CPU/RSS/UDP 护栏全绿时逐步增容，在队列积压、CPU 过载或出现 UDP 丢包时快速回退。
2. **Layer 1（截断更新回报最优超时）**：
   对每个地址族 $f \in \{\text{v4}, \text{v6}\}$，最大化单位槽秒有效响应率：

   $$\tau_f^* = \arg\max_{\tau \in [\tau_{\min}, \tau_{\max}]} \frac{\hat{F}_f(\tau)}{\int_0^\tau (1 - \hat{F}_f(t))\,dt + c_{\text{overhead}}}$$

   最优解满足风险率等于均值回报率 $h_f(\tau_f^*) = \Phi_f(\tau_f^*)$，直接基于 `LiveObservations::sample_rtt` 的 35 桶直方图在线离散求解。
3. **Layer 2（Frontier 准入、背包 Bandit 与 Revisit 门槛）**：
   - 改为 **Drop-Oldest Ring-LIFO**（满队淘汰最老队首、弹出派发时才写入 `visited_ips`）；
   - 按 `(address_family, source_stage, id_prefix_4bit)` 划为 96 个低维上下文桶（< 16 KB），以 EWMA 估计单位槽秒收益 $\hat{u}_c / \hat{w}_c$ 并用 Discounted UCB 调度（保留 10% 探索份额）；
   - `schedule_revisit` 引入机会成本门槛：仅当基于 `res.num` 与历史新颖度收缩估计的预期复采单位槽秒收益 $\ge \Phi_{\text{fresh}}$ 时才入 `revisit` 堆。
4. **Layer 3（Metadata 交错对冲与贝叶斯最优停止）**：
   - 对齐 $W_M \cdot \bar{K}_{\text{eff}} \approx L_{\text{tcp}}$，将 `get_peers_scrape` 移出关键路径或设为可配置关闭；
   - 以 **Staggered Hedging**（$t=0$ 先发 $K_0=2$，$\delta_h \approx 200\text{ ms}$ 或快速 `Io` 失败后补发）替代 $t=0$ 齐发 4 路；
   - 基于分层 Beta-Bernoulli 隐活性模型，按 `metadata_queue` 压力设置自适应止损上限 $f_{\max}(q_M)$（饥饿时多尝试，积压时快速放弃死种）。

---

## 4. 分阶段实施路线图（全部收益待实测验证 / Pending Validation）

> 每个子项必须**独立 commit**，严禁多个优化混入同一轮对比；每阶段需先完成本地单元测试与 `cargo build --release`，再到 `bench-host` 执行标准递进测试。

### Stage 0（观测基线补齐 / Observability Gate）
- **目标**：用现有 `--windows-jsonl` 采集新基线（30 分钟 + 4 小时），为 P0–P3 提供可辨识参数标定。
- **需核实指标**：
  - 分族 `sample_success_rtt_by_dht_family` 直方图分位与尾部分布（标定 $\tau_{\text{v4}}^*, \tau_{\text{v6}}^*$ 与 $c_{\text{overhead}}$）；
  - 各阶段真实 `inflight`、队列 `current` 与 `slot-seconds`；
  - 新增只读诊断：metadata 按 peer 尝试序号 $k=1,2,\dots$ 的边际成功计数（标定 $p(f)$ 衰减曲线）；
  - 进程级窗口 CPU 峰值、`udp_rcvbuf_errors_delta`、FD 峰值。
- **验收**：纯观测改动零吞吐回归（1800s $\ge$ 当前基线，无额外内存膨胀）。

### Stage 1 / P0：Kanban 动态 `sample_sem` + 分族自适应 $\tau_S^*$
- **拆分 A（P0a：分族静态/自适应采样超时）**：
  - 将 `sample_infohashes_frontier` 超时拆分为 v4/v6 可配置项，并在 `sample_rtt` 直方图上实现保守区间内的周期自适应（如 $[0.8\text{s}, 2.5\text{s}]$，带平滑与滞回）。
  - 预期检验假设（待验证）：释放被死节点占用的 `sample_sem` 槽秒，提高 `sample_ok/s` 而不引发 `udp_rcvbuf_errors`。
- **拆分 B（P0b：Kanban 动态采样并发上限）**：
  - 将固定 `sample_sem = 200` 升级为受控动态许可池（如范围 `[100, 600]`），由下游 `hash_queue` / `metadata_queue` 水位与 CPU / UDP 丢包护栏共同驱动。
  - 预期检验假设（待验证）：缓解 4h/12h 长跑中后期因 $\nu(M_t)$ 衰减引起的下游饥饿，提升中后段持续产出与 CPU 有效利用率。

### Stage 2 / P1：`SampleFrontier` Drop-Oldest Ring-LIFO + 延迟标记 `visited_ips`
- **改动点**（`src/dhtcrawler/frontier.rs`）：
  - 满队时 `queue.pop_front()` 淘汰最老条目再 `push_back()` 新条目；
  - `push_discovered` 仅做 `visited_ips.contains(ip)` 检查（及有界在队去重），改为 `pop_batch` 真正出队派发时再 `visited_ips.add(ip)`；
  - 同步补充 `frontier_evicted_oldest` 诊断计数，保持队列长度与 `observability_window` 对账守恒。
- **预期检验假设（待验证）**：消除 4,032 栈底死木与 94% 周期尾丢弃，降低 `frontier_ready_to_sample_start` 等待年龄，提升采样存活率与新 hash 产出。

### Stage 3 / P2：Metadata 竞速重构与贝叶斯最优停止
- **拆分 A（P2a：并发配比对齐 + 可选关闭/旁路 `get_peers_scrape`）**：
  - 合理配置 `metadata_workers` 与 `requester.semaphore` 比例（避免 4× 信号量争抢与 `peer_busy`）；
  - 为纯 crawl / 非 scrape 场景提供 `enable_scrape` 开关或异步旁路。
- **拆分 B（P2b：交错对冲 Staggered Hedging）**：
  - 将 `fetch_metadata_request` 从 $t=0$ 齐发 4 路改为初始 $K_0=2$ + 延迟 $\delta_h$（如 200ms）或快速失败触发补发至 $K_{\max}=4$。
- **拆分 C（P2c：队列感知最优停止 $f_{\max}(q_M)$）**：
  - 依据 `metadata_queue` 水位动态截断单 hash 最大 peer 尝试数与重试触发条件，停止在死种上耗尽 15s 预算。
- **预期检验假设（待验证）**：降低 `peer_timeout` / TCP SYN / FD 消耗，提高单位 TCP 槽秒的 verified unique 产出。

### Stage 4 / P3：上下文 Knapsack-Bandit 调度与 Revisit 机会成本门槛
- **拆分 A（P3a：Revisit 机会成本准入）**：
  - 在 `schedule_revisit` 处使用 `res.num`、样本新颖度收缩估计和 `Phi_fresh` 基准过滤低产出重访节点。
- **拆分 B（P3b：96 桶上下文 Bang-per-Buck UCB 调度）**：
  - 按 `(family, source_stage, id_prefix_4bit)` 维护有界 EWMA（奖励/槽秒）与 10% 探索保底，替代无差别单一队列出队，同时实现 v4/v6 预算的自动最优配比。
- **预期检验假设（待验证）**：进一步提升单次采样的边际新颖度与跨 keyspace 长期覆盖率，减缓 24h 长跑衰减斜率。

### Stage 5 / P4（中长期扩展 / Research Extensions）
- **延迟信用分配**：利用 `SourceObservations`（`source_generation`）将 Bandit 奖励信号从中间指标 `sample_hashes_new` 升级为终端目标 **verified unique metadata**；
- **入站流量与高价值路径优先**：对高转化率的入站 `announce_peer` `direct_peer` 路径保留独立快速通道；
- **端到端背压联合控制**：将纯 crawl 流体控制扩展至完整应用（PostgreSQL 写入延迟 + HTTP API 隔离），防止数据库写放大拖垮 DHT 采样与内存。

---

## 5. 实验纪律、验收门槛与回退准则

所有阶段严格遵守 [AGENTS.md](https://github.com/dhtrawl/dhtrawl-core/blob/main/AGENTS.md)：

1. **环境隔离**：仅在 `build-host` 构建，仅在 `bench-host`（1 vCPU / 512 MiB）运行性能测试；不并发跑多个 bench，不覆盖或 kill 正在运行的长测，逐次使用独立编号二进制与原始 JSON/JSONL。
2. **提交前必检**：
   ```bash
   cargo test --lib
   cargo build --release
   ```
3. **递进时长验收**：
   - **120s**：连续两次达标才视为稳定（单次结果不作定论）；
   - **660s $\to$ 1800s（30 分钟） $\to$ 4h/5h $\to$ 24h** 递进验证；
   - **硬性回归门槛**：任何新优化在 30 分钟长跑（1800s）均速**不得低于 `b57dc31` 基线 22.12 条/s**（同时与当前最新 Phase 3 Step 1 阶段基线做对照）；低于门槛或相对当前基线产生显著退化则 **revert**，并将失败结果如实记录到文档。
4. **文档同步**：每轮实测必须同步更新 `docs/benchmark.md` / `docs/benchmark.en.md`、`docs/optimization-history.md` / `docs/optimization-history.en.md` 及 `docs/index.md` 图表。

---

## 6. 分支实现进展与 120s 短测探针记录（大测试待跑 / Large Runs Pending）

当前分支 `docs/dht-optimization-roadmap` 已完成 **P0、P1、P2、P3（含 P4 延迟归因）与 Stage G 流体配平** 全部代码实现与 120 项单元测试（`cargo test --lib` 全部通过），并在远端机 `bench-host`（`107.172.148.221`，1 vCPU，`--duration-secs 120 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30 --json`）完成了逐阶段 120s 短测探针验证：

| 阶段 / Commit | 核心改动 | 120s 均速（unique/s） | Unique 总量 | CPU | 峰值 RSS | `sample_ok` 率 | `sample_hashes_new` | 背压暂停 | 原始 JSON 路径 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| 基线 (`fdd7de5`) | 当前 `main` 基线对照 | 64.26 | 7,719 | 36.6% | 236.5 MiB | 50.0% | 82,371 | 12 | `/tmp/bench_rm0_base_120.json` |
| P0 (`cdfe66e`) | 分族截断更新回报最优超时（收敛至 `803/864ms`）+ Kanban 并发控制 | 66.17 | 7,948 | 36.4% | 243.3 MiB | 50.6% | 82,394 | 12 | `/tmp/bench_rm1_p0_120.json` |
| P1 (`da34098`) | 5s 年龄门控 Drop-Oldest Ring-LIFO + 弹出时写 `visited_ips`（`fresh_wait` p50/p95=24/128ms） | 63.48 | 7,630 | 36.7% | 240.1 MiB | 49.4% | 81,393 | 12 | `/tmp/bench_rm2_p1b_120.json` |
| P2 (`774fade`) | `requester` 1600 对齐 + 800ms 有界 Scrape + 交错对冲 + 贝叶斯最优停止 + 低收益重试门控 | 85.08 | 10,217 | 47.6% | 246.6 MiB | 48.9% | 118,647 | 0 | `/tmp/bench_rm3_p2b_120.json` |
| P3 (`8b8ada9`) | 32 桶分层 Ring-LIFO + 单位槽秒 UCB Bandit（5% 探索）+ Revisit 机会成本门槛 + P4 延迟归因 | 79.06 | 9,492 | 43.9% | 232.7 MiB | 58.7% | 125,039 | 7 | `/tmp/bench_rm4_p3b_120_1.json` |
| P3c #1 (`2c69130`) | 全链路流体配平：`get_peers_workers` 850 → 1400 + 延迟归因权重 10.0（连续验证 #1） | **102.46** | **12,312** | 66.6% | 269.6 MiB | 57.3% | 140,605 | 0 | `/tmp/bench_rm5_full_120_1.json` |
| P3c #2 (`2c69130`) | 同上（连续验证 #2，单 30s 窗峰值 116.2/s） | **100.38** | **12,056** | 67.6% | 266.8 MiB | 58.7% | 147,795 | 0 | `/tmp/bench_rm5_full_120_2.json` |
| **P3c 30min (`2c69130`)** | **1800s 回归验收（58 窗 JSONL；5m 分桶 114.3→121.6→115.4→119.9→121.9→112.8）** | **117.95** | **212,319** | 63.2% (峰 78.4%) | 273.0 MiB | 55.9% | 1,923,380 | 0 | `/tmp/bench_rm5_full_1800*.json*` |
| **P3c 4h (`2c69130`)** | **14400s 长跑验收（237 窗；逐小时 102.8→59.1→54.7→50.8，末 5m 51.84；Kanban 100→210）** | **66.66** | **959,927** | 35.2% (峰 77.3%) | 312.3 MiB | 38.0% | 7,700,113 | 0 | `/tmp/bench_rm5_full_4h*.json*`、`docs/data/phase4-4h.json` |
| Phase 4.1 #1 (`ff64fe2`) | Kanban 丢包率护栏 + 200k 价值感知复采池 + 非对称 45m/6h IP 冷却（120s 连续验证 #1） | **116.17** | **13,955** | 75.0% (峰 75.9%) | 241.5 MiB | 58.1% | 165,193 | 0 | `/tmp/bench_rm6_p41_120_r1*.json*` |
| Phase 4.1 #2 (`ff64fe2`) | 同上（120s 连续验证 #2） | **108.74** | **13,059** | 73.2% (峰 83.6%) | 244.6 MiB | 57.7% | 153,030 | 0 | `/tmp/bench_rm6_p41_120_r2*.json*` |
| **Phase 4.1 30min (`ff64fe2`)** | **1800s 回归验收（59 窗；5m 分桶 118.8→124.7→122.1→129.0→116.2→121.8；`rev_q=117,814/200k`）** | **122.17** | **219,920** | 70.5% (峰 87.5%) | 293.5 MiB | 58.5% | 2,061,610 | 0 | `/var/tmp/bench-archive/bench_rm6_p41_1800*.json*` |
| **Phase 4.1 4h (`ff64fe2`)** | **14400s 长跑验收（238 窗；逐小时 112.1→97.3→96.4→77.1，末 5m 64.68；Kanban 103→578；`rev_pop=918k`）** | **95.73** | **1,378,592** | 53.0% (峰 83.2%) | 360.1 MiB | 44.0% | 11,452,924 | 1 | `/var/tmp/bench_rm6_p41_4h_r2*.json*`、`docs/data/phase41-4h.json` |
| Phase 4.2 #1/#2 (`e5774a1`) | Kanban `L_max=1000` + `100ms` 补槽 + 低水位 `find_node` + 16M `metadata_seen`（120s ×2） | **104.90 / 104.41** | **12,605 / 12,537** | 75.0% / 74.3% | 263.9 / 247.9 MiB | 52.7% / 54.3% | 149k / 156k | 0 | `/var/tmp/bench_rm7_p42_120_r{1,2}*.json*` |
| **Phase 4.2 30min (`e5774a1`)** | **1800s 回归验收（59 窗；5m 分桶 121.0→127.8→127.1→125.7→122.1→126.2；`infS/kb` 82–87%；`rev_q=132k`）** | **124.82** | **224,693** | 75.5% (峰 86.3%) | 315.2 MiB | 54.1% | 2,250,437 | 0 | `/var/tmp/bench_rm7_p42_1800*.json*` |
| Phase 4.2 4h (`e5774a1`) | 14400s（前 2h 119.8/110.0，第 4h 因 45m 冷却锯齿饥饿跌至 42.2；由 4.2b 修复） | 90.69 | 1,305,901 | 55.9% (峰 83.6%) | 377.8 MiB | 36.6% | 11,398,462 | 1 | `/var/tmp/bench_rm7_p42_4h*.json*` |
| Phase 4.2b 120s/30m (`5af6fa3`) | `visited_ips` 15m/1M + Kanban `L_max=800` & `fq>=25%` 门控（120s: 100.0/107.6；30m: 118.96） | **118.96** | **214,150** | 76.7% (峰 86.9%) | 295.2 MiB | 56.7% | 2,283,516 | 0 | `/var/tmp/bench_rm8_p42b_1800*.json*` |
| **Phase 4.2b 4h (`5af6fa3`)** | **14400s 长跑验收（238 窗；逐小时 118.2→110.6→92.5→72.5；Kanban 106→652；`rev_q=151k`；`meta_rot=0`）** | **98.36** | **1,416,380** | 60.5% (峰 90.2%) | 387.1 MiB | 45.0% | 12,299,723 | 2 | `/var/tmp/bench_rm8_p42b_4h*.json*`、`docs/data/phase42b-4h.json` |

**实测迭代修正记录与 Phase 4.1 落地**：
- P1 初版无节制淘汰全量候选导致单核 CPU +3.1% 与 `udp_err=1158`，修正为 **5s 年龄门控 Ring-LIFO** 后 CPU 回到 36.7%、`udp_err=461` 且队首新鲜度控制在 24/128ms；
- P3 初版 96 桶在 120s 短跑中冷启动过度探索低响应 IPv6/FindNode 桶，收敛为 **32 桶**（`2 来源类 × 2 地址族 × 8 keyspace 扇区`，单桶 128 槽 = 4,096 总容量）+ 5% 探索保底后，`sample_ok` 跃升至 58.7%、RSS 降至 232.7 MiB；
- 解封 Stage M 与提升 Stage S 后，`get_peers`（850 workers）成为唯一 100% 满载瓶颈；扩容至 1,400 workers（共享单 UDP socket，零额外 FD）后，120s ×2 达 **102.46 / 100.38 /s**，30 分钟均速 **117.95 条/s**，**4 小时均速 66.66 条/s（959,927 unique，+20.5% vs Phase 3 Step 1，CPU 均值仅 35.24%，末 5 分钟 51.84/s）**；
- **Phase 4.1（`ff64fe2`）已通过 120s ×2、30m 与 4h 全量验收**：针对 4h 中后段 `8,192` Revisit 堆 20 分钟锁死、存活节点被 6–12h 封禁、以及 Kanban 单包 UDP 过早刹车，升级为 200k 双堆价值感知 Revisit 池（60% 份额上限）+ 非对称 45m/6h IP 冷却 + Kanban 丢包率护栏（`>= 25 & > 0.5%`）。120s ×2 跃升至 **116.17 / 108.74 条/s**，30 分钟刷新历史新高至 **122.17 条/s（219,920 unique）**，**4 小时均速跃升至 95.73 条/s（1,378,592 unique，+43.6% vs Phase 4，逐小时 112.1→97.3→96.4→77.1，末 5m 64.68/s，CPU 均值 53.04%，Kanban 平滑爬升 103→578）**。

> [!NOTE]
> Phase 4.1（`ff64fe2`）已通过 **120s ×2、30 分钟（1800s）与 4 小时（14400s）**全量实测验收（`duplicate_torrents=0`）；**24 小时超长跑待验证（pending validation）**。第 4 小时 Kanban 已逼近 `L_max=600` 而 CPU 仅 41.4%，后续 24h 迭代可评估进一步放宽 `L_max`。

---

## 7. 明确的非目标（Non-Goals）

- **不实现全状态精确 POMDP 或博弈论均衡求解器**：全网 DHT 图与去重集合不可观测，且公网无策略性对抗证据，不在核心路径引入高内存/高 CPU 的重型模型；
- **不以单指标局部最优替代终端目标**：减少 `frontier_dropped_full`、降低 `sample_timeout_rate` 或提高 `sample_hashes_new` 均不是最终目标，一切以同等约束下的 **exact unique metadata / s** 为准；
- **不合并多变量黑盒调参**：禁止将 P0–P3 打包在单次 commit 中验证，确保每一项收益与退化均可归因、可独立回退。

## 8. Phase 6 · 失败资源恢复（已观测，重试收益待验证）

以 24 小时内抓到的不同种子数验收。两轮长测首末四小时对比中，每秒完成的元数据任务数下降对应约 81%–82% 的对数吞吐降幅。详见[抓取率分解与跨轮回放](./math-model-and-optimization.md)第 1.1 节。

**研究问题**：首次元数据获取失败后，哪些 Hash 再次获得可尝试的 Peer，却被元数据去重跳过？其中有多少能通过一次额外尝试转化为新增唯一产出？

### 6.0 被动观测

在现有 crawl 参数后增加 `--observe-recovery`。默认关闭，开启后不改变请求、去重或调度策略。每个进程随机选取约 1/1024 的 Hash，同一 Hash 在本次运行中始终做相同的采样决定。按元数据处理完成的顺序记录首次结果，保留最多 32,768 个完整 Hash。仅导出聚合计数。

| crawl_stats 字段 | 口径 |
|---|---|
| `recovery_sampled_hashes` | 样本中首次完成元数据处理的不同 Hash 数，包含首次成功 |
| `recovery_first_failed` | 首次处理失败的不同 Hash 数 |
| `recovery_later_success` | 首次失败后在原策略下成功，含即时重试 |
| `recovery_blocked` | 首次失败至少 300 秒后、成功前，被元数据去重跳过的不同 Hash 数 |
| `recovery_blocked_announce` / `recovery_blocked_values` | 来自有效宣告或经过地址、失败缓存过滤的查询结果。两组可能重叠 |
| `recovery_blocked_then_success` | 被跳过后仍通过原策略成功的不同 Hash 数 |
| `recovery_overflow_events` | 容量不足时未纳入的处理事件次数。非零时应标记样本截断 |

在同一累计快照中，`recovery_blocked - recovery_blocked_then_success` 是仍未成功的候选数。单窗口差值可能为负，因为两件事可以跨窗口发生。候选可能是旧 Peer，且晚入组的 Hash 可观察时间更短。探针看不到被上游 Hash 过滤器直接丢弃的资源。禁止将候选数直接解读为损失量或乘以 1024 外推。

**[2026-12-28 · 24h](./benchmark.md)** · 24 小时样本中，首次失败的 12,651 个 Hash 有 2,840 个（22.45%）在至少 300 秒后遇到元数据去重拦截，其中 2,802 个来自查询结果，42 个来自宣告，4 个两者都有。受阻后在本轮内成功的为 0。首次失败后成功的 158 个包含即时重试。 候选可能包含旧 Peer，晚入组的观察期较短。额外重试的净收益待对照验证。

下一轮先用[详细观测脚本](./observability-math.md)分离已成功后的查询与首次出现未试端点的失败 Hash。两组的实际净收益均待验证。

### 6.1 随机对照方案（尚未启用）

1. 首次符合条件时按首个来源和时段分层，在层内随机分组并固定 Hash 的组别，按宣告和查询来源分别报告。对照组保留原策略，实验组最多额外尝试一次。排除已成功、在途、封禁和无效 Peer，保留失败缓存和现有背压限制。
2. 仅在空闲预算内尝试。独立记录获分配、预算拒绝、实际请求及成功数。按初始分组分析，包括未获预算的 Hash。每组统一观察 30 分钟，末尾随访不完整的样本单列。
3. 比较两组唯一成功比例、额外 TCP/UDP 成本及全局去重均速。共享资源会产生相互影响，需另做串行开关对照检查净收益。保持零重复并检查内存峰值和丢包。
4. 只在指定测试机上串行执行。120 秒双跑检查开销，无法覆盖 300 秒门槛。660 秒可检查延迟信号。30 分钟用于回归检查，完整随访和长尾收益需更长测试验证。
