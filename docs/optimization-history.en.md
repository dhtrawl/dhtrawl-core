# Optimization History and Benchmark Scripts

[English](./optimization-history.en.md) | [简体中文](./optimization-history.md)

This document records the 11 optimization milestones of the `bitmagnet-rs` DHT crawler, ineffective/rollback directions, and benchmark/observation script usage. See [benchmark.en.md](./benchmark.en.md) for test conditions, standard commands, and full results.

## Hong Kong · 40% CPU quota diagnostic

Main `16ec5ef` completed 30 minutes alone under a 40% single-core service quota. Across 345 observations, mean service CPU was 39.02%. Throttling affected 16,522 of 18,047 periods and totaled 754.3 seconds. Available memory reached a low of 283.0 MiB with 0.000 seconds of full memory pressure. Container and service OOM kill counters rose by 0 and 0 respectively.

The quota was intentional. Without previous host events, CPU overload and OOM remain unconfirmed explanations for the earlier interruption. This diagnostic is excluded from normal throughput comparisons. The table shows mean and peak window process CPU, then final and peak RSS.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [1800 A](https://dhtrawl.github.io/page/#pr2diag-1800) | 38,920 / 38,920 | 21.61 | 38.15 / 41.23 | 187.05 / 190.48 | 2,048 / 842 | 25,424 / 23,025 | 386,586 / 60,567 | 693,447 | 0 / 0 |

`TOKIO_WORKER_THREADS=1` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `--duration-secs 1800` · `CPUQuota=40%` · `/var/tmp/pr2diag-16ec5ef-20270101/1800.{summary.json,jsonl}` · `resources.csv` · `quota.log` · `lifecycle.log`

## Phase 6.9 · Startup checks

Two serial 120-second runs used the main selection rule. The first 30 minutes are warm-up. After warm-up, adjacent 30-second blocks randomize whether to offer one additional slot to an eligible revisit when the usual cap is reached and fresh nodes are queued. The fresh frontier uses the main scheduler in both arms.

| Run | Total / unique | Unique/s | CPU mean / peak % | RSS end / peak MiB | KTable nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / drops | Marked dispatches |
|---|---|---|---|---|---|---|---|---|
| [120-r1](https://dhtrawl.github.io/page/#phase69-120-r1) | 11897 / 11897 | 99.06 | 78.26 / 88.80 | 231.38 / 236.92 | 2048 / 873 | 11172 / 150719 / 12701 | 248446 / 11897 / 0 | 0 |
| [120-r2](https://dhtrawl.github.io/page/#phase69-120-r2) | 12598 / 12598 | 104.96 | 78.84 / 85.69 | 238.61 / 238.61 | 2050 / 762 | 12056 / 165518 / 12516 | 271672 / 12598 / 0 | 0 |

`/var/tmp/phase69-256d83a-20270102/120-r{1,2}.{summary.json,jsonl}` · `--revisit-budget-trial --allow-ipv6 --scaling-factor 10 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · Fresh-node selection

Pairs of adjacent 30-second blocks use randomized order. Control uses the main scoring rule. Treatment learns only from fresh dispatches and scores new hashes per RPC second. Both policies observe the same traffic. Rates by arm use unique metadata delivery time in the first four blocks. Delays can carry outcomes into the next block. Whole-run figures include the tail. Long-run yield requires later validation.

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [120-r1](https://dhtrawl.github.io/page/#phase68-120-r1) | 95.05 / 105.05 | 12039 / 100.16 | 86.20 / 92.89 | 239.7 / 241.8 | 2048 / 1091 | 11872 / 157473 / 10558 | 245692 / 12039 / 0 |
| [120-r2](https://dhtrawl.github.io/page/#phase68-120-r2) | 92.95 / 109.42 | 12151 / 101.22 | 86.35 / 89.68 | 244.1 / 245.0 | 2049 / 931 | 11211 / 154710 / 10308 | 240992 / 12151 / 0 |

`/var/tmp/phase68-488189e-20270101/120-r{1,2}.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · 11 and 30 minutes

Pairs of adjacent 30-second blocks use randomized order. Control uses the main scoring rule. Treatment learns only from fresh dispatches and scores new hashes per RPC second. Both policies observe the same traffic. Rates by arm use unique metadata delivery time in the complete paired blocks. Delays can carry outcomes into the next block. Whole-run figures include the tail. Long-run yield requires later validation.

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [660](https://dhtrawl.github.io/page/#phase68-660) | 117.03 / 116.16 | 76968 / 116.61 | 89.24 / 94.25 | 262.1 / 275.1 | 2048 / 1216 | 71731 / 840121 / 155956 | 1356133 / 76968 / 0 |
| [1800](https://dhtrawl.github.io/page/#phase68-1800) | 119.42 / 118.88 | 214471 / 119.15 | 87.66 / 93.43 | 284.0 / 314.1 | 2050 / 1300 | 198351 / 2177475 / 520298 | 3580946 / 214471 / 0 |

`/var/tmp/phase68-488189e-20270101/{660,1800}.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · 6 hours

Pairs of adjacent 30-second blocks use randomized order. Control uses the main scoring rule. Treatment learns only from fresh dispatches and scores new hashes per RPC second. Both policies observe the same traffic. Rates by arm use unique metadata delivery time in the complete paired blocks. Delays can carry outcomes into the next block. Whole-run figures include the tail. In hours 4–6, fresh new hashes per RPC second were 0.846 for control and 0.854 for treatment. Unique deliveries were 44.29/s and 43.69/s. Hourly new hash rates were 1073.50, 822.94, 768.18, 661.56, 469.06 and 367.15/s.

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [21600](https://dhtrawl.github.io/page/#phase68-21600) | 78.25 / 76.75 | 1673970 / 77.50 | 59.01 / 94.73 | 394.1 / 394.1 | 2050 / 1187 | 6518942 / 14984334 / 96901658 | 33517244 / 1673970 / 0 |

`/var/tmp/phase68-488189e-20270101/21600.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.7 · 660 seconds on the same host

B (`f591750`) ran first, followed by main A (`11050be`). In A → B order, unique throughput was **115.19 → 114.11/s (-0.94%)**. From the saved boundary nearest 120 seconds until the end, the rates were 119.01 → 119.10/s. Output per CPU second went from 126.84 to 132.43.

B favored IPv4 24 times and IPv6 4 times, with 27 neutral decisions. Recovery assigned 0 controls and 0 treatments, with 0 budget denials, 0 extra TCP starts and 0 direct verifications. No assignment completed 30 minutes of follow-up. Net recovery benefit is unresolved. This sequential pair is sensitive to time variation. Long-term performance is pending validation. CPU shows mean and window peak. RSS shows final and peak.

The first 122 seconds averaged 98.35/s for A and 92.12/s for B. The gap was concentrated at startup. B used 4.65 percentage points less mean CPU but had 9.27 MiB higher peak RSS. With no consistent throughput win across both durations, keep the branch experimental. The next comparison should isolate startup weighting and measure delayed recovery separately.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [660-r1 B](https://dhtrawl.github.io/page/#phase67-660-r1) | 75,314 / 75,314 | 114.11 | 86.17 / 92.29 | 277.83 / 284.35 | 2,055 / 1,155 | 69,019 / 56,624 | 809,455 / 141,869 | 1,363,077 | 0 / 74,088 |
| [660-r2 A](https://dhtrawl.github.io/page/#phase67-660-r2) | 76,028 / 76,028 | 115.19 | 90.82 / 94.30 | 256.71 / 275.08 | 2,048 / 1,193 | 68,875 / 50,414 | 832,733 / 130,445 | 1,320,025 | 0 / 97,477 |

`TOKIO_WORKER_THREADS=1` · `--duration-secs 660 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · B `--adaptive-yield --recovery-trial` · `/var/tmp/phase67-c0b7e19-20270101/660-r{1,2}.{summary.json,jsonl}`

## Phase 6.7 · Dual-stack scheduling and targeted recovery after PR #2

The original host ran serial cold starts in ABBA order. A is merged main `11050be`, B is experiment `f591750`. Total unique counts divided by total elapsed seconds per arm give **99.43 → 99.71/s (+0.28%)**.

The paired relative differences were −7.37% and +8.37%. Mean process CPU rose from 82.89% to 85.50%, and output per CPU second fell from 119.95 to 116.62. Neither a reproducible throughput gain nor improved efficiency is established. Both features remain opt-in on [the experiment branch](https://github.com/dhtrawl/dhtrawl-core/commit/f591750).

Every 15 seconds B adjusts sampling weights from first verified credits and new hashes by discovery origin. History has a 60-second half-life. Weights stay within 0.75–1.25 and exploration remains at 5%. The 120-second runs end before the 300-second cooldown. They measure startup, scheduling and instrumentation only. Recovery requires 30 minutes of follow-up after assignment. The 30-minute gate, full day and replication at other times remain pending validation. The table shows mean and peak window process CPU, then final and peak RSS.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [120-r1 A](https://dhtrawl.github.io/page/#phase67-120-r1) | 12,275 / 12,275 | 102.20 | 84.55 / 92.74 | 236.13 / 236.13 | 2,048 / 707 | 11,198 / 8,549 | 150,497 / 12,039 | 240,665 | 0 / 14,383 |
| [120-r2 B](https://dhtrawl.github.io/page/#phase67-120-r2) | 11,368 / 11,368 | 94.67 | 83.82 / 91.00 | 234.37 / 234.37 | 2,048 / 750 | 11,496 / 8,649 | 155,558 / 12,114 | 238,976 | 0 / 15,615 |
| [120-r3 B](https://dhtrawl.github.io/page/#phase67-120-r3) | 12,578 / 12,578 | 104.75 | 87.17 / 92.18 | 235.87 / 238.80 | 2,090 / 1,246 | 11,700 / 9,562 | 152,397 / 13,348 | 255,322 | 0 / 14,199 |
| [120-r4 A](https://dhtrawl.github.io/page/#phase67-120-r4) | 11,607 / 11,607 | 96.65 | 81.23 / 86.20 | 252.64 / 252.64 | 2,062 / 824 | 10,765 / 10,036 | 131,929 / 13,639 | 245,273 | 0 / 8,360 |

| B | Credit IPv4 / IPv6 | Favor IPv4 / IPv6 / neutral | Recovery TCP / verified |
|---|---|---|---|
| 120-r2 B | 10,419 / 372 | 6 / 0 / 6 | 0 / 0 |
| 120-r3 B | 11,566 / 434 | 6 / 0 / 5 | 0 / 0 |

`TOKIO_WORKER_THREADS=1` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `--duration-secs 120` · B `--adaptive-yield --recovery-trial` · `/var/tmp/phase67-c0b7e19-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

### Why the two time scales matter

[Phase 6.1 over 24 hours](https://dhtrawl.github.io/page/#phase61-24h) uses the closest saved windows to each four-hour boundary. From first to last segment, successful samples rose from 249.81 to 415.40/s while the share of new hashes fell from 19.55% to 4.90%. Completed metadata tasks went from 515.51 to 117.62/s and unique output from 95.07 to 14.34/s. This illustrates the limits of ranking sources by response volume alone. It cannot identify the network family as the cause.

Keep the existing reward per sample slot-second and adjust it using first verified credits by discovery origin. For each family, decay previous new hashes N and credits C by `2^(-Δt/60)` before adding the current increments. The pooled rate is `p=(C4+C6)/(N4+N6)`. The regularized signals are `rᵢ=min(1,(Cᵢ+128p)/(Nᵢ+128))`. Delayed completions can cross windows, so these signals do not measure matched-cohort probabilities.

Let `z=(r6−r4)/(r6+r4)`. Target zero when the absolute gap is below 0.03 and otherwise clip to ±0.25. Move by up to 0.08 from the previous tilt toward the target, producing x and weights `(1−x,1+x)`. This minimizes squared distance to the target within the permitted step. The loss decreases to the left of the target and increases to its right, so the nearest feasible point is optimal. This result applies only to that local objective. Changing supply, latency and queuing preclude a claim of optimal daily throughput.

Return to neutral when either family has no new hashes this interval, either discounted new count falls below 128, combined credits are below 32, or queue pressure triggers the guard. Phase 6.1 samples 1/1024 of hashes, assigns randomized pairs within strata and attempts a single untried peer only with spare capacity. Unique output already includes direct recoveries. Evaluate recovery by the difference between fully followed arms, and scheduling by comparing early, final 12-hour and full-day rates at matched durations.

## PR #2 · 30-minute comparison on the original benchmark host

On the original benchmark host, main A (`16ec5ef`) ran first, then the revised build B (`f9812e5`), for 30 minutes each. Unique rate **114.10 → 112.88/s (-1.07%)**. Mean CPU changed by -3.17 pp and peak RSS by -9.82 MiB. Unique results per CPU second changed from 123.87 to 126.91 (+2.45%).

Both builds started automatically and crawled continuously without a pause. Network conditions and swarm activity vary over time. One sequential comparison cannot establish zero overhead. Historical 4.3 delivered 121.53/s on an earlier date. Hong Kong results are separate. CPU shows mean and window peak. RSS shows final and peak.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [1800-r1 A](https://dhtrawl.github.io/page/#pr2main-1800-r1) | 205,409 / 205,409 | 114.10 | 92.12 / 96.63 | 297.25 / 312.16 | 2,048 / 1,465 | 193,319 / 153,847 | 2,124,034 / 506,806 | 3,693,519 | 0 / 295,397 |
| [1800-r2 B](https://dhtrawl.github.io/page/#pr2main-1800-r2) | 203,214 / 203,225 | 112.88 | 88.95 / 94.69 | 295.12 / 302.34 | 2,052 / 1,519 | 191,146 / 153,887 | 2,085,518 / 509,970 | 3,600,658 | 0 / 236,920 |

`TOKIO_WORKER_THREADS=1` · `--duration-secs 1800 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/pr2main-fa9e286-20270101/1800-r{1,2}.{summary.json,jsonl}`

## PR #2 · Impact of pause support on normal crawling

Four serial 120 s cold starts on the original Hong Kong host in A–B–B–A order. A is main `16ec5ef` and B is the revised patch `f9812e5`. Both started automatically and ran without pausing. Each rate divides the sum of within-run unique counts by total elapsed time for that version.

Unique rate **63.16 → 68.96/s (+9.17%)**. Mean CPU 87.59% → 88.11% (+0.52 pp), approximately 72.11 → 78.26 unique results per CPU second. Maximum RSS 206.48 → 196.68 MiB.

The 660 s runs used B then A. In main → revised order the unique rate was **57.57 → 67.70/s (+17.58%)**. Mean CPU was 87.56% → 89.01%, for approximately 65.75 → 76.05 results per CPU second.

The revised build delivered **112,047** unique results in 30 minutes at **62.24/s**, meeting the project floor of 22.12/s. The Hong Kong main run was interrupted. No relative change is reported for this duration.

**The two completed short comparisons in Hong Kong showed no slowdown.** In the 660 s comparison the revised build used 1.45 percentage points more CPU and 2.85 MiB more peak RSS, with higher unique output per CPU second. Its two short runs alone differed by 18.49/s. Public peers, swarm activity and cold starts vary, so these differences cannot be attributed entirely to pause support or establish zero overhead. The benchmark covers pure crawling with automatic startup. Separate local regression tests cover HTTP pause and resume, TCP cancellation, UDP silence and output backpressure.

30-minute pipeline. Historical 4.3 used a different host and gives context for absolute rates. The current builds used one Hong Kong host at different times. Conversion divides unique output by completed metadata tasks.

| Version | New hashes/s | get_peers OK/s | Metadata tasks/s | Conversion | Unique/s |
|---|---:|---:|---:|---:|---:|
| 4.3 · c00cfff | 1,269.56 | 2,135.87 | 646.70 | 18.79% | 121.53 |
| HK · PR #2 | 623.04 | 1,059.15 | 294.13 | 21.16% | 62.24 |

Each worker subscribes once to pause notifications. Normal requests avoid an extra mutex and cancellation-token clone. Pausing cancels in-flight TCP work and clears pending UDP queries. Queues and verified output awaiting delivery survive a pause. Sampling cadence, concurrency limits and retries follow main.

Total equals unique. CPU shows mean and window peak. RSS shows final and peak.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [120-r1 A](https://dhtrawl.github.io/page/#pr2hk-120-r1) | 6,658 / 6,658 | 55.35 | 85.69 / 88.79 | 194.97 / 194.97 | 2,051 / 802 | 4,728 / 4,222 | 73,957 / 4,077 | 126,180 | 0 / 0 |
| [120-r2 B](https://dhtrawl.github.io/page/#pr2hk-120-r2) | 7,176 / 7,176 | 59.71 | 87.56 / 90.08 | 181.92 / 190.25 | 2,048 / 1,044 | 5,075 / 3,735 | 77,261 / 4,197 | 128,567 | 0 / 0 |
| [120-r3 B](https://dhtrawl.github.io/page/#pr2hk-120-r3) | 9,396 / 9,396 | 78.20 | 88.66 / 91.72 | 193.78 / 196.68 | 2,048 / 937 | 4,375 / 2,764 | 76,616 / 7,433 | 129,185 | 0 / 0 |
| [120-r4 A](https://dhtrawl.github.io/page/#pr2hk-120-r4) | 8,535 / 8,535 | 70.97 | 89.49 / 91.06 | 195.60 / 206.48 | 2,048 / 750 | 5,105 / 5,782 | 86,549 / 8,612 | 157,274 | 0 / 0 |
| [660-r1 B](https://dhtrawl.github.io/page/#pr2hk-660-r1) | 44,693 / 44,693 | 67.70 | 89.01 / 93.49 | 198.98 / 215.70 | 2,048 / 1,067 | 27,201 / 22,395 | 418,562 / 59,649 | 726,994 | 0 / 0 |
| [660-r2 A](https://dhtrawl.github.io/page/#pr2hk-660-r2) | 38,022 / 38,022 | 57.57 | 87.56 / 91.04 | 202.79 / 212.85 | 2,048 / 929 | 28,354 / 21,228 | 401,790 / 45,769 | 686,948 | 0 / 0 |
| [1800 B](https://dhtrawl.github.io/page/#pr2hk-1800) | 112,047 / 112,047 | 62.24 | 88.49 / 93.32 | 212.88 / 220.57 | 2,048 / 1,226 | 86,441 / 63,487 | 1,121,547 / 205,540 | 1,906,594 | 0 / 0 |

[PR #2](https://github.com/dhtrawl/dhtrawl-core/pull/2) · `TOKIO_WORKER_THREADS=1` · `--duration-secs <120|660|1800> --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/pr2hk-fa9e286-20270101/{120-r1,120-r2,120-r3,120-r4,660-r1,660-r2,1800,1800-r2}.{summary.json,jsonl}`

### Interrupted Hong Kong main run

Main `16ec5ef` (`/tmp/bitmagnet-bench13`, PID 143383) was scheduled for 1,800 s. It started on 2027-01-01 at 15:31:41 UTC+8. The last write at 15:50:07 captured the 36th complete window at 1,105.24 s. The actual stop time is unknown. The container restarted at 16:18:32. The summary was empty and no final record exists. No OOM kill appeared in the previous container journal. Host kernel logs were unavailable. The cause remains unknown and process RSS does not measure total container memory. These windows are excluded from completed runs, relative changes and acceptance.

| Observed seconds | Total = unique = metadata_success | /s | CPU mean / window peak % | RSS last / peak MiB | KTable nodes / hashes | sample_ok / fail | New / ignored | get_peers_ok | Queue drops |
|---|---|---|---|---|---|---|---|---|---|
| 1,105.24 | 63,957 | 57.87 | 86.66 / 91.94 | 211.60 / 218.00 | 2,048 / 984 | 47,604 / 33,729 | 652,506 / 88,254 | 1,097,166 | 0 |

[36 windows and JSON](https://dhtrawl.github.io/page/#pr2hk-1800) · `/var/tmp/pr2hk-fa9e286-20270101/1800-r2.jsonl`. Collect host memory events alongside container metrics in future runs. An SSH disconnect alone cannot establish OOM.

## Phase 6.6 · Independent 30-minute replication

[Replication and methods](family-switchback.en.md) · [HK 1800s](https://dhtrawl.github.io/page/#phase66hk-1800)

Using the final 15 seconds of each block over 29 new pairs, original A delivered **57.15/s** and adaptive B **60.93/s**. Relative change **+6.61%**. B led in 17 pairs. Exact two-sided randomization p = 0.0529921. This excludes the ten screening pairs.

**The replication missed the predefined gate.** The primary lift exceeded +5%, but the two-sided p = 0.0530 exceeded 0.05. Full 30 s blocks showed +3.97% (p = 0.1194). The +21.22% screening effect did not replicate. Keep the scheduler opt-in. Delayed rewards, shared queues and time variation can affect this estimate. Predefine a fresh duration and use longer blocks to test for carryover. A mixed run cannot establish 30-minute acceptance for a single policy.

Including settling, each policy ran for 870 s after warm-up. A had 50,671 unique results, B had 52,681 (+3.97%). Dropping 10 or 20 seconds gave +6.33% and +10.52%. IPv6 dispatch share was 24.99% in A and 49.00% in B. Descriptive differences grouped by order were AB (n=17) +6.29% · BA (n=12) +7.07%.

The SD of paired differences was 10.18/s. Applying the same planning model to this replication gives 101, 26, 13 minutes for target lifts of 5%, 10%, 15% respectively. Noise varies by period. These estimates are for planning only.

Full-run rates include warm-up and both policies. Total equals unique. CPU shows average and window peak. RSS shows final and peak.

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| 1800 | 106,314 / 106,314 | 59.05 | 86.61 / 92.36 | 221.95 / 232.45 | 2,048 / 1,075 | 77,835 | 1,039,467 / 200,600 | 1,777,313 | 0 / 0 |

`2960ae9` · `--duration-secs 1800 --family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/1800.{summary.json,jsonl}`

## Phase 6.6 · How long to test dual-stack scheduling?

[Design, duration and pair counts](family-switchback.en.md) · [HK 660s](https://dhtrawl.github.io/page/#phase66hk-660)

On the original HK test host only the sampling weights switched. Peer order stayed fixed. Two 120 s checks are separate. The 660 s run began with a 60 s warm-up and randomized AB or BA each minute. Across ten pairs, using the last 15 s per block, original A delivered **50.17/s** and adaptive B **60.82/s**. Difference **+21.22%**, exact two-sided randomization p = 0.00195.

B led in all ten pairs. Dropping the first 10 or 20 seconds per block gave +15.88% and +18.97%. Including every second after warm-up, A and B had 300 seconds each, with 15,285 and 17,148 distinct results (+12.19%). Settling affects the magnitude of the gain. This passes the screening threshold. An independent replication uses the same 60 s warm-up, 29 randomized pairs and the last 15 s per block with a single two-sided test. It excludes screening data. A single-policy regression test is still needed.

The SD of minute-pair differences was 8.83/s. Assuming independent stationary pairs, two-sided 5% significance and 80% power, the normal approximation suggests **99, 26, 12 minutes** for 5%, 10%, 15% relative effects respectively, including one warm-up. These are planning values only.

Total equals unique within each run. CPU shows mean and window peak, RSS final and peak. Each full run includes both policies. Its overall rate describes that mixed run only.

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| 120-r1 | 6,515 / 6,515 | 54.19 | 79.84 / 84.50 | 198.06 / 199.11 | 2,098 / 776 | 4,104 | 69,279 / 4,712 | 120,871 | 0 / 0 |
| 120-r2 | 5,729 / 5,729 | 47.57 | 78.75 / 83.80 | 190.45 / 190.47 | 2,048 / 926 | 4,079 | 63,405 / 3,333 | 105,671 | 0 / 0 |
| 660 | 35,781 / 35,781 | 54.20 | 82.31 / 90.10 | 198.71 / 199.50 | 2,048 / 798 | 24,193 | 362,579 / 39,591 | 617,153 | 0 / 0 |

| Run | Pairs | A / B per s | Main change | Skip 10 / 20 s | IPv6 share A / B |
|---|---|---|---|---|---|
| 120-r1 | 1 | 61.20 / 69.40 | +13.40% | +17.21% / +3.92% | 82.98% / 97.18% |
| 120-r2 | 1 | 54.80 / 43.07 | -21.41% | -25.13% / -13.32% | 48.65% / 43.10% |
| 660 | 10 | 50.17 / 60.82 | +21.22% | +15.88% / +18.97% | 29.65% / 55.49% |

`--family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/{120-r1,120-r2,660}.{summary.json,jsonl}`

## Phase 6.5 · Online ranking and dual-stack scheduling under a fixed cap

[Proof, protocols, papers and reproduction](adaptive-peers.en.md) · [HK ABBA](https://dhtrawl.github.io/page/#phase65hk-120-r2)

Both B runs together yielded 24,184 complete 20 s pairs. Scored ordering succeeded 6,207 times and original ordering succeeded 6,141 times. 4,425 pairs succeeded only with scoring and 4,359 only with original ordering. Paired difference **+0.27 percentage points**, two-sided exact p = 0.48798. Assuming independent pairs, the approximate 95% interval is [-0.49, +1.03] percentage points.

Pooled unique rates were 64.76/s in baseline A and 61.13/s in experiment B (-5.61%). The equal-weight ABBA contrast was -3.63/s. Unique results per CPU second changed from 75.04 to 70.51.

Both arms in B share the adaptive scheduler. Only treatment reorders and replaces. The paired contrast measures first-job success. Replacement wins include short follow-up and do not measure net gains. Network conditions affect the host comparison. The baselines differed by 21.86/s and observed host throughput did not improve. The ranking interval spans zero. Keep this opt-in and hold longer runs. Next, switch only the dual-stack scheduler while retaining original ordering and compare verified throughput and CPU cost across repeated blocks on the same host.

Each run deduplicates independently. Total output equals the unique count. CPU shows mean and window peak. RSS shows final and peak values.

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 · A | 6,476 / 6,476 | 53.84 | 85.96 / 87.15 | 196.06 / 201.66 | 2,108 / 978 | 4,592 | 72,234 / 2,920 | 116,097 |
| R2 · B | 7,447 / 7,447 | 61.89 | 87.16 / 91.25 | 199.60 / 199.60 | 2,095 / 587 | 4,080 | 71,867 / 5,409 | 129,673 |
| R3 · B | 7,264 / 7,264 | 60.37 | 86.25 / 90.36 | 202.84 / 202.84 | 2,097 / 766 | 4,047 | 68,160 / 6,107 | 117,317 |
| R4 · A | 9,104 / 9,104 | 75.69 | 86.65 / 89.22 | 197.98 / 199.65 | 2,078 / 724 | 4,234 | 71,311 / 8,061 | 120,623 |

| Run | Assigned T/C | T TCP/cap | C TCP/cap | Pairs | T only/C only | Delta pp | Tail wins/picks | Late wins/picks |
|---|---|---|---|---|---|---|---|---|
| R2 · B | 14373 / 14371 | 34,841 / 36,737 | 35,033 / 36,519 | 12,280 | 2,266 / 2,261 | +0.04 | 17 / 57 | 1 / 9 |
| R3 · B | 14576 / 14576 | 35,763 / 37,517 | 35,805 / 37,556 | 11,904 | 2,159 / 2,098 | +0.51 | 22 / 64 | 6 / 27 |

Same binary. A uses the original path. B adds `--adaptive-peer-trial` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase65hk-6a8ebbb-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

## Phase 6.4 · Merge duplicate replies during a live job

[Proof, protocols, papers and reproduction](peer-merge.en.md) · [HK ABBA](https://dhtrawl.github.io/page/#phase64hk-120-r2)

The two trial runs contributed 466 complete randomized pairs. Within 30 s, 18 pairs succeeded only in treatment and 0 only in control. Paired difference **+3.86 percentage points**, exact two-sided p = 7.6294e-06. Across all 593 supplemental attempts there were 22 verified successes, including incomplete follow-up.

Pooled unique rates were 56.50/s in baseline A and 44.56/s in experiment B (-21.13%). The equal-weight ABBA contrast was -11.94/s. Unique results per CPU second changed from 72.17 to 56.13.

B exposes roughly half the eligible jobs to rescue. The paired estimate measures local recovery. Concurrency and live network conditions can affect host throughput. Two baseline runs cannot establish daily net gain or global optimality.

**Hold longer tests.** The B runs produced 2,869 fewer results than the A runs. By winning endpoint, IPv6 successes changed from 9,583 to 5,280 (−4,303), while IPv4 changed from 4,013 to 5,447 (+1,434). IPv6 successes ranged from 1,906 to 6,241 per run. This accounting describes the mix. Four runs cannot isolate the causal effects of the network and the algorithm. Both groups recorded zero hash queue drops and UDP receive buffer errors. The feature remains off by default on its experimental branch. No 30-minute acceptance run was started.

Each run deduplicates independently. Total output equals the unique count. CPU shows mean and window peak. RSS shows final and peak values.

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 · A | 5,923 / 5,923 | 49.23 | 73.29 / 77.20 | 188.62 / 188.71 | 2,064 / 1,006 | 3,492 | 57,869 / 3,014 | 95,129 |
| R2 · B | 5,555 / 5,555 | 46.17 | 78.87 / 81.42 | 192.43 / 192.43 | 2,077 / 937 | 3,684 | 59,265 / 3,006 | 106,160 |
| R3 · B | 5,172 / 5,172 | 42.95 | 79.90 / 83.42 | 185.72 / 193.39 | 2,048 / 1,018 | 3,970 | 61,136 / 2,547 | 100,375 |
| R4 · A | 7,673 / 7,673 | 63.78 | 83.28 / 84.64 | 194.77 / 195.42 | 2,059 / 1,099 | 3,694 | 63,744 / 4,688 | 109,426 |

| Run | Live replies | Fresh on failure | Capped | Assigned T / C | Denied | TCP / verified | Pairs | T only / C only |
|---|---|---|---|---|---|---|---|---|
| R2 · B | 1,394 | 668 | 97 | 285 / 286 | 4 | 281 / 18 | 220 | 15 / 0 |
| R3 · B | 1,591 | 761 | 86 | 338 / 337 | 26 | 312 / 4 | 246 | 3 / 0 |

Same binary. A uses the original path. B adds `--peer-merge-trial` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase64hk-23b2548-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

## Phase 6.3 · HK accelerated checks

Randomization occurs at the first failed metadata job for sampled hashes with a known source node and a recorded TCP attempt. Both arms may query once on a later eligible sample. Treatment adds timed checks even without a new signal. Each check can contact one untried peer. Success stops recovery.

The original test host used a 10 s cooldown, probes at 20 and 40 s, and 60 s follow-up. Standard timings are 5, 10, 20 and 30 minutes. These checks exercise the workflow on a different host. Daily net gain remains pending validation.

Totals equal unique counts. The metadata_success counter advances before delivery and may exceed output at the cutoff. CPU shows mean and window peak. RSS shows final and peak values.

R1 and R2 used the default frontier capacity of 4096. All 37 budget denials occurred before lookup, leaving zero extra queries. R3 and R4 used a capacity of 2 with the same resource guards to isolate scheduling behavior. `--frontier-queue-cap 2`

12 timed queries received 12 replies. One reply contained an untried peer. The subsequent TCP attempt yielded no verified metadata. This sample only verifies scheduling. **Lesson** · Check budget availability, useful replies and verified output separately before expanding retries. The reduced frontier is a diagnostic setting only.

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 | 6,980 / 6,980 | 57.86 | 86.11 / 87.07 | 182.67 / 194.60 | 2,109 / 876 | 4,588 | 75,979 / 5,117 | 135,140 |
| R2 | 7,175 / 7,199 | 59.12 | 85.93 / 90.48 | 200.76 / 200.76 | 2,084 / 725 | 4,744 | 76,440 / 5,959 | 137,030 |
| R3 | 1,357 / 1,357 | 11.28 | 34.82 / 38.17 | 140.23 / 140.23 | 2,048 / 711 | 1,058 | 14,123 / 481 | 28,503 |
| R4 | 1,410 / 1,410 | 11.72 | 40.62 / 44.33 | 148.30 / 148.30 | 2,071 / 636 | 1,128 | 15,389 / 499 | 30,415 |

| Run | Assigned T / C | Treatment success / followed | Control success / followed | Denied | Timed lookups | Timed TCP | Timed verified | Before reactive attempt |
|---|---|---|---|---|---|---|---|---|
| R1 | 9 / 10 | 0 / 6 | 0 / 6 | 16 | 0 | 0 | 0 | 0 |
| R2 | 14 / 14 | 0 / 8 | 0 / 8 | 21 | 0 | 0 | 0 | 0 |
| R3 | 3 / 2 | 0 / 1 | 0 / 1 | 0 | 5 | 0 | 0 | 0 |
| R4 | 6 / 5 | 0 / 3 | 0 / 3 | 0 | 7 | 1 | 0 | 0 |

Raw files · `/var/tmp/phase63hk-f7fe0d2-20270101/120-r{1,2,3,4}.{summary.json,jsonl}` · `--scheduled-recovery-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · [HK timing patch](data/phase63-hk-smoke.patch) · [R1](https://dhtrawl.github.io/page/#phase63hk-120-r1) · [R2](https://dhtrawl.github.io/page/#phase63hk-120-r2) · [R3](https://dhtrawl.github.io/page/#phase63hk-120-r3) · [R4](https://dhtrawl.github.io/page/#phase63hk-120-r4)

## Recovery experiments

[Interactive archive and full windows](https://dhtrawl.github.io/page/#phase62-24h) · Both 120-second runs end before the 300-second cooldown and check throughput and logging only.

In the 660-second run the budget blocked all five treatment assignments. Phase 6.2 averaged 116.73/s over 30 minutes, above the 22.12/s regression threshold and 0.94% below the single Phase 6.1 run of equal duration. Of 23 assignments per arm, 22 treatment attempts were denied by the budget. The sole extra lookup received a reply with no usable peer. Neither run had extra TCP connections or complete 30-minute follow-up. Recovery rates are pending validation.

**Phase 6.2 · 24 hours**　Treatment and control enrolled 5,515 and 5,513 hashes. Recovery with 30 minutes of follow-up was **50/5,454 (0.92%)** and **0/5,454 (0.00%)** respectively. The 1,590 budget denials kept their original assignments. Of 3,934 extra lookups, 3,866 received replies, 2,455 returned usable peers and 1,035 included untried peers. The 1,026 extra TCP attempts yielded 50 verified results including incomplete follow-up. Hash queue drops 0, UDP buffer errors 954,191.

Per 100 extra TCP attempts, Phase 6.2 verified 4.87 results and Phase 6.1 verified 6.90. Full-day unique rates were 30.37/s and 31.18/s respectively. Eligibility and dates differ. This does not establish a host-wide gain from earlier queries. Recovery counts refer only to sampled hashes with full follow-up.

**Phase 6.2 · 5 hours**　Treatment and control received 2,370 and 2,369 hashes. Recovery among hashes with full 30-minute follow-up was 14/2223 (0.63%) and 0/2222 (0.00%), respectively. The 1,115 budget denials retained their original assignments. Of 1,267 extra lookups, 1,247 received replies, 784 returned usable peers and 342 included an untried peer. The 330 extra TCP attempts yielded 17 verified results regardless of follow-up.

Using cumulative snapshots nearest the hour boundaries, Phase 6.2 yielded 36.53 unique torrents/s in hour five versus 53.35/s in the same interval of the Phase 6.1 day run. New hashes/s were 329.11 versus 495.19. Metadata tasks completed per second were 229.43 versus 326.40, with unique yields of 15.92% versus 16.34%. A single cross-day comparison cannot establish causation.

Phase 6 Detail observed 1,876 sampled hashes with an untried peer after failure. Of those, 1,766 completed 30 minutes of follow-up with zero successes.

Phase 6.1 randomized hashes at metadata deduplication by source and runtime block. Among hashes with complete 30-minute follow-up, treatment recovered 61/957 (6.37%) and control recovered 0/963. Of the 1,008 / 1,012 assignments, 51 / 49 lacked full follow-up. The 95 budget denials retained their original assignments. The 913 extra TCP attempts yielded 63 verified results regardless of follow-up. Cross-day throughput differences cannot establish a causal gain.

Phase 6.2 randomizes at sample deduplication, retaining 1/1024 sampling and a 300-second cooldown. Treatment queries the sample source once and tries at most one untried peer. Control follows the ordinary path. Eligibility differs between trials, so compare 30-minute recovery within each run. Full-day net impact still requires a concurrent control.

| Phase · run | Total = unique = metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 Detail · 24h | 2,684,171 | 31.07 | 39.16 / 95.16 | 427.48 / 465.77 | 2,051 / 1,262 | 29,689,870 | 32,160,686 / 495,875,702 | 98,520,628 |
| 6.1 · 120-r1 | 10,340 | 86.03 | 93.43 / 94.91 | 235.28 / 238.40 | 2,071 / 1,118 | 9,788 | 137,032 / 10,220 | 232,708 |
| 6.1 · 120-r2 | 10,702 | 89.05 | 90.86 / 94.80 | 222.72 / 239.97 | 2,056 / 657 | 10,150 | 140,834 / 9,407 | 254,183 |
| 6.1 · 660 | 73,025 | 110.62 | 88.09 / 96.76 | 257.19 / 270.99 | 2,052 / 1,298 | 71,128 | 849,948 / 159,249 | 1,519,231 |
| 6.1 · 1800 | 212,131 | 117.84 | 86.70 / 96.37 | 292.52 / 303.61 | 2,048 / 1,362 | 203,618 | 2,259,570 / 604,738 | 3,962,994 |
| 6.1 · 24h | 2,693,832 | 31.18 | 40.14 / 93.96 | 433.13 / 473.57 | 2,048 / 1,282 | 29,519,950 | 32,872,089 / 493,021,185 | 103,102,562 |
| 6.2 · 120-r1 | 11,955 | 99.52 | 84.08 / 90.55 | 223.71 / 235.88 | 2,048 / 831 | 11,882 | 160,465 / 13,718 | 264,468 |
| 6.2 · 120-r2 | 12,232 | 101.84 | 81.22 / 87.86 | 240.86 / 240.86 | 2,062 / 737 | 11,722 | 163,717 / 13,162 | 272,219 |
| 6.2 · 660 | 75,482 | 114.35 | 86.40 / 94.23 | 260.44 / 263.08 | 2,065 / 1,207 | 71,278 | 847,163 / 153,802 | 1,496,382 |
| 6.2 · 1800 | 210,139 | 116.73 | 86.87 / 94.40 | 294.51 / 294.51 | 2,048 / 1,211 | 201,038 | 2,189,907 / 571,888 | 3,926,529 |
| 6.2 · 5h | 1,456,868 | 80.94 | 60.00 / 95.34 | 359.89 / 364.68 | 2,048 / 1,185 | 4,806,871 | 12,604,935 / 72,855,458 | 28,079,692 |
| 6.2 · 24h | 2,624,077 | 30.37 | 38.50 / 95.80 | 426.07 / 460.49 | 2,048 / 1,285 | 28,074,855 | 30,574,965 / 470,237,301 | 92,939,216 |

[Conditions and raw file locations](./benchmark.en.md)

## Optimization milestones

Real public-DHT results on the same remote host (`scaling_factor=10`):

| Stage | Main change | Duration | Rate (torrents/s) | Notes |
|---|---|---:|---:|---|
| Baseline | Initial real baseline before full-app work | 120s | 2.16 | Starting baseline |
| 1 | Metadata concurrency, get_peers fallback, non-blocking hash dispatch | 90s | 5.74 | First optimization round |
| 2 | Dedicated sampling semaphore, KTable node dedup, pre-ping capacity check | 90s | 6.18 | Found node-pool/scheduling bottleneck |
| 3 | End-to-end concurrency scaling and higher metadata concurrency | 90s | 13.44 | Large throughput jump |
| 4 | Concurrency raised to the 850 level, cache/queue expansion | 90s | 17.00 | Approaching 1,000 torrents/min |
| 5 | Private/invalid/IPv6 peer filtering and stage counters | 90s | 17.45 | Continued stable gains |
| 6 | Cache pruning fix, sampling interval and node-pool tuning | 120s | 19.61 | First 120s run over 1,000 torrents/min |
| 7 | 800ms peer connect timeout, metadata retry, dedup tracking | 90s | 23.87 | Peer connection failure management |
| 8 | UDP `SO_RCVBUF=8MB` to eliminate receive-buffer drops, faster warm-up | 90s | 28.13 | Found and fixed `RcvbufErrors` packet loss |
| 9 | KTable `NODES_K=640`, larger sampling pool, adjusted intervals | 90s | 31.25 | Reduced redundant resampling |
| 10 | Final 120s acceptance run | **120s** | **32.95** | **3,954 torrents / 120s ≈ 1,977 torrents/min, CPU 63%, RSS 113 MB** |

Key resources for the final 120s run: about 63% CPU on 1 vCPU, peak process RSS about 113 MB, host network receive about 2.7 MiB/s; `unique_torrents=3954` (no duplicate counting).

## Long-running steady-state fix (660s)

The full application experienced a throughput drop after roughly 8–10 minutes of running; this was reproduced on the same 1C/512M remote host with `bitmagnet-bench crawl --duration-secs 660 --report-interval-secs 60 --json`.

- **Before fix (baseline, 660s)**: 12,023 torrents, average **18.22 torrents/s (1,093 torrents/min)**, falling to **7 torrents/s** in the final buckets. Root cause: `sample_hashes_new` dropped 316/s→75/s, `sample_hashes_ignored` rose 17/s→200–296/s, and the KTable node pool declined 9,344→8,838 with new nodes rejected.
- **Fix (commit `115b125`)**:
  - Sampling node scheduling: track `last_sampled_at` / `last_new_hash_at` / `no_new_samples`; exponentially back off nodes with no new hashes 300s→6h; obey the node-returned interval (60s–6h); prioritize the least-recently sampled nodes.
  - KTable `NODES_K` 640→1280, growing the node pool from about 9k to about 13.9k.
  - Discovery flow checks whether KTable can accept a node before writing to the seen cache.
  - Sampling backpressure: batch drops 60→10 when queues become shallow.
- **After fix (660s)**: 18,748 unique torrents, average **28.41 torrents/s (1,704 torrents/min)**, sustaining 22–28 torrents/s within the 660s window; CPU 57.7%, RSS 118 MB, peak 127.8 MB, no OOM/panic. This result only covers the 660s window; a follow-up 30-minute validation dropped again at about t≈671s (29.7 → 7.8 torrents/s).

See [benchmark.en.md](./benchmark.en.md#long-running-steady-state-test--660-seconds) for the full before/after per-minute buckets and comparison with public data.

<style>
.chart-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(320px,1fr));gap:16px;margin:20px 0}
.chart-card{background:#0b1220;border:1px solid #26344a;border-radius:12px;padding:14px 14px 10px;box-shadow:0 8px 24px rgba(0,0,0,.28)}
.chart-card.wide{grid-column:1/-1}
.chart-card h3{margin:0 0 10px;color:#e2e8f0;font-size:15px;font-weight:600}
.chart-box{position:relative;height:320px;width:100%}
.chart-box.tall{height:360px}
.chart-note{color:#94a3b8;font-size:12px;margin:8px 0 0}
@media(max-width:640px){.chart-box{height:260px}.chart-box.tall{height:320px}}
</style>

## 5-hour long run and follow-up fixes

The 660s result does not represent long-term steady state. A follow-up 30-minute validation (bench2) dropped again at about t≈671s and was addressed in sequence:

- `3665fa0`: cap sampling interval/backoff, add sample claim leases, low-water fallback, and evict stale unproductive nodes.
- `b57dc31`: fallback fills the full batch and adds per-tick sampling diagnostics.
- `f3fd18e`: node-pool refresh (10-minute stale TTL eviction, high-water gating, dedicated `find_node` semaphore with 40/s random-target discovery, bootstrap reseed every 5 minutes); the follow-up bench4 30-minute validation regressed to **14.48 torrents/s** average (dropping to 3–6 torrents/s at t≈489s; bench3/`b57dc31` was **22.12 torrents/s**), so it has been **reverted**; the current baseline remains `b57dc31`.

5-hour run (bench3 built from `b57dc31`, 18000s, 30s buckets):

- **210,421 unique torrents** (duplicate 0), average **11.69 torrents/s = 701 torrents/min**, average CPU 32.6%, peak RSS 198.85 MB, network rx 16.26 GB (average 903 KB/s).
- Hourly: 0–60min 17.95/s, 60–120min 11.74/s, 120–180min 10.44/s, 180–240min 9.58/s, 240–300min 8.71/s (523 torrents/min).
- First 10 minutes peaked near 35.4 torrents/s and then slowly decayed; `sample_ok` stayed stable at 36–39/s (not sampling starvation), while `sample_hashes_new` fell 164→79/s and `ignored` rose 208→291/s, indicating dedup saturation limits new-hash output; KTable nodes declined 13.4k→9.8k.

See [benchmark.en.md](./benchmark.en.md) for full hourly data, the 5-minute curve, internal counters, and public-data comparison.

## Optimization milestone chart

<div class="chart-grid" markdown="0">
  <div class="chart-card wide">
    <h3>Optimization milestones: throughput trend (torrents/s)</h3>
    <div class="chart-box"><canvas id="milestoneChart"></canvas></div>
    <p class="chart-note">11 optimization milestones matching the table above; see <a href="./benchmark.en.md">benchmark.en.md</a> for the long-run comparison.</p>
  </div>
</div>
<script src="https://cdn.jsdelivr.net/npm/chart.js"></script>
<script>
(function () {
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  new Chart(document.getElementById('milestoneChart'), {
    type: 'line',
    data: {
      labels: [
    '2.16 Original version',
    '5.74 Non-blocking send_hash + concurrency scaling',
    '6.18 Dedicated sample semaphore + node IP dedup',
    '13.44 End-to-end concurrency scaling',
    '17.00 Concurrency 850',
    '17.45 Peer filtering + counters',
    '19.61 Cache pruning / sample interval / NODES_K 320',
    '23.87 Metadata retry / dedup + fallback depth',
    '28.13 UDP receive buffer 8 MB',
    '31.25 NODES_K 640',
    '32.95 Tighter sample interval, 120s run',
    '43.14 Phase 2 Frontier 120s',
    '46.66 Phase 2 Frontier 30min',
    '54.92 Phase 2.5 30min',
    '50.91 Phase 2.5 4h',
    '55.31 Phase 3 Step 1 4h (IPv6+gp2s)',
    '117.95 Phase 4 30min (4-layer control+balance)',
    '66.66 Phase 4 4h (959k unique)',
    '122.17 Phase 4.1 30min (200k revisit+Kanban)',
    '95.73 Phase 4.1 4h (1.38M unique)',
    '124.82 Phase 4.2 30min (100ms pacing+Lmax1000)',
    '98.36 Phase 4.2b 4h (1.42M unique)'
      ],
      datasets: [{
        label: 'torrents/s',
        data: [2.16, 5.74, 6.18, 13.44, 17.00, 17.45, 19.61, 23.87, 28.13, 31.25, 32.95, 43.14, 46.66, 54.92, 50.91, 55.31, 117.95, 66.66, 122.17, 95.73, 124.82, 98.36],
        borderColor: '#38bdf8',
        backgroundColor: 'rgba(56,189,248,0.18)',
        pointBackgroundColor: '#38bdf8',
        pointRadius: 4,
        pointHoverRadius: 6,
        tension: 0.25,
        fill: false
      }]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: { label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; } }
        }
      },
      scales: {
        x: { ticks: { color: text, maxRotation: 45, minRotation: 0 }, grid: { color: grid } },
        y: {
          beginAtZero: true,
          title: { display: true, text: 'torrents/s', color: text },
          ticks: { color: text },
          grid: { color: grid }
        }
      }
    }
  });
})();
</script>

## Phase 0 observation probe (zero behavior change)

Without changing crawler scheduling or behavior, add read-only diagnostic counters and snapshots:

- `src/dhtcrawler/crawler.rs`: split `node_sem_skipped` (bootstrap / find_node / old_ping / discovered) and `sample_sem_skipped`; split `sample_fail` (timeout / krpc / other); add `sample_empty_responses`, `sample_zero_new`, `sample_fallback_*`, `ignore_hashes_rotations`.
- `src/protocol/dht/ktable/mod.rs`, `btree.rs`: add `diag_stats()` (BEP-51 yes/no/unknown, unproductive, full buckets, /24 distribution) and `full_bucket_count()`; mark fallback samples via `NodeSnapshot.is_fallback`.
- `src/protocol/dht/responder.rs`: add inbound `ping/find_node/get_peers/announce_peer/sample_infohashes/other` counters.
- `src/bin/dhtrawl-bench.rs`: include those diagnostics plus `udp_rcvbuf_errors_delta` in samples and summary.

Results (details in [benchmark.en.md](./benchmark.en.md)): 120s ×2 **39.81 / 41.77 torrents/s**; 1800s **23.29 torrents/s (41,925 unique)**, passing the ≥ 22.12 regression gate. Key findings: 85.5% of `sample_fail` is timeout; 47.4% of `sample_ok` return empty samples; fallback sampling is 34.7% of dispatches and 85.7% of fallback results yield zero new hashes; `Bep51::No` nodes are 15.4% of KTable; inbound `announce_peer` is only ~0.03/s (NAT host, Phase 4 not triggered); `udp_rcvbuf_errors_delta=0`. The 4h comparison baseline (v0.2.12) is **12.83 torrents/s (184,701 unique, last hour 9.9)**.

## Phase 1 structural stabilization (`6ecd03d`, `ca30ab2`, `b30b1c2`)

- **Bounded `metadata_seen` & aligned `IgnoreHashes` (`6ecd03d`)**: Replaced unbounded `DashMap<Id, ()>` with a 2-generation rotating Bloom filter (6M @ 0.1% FP, 24h rotation, ~21.6 MiB cap) reusing the previous buffer in-place on rotation; raised `IgnoreHashes` defaults to 4M / 12h (~14.4 MiB cap); 1800s **23.14 torrents/s (41,649 unique)**.
- **Prioritize evicting `Bep51Support::No` nodes (`ca30ab2`)**: `evict_unproductive_nodes` evicts confirmed non-BEP-51 nodes first, dropping `bep51_no` from 1,845 to **1**; 1800s reached **23.90 torrents/s (43,012 unique, tail 16.04/s)**. Note: an A/B experiment that skipped `no_new_samples` on fallback zero-new responses stalled turnover of empty-sample nodes (73.3%) and dropped 1800s to **16.31 torrents/s** (reverted).
- **Cap `old_nodes_ping_loop` batch size (`b30b1c2`)**: Changed `get_oldest_nodes(cutoff, 0)` to `64` to eliminate unbounded 10s permit bursts; 1800s **23.51 torrents/s (42,322 unique)**.

## Phase 2 cross-keyspace `SampleFrontier` + direct sampling + Splider prefix targets (`78309ad`)

Eliminated single-origin KTable rejection (`ktable_rejected > 1,000/s`) and the t≈600s resampling cliff:

- Added `src/dhtcrawler/frontier.rs`: `SampleFrontier` (32,768 bounded queue + 8,192 BEP-51 revisit min-heap + 4M/6h in-place rotating IP Bloom filter ~14.4 MiB) and `SpliderTargetGen` (16-bit bit-reversal prefix sweeping).
- Newly discovered nodes bypass `KTable::would_accept` and pre-sampling `ping`, receiving direct `sample_infohashes` probes (liveness + sampling + routing expansion in one UDP packet); KTable stays lightweight (≤2,048 nodes) for `get_peers` and low-water refill, with `--legacy-ktable-mode` preserved for A/B comparison.
- Results: 120s ×2 **42.07 / 43.14 torrents/s**; 1800s **46.66 torrents/s (83,988 unique, +110.9% vs 22.12 baseline, tail 44.84/s — cliff eliminated)**, peak RSS **163.3 MiB** (flat ~150 MiB), 96.5% fewer pings, `udp_rcvbuf_errors` delta 0.
- Long runs: 4h **39.35 torrents/s (566,650 unique, hourly 44.4→44.9→37.5→30.8)**; 24h **19.75 torrents/s (1,706,336 unique, 2.91× v0.2.9, hourly 50.6→…→9.6, last 5 min 9.05)**, CPU 37.2%, peak RSS 239.2 MiB, `sample_fallback_total=0`. Decay remains (upstream `sample_ok/s` and per-sample freshness erosion); next is Phase 2.5. Raw data: `docs/data/phase2-4h.json`, `docs/data/phase2-24h.json`.

### Phase 5 (Phase 2.5): 2s Sampling Short Timeout + 4,096 LIFO Frontier + KTable/Bloom Fixes (`9d59dab`, `5dc10be`, `ccdf85f`, `095f3c8`)

Targeted the `sample_sem` 4s-timeout saturation, 32k FIFO queue aging, and two latent overhead issues uncovered by the Phase 2 4h/24h runs via strict per-commit A/B validation:

- `9d59dab` (Item 1): Added `DhtClient::sample_infohashes_with_timeout` and configurable `frontier_sample_timeout=2s` (preserving 4s default `query_timeout`), raising non-pressured tick `max_batch` from 40 to 64. 1800s **53.93 torrents/s (+15.6% vs 46.66)**, `sample_ok` 39.1 → **49.3/s**.
- `5dc10be` (Item 2): Shrank Frontier queue from 32,768 to **4,096** and defaulted to **LIFO** pop order (winning 120s ×2 A/B vs 4096 FIFO), eliminating ~6.6 min queue aging. 1800s **55.16 torrents/s (+18.2% vs 46.66)**, peak RSS down to **150.7 MiB**.
- `ccdf85f` (Item 3a): Gated `get_peers_request` KTable writes to `< 2,048` in frontier mode, cutting `ktable_nodes_end` from 12.9k down to **2,048**.
- `095f3c8` (Item 3b): Expanded `IgnoreHashes` default Bloom filter to **16M / 0.5% FP / 24h** (~22.1 MiB per generation), eliminating 4–6 rotations per 24h. Full 1800s **54.92 torrents/s (+17.7%)**; **4h long run 50.91 torrents/s (733,125 unique, +29.4% vs Phase 2's 39.35, last 5m 40.89, CPU 70.2%, peak RSS 191.4 MiB, `ktable=2,048`, `ig_rot=0`)**. Raw data: `docs/data/phase25-4h.json`.

### Phase 6 (Phase 3 Step 1): Dual-stack IPv4+IPv6 `DhtServer` + Inbound `announce_peer` Direct-Peer Wiring + 2s `get_peers` Timeout (`dfa6745`)

Unlocked public IPv6 active/passive discovery and relieved 4s `get_peers` timeout occupancy:

- Bound independent `0.0.0.0:port` and `[::]:port` (`IPV6_V6ONLY=1`) UDP sockets in `DhtServer` when `allow_ipv6=true`, routing sends/receives by address family to eliminate single-socket cross-family `EAFNOSUPPORT`;
- Wired validated `Responder` inbound `announce_peer` events via a bounded non-blocking channel into the `direct_peer` metadata pipeline, added `v6_*` / `inbound_direct_peer_*` diagnostic counters, and exposed `--get-peers-timeout-ms`;
- Results: 120s Probe A (`--allow-ipv6`, `gp=4s`) **46.93 torrents/s (v6 946 / 16.8%)** → Probe B (`--allow-ipv6 --get-peers-timeout-ms 2000`) **49.89 torrents/s (v6 1,024 / 17.1%, `hash_queue_dropped` -36.5%)**; **4h long run 55.31 torrents/s (796,483 unique, +8.64% vs Phase 2.5's 50.91, 4.31× v0.2.12, hourly 54.8→59.8→57.9→48.3, last 5m 43.68, v6 contributed 144,391 / 18.1%, inbound `direct_peer` converted 710/2,677 = 26.5%, CPU 76.6%, peak RSS 194.8 MiB, `udp_rcvbuf_errors_delta=0`)**. Raw data: `docs/data/step1-v6-4h.json`.

### Phase 7 (Phase 4 / Full Roadmap): Four-Layer Near-Optimal Control & Three-Stage Fluid Balance (`cdfe66e`, `da34098`, `774fade`, `8b8ada9`, `2c69130`)

Implemented the four-layer control model from [roadmap.en.md](./roadmap.en.md) in isolated per-stage commits:

- **P0 (`cdfe66e`)**: Added `src/dhtcrawler/control.rs` with an online per-family Truncated Renewal-Reward (Marginal Value Theorem) sample timeout solver (converging to `v4/v6 ≈ 769ms`) and a demand-pull Kanban sample concurrency controller guarded by queues, CPU, and UDP drops;
- **P1 (`da34098`)**: Upgraded `SampleFrontier` to a 5s age-gated Drop-Oldest Ring-LIFO with pop-time `visited_ips` marking (eliminating ~4,032-entry bottom stagnation and false Bloom burns; 992k stale evictions over 30m, fresh wait p50/p95 = 24/128ms);
- **P2 (`774fade`)**: Aligned `requester.semaphore` to 1,600 (eliminating 4× internal contention), bounded/toggleable 800ms `get_peers_scrape`, staggered metadata hedging ($K_0=1\text{–}2 \to K_{\max}=2\text{–}4$, 200ms hedge), queue-aware Bayesian optimal stopping $f_{\max}(q_M)$, and backlog-gated retry;
- **P3 + P3c (`8b8ada9`, `2c69130`)**: Stratified 32-bucket Ring-LIFO + discounted Bang-per-Buck UCB Bandit (5% exploration floor + `SourceObservations` P4 delayed verified-unique credit assignment) + revisit opportunity-cost gate + `get_peers_workers` scaled to `140*scaling=1400` for full three-stage fluid balance;
- **Results (remote 1 vCPU / Debian 13, `--allow-ipv6 --get-peers-timeout-ms 2000`)**:
  - **120s ×2**: **102.46 / 100.38 torrents/s** (+56%–59% vs 64.26 same-day baseline);
  - **30-minute (1800s)**: **117.95 torrents/s** (212,319 unique, dup=0, 5.33× `b57dc31` 22.12 regression gate, 2.15× Phase 2.5's 54.92), flat across all six 5-minute buckets (`114.3→121.6→115.4→119.9→121.9→112.8`), avg CPU 63.18% (window peak 78.44%), peak RSS 273.0 MiB;
  - **4-hour (14400s)**: **66.66 torrents/s (959,927 unique, dup=0, +20.5% vs Phase 3 Step 1's 55.31, 5.20× v0.2.12)**, hourly `102.76→59.12→54.70→50.77`, last 5m **51.84 torrents/s** (+18.7% vs Phase 3 Step 1's 43.68), avg CPU only **35.24%** (less than half of Phase 3 Step 1's 76.6%, 2.6× unique per CPU-second), peak RSS 312.3 MiB, `backpressure_pause=0`, `hash_queue_dropped=0`, `peer_busy=0`, zero Bloom rotations, Kanban auto-scaling from `100` to `210` in hours 2–4 (first 2 peer attempts winning 79.4% of metadata; host `udp_rcvbuf_errors_delta=99,129`). Compact series: `docs/data/phase4-4h.json`.

### Phase 8 (Phase 4.1 Anti-Decay): Kanban Drop-Rate Guardrail + 200k Value-Aware Revisit Pool + Asymmetric IP Cooldown (`ff64fe2`)

Forensic multiplicative decomposition of the Phase 4 4h run showed roughly half of the Hour 2–4 drop came from physical novelty depletion ($\nu: 82.7\%\to 42.7\%$) while the other half came from avoidable engineering bottlenecks: the `8,192`-slot revisit heap locked up by minute 20 while `visited_ips` banned confirmed-alive BEP-51 IPs for 6–12h (`v4_ok` fell `57.6% → 27.3%`), and Kanban over-braked on single host UDP drops, leaving 70% CPU idle in Hours 2–4. Three targeted fixes were implemented:

- **Kanban drop-rate guardrail & responsiveness (`control.rs`, `crawler.rs`)**: Gate host kernel `udp_rcvbuf_errors` backoff on `>= 25 drops AND > 0.5% drop rate` (keeping immediate backoff on process-local `raw_udp_drops > 0`), relax pre-refill saturation to `50%`, raise `step_up` to `(3*scaling).clamp(12, 40)`, and raise per-tick `max_batch` to `(target/2).clamp(64, 320)`;
- **200k value-aware dual-heap revisit pool + 60% share cap (`frontier.rs`)**: Expanded `DEFAULT_REVISIT_HEAP_CAP` from `8,192` to **`200,000`** using dual time/score min-heaps (evicting lowest `expected_yield` when full instead of Drop-New) with `revisit_ips` deduplication and a 60% revisit share cap when fresh nodes are queued;
- **Asymmetric alive/dead IP cooldown (`frontier.rs`, `crawler.rs`)**: Shortened `visited_ips` pop-time cooldown to `45m / 2M` while adding a dedicated `dead_ips` (`6h / 4M`) filter populated on timeouts, KRPC errors, and empty-inventory responses;
- **Results (remote 1 vCPU / Debian 13, `--allow-ipv6 --get-peers-timeout-ms 2000`, 123/123 unit tests passing)**:
  - **120s ×2**: **116.17 / 108.74 torrents/s** (13,955 / 13,059 unique, dup=0, **+8.3%–+13.4%** vs Phase 4's `102.46 / 100.38`), CPU `74.98% / 73.21%`, `bp=0`, `raw_drop=0`, `rev_drop=0`;
  - **30-minute (1800s)**: **122.17 torrents/s (219,920 unique, dup=0, new best 30min baseline, +3.6% vs Phase 4's 117.95, 5.52× `b57dc31` 22.12 regression gate)**, six 5-min buckets `118.8→124.7→122.1→129.0→116.2→121.8`, `v4_ok` steady at `58.3%–61.8%`, `rev_q` growing cleanly to **`117,814 / 200,000`** (`rev_drop=0`), avg CPU 70.52% / peak 87.50%, peak RSS 293.5 MiB, `bp=0`, `hdrop=0`, `peer_busy=0`;
  - **4-hour (14400s)**: **95.73 torrents/s (1,378,592 unique, dup=0, new best 4h baseline, +43.6% vs Phase 4's 66.66, +73.1% vs Phase 3 Step 1's 55.31, 7.46× v0.2.12)**, hourly `112.09→97.30→96.41→77.11` (Hours 2–3 flattened near 100/s, gaining **+64.6% / +76.3% / +51.9%** over Phase 4), last 5m **64.68 torrents/s**; `rev_pop=918,791` (14.6% share, `rev_drop=46`), `v4_ok` held at `58%–66%` through Hours 1–2, Kanban smoothly climbed `103 → 578` (`λ_S: 178→758/s`), avg CPU only **53.04%** (window peak 83.17%), peak RSS 360.1 MiB, `raw_drop=0`, `hdrop=0`, `peer_busy=0`, `bp=1`. Compact series: `docs/data/phase41-4h.json`.

### Phase 9 (Phase 4.2 Fine Pacing & Higher Ceiling): Kanban `L_max=1000` + `100ms` Pacing + Low-Water `find_node` Refill + 16M `metadata_seen` (`e5774a1`)

Targeted the four remaining engineering bottlenecks surfaced by Hour 4 of Phase 4.1 (`210–240m`): Kanban pinning at `600` while CPU averaged `41.4%`, ~21% slot drain under `250ms` ticks, fresh queue thinning to `1,958` under 20/s `find_node`, and `metadata_seen` (6M) rotating at ~2.5h:

- **Kanban ceiling & step (`control.rs`)**: Raised `max_target` to `(100*scaling).clamp(initial, 1000)` and `step_up` to `(4*scaling).clamp(16, 50)`, preserving all CPU/UDP/queue guardrails;
- **100ms pacing + tiered `find_node` + 16M `metadata_seen` (`crawler.rs`)**: Shortened frontier sample ticks to `100ms` with smoother per-tick batch `(target/3).clamp(32, 240)`, raised `FRONTIER_LOW_WATER` to `3,000` with tiered `find_node` refill (`48/s <3000`, `96/s <1500`), and aligned `metadata_seen` to `16M / 0.5% FP / 24h`;
- **Results (remote 1 vCPU / Debian 13, 123/123 unit tests passing)**:
  - **120s ×2**: **104.90 / 104.41 torrents/s** (12,605 / 12,537 unique, `infS/kb` lifted to 84%–96%, `bp=0`, `raw_drop=0`);
  - **30-minute (1800s)**: **124.82 torrents/s (224,693 unique, dup=0, new best 30min baseline, +2.2% vs Phase 4.1's 122.17, 5.64× `b57dc31` 22.12 gate)**, six 5m buckets `121.0→127.8→127.1→125.7→122.1→126.2`, `infS/kb` steady at `82.1%–87.4%`, kernel `udp_err` rate down `2.70% → 2.36%` despite +9.1% higher UDP packet volume, avg CPU 75.46% / peak 86.25%, peak RSS 315.2 MiB, `rev_q=132,467/200k` (`rev_drop=0`, `meta_rot=0`, `bp=0`, `hdrop=0`);
  - **4-hour (14400s, Phase 4.2 `e5774a1` intermediate)**: **90.69 torrents/s (1,305,901 unique, hourly `119.8→110.0→91.2→42.2`)** — led Phase 4.1 by +74k through H2, but `L_max=1000` over-drained alive IPs into 45m `visited_ips` sawtooth starvation (`fq→0`); superseded by Phase 4.2b;
- **Phase 4.2b fix (`5af6fa3`)**: Shortened alive-IP cooldown `DEFAULT_VISITED_IP_ROTATION` from `45m/2M` to **`15m/1M`** (keeping `dead_ips` at `6h/4M`), capped Kanban at `L_max=800`, and added a `frontier_util >= 25%` scale-up gate;
  - **120s ×2**: **100.04 / 107.57 torrents/s** (12,018 / 12,917 unique, `sample_ok` 56.8%/58.5%, peak RSS 242.8/248.0 MiB);
  - **30-minute (1800s)**: **118.96 torrents/s (214,150 unique, 5.38× `22.12` gate, `sample_hashes_new=2,283,516` @ 81.3% novelty)**;
  - **4-hour (14400s)**: **98.36 torrents/s (1,416,380 unique, dup=0, +2.75% vs Phase 4.1's 95.73, +47.6% vs Phase 4's 66.66, 7.67× v0.2.12)**, hourly `118.23→110.56→92.46→72.51` (eliminated Hour-4 starvation, +71.7% H4 recovery over Phase 4.2), **12.30M** distinct hashes discovered, `rev_q` climbed cleanly to `151,267/200k` (`rev_drop=85`), `meta_rot=0`, `ig_rot=0`, `raw_drop=0`, `hdrop=0`, `peer_busy=0`, avg CPU 60.49% / peak 90.22%, peak RSS 387.1 MiB. Compact series: `docs/data/phase42b-4h.json`.

### Phase 4.3 (`c00cfff`): Passive `get_peers` Harvesting + Stage G Cleanup & Adaptive Timeout + Whale Grace

Targeted the four structural losses exposed by Phase 4.2b's 4-hour forensics (4.56M inbound `get_peers` discarded, 2.89M `metadata_no_peers` wasting Stage M slots, 5.56M retries winning only 2.16%, 3.24M Stage G RPCs timing out at 2s, and 67.9% `0-new` sample draws evicting high-inventory whales in Hours 3–4):

- **Low-water passive `inbound_get_peers` harvesting (`responder.rs` + `crawler.rs`)**: Non-blocking capture of unseen inbound `Q_GET_PEERS` hashes, injected only when both `hash_queue < hash_low/2` and `metadata_queue < metadata_low/2`, routed to the closest KTable node (`n.addr != ev.from`) for zero-Stage-S counter-cyclical supply;
- **Stage G dead-peer prefilter + immediate depth-1 fallthrough (`crawler.rs`)**: Filter `failed_peers` and deduplicate inside `get_peers_request` before `metadata_seen` / `metadata_tx`, turning all-dead depth-0 replies into immediate depth-1 closer-node lookups;
- **Stage G adaptive Renewal-Reward timeout (`control.rs` + `crawler.rs`)**: Solve optimal $\tau_{\text{gp}}^* \in [800\text{ms}, 2000\text{ms}]$ online from `get_peers_rtt` histograms;
- **Stage M retry tightening (`control.rs` + `crawler.rs`)**: Restrict `alt_nodes` retries to `meta_util <= 0.10 && hash_util <= 0.10 && peers_attempted <= 3`;
- **1-strike whale grace (`control.rs` + `frontier.rs` + `crawler.rs`)**: Track `zero_streak` on `FrontierNode`/`RevisitRecord` and apply conservative Laplace shrinkage `0.5/(m+2)` for confirmed whales (`num >= 200`) on their first `0-new` draw, still gated by `revisit_opportunity_gate`;
- **Results (remote 1 vCPU / Debian 13, 123/123 unit tests passing)**:
  - **120s ×2**: **101.36 / 107.51 torrents/s** (12,185 / 12,919 unique, `meta_ok/proc` lifted 13.5% → **18.00% / 18.02%**, `no_peers` down ~25k → 350 / 419, $\tau_{\text{gp}}^*$ converged to 1052ms);
  - **30-minute (1800s)**: **121.53 torrents/s (218,779 unique, dup=0, +2.16% vs Phase 4.2b's 118.96, 5.49× `b57dc31` 22.12 gate)**, 5m buckets `110.5→124.2→121.2→125.0→124.6→122.8`, `meta_ok/proc` lifted to **18.79%** (+4.51pp), `no_peers` slashed **-98.2%** (373k → 6,681), `retries` cut **-65.4%**, `gp_ok` **+6.7%**, $\tau_{\text{gp}}^* = 1025\text{ms}$;
  - **4-hour (14400s)**: **99.51 torrents/s (1,433,024 unique, dup=0, current best 4h baseline, +1.17% vs Phase 4.2b's 98.36, +3.95% vs Phase 4.1's 95.73, +49.3% vs Phase 4's 66.66, 7.76× v0.2.12)**, hourly `115.20→108.56→95.17→79.45` (Hour 4 **+9.6%**, last 30m **76.55 vs 66.13**, last 5m **69.50 vs 34.14 = 2.04×**, M8 `fq` held `1,273/1,578` with zero starvation); passive `inbound_get_peers_enqueued` reached **1,231,354** (`H1 141k → H2 +215k → H3 +389k → H4 +487k` counter-cyclical ramp), Stage G pre-filtered **8.73M** dead peers slashing `metadata_no_peers` **-99.44%** (2.89M → 16,257) and boosting `meta_ok/proc` to **17.93%** (+4.75pp) and `gp_ok` **+18.3%** (25.85M), `whale_grace` auto-triggered **1,433** times in late low-novelty hours, **`bp=0`, `hdrop=0`, `raw_drop=0`, `meta_rot=0`, `ig_rot=0`** throughout, avg CPU 61.53% / peak 90.29%, peak RSS 398.0 MiB. Compact series: `docs/data/phase43-4h.json`;
  - **24-hour (86400s)**: **31.17 torrents/s (2,692,946 unique, dup=0, new all-time 24h record, +57.8% / +986,610 unique vs Phase 2's 19.75/s, 4.60× v0.2.9's 6.78/s)**. Hours 1–4 replicated the standalone 4h run within `0.02%` (`115.34→106.91→96.99→78.68`, `1,432,607` = `99.49/s`), Hours 5–8 completed stock-depletion transition (`47.7→38.0→27.8→21.0/s`), and Hours 9–24 settled onto the exogenous birth/re-seeding plateau (`9.3–18.7/s`, last 6h avg **`13.07/s`**, last 1h **`10.38/s`**); passive `inbound_get_peers_enqueued` delivered **`14.01M`** unseen hashes (`157–240/s` in H13–H24 at zero Stage S cost), Stage G pre-filtered **`21.43M`** dead peers (`meta_ok/proc = 15.72%`, `whale_grace = 54,443`); 24h avg CPU **`36.72%`**, peak RSS **`463.1 MiB`** (flat `429.7–432.5 MiB` across H09–H24, zero leak), `hdrop=0`, `raw_drop=0`, `peer_busy=0`, `meta_rot=1` (at H24), `ig_rot=5` (45.97M cumulative inserts across 16M capacity). Compact series: `docs/data/phase43-24h.json`.

### Phase 5 Experimental Branch (`0d55629` / `1acd379`, not merged): Virtual NodeID Falsification & Execution-Plane Findings

On isolated branch `feat/phase5-multi-id-passive-dht`, we systematically tested single-socket 16-bit zone-partitioned virtual NodeIDs (65,536 zones), closed-loop `passive_promote` thermostat control, a lock-free batching Responder, and XOR-sorting of `get_peers` `res_nodes`:

- **Phase 5a/5b (120s/30m probes)**: Always-on 16-bit virtual IDs amplified valid `announce_peer` **50×** (`1.9 → 97/s`) within 90s, but pushed total inbound queries past `1,000/s`, saturating 1 vCPU (`97.5%`) and causing `q_drop=12.9k–33.9k`. Replacing the 64-worker Mutex with a single `recv_many(32)` + `try_send_to` batching Responder, single-pass raw-IP SHA-256 tokens, and 1/16 sampled `KTable::put_hash` reduced `q_drop` to `0`;
- **Phase 5c (`0d55629`, not merged)**: Reached `122.10/s` on 30m (`meta_ok/proc = 19.77%`), but regressed on 4h to **`95.24 torrents/s`** (1,371,463 unique, -4.27/s vs Phase 4.3) because sorting `res_nodes` by `n.id XOR info_hash` pushed Sybil/honeypot/dead nodes to the front, inflating `gp_fail` **+75.7%** (`4.26M → 7.48M`, `14.1% → 24.4%`);
- **Phase 5d (`1acd379`, not merged)**: Reverting XOR-sorting and raising `passive_promote` QPS limits to `900/1200` restored `gp_fail` to `15.0%`, held `q_drop=0`, and lowered peak RSS to `363.1 MiB` (-35 MiB), yet 4h throughput dropped to **`86.01 torrents/s`** (1,238,518 unique, -13.50/s vs Phase 4.3).
  - **Key falsification**: Just 7/238 thermostat pulses attracted **`+7.6M` extra inbound UDP packets** (`in_gp=11.06M` = 2.44×, `valid_ann=144,920` = 5.23×), yielding only **`+3,549` extra direct-peer torrents (`+0.25/s`)** while pushing kernel `udp_rcvbuf_errors` under `212 KiB rmem_max` up **+41%** (`568k → 802k`), causing Kanban to halve active BEP-51 concurrency `Ls` (`306→153`, `663→290`) and forfeit `-1.70M` active new hashes (`-13.50/s`, net ROI **`-54:1`**). Virtual NodeIDs therefore belong only on a dedicated multi-core/separate-socket passive listener, not sharing a single `212 KiB` socket with an active crawler.

### Phase 6 passive recovery observations (`e57edb3`, 2026-12-27–28)

Use distinct torrents delivered in 24h as the primary outcome. Comparing the first and last four hours of both runs, lower metadata completions per second account for about 81–82% of the log throughput decline. See [yield accounting and cross-run replay](./math-model-and-optimization.en.md), §1.1.

[Offline replay](./observability-math.en.md) of the original 24h file confirmed 4,637,457 dedup skips and 147,375 existing retry successes. The log lacks untried endpoint history.

The 120s runs returned 105.69/s (12,703) and 106.80/s (12,827). The 24h run returned 2,714,664 unique results. The 24h rate was 31.42/s versus 31.17/s for Phase 4.3 (+0.81%), with zero duplicates in both runs. One comparison on the public DHT cannot isolate probe overhead from network variation.

Of 12,651 sampled hashes that failed initially over 24h, 2,840 (22.45%) hit metadata deduplication at least 300 seconds later. Query results accounted for 2,802 and announcements for 42, with four in both groups. None succeeded after a block during the run. The 158 later successes after initial failure include immediate retries. Candidates can include previously seen peers. Late arrivals had shorter follow-up. Net gains from extra retries need a controlled test.

[Configuration and results](./data/phase6.json) · [Benchmark](./benchmark.en.md)

## Ineffective and rollback directions

The following directions were verified during iteration to have limited benefit or negative returns; avoid reverting to them:

- **Blindly raising concurrency before fixing underlying bottlenecks**: while UDP receive buffers, caches, node pools, and scheduling bottlenecks remain, increasing `scaling_factor` or metadata concurrency yields little and can amplify packet loss and queueing.
- **Stacking concurrency without enlarging the UDP receive buffer**: before `SO_RCVBUF=8MB`, receive-buffer overflow caused `RcvbufErrors` packet loss; more concurrency only added ineffective sends.
- **Reverting node dedup / peer filtering**: KTable node dedup, sampling node dedup, and private/invalid/IPv6 peer filtering reduce redundant sampling and useless peer requests; reverting them clearly lowers throughput.
- **Using 90s runs as acceptance results**: 90s runs are heavily affected by the first 15–30s warm-up ramp and short-term variance; do not mix or compare them with 120s results.
- **Disabling metadata retries and connect timeout management**: this reduces recovery after peer connection failures and lowers useful metadata output.
- **Extrapolating end-to-end performance from pure-crawl numbers**: the full application also includes PostgreSQL writes, HTTP/API, WebUI, and classifier processing, so end-to-end throughput is clearly lower than pure crawl; track them separately.
- **XOR-sorting `get_peers` `res_nodes` (falsified in Phase 5c)**: Sybil/honeypot/stale nodes cluster at close XOR prefixes of popular info_hashes; overriding remote routers' liveness-first ordering inflated `get_peers_fail` by `+75.7%` (`14.1% → 24.4%`) and starved `SampleFrontier` of node discoveries.
- **Enabling zone-partitioned virtual NodeIDs on a 1 vCPU / `212 KiB rmem_max` single-socket active crawler (falsified in Phase 5d)**: amplifying inbound `announce_peer` 5×–50× yielded only `+0.25/s` direct metadata wins while attracting `+7.6M` extra inbound UDP packets, inflating kernel UDP drops `+41%`, halving Kanban active `Ls`, and causing `-13.50/s` net loss (`-54:1` ROI). Virtual IDs should only run on a separate passive-listener socket/host.

## Test and observation scripts

Both scripts live in `scripts/` and are executable.

### `scripts/dht-bench.sh`

Runs a real-DHT crawl benchmark with standard defaults:

```text
--duration-secs 120 --scaling-factor 10 --report-interval-secs 20 --json
```

It prints JSON to stdout and saves it (default: `bench-results/dht-bench-<timestamp>.json`):

```bash
# Standard 120s run
scripts/dht-bench.sh

# Override defaults with extra arguments
scripts/dht-bench.sh --duration-secs 90 --scaling-factor 10
scripts/dht-bench.sh --duration-secs 120 --metadata-timeout-ms 6000 --dht-query-timeout-ms 4000

# Custom output file or binary
OUT_FILE=bench-results/run.json scripts/dht-bench.sh
BITMAGNET_BENCH=/path/to/bitmagnet-bench scripts/dht-bench.sh
```

### `scripts/dht-bench-observe.sh`

Samples CPU, RSS, fd count, and network bytes for the target process from `/proc` every N seconds and writes a CSV time series:

```bash
# Observe a specific PID every 5s for 130s
scripts/dht-bench-observe.sh --pid <pid> --interval 5 --duration 130

# Auto-detect a running bitmagnet-bench crawl / bitmagnet process
scripts/dht-bench-observe.sh --interval 5 --duration 130

# Run bench in the background while observing it
./dist/bitmagnet-bench-linux-amd64 crawl \
  --duration-secs 120 --scaling-factor 10 --report-interval-secs 20 --json \
  > /tmp/dht-bench.json &
BENCH_PID=$!
scripts/dht-bench-observe.sh --pid "$BENCH_PID" --interval 5 --duration 130
wait "$BENCH_PID"
```

CSV columns:

```text
timestamp,elapsed_s,rss_kb,cpu_percent,fd_count,net_rx_bytes,net_tx_bytes,net_rx_bps,net_tx_bps
```

Notes: CPU uses utime+stime deltas from `/proc/<pid>/stat`; RSS comes from `VmRSS` in `/proc/<pid>/status`; fd count counts entries in `/proc/<pid>/fd`; network bytes are summed over non-loopback interfaces in `/proc/<pid>/net/dev` (network-namespace totals, not strictly per-process traffic).


## Phase 6.9 · 660 seconds

Verified [77,706 unique · 117.71/s](https://dhtrawl.github.io/page/continuous/#experiment)


## Continuous benchmark history

| Run (UTC) | Profile | Seconds | State | Unique/s | CPU % | Peak MiB |
|---|---|---:|---|---:|---:|---:|
| [20270102T184422Z-9c05e15b](https://dhtrawl.github.io/page/continuous/20270102T184422Z-9c05e15b.json) | phase71 | 660 | complete | 123.45 | 87.88 | 239.86 |
| [20270102T184118Z-a4fd77de](https://dhtrawl.github.io/page/continuous/20270102T184118Z-a4fd77de.json) | phase71 | 120 | complete | 105.28 | 82.39 | 203.61 |
| [20270102T183812Z-a9db4123](https://dhtrawl.github.io/page/continuous/20270102T183812Z-a9db4123.json) | phase71 | 120 | complete | 101.79 | 80.91 | 228.99 |
| [20270102T133342Z-7de7193d](https://dhtrawl.github.io/page/continuous/20270102T133342Z-7de7193d.json) | phase7 | 18000 | complete | 64.31 | 50.70 | 298.19 |
| [20270102T130238Z-96b04c3c](https://dhtrawl.github.io/page/continuous/20270102T130238Z-96b04c3c.json) | phase7 | 1800 | complete | 98.33 | 70.42 | 241.06 |
| [20270102T125032Z-1511042b](https://dhtrawl.github.io/page/continuous/20270102T125032Z-1511042b.json) | phase7 | 660 | complete | 115.66 | 82.32 | 202.21 |
| [20270102T124728Z-b67a4d0f](https://dhtrawl.github.io/page/continuous/20270102T124728Z-b67a4d0f.json) | phase7 | 120 | complete | 104.76 | 89.72 | 186.89 |
| [20270102T124422Z-ef4e57f1](https://dhtrawl.github.io/page/continuous/20270102T124422Z-ef4e57f1.json) | phase7 | 120 | complete | 100.85 | 85.98 | 194.86 |
| [20270102T121138Z-151be088](https://dhtrawl.github.io/page/continuous/20270102T121138Z-151be088.json) | baseline | 1800 | complete | 113.35 | 86.84 | 307.39 |
| [20270102T115932Z-09250ed4](https://dhtrawl.github.io/page/continuous/20270102T115932Z-09250ed4.json) | revisit-budget | 660 | complete | 107.47 | 89.38 | 272.61 |
| [20270102T114728Z-31dd11d8](https://dhtrawl.github.io/page/continuous/20270102T114728Z-31dd11d8.json) | baseline | 660 | complete | 102.78 | 87.83 | 280.98 |
| [20270102T114422Z-1e7eaaa9](https://dhtrawl.github.io/page/continuous/20270102T114422Z-1e7eaaa9.json) | revisit-budget | 120 | complete | 96.98 | 89.36 | 247.19 |
| [20270102T114118Z-2719a702](https://dhtrawl.github.io/page/continuous/20270102T114118Z-2719a702.json) | revisit-budget | 120 | complete | 91.81 | 88.98 | 249.39 |
| [20270102T113812Z-dbbfa7f6](https://dhtrawl.github.io/page/continuous/20270102T113812Z-dbbfa7f6.json) | baseline | 120 | complete | 83.02 | 82.30 | 241.87 |
| [20270102T113507Z-372ea303](https://dhtrawl.github.io/page/continuous/20270102T113507Z-372ea303.json) | baseline | 120 | complete | 95.87 | 88.95 | 239.96 |
