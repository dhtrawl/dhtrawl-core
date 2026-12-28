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

#### Measure distinct torrents delivered in one day

For equal hardware and starting state, maximize U, the number of distinct verified info hashes first delivered within 24 hours. Divide by actual elapsed seconds T for the rate. CPU, memory and request counts diagnose differences and check constraints. The pure crawl benchmark starts empty. It cannot measure additions to a populated database or establish uniqueness across runs.

**Locating the slowdown.** Let Q count successful `get_peers` queries, V responses retaining peers after filtering, and M completed metadata tasks. Difference cumulative counters over the same interval. When denominators are positive, cancellation gives

$$
\frac{U}{T}=\frac{Q}{T}\,\frac{V}{Q}\,\frac{M}{V}\,\frac{U}{M}.
$$

M/V is a flow ratio affected by direct announcements, retries and completions across boundaries. D counts `metadata_duplicate_skipped` events from both queries and announcements, including repeats. Its definition differs from V−M. Each row covers part of a continuous run using snapshots within 32 seconds of the indicated boundaries.

| Phase | Hours | Q/s | V/Q | M/V | U/M | D | New U | U/s |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 4.3 | 0–4 | 1,803.9 | 32.15% | 0.963 | 17.80% | 336,542 | 1,432,607 | **99.42** |
| 4.3 | 4–8 | 1,076.7 | 21.03% | 0.978 | 15.17% | 122,096 | 483,841 | **33.57** |
| 4.3 | 8–12 | 840.0 | 17.32% | 0.770 | 14.07% | 517,357 | 226,267 | **15.76** |
| 4.3 | 12–16 | 831.7 | 16.80% | 0.645 | 13.37% | 752,052 | 173,645 | **12.05** |
| 4.3 | 16–20 | 980.9 | 18.47% | 0.578 | 12.90% | 1,155,243 | 194,590 | **13.50** |
| 4.3 | 20–24 | 1,076.1 | 18.57% | 0.515 | 12.29% | 1,451,952 | 181,996 | **12.64** |
| 6 | 0–4 | 1,829.1 | 31.60% | 0.962 | 18.09% | 343,561 | 1,451,077 | **100.65** |
| 6 | 4–8 | 1,045.1 | 20.10% | 0.978 | 15.44% | 110,056 | 455,555 | **31.74** |
| 6 | 8–12 | 904.3 | 16.72% | 0.781 | 13.97% | 532,013 | 237,967 | **16.50** |
| 6 | 12–16 | 919.9 | 16.32% | 0.655 | 13.06% | 805,800 | 185,100 | **12.84** |
| 6 | 16–20 | 1,059.2 | 17.45% | 0.583 | 12.26% | 1,177,971 | 190,438 | **13.21** |
| 6 | 20–24 | 1,220.0 | 18.07% | 0.496 | 12.36% | 1,668,056 | 194,527 | **13.53** |

**Decline accounting.** Compare the first and last blocks. Denote each positive factor by x and the rate by R. Taking logs turns products into sums. Each share of the total log decline is

$$
s_i=\frac{\log(x_{i,\mathrm{first}}/x_{i,\mathrm{last}})}{\log(R_{\mathrm{first}}/R_{\mathrm{last}})},\qquad \sum_i s_i=1.
$$

In equation order the shares are 25.05%, 26.62%, 30.37%, 17.96% for Phase 4.3 and 20.18%, 27.85%, 32.98%, 18.99% for Phase 6. M/V is the largest individual term in both. Combining the first three terms gives M/T, accounting for about 82% and 81% of the log decline. This accounting depends on factorization. The shares do not measure recoverable yield.

**Cross-run replay.** Fit a coefficient by dividing total U by total M within each age band of one run. Multiply each observed hourly M in the other run by its matched coefficient. WAPE divides the sum of hourly absolute errors by observed daily U. Swap runs and repeat.

| Calibration → replay | One daily coefficient | Four-hour bands | Hourly bands |
|---|---:|---:|---:|
| 4.3 → 6 | 14.378% | 3.482% | 2.112% |
| 6 → 4.3 | 12.740% | 3.611% | 2.181% |

Hourly bands have the smallest errors in these replays. This tests conversion conditional on observed M. Both runs informed model selection. Validate on an independent third run before generalizing. The replay cannot forecast daily yield under an untested policy.

**Decision rule.** First record dedup hits by run hour, source, prior status (successful, in flight, failed or unknown) and peer novelty. Test whether suppressing repeated lookups of already successful hashes increases first-time useful work. Separately test one extra attempt after a failure with a new peer. Randomize order within serial pairs on the same bench-host and keep the 30-minute regression check. Record differences in global 24h distinct counts and actual rates per independent run pair. For treatment and control success sets A and B, partitioning gives

$$
|A|-|B|=|A\setminus B|-|B\setminus A|.
$$

Net gain requires additions to exceed losses. Aggregate logs give only the count difference. They cannot identify the two set differences or rule out network variation. One comparison cannot establish repeatability.

[48 cumulative snapshots](./data/yield-24h.json) · `python3 scripts/check-yield.py`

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
- **Dynamic Kanban controller** (updates `sample` target $L_S \in [100, 800]$ every 5s; Phase 4.1 upgraded kernel UDP backoff to a drop-rate guardrail $\text{udp\_overloaded} \equiv (\Delta\text{raw\_drop} > 0) \lor (\Delta\text{rcvbuf} \ge 25 \land \frac{\Delta\text{rcvbuf}}{\Delta\text{pkts}} > 0.5\%)$, and Phase 4.2b added a fresh-frontier supply gate $u_F \ge 0.25$ to prevent boom-bust over-draining):

$$
L_S \leftarrow \begin{cases}
\min(L_{\max},\; L_S + \Delta_+) & u_h < 0.15 \land u_m < 0.25 \land u_F \ge 0.25 \land \text{CPU} \le 78\% \land \neg\text{udp\_overloaded} \land I_S \ge 0.50\,L_S \\
\max(L_{\min},\; \lfloor 0.85\,L_S \rfloor) & \text{udp\_overloaded} \lor \text{CPU} > 85\% \lor u_h > 0.55 \lor u_m > 0.65 \\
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
| **Layer 0**: Kanban sample concurrency | $L_S \in [100, 800]$, 5s tick, UDP drop-rate guardrail + $u_F \ge 0.25$ supply gate | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`KanbanSampleController`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-kanban-sample` |
| **Layer 0**: Three-stage fluid balance + low-water `find_node` | `requester=1600`, `get_peers_workers=1400`, `100ms` pacing, tiered `48/96/s` refill | [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) (`Crawler::bind`, `find_node_loop`) | `--scaling-factor` |
| **Layer 1**: Dual-stage Renewal-Reward timeout | Stage S $[768, 2500]\text{ ms}$ (converges `769ms`) + Stage G $[800, 2000]\text{ ms}$ (converges `1025ms`) | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`AdaptiveSampleTimeout`, `solve_optimal_timeout_ms`) | `--no-adaptive-sample-timeout`, `--get-peers-timeout-ms` |
| **Layer 2**: 32-bucket Ring-LIFO + asymmetric IP cooldown + 200k dual-heap revisit | 5s eviction age, `visited_ips` `15m/1M` vs `dead_ips` `6h/4M`, 60% revisit share cap | [frontier.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/frontier.rs) (`SampleFrontier`) | `--frontier-fifo`, `--frontier-queue-cap` |
| **Layer 2**: 32-bucket Knapsack-Bandit + P4 credit | $\gamma=0.995$, $\beta=1.0$, 5% floor, $B_{\text{verified}}=10.0$ | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`BanditScheduler`), [observation.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/observation.rs) (`SourceObservations::success`) | `--no-bandit` |
| **Layer 2**: Revisit opportunity gate + 1-strike whale grace | $\text{revisit\_yield} \ge 0.85\,\Phi_{\text{fresh}}$; confirmed whales ($N\ge 200$) get $0.5/(m+2)$ 1-strike grace | [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`revisit_expected_yield_with_grace`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-revisit-gate` |
| **Layer 3**: Stage G dead-peer prefilter + passive `get_peers` + staggered hedging & stopping | Pre-filter `failed_peers` with immediate depth-1 fallthrough; low-water passive `get_peers`; $K_0=1\text{–}2 \to K_{\max}=2\text{–}4$, retry gate $\le 10\%$ & `attempts<=3` | [responder.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/protocol/dht/responder.rs), [control.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/control.rs) (`metadata_race_plan`), [crawler.rs](https://github.com/dhtrawl/dhtrawl-core/blob/main/src/dhtcrawler/crawler.rs) | `--no-metadata-adaptive-race`, `--no-scrape` |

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
   - **Phase 4.2 → 4.2b (`e5774a1`, `5af6fa3`, fine pacing & alive-IP cooldown alignment)**: Shortened frontier refill ticks `250ms → 100ms`, added tiered low-water `find_node` refill, and aligned `metadata_seen` to `16M / 0.5%` (`meta_rot=0`); initial `L_max=1000` with `45m` cooldown hit a new 30m record (**`124.82 /s`**) and strong H1–H2 (`119.8/110.0`), but hit `fq→0` sawtooth starvation in H4 (`90.69 /s`). Phase 4.2b shortened alive-IP cooldown to **`15m/1M`** (retaining `dead_ips` at `6h/4M`) and gated Kanban (`L_max=800`, `fq>=25%`), reaching **`98.36 /s` (`1,416,380 unique`, `dup=0`)** on 4h;
   - **Phase 4.3 (`c00cfff`, current `main` all-time 4h & 24h record)**: Added low-water passive `inbound_get_peers` harvesting, Stage G `failed_peers` pre-filtering with adaptive $\tau_{\text{gp}}^*$ (converging to `1025ms`), tightened Stage M retries ($\le 10\%$ & `attempts<=3`), and 1-strike whale grace. Measured **`121.53 /s`** on 30m (`218,779 unique`, `meta_ok/proc = 18.79%`), **`99.51 /s`** on 4h (`1,433,024 unique`, `dup=0`, 7.76× v0.2.12, last 5m `69.50 /s`), and **set a new all-time 24h record of `31.17 /s` (`2,692,946 unique`, `dup=0`, +57.8% vs Phase 2's `19.75/s`, 4.60× v0.2.9)**, replicating Hours 1–4 within `0.02%` (`99.49/s`), settling onto the H09–H24 birth-tracking plateau (`9.3–18.7/s`, last 6h `13.07/s`) with `14.01M` passive `in_gp_enq`, `36.72%` avg CPU, and `463.1 MiB` peak RSS (flat `429.7–432.5 MiB` across H09–H24).
   - **Phase 5 experimental branch (`feat/phase5-multi-id-passive-dht`, archived & falsified, not merged)**: Explored zone-partitioned virtual NodeIDs + lock-free batching Responder. Always-on 16-bit virtual IDs (5a) proved **50×** `announce_peer` amplification (`1.9 → 97/s`) but saturated 1 vCPU in 90s; 5b/5c added a closed-loop `passive_promote` thermostat and lock-free batching Responder, achieving **`q_drop=0`** and lower RSS (`363–391 MiB`), while 5c's 4h run (`95.24 /s`) uncovered the adversarial-DHT penalty of XOR-sorting `res_nodes` (`+75.7%` `gp_fail`). Phase 5d reverted the XOR sort (restoring 4h `gp_fail` to `15.0%`), but 4h throughput fell to **`86.01 /s` (`1,238,518 unique`, `-13.50/s` vs Phase 4.3)**, formally falsifying single-socket virtual NodeIDs on a 1 vCPU / `212 KiB rmem_max` host (`-54:1` net ROI).

---

## 6. Empirical Model Refinements (v2: Six Boundary Laws & Counter-Intuitive Findings)

Over 40+ hours of controlled head-to-head public-DHT experiments from Phase 4 through Phase 5d revealed **six physical boundary conditions and adversarial topology phenomena** absent from the original four-layer abstraction, elevating the framework to v2:

### Refinement 1: Finite Alive-Pool Cooldown Stability Inequality (Eliminating Sawtooth Starvation)

The original Layer 0 fluid bound implicitly assumed an unbounded supply of fresh BEP-51 nodes. Live measurements show reachable public-DHT BEP-51 nodes form a finite pool $N_{\text{alive}} \approx 3\times 10^5\text{–}5\times 10^5$ active IPs. For alive consumption rate $\mu_{S,\text{alive}}(L_S)$ and alive cooldown period $T_{\text{alive}}$, starvation-free steady state requires:

$$\mu_{S,\text{alive}}(L_S)\cdot T_{\text{alive}} \lesssim N_{\text{alive}} \qquad \land \qquad T_{\text{dead}} \gg T_{\text{alive}}$$

- **Empirical falsification (Phase 4.2 `e5774a1`)**: With $L_{\max}=1000$ and $T_{\text{alive}}=45\text{ min}$, the pool drained in 6–10 minutes and stalled for ~30 minutes waiting for discrete Bloom rotation (`fq → 0`), crashing Hour 4 to `42.2/s` (4h avg `90.69/s`).
- **Stable solution (Phase 4.2b `5af6fa3`)**: Splitting into **asymmetric IP filters** ($T_{\text{alive}}=15\text{ min}/1\text{M}$ vs. $T_{\text{dead}}=6\text{ h}/4\text{M}$) plus Kanban $L_{\max}=800$ and fresh-supply gate $u_F \ge 0.25$ eliminated sawtooth oscillation and lifted Hour 4 **+71.7%** to `72.5/s`.

### Refinement 2: Dual-Stage Renewal-Reward & Upstream Dead-Peer Pre-Filtering

Layer 1 Theorem 1 ($h_f(\tau^*) = \Phi_f(\tau^*)$) applies symmetrically to **Stage G (`get_peers`)**. With response-time sub-distribution $F_{G,f}(t)$, optimal `get_peers` timeout satisfies:

$$h_{G,f}(\tau_{G,f}^*) = \Phi_{G,f}(\tau_{G,f}^*) = \frac{F_{G,f}(\tau_{G,f}^*)}{\int_0^{\tau_{G,f}^*} (1 - F_{G,f}(t))\,dt + c_{G,\text{overhead}}}$$

- **Empirical confirmation (Phase 4.3 `c00cfff`)**: The online solver converged $\tau_{\text{gp}}^*$ from fixed `2000ms` to **`1025ms`**, increasing 4h `get_peers_ok` throughput **+18.3%** (`21.85M → 25.85M`).
- **Pre-filtering invariance**: Filtering `failed_peers` only inside Stage M wasted `2.89M` `metadata_no_peers` jobs in Phase 4.2b. Moving dead-peer filtering and deduplication upstream into Stage G turns all-dead depth-0 replies into immediate depth-1 lookups, stripping **8.73M** dead peers, slashing `metadata_no_peers` **-99.44%** (`2.89M → 16.3k`), and lifting Stage M conversion $q_M$ from `13.18%` to **`17.93%` (+36.0% relative)**.

### Refinement 3: Dual-Source Counter-Cyclical Supply (Active Stock + Passive Real-Time Stream)

Pure active BEP-51 crawling decays along $\nu(M_t)$ as cumulative seen mass $M_t$ grows. Upgrading Layer 0 to a **dual-source supply equation** couples active exploration with an exogenous real-time passive stream:

$$\Lambda_{\text{supply}}(t) = \underbrace{\mu_{S,\text{ok}}(L_S,\tau_S)\,Y_S\,\nu(M_t)}_{\text{Active BEP-51 stock crawl (decays with } M_t\text{)}} + \underbrace{\mathbf{1}_{\text{starved}}(u_h, u_m)\Bigl(\lambda_{\text{ann}}(t)\,\nu_{\text{ann}}(t) + \lambda_{\text{gp}}(t)\,\nu_{\text{gp}}(t)\Bigr)}_{\text{Passive inbound stream (exogenous churn floor, counter-cyclical)}}$$

- **Counter-cyclical gain (Phase 4.3 `c00cfff`)**: Passive `inbound_get_peers` injected `1.23M` unseen hashes over 4h with strong counter-cyclical acceleration (`H1 141k → H2 +215k → H3 +389k → H4 +487k`, ~135/s free supply in H4), raising H4 to **`79.45/s`** and **doubling the final 5m rate** (`34.14 → 69.50/s`).
- **Strict starvation gating (Phase 5b → 5c)**: Because passive `get_peers` requires DHT hops from a 2k KTable and single-peer `announce_peer` hits ~85% NATted home clients (~11.6% direct hit vs. 18.8% multi-peer active jobs), passive admission MUST be gated by $\mathbf{1}_{\text{starved}}$ (`hash_len < hash_low/8 && meta_len < metadata_low/8`) so it never dilutes Stage M or steals CPU during saturated Hour 1 (tightening this gate lifted 30m from `117.38` to `122.10/s` at `-4 pp` CPU).

### Refinement 4: Low-Novelty Bayesian 1-Strike Whale Grace

When late-run novelty falls to $\nu \approx 0.10$, a confirmed BEP-51 whale ($N \ge 200$, $m=8$) draws $k=0$ new hashes with binomial probability $(1-\nu)^m \approx 43\%$ purely from sampling noise. Replacing hard 0-new eviction with conservative Laplace shrinkage:

$$\hat{\nu}_v = \begin{cases} \frac{k + 1}{m + 2} & k \ge 1 \\ \frac{0.5}{m + 2} & k = 0 \land \text{zero\_streak}=0 \land N \ge 200 \\ 0 & \text{otherwise} \end{cases}$$

still gated by $\hat{\Phi}_{\text{rev}} \ge 0.85\,\Phi_{\text{fresh}}$, yields automatic regime switching: `0` triggers in the first 30m ($\Phi_{\text{fresh}} \approx 12\text{/s}$), self-activating `1,433` times in Hours 2–4 as $\Phi_{\text{fresh}} \to 1\text{/s}$ to sustain `revisit_queue = 167.6k/200k`.

### Refinement 5: Adversarial DHT Topology — Liveness-First Beats Geometric XOR-Sorting

Ideal Kademlia assumes uniformly live, honest peers, where sorting `res_nodes` by $d_{\text{XOR}}(n.\text{id}, h) = n.\text{id} \oplus h$ minimizes hop distance. On the live public DHT, however, Sybil nodes, honeypots, and stale crawlers deliberately occupy the closest XOR prefixes of popular hashes, while honest routers (e.g. libtorrent) return `res_nodes` ordered by **recent liveness**. True expected progress per hop is **liveness-weighted**:

$$n^* = \arg\max_{n \in \text{res\_nodes}} \; p_{\text{alive}}(n)\cdot \Delta d_{\text{XOR}}(n, h) \;\;\neq\;\; \arg\min_{n} \; d_{\text{XOR}}(n, h)$$

- **Controlled falsification (Phase 5c vs. Phase 4.3 & 5d)**: Adding `res_nodes.sort_unstable_by_key(|n| n.id.xor(&req.info_hash))` alone inflated 4h `get_peers_fail` by **+75.7%** (`4.26M → 7.48M`, `14.1% → 24.4%` failure rate), forfeiting `2.71M` `gp_ok` replies (and their downstream `SampleFrontier` node discoveries) and dropping 4h throughput from `99.51` to `95.24/s`. Reverting *only* the XOR sort in Phase 5d immediately restored `gp_fail` to **`16.6%–17.2%`**.

### Refinement 6: Single-Socket Zero-Sum UDP-Buffer ROI Law (Virtual NodeID Falsification)

Presenting $k$-bit zone-partitioned virtual NodeIDs (`id = base_id.with_prefix_from(target, k)`, $k=16 \Rightarrow 65{,}536$ deterministic zones) on the same UDP socket breaks the single-ID coverage ceiling, but creates **self-reinforcing routing-table feedback** and **zero-sum kernel UDP receive-buffer contention**:

1. **Lock-free batching execution plane (independent win)**: A single `recv_many(32)` + `try_send_to` Responder task, single-pass raw-IP SHA-256 tokens, and 1/16 sampled `KTable::put_hash` writes held **`query_queue_dropped = 0`** and lowered peak RSS by `35 MiB` (`398.0 → 363.1 MiB`) even under `11.06M` inbound `get_peers` (2.44× Phase 4.3);
2. **Closed-loop thermostat $u_{\text{virt}}(t) \in \{0, 1\}$** kept CPU bounded, yet **Phase 5d's 4h run formally falsified positive net ROI on a single-socket 1 vCPU host**:

$$\text{ROI}_{\text{virt}} = \frac{\Delta \Theta_{\text{passive}}}{\Delta \Theta_{\text{active\_lost}}} = \frac{+0.25\text{ /s}}{-13.50\text{ /s}} \approx \mathbf{-54 : 1}$$

- **Quantitative mechanism (Phase 5d 4h `86.01/s` vs. Phase 4.3 `99.51/s`)**: Just `7/238` thermostat pulses attracted **`+7.6M` extra inbound UDP packets** (`in_gp` `4.53M → 11.06M`, `valid_ann` `27.7k → 144.9k`). Under `rmem_max = 212 KiB`, this raised kernel `udp_rcvbuf_errors` by **`+41%`** (`568k → 802k`), repeatedly tripping Kanban's drop-rate guardrail and **halving active BEP-51 concurrency `Ls` in H2–H3** (`306→153`, `663→290`), forfeiting **`-1.70M` active new hashes (`-194,506` torrents)** while `144.9k` valid announces added only `+3,549` direct-peer torrents (`+0.25/s`).
- **Architectural boundary**: On a single-socket `rmem_max`-constrained host, active BEP-51 crawling and virtual-ID passive amplification are strongly negatively coupled. Zone-partitioned virtual IDs should only run on a **dedicated multi-core / separate-socket passive listener**, never sharing a single `212 KiB` kernel receive buffer with an active crawler.

---

### Phase 6 recovery opportunities and identification limits

The [24h sample](./data/phase6.json) comes from the passive probe in `e57edb3`. Each row uses the cumulative report nearest the hour. A hash enters the blocked set once and remains there after any later success.

| Approximate elapsed time | First failures | Blocked after at least 300 seconds | Later successes including immediate retries |
|---|---:|---:|---:|
| 4 h | 5,748 | 5 | 100 |
| 8 h | 7,920 | 11 | 123 |
| 12 h | 9,203 | 340 | 129 |
| 18 h | 10,960 | 1,376 | 144 |
| 24 h | 12,651 | 2,840 | 158 |

**Counting proof.** The blocked set B is the union of hashes blocked on query results V and announcements A. Inclusion–exclusion gives 2,802 + 42 − 2,840 = 4 in both sets, leaving 2,798 query-only and 38 announcement-only hashes. After the hour-12 snapshot, 2,500 hashes first entered B, or 88.03% of the final set. This difference dates first blocks only. It cannot measure time since first failure. Cumulative samples overlap and cannot serve as independent replications.

**Yield bounds.** Fix the 2,840 hashes and the original cutoff. Each hash has a binary success outcome. The observed policy produced zero successes after blocking. Summing the binary outcomes bounds additional unique successes within this set under a one-extra-attempt policy between 0 and 2,840. Both extremes fit the passive data because the probe issued no extra attempts. These counts alone cannot narrow the bounds. They exclude potential displacement of other requests and cannot be scaled by the sampling denominator.

**Next test.** Prioritize distinguishing new from repeated query peers. Stratify by first trigger source and enrollment period. Randomly split hashes within each stratum into fixed groups differing in size by at most one. Record delay from failure to blocking, in-flight status, budget denials, actual attempts, successes, CPU time and traffic in aggregate only. Allow 30 minutes of follow-up and report later enrollments separately. Compute success rate differences by assignment, keeping budget denials in the denominator.

$$
\widehat{\Delta}=\sum_h \frac{N_h}{N}
\left(\frac{S_{h,1}}{N_{h,1}}-\frac{S_{h,0}}{N_{h,0}}\right).
$$

For each stratum h, N counts fully followed assignments and S counts successful hashes. Arm 1 allows one extra attempt and arm 0 keeps the original policy. Both arms need observations. With random assignment and no interference, each arm mean is unbiased for its stratum potential-outcome mean by equal inclusion probability. Shared CPU and bandwidth can violate this assumption. Repeat serial on/off runs in randomized order and compare paired differences in unique/s, CPU/unique, UDP drops and peak RSS. Report uncertainty across independent run pairs. The CPU ceiling in §7.4 depends on an assumed unit cost and utilization. It cannot prove global optimality.

## 7. Physical System Boundaries & Asymptotic Optimality Bounds (v2.1)

While Section 6 refined the 0–4h dynamics and adversarial DHT topology from controlled experiments, four physical boundary equations close the mathematical framework across **24h+ horizons, memory sizing, kernel UDP burst drops, and the single-vCPU throughput ceiling**.

### 7.1 24h+ Dual-Regime Conservation Bound (Stock-Mining vs. Birth-Tracking)

The depletion curve $\nu(M_t)$ models finite-stock species discovery, whereas over 24h+ horizons the public DHT simultaneously exhibits a **finite reachable torrent stock** $N_{\text{stock}}$ and an **exogenous torrent birth/re-seeding rate** $\lambda_{\text{birth}}$. Any policy's cumulative exact-unique yield over horizon $T$ obeys the dual-regime conservation bound:

$$\int_0^T \Theta(t)\,dt \;\le\; N_{\text{stock}}\bigl(1 - e^{-\mathrm{cov}(T)}\bigr) + \lambda_{\text{birth}}\cdot T$$

where $\mathrm{cov}(T) \ge 0$ denotes cumulative effective coverage of the reachable stock over $[0, T]$. Differentiating with respect to $T$ bounds instantaneous exact-unique throughput:

$$\Theta(T) \;\le\; N_{\text{stock}}\,e^{-\mathrm{cov}(T)}\,\frac{d\,\mathrm{cov}(T)}{dT} + \lambda_{\text{birth}}$$

This establishes a **two-regime phase transition**:

1. **Stock-Mining Regime (e.g. Hours 0–4)**: $e^{-\mathrm{cov}(T)}$ remains substantial, so throughput is governed by active BEP-51 coverage speed $\frac{d\,\mathrm{cov}}{dT}$ and single-vCPU pipeline efficiency (Phase 4.3 4h measured `115.2 → 108.6 → 95.2 → 79.5 /s`, collecting `1,433,024 unique` in 4h);
2. **Birth-Tracking Asymptote ($T \to \infty$)**: Once $\mathrm{cov}(T)$ saturates the stock, steady-state exact-unique throughput of any crawler is strictly bounded by the exogenous public-DHT birth rate:

$$\lim_{T \to \infty} \Theta(T) \;\le\; \lambda_{\text{birth}}$$

This explains the physical origin of the late-run novelty floor $\nu_\infty$: it is not crawler degradation, but the inevitable transition from mining existing stock to tracking real-time torrent births. **Phase 4.3's 24-hour live run (`2026-12-27`, `2,692,946 unique` / `31.17 /s`, `dup=0`) directly confirmed this dual-regime transition**:
- **H01–H04 (Stock-Mining Regime)**: `115.3 → 106.9 → 97.0 → 78.7 /s` (`1,432,607 unique` in the first 4 hours = `53.2%` of the 24h total);
- **H05–H08 (Depletion Transition)**: `47.7 → 38.0 → 27.8 → 21.0 /s` (novelty `new%` declining from `10.0%` to `3.3%`);
- **H09–H24 (Birth-Tracking Asymptote)**: Stabilized in the **`9.3–18.7 /s`** diurnal band (last 6h avg **`13.07 /s`**, last 1h `10.38 /s`), empirically pinning the single-host reachable public-DHT birth/re-seeding floor at $\lambda_{\text{birth}} \approx \mathbf{10\text{–}15\text{ unique/s}}$ (~`0.9–1.3M` torrents/day), with passive `inbound_get_peers` supplying `157–240/s` at zero Stage S cost across H13–H24 (`14.01M` total).

### 7.2 Two-Generation Rotating Bloom Filter Memory–FP–Rotation Coupling Law

`dhtrawl-core` uses **two-generation rotating Bloom filters** (`current` + `previous`) for both `IgnoreHashes` (`16M / 0.5% / 24h`) and `metadata_seen` (`16M / 0.5% / 24h`) to deduplicate tens of millions of hashes inside a `512 MiB` budget without cold-reset amnesia. Their memory footprint, effective false-positive (silent skip) rate, and zero-early-rotation capacity satisfy three coupled equations:

$$M_{\text{bloom}} = 2 \cdot \frac{-C_B \ln p_{\text{fp}}}{8\,(\ln 2)^2}\text{ bytes}, \qquad p_{\text{fp,eff}} = 1 - (1 - p_{\text{fp}})^2 \approx 2\,p_{\text{fp}}$$

$$C_B \;\ge\; \lambda_{\text{insert}} \cdot T_{\text{rot}} \qquad \text{(zero capacity-triggered early rotation)}$$

- **Production calibration**: Plugging in $C_B = 16\times 10^6$, $p_{\text{fp}} = 0.005$, and $T_{\text{rot}} = 24\text{ h}$:
  - Each element requires $-\ln(0.005)/(\ln 2)^2 \approx 11.03\text{ bits}$ (`21.03 MiB` per generation), so a full two-generation filter uses $M_{\text{bloom}} \approx \mathbf{42.1\text{ MiB}}$ (`~84.1 MiB` combined for `IgnoreHashes` + `metadata_seen`);
  - Querying both generations caps the effective false-positive rate at $p_{\text{fp,eff}} \approx \mathbf{1.0\%}$ (exact `0.9975%`);
  - **Empirical validation (4h & 24h)**: In Phase 4.1, an undersized `metadata_seen` (`4M`) triggered mid-run rotations (`meta_rot > 0`); resizing to `16M / 0.5%` achieved `meta_rot = 0`, `ig_rot = 0`, `dup = 0` over 4h. In **Phase 4.3's 24h run**, the sizing law was confirmed quantitatively: `IgnoreHashes` absorbed `sample_hashes_new (31.96M) + inbound_get_peers_new (14.01M) = 45.97M` inserts, triggering **`ig_rot = 5`** (at H06/H09/H14/H18/H22) as expected beyond `16M`, while `metadata_seen` stayed at **`m_rot = 0`** through H23 (1 time-rotation at H24) and caught `4.34M` duplicates, maintaining **`dup = 0`** and flat `429.7–432.5 MiB` RSS from H09 through H24 (peak `463.1 MiB`).

### 7.3 Single-Core Kernel UDP Buffer Scheduling-Jitter Burst Inequality

On a Linux single-UDP-socket host, effective receive-buffer capacity is bounded by `SO_RCVBUF` and `net.core.rmem_max` (the kernel doubles the requested size to account for `skb->truesize`; on `bench-host`, `rmem_max = 212,992 B` gives $B_{\text{rcvbuf}} \approx 416\text{ KiB}$). Let $\lambda_{\text{udp}}$ be aggregate inbound packet rate, $\bar{S}_{\text{skb}}$ average kernel `skb` accounting size (`~768–1024 B` including `sk_buff` metadata), $\Delta t_{\text{sched}}$ worst-case single-vCPU scheduling/event-loop preemption pause, and $\kappa_{\text{burst}} \ge 1$ a burstiness factor. Zero kernel `udp_rcvbuf_errors` requires:

$$\lambda_{\text{udp}} \cdot \bar{S}_{\text{skb}} \cdot \Delta t_{\text{sched}} \cdot \kappa_{\text{burst}} \;\le\; B_{\text{rcvbuf}} = 2\,\text{rmem\_max}$$

- **Super-linear drop amplification**: On 1 vCPU, increasing $\lambda_{\text{udp}}$ simultaneously raises CPU utilization and stretches the scheduling tail $\Delta t_{\text{sched}}$, making the left-hand side grow **super-linearly**. This quantitatively explains Phase 5d's 4h collapse: `+7.6M` extra inbound UDP packets (`~+17%` total rx) drove `udp_rcvbuf_errors` up **`+41%`** (`568k → 802k`), repeatedly tripping Kanban's drop-rate guardrail, halving active `Ls`, and costing `-13.50 /s` net;
- **Separating algorithmic limits from OS limits**: Even with zero userspace drops (`query_queue_dropped = 0` in Phase 5d's lock-free batching Responder), a `212 KiB` `rmem_max` socket cannot absorb virtual-ID inbound bursts. Raising `rmem_max` to `8 MiB` expands $B_{\text{rcvbuf}}$ by **`~38×`**, cleanly separating an OS `sysctl` ceiling from algorithmic control limits.

### 7.4 Conditional single-core throughput bound

Let T be elapsed seconds, C process CPU seconds and N positive unique verified results. With utilization U = C/T and unit cost c = C/N, throughput N/T equals U/c by cancellation. If utilization stays at or below a chosen budget and unit cost stays at or above a positive floor, division gives the bound below. Here we use the observed mean cost as a scenario assumption. The 78–80% budget is a scheduling target.

$$\Theta_{\text{ceil,1vCPU}} = \frac{U_{\text{safe}}}{\bar{c}_{\text{unit}}}$$

- **Calibrated directly from Phase 4.3 4h (`c00cfff`, `bench-host` 1 vCPU)**:
  - Over `14,400 s` at `61.53%` avg CPU, total CPU consumed was $14{,}400 \times 0.6153 = \mathbf{8{,}860.3\text{ CPU-s}}$;
  - Total exact-unique yield was $\mathbf{1{,}433{,}024\text{ unique}}$ (`dup = 0`);
  - Empirical unit CPU cost:

$$\bar{c}_{\text{unit,4h}} = \frac{8{,}860.3\text{ s}}{1{,}433{,}024} \approx \mathbf{6.18\text{ ms CPU / unique torrent}}$$

  - Substituting $U_{\text{safe}} = 78\%\text{–}80\%$ gives this conditional bound:

$$\Theta_{\text{ceil,1vCPU}} = \frac{0.78\text{–}0.80}{0.00618\text{ s}} \approx \mathbf{126.2\text{–}129.4\text{ torrents/s}}$$

**Cross-check.** At 24h, Phase 4.3 used 36.72% CPU at 31.17/s (11.78 ms/unique). Phase 6 used 37.88% at 31.42/s (12.06 ms/unique). The 4h mean cannot establish a cost floor across durations. The 30-minute results of 121.53/s and 124.82/s therefore leave the achievable improvement open. Two options to test are

  1. **Reducing $\bar{c}_{\text{unit}}$ itself** (zero-copy bencode, batched `recvmmsg`/`sendmmsg`, or cherry-picking Phase 5's lock-free batching Responder without single-socket virtual NodeIDs);
  2. **Lifting host physical boundaries** (larger `rmem_max`, multi-vCPU parallelism, or splitting active BEP-51 crawling and passive zone-partitioned virtual-ID listening onto separate sockets/cores).
