# Phase 6.5 · Choosing peers under a fixed connection cap

[中文](adaptive-peers.md) · [Full record](benchmark.en.md) · [Data and export](https://dhtrawl.github.io/page/#phase65hk-120-r2)

## Results from the original Hong Kong test host

Both arms in B share the adaptive scheduler. Only treatment reorders and replaces. The paired contrast measures first-job success. Replacement wins include short follow-up and do not measure net gains. Network conditions affect the host comparison. The baselines differed by 21.86/s and observed host throughput did not improve. The ranking interval spans zero. Keep this opt-in and hold longer runs. Next, switch only the dual-stack scheduler while retaining original ordering and compare verified throughput and CPU cost across repeated blocks on the same host.

Both B runs together yielded 24,184 complete 20 s pairs. Scored ordering succeeded 6,207 times and original ordering succeeded 6,141 times. 4,425 pairs succeeded only with scoring and 4,359 only with original ordering. Paired difference **+0.27 percentage points**, two-sided exact p = 0.48798. Assuming independent pairs, the approximate 95% interval is [-0.49, +1.03] percentage points.

Pooled unique rates were 64.76/s in baseline A and 61.13/s in experiment B (-5.61%). The equal-weight ABBA contrast was -3.63/s. Unique results per CPU second changed from 75.04 to 70.51.

| Run | Assigned T/C | T TCP/cap | C TCP/cap | Pairs | T only/C only | Delta pp | Tail wins/picks | Late wins/picks |
|---|---|---|---|---|---|---|---|---|
| R2 · B | 14373 / 14371 | 34,841 / 36,737 | 35,033 / 36,519 | 12,280 | 2,266 / 2,261 | +0.04 | 17 / 57 | 1 / 9 |
| R3 · B | 14576 / 14576 | 35,763 / 37,517 | 35,805 / 37,556 | 11,904 | 2,159 / 2,098 | +0.51 | 22 / 64 | 6 / 27 |

3,187 picks had endpoint history. Order changed on 1,088 picks. Weight updates favored IPv4 / IPv6 on 48 / 759 occasions. Tracking overflows totaled 0.

| Run | IPv6 sample starts/all | IPv6 metadata | Hash queue drops | UDP buffer errors |
|---|---|---|---|---|
| R1 | 3,207 / 8,351 | 2,610 | 0 | 0 |
| R2 | 7,068 / 8,302 | 6,128 | 0 | 0 |
| R3 | 5,494 / 7,609 | 5,405 | 0 | 0 |
| R4 | 5,532 / 7,200 | 7,243 | 0 | 0 |

[GitHub · 60ac516](https://github.com/dhtrawl/dhtrawl-core/commit/60ac516) · Git tree `6a8ebbb` · `/tmp/bitmagnet-bench11` · SHA-256 `545435b803d310133e85e69df219a9fce879c155317c762f707bd8bade6fa7d9`

Same binary. A uses the original path. B adds `--adaptive-peer-trial` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase65hk-6a8ebbb-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

The trial recorded 2,419 late replies for live jobs. Late candidates were picked 36 times and won 7 races. Candidates beyond the original cutoff were picked 121 times and won 39 races. Replies and picks do not map one to one. Some of those 46 wins could also have succeeded under original ordering. Ranking can also change which original candidates finish. Scored jobs issued 70,604 of 74,254 allowed starts and original jobs issued 70,838 of 74,075.

## Working back from verified output

[BEP 32](https://bittorrent.org/beps/bep_0032.html) describes two routing tables. A [measurement study of unreachable peers](https://www.jstage.jst.go.jp/article/transinf/E96.D/2/E96.D_249/_article/-char/en) discusses NAT, firewalls and temporary inactivity. After receiving an address, the crawler still needs to fetch and verify [BEP 9 metadata](https://www.bittorrent.org/beps/bep_0009.html). Host throughput counts distinct valid outputs per second. A paired success requires a successful first job within 20 seconds of enrollment, excluding retries.

### Endpoint scoring

Both arms contribute feedback. A verified winner that passes content checks receives a 1. Observed errors other than Busy receive a 0. Cancellations, unavailable permits and unresolved attempts supply no failure labels. Update decayed trials n and successes s for every label y. The family belongs to the endpoint. The key includes both IP and port.

```text
n ← d n + 1                  s ← d s + y
p_f = (s_f + 2) / (n_f + 20)      d_f = 0.999
p_i = (s_i + 3 p_f) / (n_i + 3)   d_i = 0.9
```

New endpoints inherit their family estimate. Decay runs on feedback events and the process starts cold. Priors and decay rates are experimental parameters. Slower winners can be censored by a racing request. Calibration remains unverified.

### Dual-stack sampling

Track the original sample source separately. On each sample completion for a family update N ← 0.999 N + new hashes and W ← 0.999 W. Failed samples add zero. Credit W asynchronously by one per attributable first resolution. Both weights stay at 1 until N reaches 128 in each family. Then weight only the exploitation term. Keep the original exploration bonus and every twentieth exploration opportunity.

```text
q_f = clamp((W_f + 12.8) / (N_f + 128), 0, 1)
w6 = clamp(2 q6 / (q4 + q6), 0.75, 1.25)
w4 = 2 − w6
```

Delayed rewards can cross windows. The scheduler uses q as a score. Actual dispatch shares also depend on bucket availability and exploration.

### Conditional optimum and implementation bounds

Assume a static pool with known independent success probabilities, equal costs and time for all K attempts to finish. A set S succeeds with probability 1 − ∏(1 − pᵢ). Replacing a selected endpoint a with a higher probability outsider b increases this by (p_b − p_a) times the failure probability of all remaining endpoints, a nonnegative quantity. Repeated exchanges yield the top K. With serial attempts and early success, expected attempts equal the sum of probabilities of reaching each step. Descending order minimizes each prefix failure probability and therefore minimizes expected attempts. Correlated failures, different delays, new arrivals and estimation errors limit this result. It proves no global optimum for the live network or family weights.

With m valid initial candidates freeze K = min(m, original attempt cap). Each pick requires fewer than K prior picks and increments the count exactly once. New replies extend only the candidate set. A seen set prevents duplicates. Take the current maximum score with stable ties. Issued connections stay in place. By induction TCP starts per job cannot exceed K. Concurrency limits, deadline and hedge timing remain unchanged. Replacement issues no extra lookup. Early success and job mix can change realized starts between arms.

Each pick scans at most m + 32 candidates. The FIFO history and follow-up table each hold up to 32,768 entries. Up to 4,096 live jobs can buffer 32 addresses each. CPU, realized traffic and memory require separate measurement.

## Estimation and reproduction

Run cold starts sequentially in A B B A order. In B, enroll nonempty first jobs with a lookup source. Pair adjacent jobs by lookup node family and randomize one per pair to scoring. Include pairs only after both 20 s deadlines. For b scored-only successes, c original-only successes and n complete pairs, the difference is (b − c)/n. Pool counts across the two B runs. For the [exact McNemar test](https://www.statsmodels.org/stable/generated/statsmodels.stats.contingency_tables.mcnemar.html), double the lower tail of a binomial B(b+c, 1/2) through min(b,c) and cap at 1. Report no p value without discordance.

The exact reference assumes independent pair signs and exchangeability under the null. The arms share caches, learning, queues and the network, so interference is possible. With four equally spaced host observations ABBA cancels linear drift but leaves abrupt variation. The trial cannot identify daily misses or the effect of deploying scoring to every job.

Run `python3 -B scripts/adaptive_peers.py` in the [page repository](https://github.com/dhtrawl/page) to reproduce calculations from public aggregates. Addresses, resource identifiers and network messages remain private.
