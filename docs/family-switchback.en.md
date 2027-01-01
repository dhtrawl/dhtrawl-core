# Phase 6.6 · How much evidence is enough to act?

[中文](family-switchback.md) · [Full resource metrics](benchmark.en.md) · [Pair charts and JSON](https://dhtrawl.github.io/page/#phase66-pending)

## Results from the original Hong Kong test host

Both 120 s preflights finished. Comparing the final 15 s, the AB pair gave +13.40% and the BA pair −21.41%. Neither enters the main test. The 660 s primary run began at 13:25:22 UTC+8 on 2027-01-01. The last verified complete report was around 334 s with 17,118 distinct outputs, 51.22/s mixed rate, 75.7% window CPU, 194.33 MiB RSS and zero hash drops. SSH timed out. Completion, full counters and primary test remain unverified. Retain default scheduling.

| Check | Order | Unique | Full /s | Mean CPU | Peak RSS MiB | A /s | B /s |
|---|---|---|---|---|---|---|---|
| 120-r1 | AB | 6,515 | 54.19 | 79.84% | 199.11 | 61.20 | 69.40 |
| 120-r2 | BA | 5,729 | 47.57 | 78.75% | 190.47 | 54.80 | 43.07 |

[2960ae9](https://github.com/dhtrawl/dhtrawl-core/commit/2960ae9) · `--family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/{120-r1,120-r2,660}.{summary.json,jsonl}`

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

After the full export, run `python3 -B scripts/switchback.py` in the [page repository](https://github.com/dhtrawl/page) to reproduce results from aggregate counters.
