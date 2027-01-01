# Phase 6.6 · How much evidence is enough to act?

[中文](family-switchback.md) · [Full resource metrics](benchmark.en.md) · [Pair charts and JSON](https://dhtrawl.github.io/page/#phase66hk-660)

## Phase 6.6 · Independent 30-minute replication

[HK 1800s](https://dhtrawl.github.io/page/#phase66hk-1800)

Using the final 15 seconds of each block over 29 new pairs, original A delivered **57.15/s** and adaptive B **60.93/s**. Relative change **+6.61%**. B led in 17 pairs. Exact two-sided randomization p = 0.0529921. This excludes the ten screening pairs.

**The replication missed the predefined gate.** The primary lift exceeded +5%, but the two-sided p = 0.0530 exceeded 0.05. Full 30 s blocks showed +3.97% (p = 0.1194). The +21.22% screening effect did not replicate. Keep the scheduler opt-in. Delayed rewards, shared queues and time variation can affect this estimate. Predefine a fresh duration and use longer blocks to test for carryover. A mixed run cannot establish 30-minute acceptance for a single policy.

Including settling, each policy ran for 870 s after warm-up. A had 50,671 unique results, B had 52,681 (+3.97%). Dropping 10 or 20 seconds gave +6.33% and +10.52%. IPv6 dispatch share was 24.99% in A and 49.00% in B. Descriptive differences grouped by order were AB (n=17) +6.29% · BA (n=12) +7.07%.

The SD of paired differences was 10.18/s. Applying the same planning model to this replication gives 101, 26, 13 minutes for target lifts of 5%, 10%, 15% respectively. Noise varies by period. These estimates are for planning only.

`2960ae9` · `--duration-secs 1800 --family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/1800.{summary.json,jsonl}`

| Pair | Order | A last 15 s | B last 15 s | B − A per s | A IPv6 / starts | B IPv6 / starts |
|---|---|---|---|---|---|---|
| 1 | AB | 832 | 998 | +11.07 | 674 / 1,827 | 1,031 / 1,489 |
| 2 | BA | 626 | 1,125 | +33.27 | 699 / 1,763 | 1,182 / 1,427 |
| 3 | AB | 848 | 1,243 | +26.33 | 1,440 / 2,062 | 1,956 / 2,012 |
| 4 | BA | 890 | 1,056 | +11.07 | 1,187 / 2,433 | 2,134 / 2,195 |
| 5 | BA | 884 | 756 | -8.53 | 285 / 1,905 | 1,145 / 1,929 |
| 6 | BA | 761 | 854 | +6.20 | 604 / 2,066 | 648 / 1,738 |
| 7 | BA | 789 | 766 | -1.53 | 638 / 2,549 | 1,105 / 1,896 |
| 8 | AB | 879 | 717 | -10.80 | 615 / 2,276 | 744 / 1,804 |
| 9 | AB | 804 | 884 | +5.33 | 168 / 2,145 | 666 / 2,125 |
| 10 | AB | 935 | 846 | -5.93 | 544 / 2,393 | 482 / 1,643 |
| 11 | AB | 737 | 878 | +9.40 | 224 / 2,301 | 856 / 1,829 |
| 12 | BA | 888 | 821 | -4.47 | 723 / 2,146 | 894 / 1,758 |
| 13 | BA | 883 | 945 | +4.13 | 124 / 2,520 | 1,105 / 2,324 |
| 14 | BA | 953 | 1,016 | +4.20 | 792 / 2,456 | 1,379 / 2,435 |
| 15 | BA | 921 | 810 | -7.40 | 932 / 2,156 | 1,113 / 2,256 |
| 16 | AB | 914 | 953 | +2.60 | 786 / 2,596 | 1,148 / 2,295 |
| 17 | AB | 797 | 1,013 | +14.40 | 635 / 2,554 | 1,451 / 2,497 |
| 18 | BA | 977 | 1,102 | +8.33 | 1,006 / 1,963 | 1,280 / 2,086 |
| 19 | BA | 944 | 1,069 | +8.33 | 1,055 / 2,218 | 1,368 / 1,945 |
| 20 | AB | 928 | 937 | +0.60 | 1,124 / 2,652 | 1,562 / 2,606 |
| 21 | AB | 886 | 1,041 | +10.33 | 432 / 2,694 | 1,289 / 2,926 |
| 22 | AB | 934 | 790 | -9.60 | 432 / 2,637 | 648 / 2,725 |
| 23 | AB | 816 | 706 | -7.33 | 69 / 2,614 | 520 / 2,250 |
| 24 | AB | 925 | 919 | -0.40 | 503 / 2,542 | 1,033 / 2,575 |
| 25 | BA | 843 | 771 | -4.80 | 354 / 2,375 | 1,057 / 2,012 |
| 26 | AB | 826 | 947 | +8.07 | 354 / 2,693 | 955 / 2,768 |
| 27 | AB | 917 | 904 | -0.87 | 329 / 3,220 | 1,070 / 2,758 |
| 28 | AB | 796 | 774 | -1.47 | 197 / 1,976 | 342 / 2,662 |
| 29 | AB | 728 | 864 | +9.07 | 168 / 2,680 | 835 / 2,298 |

## The 660 s screen and two preflights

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

Let Aᵢ and Bᵢ be retained unique outputs in pair i. The rate difference Dᵢ = (Bᵢ − Aᵢ) / 15. Relative change equals ΣBᵢ / ΣAᵢ − 1. Test once per experiment after its full duration. Both short runs check allocation, resources and logging only. Under the sharp null of no direct or delayed effect, each pair's labels are exchangeable by design. Compute the fraction of all sign assignments (2¹⁰ in screening, 2²⁹ in replication) with |ΣDᵢ| at least as large as observed. This randomization test addresses the sharp null. Carryover can still bias effect interpretation. Daily performance remains unverified.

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
