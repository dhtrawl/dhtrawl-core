# DHT Crawler Optimization Roadmap

[简体中文](./roadmap.md) | English

This roadmap defines the next-stage (Phase 3.5 / Phase 4) **four-layer near-optimal engineering model** and **phased implementation plan** for `dhtrawl-core`, grounded in live public-DHT run data (12-hour crawl record and Phase 0–Phase 3 Step 1 benchmarks; see [benchmark.en.md](./benchmark.en.md) and [optimization-history.en.md](./optimization-history.en.md)) and a source-level quantitative audit. For full mathematical derivations, proof audits, and theorem statements, see [math-model-and-optimization.en.md](./math-model-and-optimization.en.md).

> [!IMPORTANT]
> This document strictly separates **measured facts / conservation-proven bounds** from **hypotheses pending validation**. Every optimization must follow the single-variable A/B workflow in `AGENTS.md` on `bench-host` (1 vCPU / 512 MiB) and pass regression gates before retention; regressions must be reverted and documented.

---

## 1. Objectives, Constraints, and Current Baseline

- **Objective**: Maximize exact-unique verified metadata yield $\mathbb{E}[|S_T \setminus S_0|]$ over a finite horizon $T$ (equivalently `unique_torrents_per_sec`) under strict resource budgets.
- **Target Hardware & Safety Guardrails**:
  - 1 vCPU / 512 MiB RAM (`bench-host`), `scaling_factor=10`, pure crawl mode;
  - Hard guardrails: bounded peak RSS ($< 0.85\,M_{\max}$), bounded FDs, near-zero `udp_rcvbuf_errors_delta`, compliance with BEP-51 revisit intervals and polite rate limits, and preserved inbound DHT serving.
- **Current Validated Milestones**:
  - 30-minute regression gate baseline: `b57dc31` (bench3) **22.12 torrents/s** (no new optimization may regress below this floor);
  - Phase 2.5 (2s sample timeout + 4096 LIFO Frontier + 16M Bloom): 4h **50.91 torrents/s** (733,125 unique);
  - Phase 3 Step 1 (dual-stack IPv4/IPv6 + inbound `announce_peer` + 2s `get_peers`): 4h **55.31 torrents/s** (796,483 unique);
  - 12-hour single run (`allow_ipv6=true`, `get_peers_timeout_ms=2000`): **33.07 torrents/s** (1,428,699 unique, avg CPU **19.0%**, peak RSS **296.3 MiB**).

---

## 2. Quantitative Bottleneck Diagnosis (Verified Facts)

Combining the 12h counters with the current implementation (`src/dhtcrawler/crawler.rs`, `src/dhtcrawler/frontier.rs`, `src/protocol/metainfo/requester.rs`), sample-path conservation and Little's Law establish the following structural bottlenecks without requiring stationarity assumptions:

### 2.1 Upstream `sample_sem` Saturation by 2s Timeouts (91.2%+ Slot-Seconds Lost)
- Code limits: `sample_sem = clamp(20 * scaling, 32, 200) = 200`; `frontier_sample_timeout` $\tau_S = 2.0\text{ s}$.
- 12h measurements: `sample_dispatched_total = 5,808,768` (134.5/s), `sample_fail_timeout = 3,939,771` (67.82%), `sample_ok = 1,813,469` (42.0/s).
- **Sample-path Little's Law lower bound**: Timeout requests alone lock up at least:

  $$\bar{I}_{S,\text{timeout}} \ge \frac{3{,}939{,}771 \times 2.0}{43{,}200.0015} = \mathbf{182.40\text{ / }200\text{ (91.20\%)}}$$

  Adding $43.26\text{ /s}$ responding requests (6.5–15.1 permits at 0.15–0.35s RTT) puts `sample_sem` utilization at **94.4%–98.8%** (consistent with the 187/200 in-flight residual at termination).
- **Downstream headroom**:
  - `get_peers` (850 workers): 586.4/s total (74.1/s fails $\le 148$ workers at 2s; 512.3/s ok $\approx 128$ workers at 0.25s) $\implies$ only **~32.5%** utilized;
  - `backpressure_pause` fired only **89 times** over 12 hours;
  - Average CPU was only **19.0%** on 1 vCPU, indicating substantial unused capacity.

### 2.2 `SampleFrontier` Tail-Drop + LIFO Bottom-Starvation
- Candidate arrival rate is $\approx 4{,}740\text{ /s}$ against a drain rate of $134.5\text{ /s}$ (**35:1 overload**), yielding a **96.67%** full-queue drop rate.
- `SampleFrontier::push_discovered` tail-drops when `queue.len() >= 4096`, while `pop_batch` (default `lifo = true`) pops at most 64 items from the back every 250ms.
- **Structural degradation**: Occupancy oscillates inside `[4032, 4096]`. Roughly **4,032 entries at the front sit unpopped for hours** (stale dead wood), reducing effective queue depth to 64; only the first ~15ms of each 250ms tick admits candidates, while the remaining **~94% of each tick blindly drops all arrivals**.

### 2.3 Long-Run Novelty Depletion Starves Downstream Under Static Concurrency
- Distinct-hash crawling follows a species-discovery decay with churn (Good–Turing / Gamma-Poisson): as cumulative seen hashes $M_t$ grow, novelty $\nu(M_t)$ monotonically declines (45.24% mean over 12h, lower in the tail).
- With static `sample_sem = 200`, upstream novel-hash supply shrinks with $\nu(M_t)$, starving `get_peers`, `metadata`, and CPU in later hours.

### 2.4 Metadata Concurrency Mismatch, Synchronous Scrape Hold, and 86% Failure Waste
- **4:1 semaphore oversubscription**: Both `metadata_workers` and `requester.semaphore` are set to `850`, yet each worker races up to **4 concurrent peers**, creating up to `3400 : 850` contention and `Busy` errors;
- **Synchronous `get_peers_scrape` hold**: After winning metadata, `fetch_metadata_request` still holds the worker to run a synchronous `get_peers_scrape` RPC;
- **Unbounded effort on dead hashes**: 12h `metadata_failed = 8,874,327` (**86.13%**), incurring `peer_timeout = 11,783,539` + `peer_io = 3,269,979` (>15M failed peer attempts) without posterior-based early stopping.

### 2.5 Address-Family Sample Efficiency Gap
- Over 12h, IPv6 `sample_ok` rate is `248,573 / 1,179,865 = 21.07%` versus IPv4 `1,564,896 / 4,628,903 = 33.81%`. Both currently share the same 2s timeout and an unweighted queue.

---

## 3. Four-Layer Near-Optimal Engineering Model

Rather than attempting an intractable full-state POMDP, we apply **timescale decomposition and Lagrangian relaxation** to produce four $O(1)$-overhead online control layers suitable for 1 vCPU / 512 MiB:

```mermaid
flowchart TD
    L0["Layer 0: Macro Fluid Bottleneck + Kanban Concurrency Balancing<br/>(Every 5s: adapt L_S from downstream queues, CPU, and UDP guardrails)"]
    L1["Layer 1: Truncated Renewal-Reward (Marginal Value Theorem)<br/>(Every 60s: solve per-family optimal tau_S* from sample_rtt histograms)"]
    L2["Layer 2: Drop-Oldest Ring-LIFO + 96-Bucket Knapsack-Bandit<br/>(Mark visited on pop + bang-per-buck UCB + revisit opportunity threshold)"]
    L3["Layer 3: Metadata Staggered Hedging + Bayesian Optimal Stopping<br/>(Semaphore alignment + K0=2 hedge + queue-aware f_max(q_M))"]

    L0 --> L1 --> L2 --> L3
    L3 -. "Queue watermarks / success rate / attribution feedback" .-> L0
    L3 -. "Delayed credit assignment (verified unique)" .-> L2
```

1. **Layer 0 (Macro Fluid + Kanban Balancing)**:
   Model novelty depletion via $\nu(M_t) = \nu_\infty + (1 - \nu_\infty)(1 + M_t/\kappa)^{-\alpha}$. Use a demand-pull Kanban controller to scale `sample` concurrency $L_S$ upward when downstream queues are starved and CPU/RSS/UDP guardrails are green, and step down rapidly on backlog, high CPU, or UDP drops.
2. **Layer 1 (Truncated Renewal-Reward Optimal Timeout)**:
   For each address family $f \in \{\text{v4}, \text{v6}\}$, maximize effective responses per slot-second:

   $$\tau_f^* = \arg\max_{\tau \in [\tau_{\min}, \tau_{\max}]} \frac{\hat{F}_f(\tau)}{\int_0^\tau (1 - \hat{F}_f(t))\,dt + c_{\text{overhead}}}$$

   The optimum satisfies hazard rate = average yield $h_f(\tau_f^*) = \Phi_f(\tau_f^*)$, solved directly on the existing 35-bucket `LiveObservations::sample_rtt` histograms.
3. **Layer 2 (Frontier Admission, Knapsack-Bandit & Revisit Threshold)**:
   - Switch to **Drop-Oldest Ring-LIFO** (evict oldest front entry on overflow; write `visited_ips` on pop/dispatch rather than push);
   - Partition candidates into 96 low-dimensional context buckets `(address_family, source_stage, id_prefix_4bit)` (< 16 KB), maintain discounted EWMA reward-per-slot-second $\hat{u}_c / \hat{w}_c$, and schedule via Discounted UCB with a 10% exploration floor;
   - Gate `schedule_revisit` with an opportunity-cost threshold: admit only when shrinkage-estimated revisit yield per slot-second (using `res.num` and observed novelty) $\ge \Phi_{\text{fresh}}$.
4. **Layer 3 (Metadata Staggered Hedging & Bayesian Optimal Stopping)**:
   - Align $W_M \cdot \bar{K}_{\text{eff}} \approx L_{\text{tcp}}$ and move `get_peers_scrape` off the critical worker path (or make it toggleable);
   - Replace simultaneous 4-way launch at $t=0$ with **Staggered Hedging** ($K_0=2$ initially, hedging after $\delta_h \approx 200\text{ ms}$ or immediate fast `Io` failure up to $K_{\max}=4$);
   - Apply a hierarchical Beta-Bernoulli optimal stopping cap $f_{\max}(q_M)$ indexed by `metadata_queue` pressure (try more peers when starved; fail-fast on dead hashes when backlogged).

---

## 4. Phased Implementation Roadmap (All Gains Pending Validation)

> Each item must land in an **isolated single-variable commit**. Every phase requires local unit tests + release build followed by progressive validation on `bench-host`.

### Stage 0 (Observability Gate)
- **Goal**: Capture fresh baselines (30m + 4h) with `--windows-jsonl` to calibrate P0–P3 parameters.
- **Required measurements**:
  - Per-family `sample_success_rtt_by_dht_family` histograms (calibrates $\tau_{\text{v4}}^*, \tau_{\text{v6}}^*$ and $c_{\text{overhead}}$);
  - Per-stage true `inflight`, queue `current`, and `slot-seconds`;
  - Read-only diagnostic: marginal metadata success rate by peer attempt index $k=1,2,\dots$ (calibrates $p(f)$ decay);
  - Windowed process CPU peak, `udp_rcvbuf_errors_delta`, and peak FDs.
- **Acceptance**: Zero throughput regression and bounded memory overhead.

### Stage 1 / P0: Kanban Dynamic `sample_sem` + Per-Family Adaptive $\tau_S^*$
- **Step P0a (Per-family static/adaptive sample timeout)**:
  - Split `sample_infohashes_frontier` timeout by v4/v6 and enable bounded periodic adaptation (e.g., $[0.8\text{s}, 2.5\text{s}]$ with smoothing/hysteresis) from `sample_rtt`.
  - Hypothesis (pending validation): Reclaims slot-seconds lost to dead nodes and raises `sample_ok/s` without triggering `udp_rcvbuf_errors`.
- **Step P0b (Kanban dynamic sample concurrency)**:
  - Replace static `sample_sem = 200` with a controlled dynamic permit budget (e.g., `[100, 600]`) driven by `hash_queue` / `metadata_queue` watermarks and CPU/UDP guardrails.
  - Hypothesis (pending validation): Counters long-run $\nu(M_t)$ depletion starvation and sustains higher mid/late-run throughput.

### Stage 2 / P1: `SampleFrontier` Drop-Oldest Ring-LIFO + Pop-Time `visited_ips`
- **Changes** (`src/dhtcrawler/frontier.rs`):
  - Evict oldest (`pop_front`) on full queue before `push_back`;
  - Check `visited_ips.contains(ip)` (plus bounded in-queue dedup) on push, and record `visited_ips.add(ip)` only on `pop_batch`;
  - Add `frontier_evicted_oldest` counter to preserve exact queue conservation in `observability_window`.
- **Hypothesis (pending validation)**: Eliminates the ~4,032-entry stale bottom and 94% tick blind-drop window, lowering candidate age and improving alive/novel-hash rate.

### Stage 3 / P2: Metadata Racing Overhaul & Bayesian Optimal Stopping
- **Step P2a (Concurrency alignment + optional/async `get_peers_scrape`)**:
  - Balance `metadata_workers` against `requester.semaphore` to remove 4× contention and `peer_busy`;
  - Add an `enable_scrape` flag or move scrape off the critical worker path for crawl-only workloads.
- **Step P2b (Staggered Hedging)**:
  - Launch $K_0=2$ peers at $t=0$ and hedge after $\delta_h \approx 200\text{ ms}$ (or fast `Io` error) up to $K_{\max}=4$.
- **Step P2c (Queue-aware optimal stopping $f_{\max}(q_M)$)**:
  - Cap per-hash peer attempts and retries dynamically based on `metadata_queue` pressure so dead hashes stop burning the 15s job budget.
- **Hypothesis (pending validation)**: Reduces `peer_timeout`, TCP SYN, and FD waste while increasing verified unique output per TCP slot-second.

### Stage 4 / P3: Contextual Knapsack-Bandit Scheduling & Revisit Threshold
- **Step P3a (Revisit opportunity-cost admission)**:
  - Gate `schedule_revisit` using `res.num`, shrinkage-estimated novelty, and the $\Phi_{\text{fresh}}$ baseline.
- **Step P3b (96-bucket Bang-per-Buck UCB scheduling)**:
  - Maintain bounded EWMA (reward / slot-second) per `(family, source_stage, id_prefix_4bit)` bucket with a 10% exploration floor, automatically balancing IPv4/IPv6 share and keyspace diversity.
- **Hypothesis (pending validation)**: Raises marginal novelty per sample and flattens the 24h long-run decay curve.

### Stage 5 / P4 (Medium/Long-Term Extensions)
- **Delayed credit assignment**: Upgrade Bandit rewards from intermediate `sample_hashes_new` to terminal **verified unique metadata** via `SourceObservations` (`source_generation`);
- **Fast-path inbound priority**: Reserve a dedicated fast lane for high-conversion inbound `announce_peer` `direct_peer` events;
- **End-to-end backpressure**: Extend fluid control to full-stack deployments (PostgreSQL write latency + HTTP API isolation).

---

## 5. Validation Gates, Protocol, and Rollback Rules

All work must strictly follow [AGENTS.md](https://github.com/dhtrawl/dhtrawl-core/blob/main/AGENTS.md):

1. **Environment isolation**: Build only on `build-host`; benchmark only on `bench-host` (1 vCPU / 512 MiB). Never run concurrent benches or kill an active long run; use uniquely numbered binaries and raw JSON/JSONL artifacts.
2. **Pre-commit checks**:
   ```bash
   cargo test --lib
   cargo build --release
   ```
3. **Progressive duration validation**:
   - **120s**: Two consecutive passing runs required to claim stability;
   - **660s $\to$ 1800s (30m) $\to$ 4h/5h $\to$ 24h** progression;
   - **Hard regression gate**: Any optimization averaging below **`b57dc31` baseline 22.12 torrents/s** over 30 minutes (or materially regressing vs. the latest Phase 3 Step 1 reference) must be **reverted** and documented.
4. **Bilingual doc sync**: Record every measured run in `docs/benchmark.md` / `docs/benchmark.en.md`, `docs/optimization-history.md` / `docs/optimization-history.en.md`, and `docs/index.md`.

---

## 6. Branch Implementation Status & 120s Short-Probe Results (Large Runs Pending)

Branch `docs/dht-optimization-roadmap` now implements **P0, P1, P2, P3 (including P4 delayed credit assignment), and Stage G fluid balancing** with 120 passing library unit tests (`cargo test --lib`). Progressive 120s short probes were executed on remote `bench-host` (`107.172.148.221`, 1 vCPU, `--duration-secs 120 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30 --json`):

| Stage / Commit | Key Change | 120s Avg (unique/s) | Unique Total | CPU | Peak RSS | `sample_ok` Rate | `sample_hashes_new` | Backpressure Pauses | Raw JSON Path |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| Base (`fdd7de5`) | Current `main` baseline reference | 64.26 | 7,719 | 36.6% | 236.5 MiB | 50.0% | 82,371 | 12 | `/tmp/bench_rm0_base_120.json` |
| P0 (`cdfe66e`) | Per-family Marginal-Value adaptive timeout (`803/864ms`) + Kanban concurrency | 66.17 | 7,948 | 36.4% | 243.3 MiB | 50.6% | 82,394 | 12 | `/tmp/bench_rm1_p0_120.json` |
| P1 (`da34098`) | 5s age-gated Drop-Oldest Ring-LIFO + pop-time `visited_ips` (`fresh_wait` p50/p95=24/128ms) | 63.48 | 7,630 | 36.7% | 240.1 MiB | 49.4% | 81,393 | 12 | `/tmp/bench_rm2_p1b_120.json` |
| P2 (`774fade`) | `requester` 1600 alignment + 800ms scrape cap + staggered hedging + Bayesian stopping + retry gate | 85.08 | 10,217 | 47.6% | 246.6 MiB | 48.9% | 118,647 | 0 | `/tmp/bench_rm3_p2b_120.json` |
| P3 (`8b8ada9`) | 32-bucket Ring-LIFO + Bang-per-Buck UCB Bandit (5% floor) + revisit gate + P4 delayed credit | 79.06 | 9,492 | 43.9% | 232.7 MiB | 58.7% | 125,039 | 7 | `/tmp/bench_rm4_p3b_120_1.json` |
| P3c #1 (`2c69130`) | Three-stage fluid balance: `get_peers_workers` 850 → 1400 + verified bonus 10.0 (consecutive #1) | **102.46** | **12,312** | 66.6% | 269.6 MiB | 57.3% | 140,605 | 0 | `/tmp/bench_rm5_full_120_1.json` |
| P3c #2 (`2c69130`) | Same binary (consecutive #2; peak 30s window 116.2/s) | **100.38** | **12,056** | 67.6% | 266.8 MiB | 58.7% | 147,795 | 0 | `/tmp/bench_rm5_full_120_2.json` |
| **P3c 30min (`2c69130`)** | **1800s regression gate (58-window JSONL; 5m buckets 114.3→121.6→115.4→119.9→121.9→112.8)** | **117.95** | **212,319** | 63.2% (pk 78.4%) | 273.0 MiB | 55.9% | 1,923,380 | 0 | `/tmp/bench_rm5_full_1800*.json*` |
| **P3c 4h (`2c69130`)** | **14400s long run (237 windows; hourly 102.8→59.1→54.7→50.8, last 5m 51.84; Kanban 100→210)** | **66.66** | **959,927** | 35.2% (pk 77.3%) | 312.3 MiB | 38.0% | 7,700,113 | 0 | `/tmp/bench_rm5_full_4h*.json*`, `docs/data/phase4-4h.json` |
| Phase 4.1 #1 (`ff64fe2`) | Kanban drop-rate guardrail + 200k value-aware revisit pool + asymmetric 45m/6h IP cooldown (120s #1) | **116.17** | **13,955** | 75.0% (pk 75.9%) | 241.5 MiB | 58.1% | 165,193 | 0 | `/tmp/bench_rm6_p41_120_r1*.json*` |
| Phase 4.1 #2 (`ff64fe2`) | Same binary (120s consecutive #2) | **108.74** | **13,059** | 73.2% (pk 83.6%) | 244.6 MiB | 57.7% | 153,030 | 0 | `/tmp/bench_rm6_p41_120_r2*.json*` |
| **Phase 4.1 30min (`ff64fe2`)** | **1800s regression gate (59 windows; 5m buckets 118.8→124.7→122.1→129.0→116.2→121.8; `rev_q=117,814/200k`)** | **122.17** | **219,920** | 70.5% (pk 87.5%) | 293.5 MiB | 58.5% | 2,061,610 | 0 | `/var/tmp/bench-archive/bench_rm6_p41_1800*.json*` |
| **Phase 4.1 4h (`ff64fe2`)** | **14400s long run (238 windows; hourly 112.1→97.3→96.4→77.1, last 5m 64.68; Kanban 103→578; `rev_pop=918k`)** | **95.73** | **1,378,592** | 53.0% (pk 83.2%) | 360.1 MiB | 44.0% | 11,452,924 | 1 | `/var/tmp/bench_rm6_p41_4h_r2*.json*`, `docs/data/phase41-4h.json` |
| Phase 4.2 #1/#2 (`e5774a1`) | Kanban `L_max=1000` + `100ms` pacing + low-water `find_node` + 16M `metadata_seen` (120s ×2) | **104.90 / 104.41** | **12,605 / 12,537** | 75.0% / 74.3% | 263.9 / 247.9 MiB | 52.7% / 54.3% | 149k / 156k | 0 | `/var/tmp/bench_rm7_p42_120_r{1,2}*.json*` |
| **Phase 4.2 30min (`e5774a1`)** | **1800s regression gate (59 windows; 5m buckets 121.0→127.8→127.1→125.7→122.1→126.2; `infS/kb` 82–87%; `rev_q=132k`)** | **124.82** | **224,693** | 75.5% (pk 86.3%) | 315.2 MiB | 54.1% | 2,250,437 | 0 | `/var/tmp/bench_rm7_p42_1800*.json*` |
| Phase 4.2 4h (`e5774a1`) | 14400s (H1–H2 119.8/110.0, H4 sawtooth starvation 42.2 under 45m cooldown; superseded by 4.2b) | 90.69 | 1,305,901 | 55.9% (pk 83.6%) | 377.8 MiB | 36.6% | 11,398,462 | 1 | `/var/tmp/bench_rm7_p42_4h*.json*` |
| Phase 4.2b 120s/30m (`5af6fa3`) | `visited_ips` 15m/1M + Kanban `L_max=800` & `fq>=25%` gate (120s: 100.0/107.6; 30m: 118.96) | **118.96** | **214,150** | 76.7% (pk 86.9%) | 295.2 MiB | 56.7% | 2,283,516 | 0 | `/var/tmp/bench_rm8_p42b_1800*.json*` |
| **Phase 4.2b 4h (`5af6fa3`)** | **14400s long run (238 windows; hourly 118.2→110.6→92.5→72.5; Kanban 106→652; `rev_q=151k`; `meta_rot=0`)** | **98.36** | **1,416,380** | 60.5% (pk 90.2%) | 387.1 MiB | 45.0% | 12,299,723 | 2 | `/var/tmp/bench_rm8_p42b_4h*.json*`, `docs/data/phase42b-4h.json` |

**Empirical Refinements & Phase 4.1 Validation**:
- Unthrottled Ring-LIFO overwrite in P1 added +3.1% CPU and raised `udp_err` to 1,158 under 10k/s arrival churn; gating eviction on **5s oldest-entry age** restored CPU to 36.7% and `udp_err` to 461 while bounding `fresh_wait` to 24/128ms.
- 96 context buckets in P3 over-explored sparse `FindNode`/IPv6 buckets during 120s cold start; collapsing to **32 buckets** (`2 source classes × 2 families × 8 keyspace sectors`, 128 slots/bucket = 4,096 total) with a 5% floor lifted `sample_ok` to 58.7% and lowered peak RSS to 232.7 MiB.
- Once Stage M was uncorked and Stage S yield jumped, `get_peers` (850 workers) became the sole 100%-saturated bottleneck; scaling `get_peers_workers` to 1,400 (shared single UDP socket, zero extra FDs) yielded **102.46 / 100.38 /s** (120s ×2), **117.95 /s** (30m), and **66.66 /s (4h, 959,927 unique, +20.5% vs Phase 3 Step 1, half the CPU at 35.24%, last 5m 51.84/s)**.
- **Phase 4.1 (`ff64fe2`) passed 120s ×2, 30m, and 4h validation**: Addressed the 8,192 revisit heap lockup at minute 20, 6–12h alive-node self-ban, and Kanban single-packet UDP over-braking via a 200k dual-heap value-aware revisit pool (60% share cap), asymmetric 45m/6h IP cooldown, and a kernel UDP drop-rate guardrail (`>= 25 & > 0.5%`). 120s ×2 rose to **116.17 / 108.74 /s**, 30m set a new record at **122.17 /s (219,920 unique)**, and **4h surged to 95.73 /s (1,378,592 unique, +43.6% vs Phase 4, hourly 112.1→97.3→96.4→77.1, last 5m 64.68/s, avg CPU 53.04%, Kanban smoothly climbing 103→578)**.

> [!NOTE]
> Phase 4.1 (`ff64fe2`) has passed **120s ×2, 30-minute (1800s), and 4-hour (14400s)** validation (`duplicate_torrents=0`). **24-hour runs remain pending validation.** Note that in Hour 4 Kanban approached `L_max=600` while CPU averaged only 41.4%, leaving room to evaluate a higher `L_max` in future 24h work.

---

## 7. Explicit Non-Goals

- **No exact global POMDP or game-theoretic equilibrium solver**: The global DHT graph and dedup state are unobservable, and public-DHT observations provide no evidence of strategic adversarial equilibrium;
- **No proxy-metric optimization**: Reducing `frontier_dropped_full`, lowering `sample_timeout_rate`, or increasing `sample_hashes_new` is never an end goal—only **exact unique metadata / s** under identical resource constraints counts;
- **No bundled multi-variable changes**: P0–P3 must never be merged in one untested bundle; every change must remain independently attributable and revertible.

## 8. Phase 6 · Recovery after metadata failure (retry yield pending validation)

Use distinct torrents delivered in 24h as the primary outcome. Comparing the first and last four hours of both runs, lower metadata completions per second account for about 81–82% of the log throughput decline. See [yield accounting and cross-run replay](./math-model-and-optimization.en.md), §1.1.

Which hashes receive another usable peer signal after an initial failure and then hit metadata deduplication? How many would yield unique metadata with one additional attempt?

### 6.0 Passive observation

Append `--observe-recovery` to the existing crawl arguments. The probe is off by default and leaves requests, deduplication and scheduling unchanged. A process randomly samples about one hash in 1,024 with consistent membership throughout the run. It tracks the first completed metadata outcome and retains up to 32,768 full hashes. Only aggregate counts are exported.

| crawl_stats field | Meaning |
|---|---|
| `recovery_sampled_hashes` | Distinct sampled hashes with a completed outcome, including initial successes |
| `recovery_first_failed` | Distinct hashes whose first outcome was failure |
| `recovery_later_success` | First failure followed by success under the original policy, including immediate retries |
| `recovery_blocked` | Distinct hashes skipped by metadata deduplication at least 300 seconds after first failure and before success |
| `recovery_blocked_announce` / `recovery_blocked_values` | Valid announcements and query results surviving address and failed-peer filtering. These sets can overlap |
| `recovery_blocked_then_success` | Distinct blocked hashes later recovered under the original policy |
| `recovery_overflow_events` | Outcome events excluded at capacity. Flag truncation if positive |

Within a cumulative snapshot, `recovery_blocked - recovery_blocked_then_success` counts unresolved candidates. Window differences can be negative when events span windows. Peers can repeat, late arrivals have shorter follow-up, and upstream hash suppression is invisible. Do not interpret the count as lost output or extrapolate by multiplying by 1,024.

**[2026-12-28 · 24h](./benchmark.en.md)** · Of 12,651 sampled hashes that failed initially over 24h, 2,840 (22.45%) hit metadata deduplication at least 300 seconds later. Query results accounted for 2,802 and announcements for 42, with four in both groups. None succeeded after a block during the run. The 158 later successes after initial failure include immediate retries. Candidates can include previously seen peers. Late arrivals had shorter follow-up. Net gains from extra retries need a controlled test.

Next, use the [detailed reader](./observability-math.en.md) to separate post-success lookups from failed hashes with untried endpoints. Net yield for both interventions remains unverified.

### 6.1 Randomized comparison (planned)

1. Randomize each eligible hash once within its first-source and enrollment-time stratum. Report announcements and query responses separately. Keep the original policy in control and allow at most one extra attempt in treatment. Exclude successful, in-flight and banned hashes and invalid peers. Honor the existing failed-peer cache and backpressure.
2. Use only idle capacity. Count assignments, budget denials, actual attempts and successes separately. Analyze by assignment including budget denials. Follow both arms for 30 minutes and report incomplete observations separately.
3. Compare unique success proportions, extra TCP/UDP costs and overall unique throughput. Run separate sequential on/off comparisons to check net benefit under shared capacity. Require zero duplicates and check peak memory and packet loss.
4. Run sequentially on the designated benchmark host only. Two 120-second runs check overhead. The 300-second gate requires a longer run such as 660 seconds. Use 30 minutes for regression checks and longer runs for full follow-up and sustained yield.
