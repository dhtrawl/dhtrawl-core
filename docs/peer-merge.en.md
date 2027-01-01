# Phase 6.4 · Recovering metadata from a second DHT reply

[简体中文](peer-merge.md) · [Measurements](benchmark.en.md) · [Download data](https://dhtrawl.github.io/page/#phase64hk-120-r2)

## Where could additional output come from?

A [BEP 51 sample](https://bittorrent.org/beps/bep_0051.html) indicates a record held by a node. A [BEP 5 lookup](https://bittorrent.org/beps/bep_0005.html) can return multiple peer endpoints. A useful result still requires retrieving and validating the metadata described in [BEP 9](https://www.bittorrent.org/beps/bep_0009.html).

[Yoshida and Nakao](https://www.jstage.jst.go.jp/article/transinf/E96.D/2/E96.D_249/_article/-char/en) describe how firewalls, NAT and offline peers limit reachability. The coverage discussion in [MagnetDB](https://arxiv.org/pdf/2501.09275) notes that a single vantage point may miss short-lived torrents. These findings motivate a reachability experiment. Their measured effects do not transfer directly to this host.

Phase 6.1 recorded 4,588,227 metadata deduplication skips in a day. A skipped response might concern a successful hash or contain only known peers. In the reduced-load Phase 6.3 HK checks, all 12 timed lookups received replies. One yielded an untried peer and none yielded verified metadata. Phase 6.4 asks whether an additional reply already in hand can rescue a failure before the original job ends.

## Optimality and its limits

Let U be the number of unique verified results received before the deadline. Maximize U under the query, memory and concurrency budgets. The rate is U/T. An action adds value only when it changes the eventual outcome.

Consider the decision after all initial candidates fail. A holds the original endpoints and B holds candidates cached from duplicate replies while the job was live. Form F by removing A, invalid entries and known failures from B. Let Y₀ and Yᵢ denote success within the follow-up period under the original policy and with one attempt on endpoint i. Given observations x, define

```text
gᵢ = E[Yᵢ − Y₀ | x]
   = P(Yᵢ=1, Y₀=0 | x) − P(Yᵢ=0, Y₀=1 | x)
vᵢ = gᵢ − λ E[cᵢ | x]
V* = max(0, maxᵢ∈F vᵢ)
```

The cost cᵢ covers extra resources. The opportunity price λ accounts for other work displaced by those resources. Use a dot product for multiple constraints. Count natural retry successes in both arms to measure the average effect. Counting only successful extra attempts misses cases that would have succeeded anyway.

**One-step proof.** Allow at most one extra endpoint per failed job. Stopping has incremental value zero. Choosing i has expected net value vᵢ. A randomized policy achieves a convex combination of these values, bounded above by their maximum. Choosing the highest positive value, or stopping if none is positive, attains the bound. Equally costly, conditionally exchangeable endpoints are equivalent. With additive independent gains, equal costs and K available attempts, replacing any selected lower positive value with an unselected higher value cannot decrease the objective. Repeated exchanges yield the top K positive values.

**Limits.** Two different network states may produce identical observations, with only the first candidate reachable in one state and only the second reachable in the other. No one-attempt algorithm can be optimal in both. Shared queues, bandwidth and time-varying reachability can also cause interference. Phase 6.4 takes the first eligible endpoint in cache order and randomizes whether to try it. This experiment measures the effect of that choice. It has yet to learn gᵢ or λ. Global optimality remains unproven.

## Engineering bounds

- **Zero is the minimum possible number of additional lookups.** The candidate comes exclusively from a normal get_peers reply already received. The rescue branch performs no DHT lookup. Existing retries and the optional scrape after success remain available. Whole-host packet counts and CPU may change.
- **Primary candidates retain priority.** The consumer takes and removes the cache once after the primary race ends in failure. Given m original attempts and a limit M, the condition m < M guarantees m + 1 ≤ M. No second metadata job is created. The original deadline remains in force, with an additional two-second timeout on the single attempt.
- **Bounded space and concurrency.** Track at most 4,096 live jobs with up to 32 distinct endpoints each, plus at most 4,096 follow-up records. The supplemental attempt requires one of eight dedicated nonblocking permits and an immediate permit from the existing requester. Counters separate overflow, denial and incomplete observation. This bound covers additional state only. Whole-process RSS is measured.
- **Coverage.** The test includes duplicate replies that arrive while a first ordinary job is queued or active. It excludes later reactivation, announcement-only signals and hashes with no usable initial peers. The cache retains the first 32 distinct endpoints.

## Prespecified live comparison

Use one HK test host and one binary for four sequential 120-second runs in A, B, B, A order. A disables the feature. B pairs adjacent eligible failures and randomizes which member gets the opportunity. The control retains ordinary retries. Denials stay in the assigned arm. Follow-up lasts 30 seconds from randomization after the initial failure. Incomplete observations and an unmatched final member are excluded from paired inference.

Let n be the number of complete pairs, b the number with treatment-only success and c the number with control-only success. Concordant pairs cancel in the difference, giving (b−c)/n. Under the sharp null and no interference, a fair allocation determines the direction of each discordant pair. Conditional on b+c, apply a two-sided [exact McNemar test](https://www.statsmodels.org/stable/generated/statsmodels.stats.contingency_tables.mcnemar.html). Pool complete pairs from the two B runs once, at a prespecified significance level of 0.05. Zero discordant pairs provide no directional evidence. The paired difference is primary. Report host throughput, memory and CPU separately.

Let r₁ through r₄ be the unique rates. Under equally spaced runs with linear drift, both groups have mean position 2.5. The contrast (r₂+r₃−r₁−r₄)/2 cancels that drift. Also compute pooled rates from each group's summed unique counts and actual elapsed times. Deduplication restarts each run. Nonlinear network changes, shared resources and end-of-run censoring can still affect results. These checks cannot replace a 30-minute regression gate or a full-day validation.

## Reproduction

Run `python3 scripts/peer_merge.py` in [dhtrawl/page](https://github.com/dhtrawl/page) to recompute the four-run summary and exact test from public aggregate counters.

## From paired outcomes to a host-level decision

| Metric | B · R2 | B · R3 | Total |
|---|---:|---:|---:|
| Initial failure with fresh endpoint | 668 | 761 | 1,429 |
| No remaining attempt | 97 | 86 | 183 |
| Eligible | 571 | 675 | 1,246 |
| Treatment / control | 285 / 286 | 338 / 337 | 623 / 623 |
| Actual extra attempts / verified | 281 / 18 | 312 / 4 | 593 / 22 |
| Complete pairs | 220 | 246 | 466 |
| Treatment only / control only | 15 / 0 | 3 / 0 | 18 / 0 |
| Paired difference (percentage points) | +6.82 | +1.22 | +3.86 |

The pooled two-sided p = 2 / 2¹⁸ ≈ 0.00000763 assumes valid randomization and no interference. Both runs favor treatment, with substantial variation in magnitude. Of 1,246 assignments, 932 formed complete pairs, 313 lacked full follow-up and one fully observed member was unmatched. The analysis retains all 30 denials in their assigned arms, subject to follow-up. The 22 direct verifications and 18 treatment-only pairs overlap.

The two B runs produced 10,727 results. Even if all 22 direct verifications were incremental, they could account for at most 0.2051% of that output. This bound applies only to the observed direct contribution. Indirect scheduling effects are separate. Losing more than 22 other results would erase this entire benefit. Recorded additional attempts accumulated 491.66 seconds of waiting, or 22.35 concurrent task-seconds per verified result. These intervals can overlap and measure neither CPU time nor wall-clock duration.

**Hold longer tests.** The B runs produced 2,869 fewer results than the A runs. By winning endpoint, IPv6 successes changed from 9,583 to 5,280 (−4,303), while IPv4 changed from 4,013 to 5,447 (+1,434). IPv6 successes ranged from 1,906 to 6,241 per run. This accounting describes the mix. Four runs cannot isolate the causal effects of the network and the algorithm. Both groups recorded zero hash queue drops and UDP receive buffer errors. The feature remains off by default on its experimental branch. No 30-minute acceptance run was started.

**Next falsifiable hypothesis.** Keep the attempt count fixed and randomize replacement of the original last candidate with a promising endpoint from another reply. Stratify by source, address family and queue pressure using only information available before the decision. Measure paired success at equal connection budgets and host-wide unique output per CPU second. Retain the original order if replacement fails to beat it. These measurements concern rescue after the primary candidates failed. Earlier replacement remains untested.
