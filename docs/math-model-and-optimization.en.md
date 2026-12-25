# DHT Crawler Mathematical Formulation, Proof Audit, and Near-Optimal Control

[简体中文](./math-model-and-optimization.md) | English

This document presents the **mathematical formulation, proof audit, sample-path bottleneck derivations, and four-layer near-optimal engineering control model** for the `dhtrawl-core` BitTorrent DHT crawler, mapped directly to the Rust implementation and live public-DHT measurements. See [roadmap.en.md](./roadmap.en.md) for the phased delivery plan, [observability-math.en.md](./observability-math.en.md) for metric definitions, and [benchmark.en.md](./benchmark.en.md) for full benchmark tables.

---

## 1. Problem Formulation and Structural Audit of the Full POMDP

### 1.1 Objective and Resource Constraints

On a dynamic, partially observable Kademlia DHT graph $G_t = (V_t, E_t)$ (node ID space $\{0,1\}^{160}$, hash space $\mathcal{H}=\{0,1\}^{160}$, dynamic peer set $P_t$), over a finite horizon $T$ with initial collected set $S_0$, let $M_{k+1}$ be the set of `info_hash`es that complete SHA-1 verification, pass filtering, and are delivered in decision interval $k$:

$$S_{k+1} = S_k \cup M_{k+1}, \qquad R_k = |M_{k+1} \setminus S_k|$$

The core objective is maximizing **expected exact-unique metadata yield** over horizon $T$ (equivalent to maximizing `unique_torrents_per_sec` for fixed $T$):

$$\max_{\pi \in \Pi_{\text{obs}}} J_T(\pi) = \mathbb{E}_\pi\!\left[\sum_{k=0}^{K-1} R_k\right] = \mathbb{E}_\pi\bigl[|S_K \setminus S_0|\bigr]$$

subject to hardware and protocol-politeness constraints:

- **Expected resource budgets**: $\mathbb{E}_\pi \sum_k c_{j,k} \le B_j$, $j \in \{\text{CPU seconds},\; \text{RX/TX bytes},\; \text{socket-seconds}\}$;
- **Hard capacity and concurrency limits**: $0 \le q_k^r \le C_r$, $0 \le \sum_f n_k^{r,f} \le L_r$, $\mathrm{RSS}(t) \le M_{\max}$, $\mathrm{FD}(t) \le F_{\max}$;
- **Rate limits & BEP-51 revisit compliance**: $N_v([t, t+w]) \le \rho_v w + \sigma_v$, $t_{\text{next}}(v) \ge t_{\text{last}}(v) + \ell_v$.

### 1.2 Six Structural Gaps in a Flat Constrained POMDP Formulation

Before deploying control on a 1 vCPU / 512 MiB host, six mathematical and modeling subtleties must be addressed:

1. **Timescale conflation**: A discrete-time macro action $a_k$ chosen every $\Delta = 60\text{ s}$ cannot enforce continuous-time sample-path hard constraints ($\mathrm{RSS}(t)$, $\mathrm{FD}(t)$, per-node leaky buckets, and event-level revisit intervals). The true structure is **hierarchical hybrid control**: a microsecond event-driven execution layer enforces hard constraints, while a slower layer updates shadow prices and control parameters.
2. **Exact boundary of CMDP strong duality**: In a finite-horizon CMDP over **randomized policies** $\pi_k(\cdot \mid \mathcal{F}_k)$, the feasible occupation-measure set is a convex polytope (Altman, 1999), so **discrete non-convex actions alone do not break strong duality**. Duality gaps arise instead from restricting to non-convex heuristic policy classes or adding sample-path / chance constraints that break belief-space linearity.
3. **Missing depletion / novelty state in aggregate CMDP**: If an aggregate state $z_k$ includes only window differences $\Delta C_{k-d:k}$ and omits **cumulative seen mass $M_k = |D_k|$** (or Bloom occupancy), species-discovery depletion renders $\bar{P}_k$ severely time-inhomogeneous and non-identifiable from a single run. Adding $M_k$ restores approximate time-homogeneity.
4. **Upstream saturation is already provable from 12h aggregates via sample-path Little's Law**: See Proposition 2 below—without stationarity or per-request RTTs, conservation laws establish a tight 91.20%–98.8% lower bound on `sample_sem` timeout lockup.
5. **AIMD mismatch**: AIMD targets inverted-U shared-link congestion collapse, whereas the dominant losses here are **dead-node timeout slot lockup (truncated renewal-reward)** and **three-stage pipeline imbalance**—better solved by **Marginal Value Theorem timeout control + Kanban demand-pull balancing**.
6. **Scope of game theory**: Fixed software rate limits and exogenous peer churn are captured by action-dependent stochastic response kernels; without evidence of strategic best-response by peers, Nash/stochastic game equilibria are unnecessary.

---

## 2. Conservation-Law Bottleneck Proofs (12h Record + Source Audit)

From the 12-hour run ($T=43{,}200.0015\text{ s}$, `unique=1,428,699`, `33.07/s`, avg CPU `19.0%`) and Phase 3 source code, three quantitative propositions follow directly:

### Proposition 1 (Frontier Conservation & 35:1 Overload)
- $\text{popped\_fresh}(5{,}619{,}151) + \text{popped\_revisit}(189{,}617) = 5{,}808{,}768 = \text{sample\_dispatched\_total}$;
- $\text{enqueued}(5{,}623{,}247) - \text{popped\_fresh}(5{,}619{,}151) = 4{,}096 = C_F$ (full at termination);
- Candidate arrivals run at $\lambda_{\text{in}} \approx 4{,}740\text{ /s}$ against drain $\mu_S = 134.5\text{ /s}$ (**35:1 overload**). In any overloaded finite queue with $\lambda_{\text{in}} \gg \mu_S$, the steady-state drop fraction is identically $1 - \mu_S/\lambda_{\text{in}} \approx 97\%$ independent of buffer size $C_F$. Moreover, `tail-drop + LIFO` pins occupancy in $[4032, 4096]$, stranding **~4,032 front entries indefinitely** and collapsing effective capacity to a single 64-node batch.

### Proposition 2 (Sample-Path Little's Law Lower Bound on `sample_sem` Lockup)
With `sample_sem` cap $L_S = 200$ and timeout $\tau_S = 2.0\text{ s}$, every `sample_fail_timeout` ($N_{\text{to}} = 3{,}939{,}771$) holds one permit for at least $\tau_S$ seconds. By the sample-path time-integral identity (boundary error $\le L_S\tau_S/T < 0.01$, requiring no M/M/1 or stationarity assumptions):

$$\bar{I}_S = \frac{1}{T}\int_0^T I_S(t)\,dt \ge \frac{N_{\text{to}}\cdot \tau_S}{T} + \frac{(N_{\text{ok}}+N_{\text{krpc}})\cdot \bar{W}_{\text{resp}}}{T} - \frac{L_S\tau_S}{T}$$

Substituting measured counts:

$$\bar{I}_{S,\text{timeout}} \ge \frac{3{,}939{,}771 \times 2.0}{43{,}200.0015} = \mathbf{182.40\text{ / }200\text{ (91.20\%)}}$$

Adding $43.26\text{ /s}$ responding requests (6.5–15.1 permits at $0.15\text{–}0.35\text{ s}$ RTT) gives **94.4%–98.8% saturation** (confirmed by the 187/200 in-flight residual at $t=T$). Meanwhile `get_peers` (850 workers) ran at only **~32.5%** utilization, average CPU was **19.0%**, and `backpressure_pause` fired just 89 times in 12 hours.

### Proposition 3 (Short-Run Downstream Contention & Correlated Failure)
In the high-novelty opening 120s window, three downstream losses dominate:
1. `metadata_workers = 850` each launch 4 parallel peer races against an `850`-permit `requester.semaphore`, queuing **~900 peer attempts internally** (`metadata_peer_attempt` peaking at `1,751`);
2. IPv4 vs. IPv6 `sample_ok` rates diverge sharply (`33.81%` vs. `21.07%` over 12h);
3. Metadata jobs fail **86.13%** of the time (with `alt_node` retries succeeding at only **3.38%**, ~1/4 of fresh hashes' 14%), because dead/fake torrents exhibit strongly correlated failure across peers.

---

## 3. Four-Layer Near-Optimal Engineering Control Model

Using **timescale decomposition + Lagrangian relaxation**, the intractable POMDP decomposes into four $O(1)$-overhead online layers:

```mermaid
flowchart LR
    subgraph Slow["Slow Timescale (5s – 60s)"]
        L0["Layer 0: Three-Stage Fluid Bottleneck<br/>+ Kanban Concurrency Balancing"]
        L1["Layer 1: Truncated Renewal-Reward<br/>Per-Family Optimal tau_f*"]
    end
    subgraph Fast["Fast Timescale (Per-Packet / 250ms Tick)"]
        L2["Layer 2: 32-Bucket Age-Gated Ring-LIFO<br/>+ Bang-per-Buck UCB + Revisit Gate"]
        L3["Layer 3: Metadata Staggered Hedging<br/>+ Bayesian Optimal Stopping f_max(q_M)"]
    end

    L0 -->|"Target L_S"| L2
    L1 -->|"tau_v4*, tau_v6*"| L2
    L2 -->|"High-yield node samples"| L3
    L3 -. "Queue watermarks / CPU / UDP guardrails" .-> L0
    L3 -. "Delayed credit (verified unique)" .-> L2
```

---

### Layer 0 (Macro Layer): Species-Depletion Three-Stage Fluid Model & Kanban Control

#### 1. Three-Stage Tandem Fluid Throughput Bound
Instantaneous exact-unique throughput is governed by the tightest stage or host resource:

$$
\Theta(t) = \min\!\Big(
\underbrace{\mu_{S,\text{ok}}(L_S,\tau_S)\cdot Y_S \cdot \nu(M_t) \cdot q_G \cdot q_M}_{\text{Stage S: Discovery supply}},
\;\;
\underbrace{\frac{L_G}{\bar{W}_G(\tau_G)}\cdot \frac{q_G q_M}{r_G}}_{\text{Stage G: get\_peers capacity}},
\;\;
\underbrace{\frac{L_{\text{tcp}}}{\bar{W}_{\text{job}}(K, f_{\max})}\cdot q_M(K, f_{\max})}_{\text{Stage M: Metadata capacity}},
\;\;
\underbrace{\frac{C_{\text{cpu}}^{\max}}{\sum_r \alpha_r c_r^{\text{cpu}}}}_{\text{CPU bound}},
\;\;
\underbrace{\frac{B_{\text{udp}}^{\max}}{\sum_r \alpha_r}}_{\text{UDP/FD bound}}
\Big)
$$

with **species-discovery novelty depletion** (Gamma-Poisson popularity mixture plus churn birth floor):

$$\nu(M_t) = \nu_\infty + (1 - \nu_\infty)\left(1 + \frac{M_t}{\kappa}\right)^{-\alpha}$$

#### 2. Structural Fluid Balance & Kanban Law
- **Structural balance**: Align `requester.semaphore` to `160*scaling` (1,600) to serve 850 `metadata_workers` under staggered hedging without internal queuing, and scale `get_peers_workers` to `140*scaling` (1,400, sharing the single UDP socket with zero extra FDs) to absorb uncorked Stage S supply.
- **Dynamic Kanban controller** (updates `sample` target $L_S \in [100, 600]$ every 5s):

$$
L_S \leftarrow \begin{cases}
\min(L_{\max},\; L_S + \Delta_+) & u_h < 0.15 \land u_m < 0.25 \land \text{CPU} \le 78\% \land \Delta\text{udp\_drop}=0 \land I_S \ge 0.75\,L_S \\
\max(L_{\min},\; \lfloor 0.85\,L_S \rfloor) & \Delta\text{udp\_drop} > 0 \lor \text{CPU} > 85\% \lor u_h > 0.55 \lor u_m > 0.65 \\
L_S & \text{deadband hold}
\end{cases}
$$

---

### Layer 1 (Timeout Layer): Truncated Renewal-Reward Theorem (Marginal Value Theorem)

For address family $f \in \{\text{v4}, \text{v6}\}$, let $F_f(t) = \Pr(T \le t)$ be the **sub-distribution** of sample response times (with dead-node defect $1 - p_f$ at $+\infty$, $p_f = F_f(\infty)$) and density $f_f(t)$. For timeout $\tau$, expected slot holding time is:

$$W_f(\tau) = \mathbb{E}[\min(T, \tau)] = \int_0^\tau \bigl(1 - F_f(t)\bigr)\,dt$$

By the Renewal-Reward Theorem, including fixed packet-emission overhead $c_{\text{overhead}}$ (Lagrangian shadow-price equivalent), effective responses per slot-second are:

$$\Phi_f(\tau) = \frac{F_f(\tau)}{\int_0^\tau \bigl(1 - F_f(t)\bigr)\,dt + c_{\text{overhead}}}$$

**Theorem 1 (First-Order Optimality Condition for Sample Timeout)**:
Setting $\Phi_f'(\tau_f^*) = 0$ yields the exact hazard-rate condition ($h_f(\tau) = \frac{f_f(\tau)}{1 - F_f(\tau)}$):

$$\boxed{h_f(\tau_f^*) = \Phi_f(\tau_f^*)}$$

**Interpretation & Unimodality**:
- This is Charnov's Marginal Value Theorem: wait for a still-silent node iff its instantaneous reply hazard rate $h_f(\tau)$ exceeds the average slot-second return $\Phi_f(\tau^*)$ of abandoning and sampling a fresh node.
- Because healthy internet RTT distributions (log-normal/gamma) mixed with a dead-node point mass at $+\infty$ have strictly decreasing hazard rate past the main RTT body, $\tau_f^*$ is the **unique global maximizer**.

**Online Discrete Solver**:
Every 15s, evaluate directly over the 35-bucket `LiveObservations::sample_rtt` histograms and `SAMPLE_RPC` completion counts for $b_k \in [768\text{ms}, 2500\text{ms}]$:

$$\tau_{f,\text{raw}}^* = \arg\max_{b_k} \frac{\hat{F}_f(b_k)}{\frac{1}{N}\sum_{i\le k} c_i m_i + (1 - \hat{F}_f(b_k)) b_k + c_{\text{overhead}}}, \qquad \tau_f \leftarrow (1-\alpha)\tau_f + \alpha \tau_{f,\text{raw}}^*$$

---

### Layer 2 (Frontier & Node Scheduling): Age-Gated Stratified Ring-LIFO + Knapsack-Bandit + Revisit Gate

#### 1. Age-Gated Drop-Oldest Ring-LIFO
- When a bucket is full and its oldest entry is `< 5s` old, take an $O(1)$ fast-path drop without touching Bloom/HashSet under the mutex (preventing CPU thrashing under 10k/s arrival churn). Once the oldest entry reaches $\ge 5\text{ s}$, evict it and admit the fresh arrival.
- Check `visited_ips.contains(ip)` read-only on push and write `visited_ips.test_and_add(ip)` only on `pop_batch` so evicted entries are never falsely burned into the 6h Bloom filter.

#### 2. 32-Bucket Contextual Knapsack-Bandit (Discounted Bang-per-Buck UCB)
Partition candidates into 32 context buckets ($32 \times 128 = 4{,}096$ exact total capacity; ~3 KB L1-resident state):

$$c = \bigl(\text{source\_class} \in \{\text{Sample}, \text{Other}\},\;\; \text{family} \in \{\text{v4}, \text{v6}\},\;\; \text{id\_prefix\_3bit} \in \{0..7\}\bigr)$$

Each arm maintains discounted EWMA ($\gamma = 0.995$) effective pulls $n_c^{\text{eff}}$, reward $R_c$, and slot-seconds $W_c$:
- Upstream feedback: $R_c \leftarrow \gamma R_c + \text{new\_hashes}$, $W_c \leftarrow \gamma W_c + \text{elapsed\_secs}$;
- **P4 delayed credit assignment**: When `SourceObservations::success` matches a first-time verified unique metadata torrent back to originating bucket $c$, add terminal bonus $R_c \leftarrow R_c + B_{\text{verified}}$ ($B_{\text{verified}} = 10.0$) at zero extra pull cost;
- **Selection policy**: Reserve a **5% mandatory exploration floor** (least-pulled non-empty bucket every 20th pop) and pick the remaining **95%** by discounted Bang-per-Buck UCB (Badanidiyuru et al., *Bandits with Knapsacks*):

$$I_c = \frac{R_c + 2.0}{W_c + 0.5} + \beta \sqrt{\frac{\ln(N_{\text{total}}^{\text{eff}} + 2)}{n_c^{\text{eff}} + 1.0}} \qquad (\beta = 1.0)$$

#### 3. Revisit Opportunity-Cost Gate
Given a BEP-51 response with $m$ samples, $k$ new hashes, advertised inventory $N$ (`res.num`), interval $\ell_v$, and RTT $r_v$:
- Reject immediately if $N \le m$ (inventory exhausted on first visit);
- Otherwise admit to the revisit heap iff expected revisit yield per slot-second (using shrinkage novelty $\frac{k+1}{m+2}$, remaining pool $\min(m, N-m)$, and survival decay $\hat{p}_{\text{stay}}(\ell_v)=e^{-\ell_v/3600}$) meets at least 85% of the fresh baseline $\Phi_{\text{fresh}}$:

$$\frac{\min(m, N-m)\cdot \frac{k+1}{m+2}\cdot \hat{p}_{\text{stay}}(\ell_v)}{\hat{p}_{\text{stay}}(\ell_v)\,r_v + \bigl(1 - \hat{p}_{\text{stay}}(\ell_v)\bigr)\tau_f} \ge 0.85\,\Phi_{\text{fresh}}$$

---

### Layer 3 (Metadata Racing): Staggered Hedging + Hierarchical Beta-Bernoulli Optimal Stopping

#### 1. Hierarchical Beta-Bernoulli Latent Availability & Optimal Stopping
Model per-torrent availability as a zero-inflated mixture $\theta_h \sim \pi_0\delta_0 + (1-\pi_0)\mathrm{Beta}(\alpha, \beta)$. After $f$ consecutive peer failures on hash $h$, posterior success probability $p(f)$ decreases strictly:

$$p(f) = \mathbb{E}[\theta_h \mid f \text{ failures}] = \frac{(1-\pi_0)\frac{\alpha}{\alpha+\beta+f}\prod_{j=0}^{f-1}\frac{\beta+j}{\alpha+\beta+j}}{\pi_0 + (1-\pi_0)\prod_{j=0}^{f-1}\frac{\beta+j}{\alpha+\beta+j}}$$

Using queue-indexed shadow price $\lambda_M(u_m)$, stop launching peers once $p(f) < \lambda_M(u_m)\cdot \bar{w}_{\text{peer}}$, freeing TCP slots for fresh $f=0$ hashes, and suppress 3.4%-yield `alt_node` retries whenever `hash_queue` or `metadata_queue` occupancy $\ge 15\%$.

#### 2. Staggered Hedging
Replace simultaneous 4-way TCP launches at $t=0$ with initial width $K_0 \in \{1, 2\}$, hedging up to $K_{\max} \in \{2, 4\}$ after $\delta_h = 200\text{ ms}$ (or immediately upon fast `Io` failure). Fast-winning torrents (first 2 peers win 77.5% of metadata) save 50%–75% of redundant TCP handshakes/FDs while adding at most $200\text{ ms}$ to slower peers.

---

## 4. Mapping to Source Code

| Layer / Component | Core Formula / Parameters | Source Location | A/B CLI Flags |
|---|---|---|---|
| **Layer 0**: Kanban sample concurrency | $L_S \in [100, 600]$, 5s tick, CPU/UDP/queue guardrails | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`KanbanSampleController`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-kanban-sample` |
| **Layer 0**: Three-stage fluid balance | `requester=1600`, `get_peers_workers=1400` | [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) (`Crawler::bind`, `spawn_get_peers_workers`) | `--scaling-factor` |
| **Layer 1**: Renewal-Reward optimal timeout | $h_f(\tau_f^*)=\Phi_f(\tau_f^*)$, 15s histogram solve, $[768, 2500]\text{ ms}$ | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`AdaptiveSampleTimeout`, `solve_optimal_timeout_ms`), [observation.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/observation.rs) | `--no-adaptive-sample-timeout`, `--frontier-sample-timeout-v6-ms` |
| **Layer 2**: 32-bucket age-gated Ring-LIFO | 5s eviction age + pop-time `visited_ips` | [frontier.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/frontier.rs) (`SampleFrontier`) | `--frontier-fifo`, `--frontier-queue-cap` |
| **Layer 2**: 32-bucket Knapsack-Bandit + P4 credit | $\gamma=0.995$, $\beta=1.0$, 5% floor, $B_{\text{verified}}=10.0$ | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`BanditScheduler`), [observation.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/observation.rs) (`SourceObservations::success`) | `--no-bandit` |
| **Layer 2**: Revisit opportunity-cost gate | $\text{revisit\_yield} \ge 0.85\,\Phi_{\text{fresh}}$ | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`should_schedule_revisit`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-revisit-gate` |
| **Layer 3**: Staggered hedging + optimal stopping + bounded scrape | $K_0=1\text{–}2 \to K_{\max}=2\text{–}4$, $\delta_h=200\text{ ms}$, $f_{\max}\in\{3,6,10\}$, 800ms scrape cap | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`metadata_race_plan`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) (`fetch_metadata_request`) | `--no-metadata-adaptive-race`, `--no-scrape` |

---

## 5. Live Public-DHT Verification Against Theoretical Predictions

Validated on remote `bench-host` (`107.172.148.221`, 1 vCPU / Debian 13, `scaling_factor=10`, `--allow-ipv6 --get-peers-timeout-ms 2000`, `120/120` unit tests passing; see [benchmark.en.md](./benchmark.en.md) and [roadmap.en.md](./roadmap.en.md)):

1. **Layer 1 Theorem 1 confirmed**: Baseline `sample_rtt` measured p50=192ms, p95=384ms (99.5% $\le 512\text{ ms}$). The online solver converged smoothly from `2000ms` to **`769ms / 769ms`** (`v4/v6`) while `sample_ok` rose from 50.0% to **55.92%** (jointly with Bandit).
2. **Layer 2 confirmed**: 5s age-gated 32-bucket Ring-LIFO bounded `fresh_wait` to **p50=24ms / p95=128ms** with 992,349 stale evictions over 30m and zero false Bloom burns; Bandit + delayed credit held 30m `sample_hashes_new` novelty at **82.81%** (1,923,380 / 2,322,544), while the revisit gate filtered 4,604 low-yield candidates.
3. **Layer 3 Bayesian decay confirmed**: Over 4h (959,927 verified unique torrents), empirical wins by peer attempt index were:

   $$[603{,}942,\; 200{,}888,\; 79{,}915,\; 47{,}064,\; 27{,}501,\; 18{,}844,\; 12{,}790,\; 22{,}113\text{ (8+)}]$$

   Attempt 1 won **59.6%**, attempts 1–2 won **79.4%**, and attempts 1–4 won **92.0%**, closely tracking hierarchical Beta-Bernoulli decay, with `peer_busy = 0`, `backpressure_pause = 0`, and `early_stop = 127,625`.
4. **End-to-end throughput & long-run validation**:
   - **120s ×2**: `64.26 /s` baseline → **`102.46 /s` & `100.38 /s`** (+56%–59%);
   - **30-minute (1800s)**: **`117.95 torrents/s`** (`212,319 unique`, `dup=0`, **5.33×** `b57dc31` 22.12 regression gate, **2.15×** Phase 2.5's 54.92), flat across all six 5-minute buckets (`114.3→121.6→115.4→119.9→121.9→112.8`), avg CPU 63.18% / peak 78.44%, peak RSS 273.0 MiB;
   - **4-hour (14400s)**: **`66.66 torrents/s`** (`959,927 unique`, `dup=0`, **+20.5%** vs Phase 3 Step 1's `55.31/s`, **5.20×** v0.2.12), hourly `102.8→59.1→54.7→50.8`, last 5m **`51.84 /s`** (+18.7% vs Phase 3 Step 1's `43.68/s`), avg CPU only **35.24%** (2.6× unique per CPU-second), peak RSS 312.3 MiB; as $\nu(M_t)$ declined, Kanban automatically scaled `sample` concurrency upward `100 → 130 → 170 → 210` as predicted by the fluid model;
   - **Phase 4.1 (`ff64fe2`, anti-decay fixes)**: Switched host kernel UDP backoff to a drop-rate guardrail (`>= 25 & > 0.5%`, retaining immediate backoff on process-local `raw_udp_drops > 0`), expanded the revisit pool to a 200k value-aware dual-heap (60% share cap), and split asymmetric alive/dead IP cooldowns (45m / 6h); live runs improved 120s ×2 to **`116.17 / 108.74 /s`**, set a new 30m record at **`122.17 /s`** (`219,920 unique`), and **surged 4h head-to-head throughput to `95.73 /s` (`1,378,592 unique`, `dup=0`, +43.6% vs Phase 4's `66.66/s`, hourly `112.1→97.3→96.4→77.1`, last 5m `64.68/s`, Kanban climbing `103→578`, avg CPU `53.04%`, peak RSS `360.1 MiB`)**;
   - **Phase 4.2 → 4.2b (`e5774a1`, `5af6fa3`, fine pacing & alive-IP cooldown alignment)**: Shortened frontier refill ticks `250ms → 100ms`, added tiered low-water `find_node` refill, and aligned `metadata_seen` to `16M / 0.5%` (`meta_rot=0`); initial `L_max=1000` with `45m` cooldown hit a new 30m record (**`124.82 /s`**) and strong H1–H2 (`119.8/110.0`), but hit `fq→0` sawtooth starvation in H4 (`90.69 /s`). Phase 4.2b shortened alive-IP cooldown to **`15m/1M`** (retaining `dead_ips` at `6h/4M`) and gated Kanban (`L_max=800`, `fq>=25%`), setting a **new 4h record of `98.36 /s` (`1,416,380 unique`, `dup=0`, +2.75% vs Phase 4.1, +47.6% vs Phase 4, hourly `118.2→110.6→92.5→72.5`, `12.30M` distinct hashes)**; **24h long run remains pending validation**.
