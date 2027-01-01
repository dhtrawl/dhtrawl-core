# Phase 6.6 · How much evidence is enough to act?

[中文](family-switchback.md) · [Full resource metrics](benchmark.en.md) · [Pair charts and JSON](https://dhtrawl.github.io/page/#phase66hk-660)

## Results from the original Hong Kong test host

On the original HK test host only the sampling weights switched. Peer order stayed fixed. Two 120 s checks are separate. The 660 s run began with a 60 s warm-up and randomized AB or BA each minute. Across ten pairs, using the last 15 s per block, original A delivered **50.17/s** and adaptive B **60.82/s**. Difference **+21.22%**, exact two-sided randomization p = 0.00195.

B led in all ten pairs. Dropping the first 10 or 20 seconds per block gave +15.88% and +18.97%. Including every second after warm-up, A and B had 300 seconds each, with 15,285 and 17,148 distinct results (+12.19%). Settling affects the magnitude of the gain. This passes the screening threshold. An independent replication uses the same 60 s warm-up, 29 randomized pairs and the last 15 s per block with a single two-sided test. It excludes screening data. A single-policy regression test is still needed.

The SD of minute-pair differences was 8.83/s. Assuming independent stationary pairs, two-sided 5% significance and 80% power, the normal approximation suggests **99, 26, 12 minutes** for 5%, 10%, 15% relative effects respectively, including one warm-up. These are planning values only.

| Run | Pairs | A / B per s | Main change | Skip 10 / 20 s | IPv6 share A / B |
|---|---|---|---|---|---|
| 120-r1 | 1 | 61.20 / 69.40 | +13.40% | +17.21% / +3.92% | 82.98% / 97.18% |
| 120-r2 | 1 | 54.80 / 43.07 | -21.41% | -25.13% / -13.32% | 48.65% / 43.10% |
| 660 | 10 | 50.17 / 60.82 | +21.22% | +15.88% / +18.97% | 29.65% / 55.49% |

| Pair | Order | A last 15 s | B last 15 s | B − A per s | A IPv6 / starts | B IPv6 / starts |
|---|---|---|---|---|---|---|
| 1 | BA | 652 | 1,097 | +29.67 | 734 / 1,763 | 1,155 / 1,429 |
| 2 | AB | 656 | 824 | +11.20 | 358 / 1,980 | 1,250 / 2,081 |
| 3 | AB | 652 | 737 | +5.67 | 111 / 1,543 | 825 / 1,801 |
| 4 | AB | 579 | 840 | +17.40 | 193 / 1,718 | 764 / 1,643 |
| 5 | BA | 731 | 741 | +0.67 | 397 / 1,784 | 835 / 1,759 |
| 6 | AB | 789 | 1,002 | +14.20 | 228 / 1,942 | 1,246 / 2,406 |
| 7 | BA | 830 | 905 | +5.00 | 878 / 2,415 | 1,099 / 1,996 |
| 8 | AB | 712 | 930 | +14.53 | 581 / 2,095 | 1,329 / 2,233 |
| 9 | BA | 985 | 995 | +0.67 | 1,223 / 2,072 | 1,607 / 2,690 |
| 10 | AB | 940 | 1,052 | +7.47 | 1,066 / 2,148 | 1,289 / 2,503 |

[GitHub · 2960ae9](https://github.com/dhtrawl/dhtrawl-core/commit/2960ae9) · Git tree `5e27caf` · `/tmp/bitmagnet-bench12` · SHA-256 `b5408200a3834b21304b0e1a9486b1561d0f19216f0ebe5c3abeb2450dc48041`

`--family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/{120-r1,120-r2,660}.{summary.json,jsonl}`

## Why two different clocks matter

[Phase 6.5](adaptive-peers.en.md) randomized peer ordering between contemporaneous jobs. Two jobs formed a pair. Changing the dual-stack scheduler can affect sources, queues and resource availability for all jobs at once. Treating every hash in one minute as an independent scheduling experiment would greatly overstate the available information. Here the randomization unit is one minute.

The [switchback design paper](https://arxiv.org/abs/2009.00148) discusses carryover from earlier interventions. One host alternates between original scheduling A and yield-weighted sampling B. Both retain the process, learner, deduplication state and routing tables. They share exploration logic, concurrency, endpoint order and timeouts. A assigns weight 1 to each family. B uses the Phase 6.5 weights. Attribute a sample batch to the decision that selected it. Count each distinct output when the benchmark receives it. Five-second bins on a monotonic clock avoid drift from the 30 s reports.

An independent coin flip assigns AB or BA to each pair. The process continues during warm-up and settling. Those outputs count toward the full-run rate. The primary comparison uses the final 15 s of each block. Sensitivity checks discard 10 s and 20 s instead. IPv6 shares include dispatches throughout each block. The 15 s default metadata deadline may leave carryover from queues, discovery and retries. If changing the settling time changes the conclusion, lengthen blocks before increasing the number of pairs.

## Test and decision

Let Aᵢ and Bᵢ be retained unique outputs in pair i. The rate difference Dᵢ = (Bᵢ − Aᵢ) / 15. Relative change equals ΣBᵢ / ΣAᵢ − 1. Test once after the full 660 s. Both short runs check allocation, resources and logging only. Under the sharp null of no direct or delayed effect, each pair's labels are exchangeable by design. Compute the fraction of all 1,024 sign assignments with |ΣDᵢ| at least as large as observed. This randomization test addresses the sharp null. Carryover can still bias effect interpretation. Daily performance remains unverified.

For this screen, require at least 5% relative improvement and two-sided p ≤ 0.05 before considering expansion. Otherwise retain the default. Insufficient evidence does not establish zero benefit. A mixed 660 s run cannot replace the 1,800 s single-policy regression gate. The repository's early-stop rule still applies to an established irreversible decline.

## Translating measured noise into time

Let s be the sample standard deviation of ten Dᵢ values, μ the primary control rate and r the target relative improvement. With n independent identically distributed pairs the estimated standard error of the mean is s / √n. For two-sided 5% significance and 80% power, the normal approximation gives

```text
n = max(6, ceil(((1.960 + 0.842) × s / (μ × r))²))
T = 1 + n minutes
```

Calculations use unrounded quantiles. Six pairs are a minimum for the resolution of the two-sided exact test. Five pairs would give a minimum p value of 2/32. This formula plans a separate replication and cannot guarantee power for the exact test. Just ten pairs estimate s. Positive serial dependence, changes in network conditions and cold starts all affect the requirement. Doubling the SD roughly quadruples the pair count. Check multiple time periods before claiming a durable effect.

## Reference · Peer ranking in Phase 6.5

There were 8,784 discordant outcomes among 24,184 pairs. Approximate the variance of a paired difference under the null with q = 8,784 / 24,184. The two runs took 240.649 s. After excluding the final 20 s in each, enrollment ran at about 120.53 pairs/s. For absolute success-rate change δ, plan n ≈ ceil((1.960 + 0.842)² q / δ²). A continuous test needs about n / 120.53 seconds plus 20 s of follow-up.

| Target difference | Complete pairs needed | Approximate single run |
|---|---:|---:|
| 1 percentage point | 28,509 | 4 min 17 s |
| 0.5 percentage points | 114,034 | 16 min 7 s |
| 0.27 percentage points | 391,061 | 54 min 25 s |

These planning values assume independence and stable enrollment. Shared learning and overlapping jobs affect effective sample size. This run only tests scheduling. Measuring missed reactivations would require a distinct failure cohort, randomized revisits and complete follow-up.

Run `python3 -B scripts/switchback.py` in the [page repository](https://github.com/dhtrawl/page) to reproduce results from aggregate counters.
