# Performance Testing

[English](./benchmark.en.md) | [简体中文](./benchmark.md)

This document records the conditions, methodology, results, and caveats for real-DHT crawl benchmarks of `dhtrawl`. See [optimization-history.en.md](./optimization-history.en.md) for the optimization timeline.

## Benchmark history

| Date | Commit | Duration | Conditions | Result (torrents/s) | Verdict |
|---|---|---|---|---:|---|
| 2026-12-16 | `3dd4670` | 120s | bench-host 1C/512M pure crawl, scaling_factor=10 | **32.95** (3,954 torrents) | kept |
| 2026-12-16 | `115b125` | 660s | same | before 18.22 → after **28.41** (18,748 unique) | kept (660s window only) |
| 2026-12-17 | `3665fa0` | 30min | same | **18.33** (32,992 torrents; drops after t≈671s) | kept (intermediate; superseded by `b57dc31`) |
| 2026-12-17 | `b57dc31` | 30min | same | **22.12** (39,821 torrents) | **kept (current best baseline)** |
| 2026-12-17 | `f3fd18e` | 30min | same (bench4) | **14.48** (26,058 torrents; drops to 3–6/s at t≈489s) | **reverted** |
| 2026-12-17 | `b57dc31` | 5h | same (bench3) | **11.69** (210,421 unique; 701 torrents/min) | kept (long-run record) |
| 2026-12-18 | v0.2.9 | 24h | same (86400s, 60s buckets, 1426 samples) | **6.78** (585,936 torrents); last hour 4.2 | kept (long-run baseline; dedup saturation to fix) |
| 2026-12-18 | v0.2.12 (`f5d699f`) | 4h | same (14400s, 60s buckets, 237 samples) | **12.83** (184,701 unique); last hour 9.9 | kept (pre-Phase 0 4h baseline) |
| 2026-12-18 | Phase 0 probe | 120s #1 | same | **39.81** (4,777 torrents) | kept (zero behavior change, observation probe) |
| 2026-12-18 | Phase 0 probe | 120s #2 | same | **41.77** (5,015 torrents) | kept (zero behavior change, observation probe) |
| 2026-12-18 | Phase 0 probe (`381a5a1`) | 30min | same (1800s, 60s buckets, 29 samples) | **23.29** (41,925 torrents, unique 41,925) | kept (≥ 22.12 baseline; zero behavior change, observation probe) |
| 2026-12-18 | `6ecd03d` (Phase 1a) | 120s ×2 | same | **34.45** (4,134) / **36.83** (4,420) | kept (bounded 2-gen in-place Bloom `metadata_seen` + `IgnoreHashes` 4M/12h) |
| 2026-12-18 | `6ecd03d` (Phase 1a) | 30min | same (1800s) | **23.14** (41,649 unique, tail 14.59) | kept (≥ 22.12 baseline; bounded dedup RSS) |
| 2026-12-18 | Phase 1b (skip `no_new_samples` on fallback) | 30min | same (1800s) | **16.31** (29,367 unique, tail 2.87) | **reverted** (73.3% empty-sample nodes stalled turnover) |
| 2026-12-18 | `ca30ab2` (Phase 1b-v2) | 120s ×2 | same | **37.32** (4,479) / **37.82** (4,539) | kept (prioritize evicting `Bep51Support::No` only) |
| 2026-12-18 | `ca30ab2` (Phase 1b-v2) | 30min | same (1800s) | **23.90** (43,012 unique, tail 16.04) | kept (+8.0% vs 22.12 baseline; `bep51_no` 1,845→1) |
| 2026-12-18 | `b30b1c2` (Phase 1c) | 120s ×2 | same | **33.64** (4,037) / **36.51** (4,382) | kept (cap `old_nodes_ping_loop` batch to 64) |
| 2026-12-18 | `b30b1c2` (Phase 1c) | 30min | same (1800s) | **23.51** (42,322 unique, tail 15.47) | kept (≥ 22.12 baseline; `old_ping_skip=0`) |
| 2026-12-18 | `78309ad` (Phase 2) | 120s ×2 | same (SampleFrontier + direct sample + Splider) | **42.07** (5,053) / **43.14** (5,177) | kept (93.0% new hashes, `udp_rcvbuf_errors` delta 0) |
| 2026-12-18 | `78309ad` (Phase 2) | 30min | same (1800s) | **46.66** (83,988 unique, tail 44.84) | **kept (new best 30min baseline, +110.9% vs 22.12)** |
| 2026-12-19 | `78309ad` (Phase 2) | 4h | same (14400s) | **39.35** (566,650 unique; last hour 30.8) | kept (3.07× v0.2.12 4h) |
| 2026-12-19 | `78309ad` (Phase 2) | 24h | same (86400s, 1426 × 60s samples) | **19.75** (1,706,336 unique; last hour 9.6) | **kept (new best 24h baseline, 2.91× v0.2.9)** |
| 2026-12-20 | `9d59dab` (Phase 2.5 Item 1) | 120s ×2 / 30min | same (Frontier 2s sample timeout + batch 64) | 120s: **46.51** / **49.16**; 30m: **53.93** (97,070 unique) | kept (+15.6% vs 46.66, `sample_ok` 49.3/s, `sem_skip=0`) |
| 2026-12-20 | `5dc10be` (Phase 2.5 Item 2) | 120s ×2 / 30min | same (Frontier queue 4,096 + LIFO) | 120s LIFO: **48.80** / **47.65** (FIFO: 45.68 / 50.67); 30m: **55.16** (99,290 unique) | kept (+18.2% vs 46.66, peak RSS 150.7 MiB) |
| 2026-12-20 | `ccdf85f` (Phase 2.5 Item 3a) | 120s ×2 | same (cap `get_peers` KTable writes to 2,048) | **48.33** / **47.04** | kept (`ktable_nodes_end` 12.9k → 2,048) |
| 2026-12-20 | `095f3c8` (Phase 2.5 full) | 120s ×2 / 30min | same (+ `IgnoreHashes` 16M/0.5%/24h) | 120s: **48.40** / **51.72**; 30m: **54.92** (98,858 unique) | **kept (new best full 30min baseline, +17.7% vs 46.66)** |
| 2026-12-20 | `095f3c8` (Phase 2.5 full) | 4h | same (14400s, 237 × 60s samples) | **50.91** (733,125 unique; hourly 50.3→57.7→51.9→43.9, last 5m 40.89) | kept (+29.4% vs Phase 2, 3.97× v0.2.12) |
| 2026-12-20 | `dfa6745` (Phase 3 Step 1) | 120s ×2 | same (dual-stack IPv4+IPv6 + inbound `announce_peer` + `gp=4s/2s` probes) | gp=4s: **46.93** (5,632, v6 946); gp=2s: **49.89** (5,988, v6 1,024) | kept (IPv6 peer yield 2.45× IPv4, inbound IPv6 verified) |
| 2026-12-20 | `dfa6745` (Phase 3 Step 1) | 4h | same (14400s, 237 × 60s samples, `--allow-ipv6 --get-peers-timeout-ms 2000`) | **55.31** (796,483 unique; hourly 54.8→59.8→57.9→48.3, last 5m 43.68) | **kept (new best 4h baseline, +8.64% vs Phase 2.5, 4.31× v0.2.12)** |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap full) | 120s ×2 | remote bench-host 1 vCPU / Debian 13 pure crawl, `scaling_factor=10`, `--allow-ipv6 --get-peers-timeout-ms 2000` (P0–P3c: per-family adaptive timeout + Kanban + 5s age-gated 32-bucket Ring-LIFO/Bandit + metadata staggered hedging/optimal stopping + 1600/1400 fluid balance) | **102.46** (12,312) / **100.38** (12,056) | kept (+56%–59% vs same-day 64.26 baseline, `bp_pause=0`, `sample_ok` 57.3–58.7%) |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap full) | 30min | same (1800s, `--report-interval-secs 30 --windows-jsonl`, 58 windows; `cpu_avg=63.18%` / window peak 78.44%, `rss=240.0` / peak 273.0 MiB, `ktable=2,048/1,531`, `sample_ok=172,139`, `new=1,923,380` / `ignored=399,164`, `gp_ok=3,416,681`, `meta_ok=212,319/1,450,838`, `udp_err=61,035`, raw `/tmp/bench_rm5_full_1800*.json*`) | **117.95** (212,319 unique, dup=0; 5m buckets 114.3→121.6→115.4→119.9→121.9→112.8) | **kept (new best 30min baseline, 5.33× `b57dc31` 22.12 gate, 2.15× Phase 2.5 54.92)** |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap full) | 4h | same (14400s, `--report-interval-secs 60 --windows-jsonl`, 237 windows; `cpu_avg=35.24%` / window peak 77.25%, `rss=291.4` / peak 312.3 MiB, `ktable=2,048/1,228`, `sample_ok=997,318/2,626,932` (38.0%), `new=7,700,113` / `ignored=5,541,618` (58.2%), `gp_ok=14,485,113`, `meta_ok=959,927/6,733,338` (14.26%), `bp_pause=0`, `peer_busy=0`, `kanban` 100→130→170→210, `udp_err=99,129`, raw `/tmp/bench_rm5_full_4h*.json*`, compact `docs/data/phase4-4h.json`) | **66.66** (959,927 unique, dup=0; hourly 102.8→59.1→54.7→50.8, last 5m **51.84**) | **kept (current 4h baseline, +20.5% vs Phase 3 Step 1 55.31, 5.20× v0.2.12, half the CPU)** |
| 2026-12-24 | `ff64fe2` (Phase 4.1 anti-decay) | 120s ×2 | same (Kanban kernel UDP drop-rate guardrail ≥25 & >0.5% + 50% pre-refill saturation + 200k value-aware dual-heap revisit pool + 60% revisit share cap + asymmetric 45m/6h IP cooldown; `cpu_avg=74.98% / 73.21%`, `cpu_peak=75.87% / 83.63%`, `rss_peak=241.5 / 244.6 MiB`, `ktable=2,048/927` & `2,050/1,120`, `sample_ok=11,980 / 11,203`, `new=165,193 / 153,030`, `ign=11,829 / 11,512`, `gp_ok=244,474 / 235,732`, `bp=0`, `raw_drop=0`, `rev_drop=0`, raw `/tmp/bench_rm6_p41_120_r{1,2}*.json*`) | **116.17** (13,955) / **108.74** (13,059) | kept (two consecutive runs beating Phase 4 `102.46 / 100.38` by +8.3%–+13.4%) |
| 2026-12-24 | `ff64fe2` (Phase 4.1 anti-decay) | 30min | same (1800s, `--report-interval-secs 30 --windows-jsonl`, 59 windows; `cpu_avg=70.52%` / window peak 87.50%, `rss=293.5` / peak 293.5 MiB, `ktable=2,048/1,360`, `sample_ok=184,649` / `fail=130,757`, `new=2,061,610` / `ignored=468,765`, `gp_ok=3,417,577`, `meta_ok=219,920/1,462,073`, `rev_q=117,814/200,000`, `rev_drop=0`, `bp=0`, `hdrop=0`, `peer_busy=0`, `raw_drop=0`, `udp_err=112,905`, raw `/var/tmp/bench-archive/bench_rm6_p41_1800*.json*`) | **122.17** (219,920 unique, dup=0; 5m buckets 118.8→124.7→122.1→129.0→116.2→121.8) | **kept (new best 30min baseline, +3.6% vs Phase 4 117.95, 5.52× `b57dc31` 22.12 gate)** |
| 2026-12-25 | `ff64fe2` (Phase 4.1 anti-decay) | 4h | same (14400s, `--report-interval-secs 60 --windows-jsonl`, 238 windows; `cpu_avg=53.04%` / window peak 83.17%, `rss=339.2` / peak 360.1 MiB, `ktable=2,048/1,230`, `sample_ok=2,765,016` / `fail=3,513,826` (44.0%), `new=11,452,924` / `ignored=33,644,601`, `gp_ok=21,355,918`, `meta_ok=1,378,592/9,922,811`, `rev_sched=1,057,118`, `rev_pop=918,791` (14.6%), `rev_drop=46`, `rev_q` steady 101k–142k/200k, `kanban` 103→578, `bp=1`, `hdrop=0`, `peer_busy=0`, `raw_drop=0`, `udp_err=294,547 / 33.25M pkts` (0.89%), raw `/var/tmp/bench_rm6_p41_4h_r2*.json*`, compact `docs/data/phase41-4h.json`) | **95.73** (1,378,592 unique, dup=0; hourly 112.1→97.3→96.4→77.1, last 5m **64.68**) | **kept (current 4h baseline, +43.6% vs Phase 4 66.66, +73.1% vs Phase 3 Step 1 55.31, 7.46× v0.2.12)** |
| 2026-12-25 | `e5774a1` (Phase 4.2 fine pacing & L_max=1000) | 120s ×2 | same (Kanban `L_max=1000` + `100ms` pacing + low-water `find_node` 48/96 refill + `metadata_seen` 16M/0.5%; `cpu_avg=75.02% / 74.31%`, `cpu_peak=82.26% / 86.83%`, `rss_peak=263.9 / 247.9 MiB`, `ktable=2,051/901` & `2,048/1,053`, `sample_ok=11,455 / 11,745`, `new=149,030 / 155,768`, `ign=12,047 / 11,833`, `gp_ok=251,926 / 249,803`, `infS/kb` 84%–96%, `bp=0`, `hdrop=0`, `raw_drop=0`, `rev_drop=0`, raw `/var/tmp/bench_rm7_p42_120_r{1,2}*.json*`) | **104.90** (12,605) / **104.41** (12,537) | kept (tight <0.5% run-to-run variance, slot utilization lifted) |
| 2026-12-25 | `e5774a1` (Phase 4.2 fine pacing & L_max=1000) | 30min | same (1800s, `--report-interval-secs 30 --windows-jsonl`, 59 windows; `cpu_avg=75.46%` / window peak 86.25%, `rss=313.0` / peak 315.2 MiB, `ktable=2,048/1,468`, `sample_ok=208,628` / `fail=177,352`, `new=2,250,437` / `ignored=555,361`, `gp_ok=3,776,730`, `meta_ok=224,693/1,548,611`, `infS/kb` 82.1%–87.4%, `rev_q=132,467/200,000`, `rev_drop=0`, `meta_rot=0`, `bp=0`, `hdrop=0`, `peer_busy=0`, `raw_drop=0`, `udp_err=107,841 / 4.56M pkts` (2.36%), raw `/var/tmp/bench_rm7_p42_1800*.json*`) | **124.82** (224,693 unique, dup=0; 5m buckets 121.0→127.8→127.1→125.7→122.1→126.2) | kept (new best 30min baseline, +2.2% vs Phase 4.1 122.17, 5.64× `b57dc31` 22.12 gate) |
| 2026-12-25 | `e5774a1` (Phase 4.2 fine pacing & L_max=1000) | 4h | same (14400s, `--report-interval-secs 60 --windows-jsonl`, 238 windows; `cpu_avg=55.93%` / peak 83.61%, `rss=356.1` / peak 377.8 MiB, `ktable=2,048/1,249`, `sample_ok=2,901,785` / `fail=5,026,420`, `new=11,398,462` / `ign=37,401,810`, `gp_ok=20,241,811`, `meta_ok=1,305,901/9,926,287`, `meta_rot=0`, `bp=1`, raw `/var/tmp/bench_rm7_p42_4h*.json*`) | **90.69** (1,305,901 unique, dup=0; hourly 119.8→110.0→91.2→42.2, last 5m 18.64) | **superseded (strong H1–H2 gains, but `L_max=1000` over-drained alive IPs into 45m `visited_ips` sawtooth starvation, `fq→0`; fixed by Phase 4.2b)** |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m alive cooldown + `fq` gate) | 120s ×2 | same (`visited_ips` 15m/1M + `dead_ips` 6h/4M + Kanban `L_max=800` & `fq>=25%` gate; `cpu_avg=81.55% / 77.04%`, `cpu_peak=85.79% / 79.26%`, `rss_peak=242.8 / 248.0 MiB`, `ktable=2,048/1,068` & `2,048/796`, `sample_ok=11,698 / 12,298` (56.8%/58.5%), `new=155,375 / 169,723`, `ign=11,468 / 11,185`, `gp_ok=236,509 / 251,649`, `bp=0`, `raw_drop=0`, `rev_drop=0`, raw `/var/tmp/bench_rm8_p42b_120_r{1,2}*.json*`) | **100.04** (12,018) / **107.57** (12,917) | kept (two consecutive passing runs, peak RSS -16 MiB) |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m alive cooldown + `fq` gate) | 30min | same (1800s, `--report-interval-secs 30 --windows-jsonl`, 59 windows; `cpu_avg=76.73%` / peak 86.93%, `rss=293.3` / peak 295.2 MiB, `ktable=2,048/1,363`, `sample_ok=207,025` / `fail=158,188` (56.7%), `new=2,283,516` / `ign=526,840` (81.3%), `gp_ok=3,603,874`, `meta_ok=214,151/1,499,204`, `rev_q=130,723/200k`, `ip_rot=2`, `meta_rot=0`, `bp=0`, `hdrop=0`, `raw_drop=0`, raw `/var/tmp/bench_rm8_p42b_1800*.json*`) | **118.96** (214,150 unique, dup=0; 5m buckets 109.0→122.4→122.4→123.3→119.5→119.0) | kept (5.38× `b57dc31` 22.12 gate; highest 30m `sample_hashes_new` & novelty) |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m alive cooldown + `fq` gate) | 4h | same (14400s, `--report-interval-secs 60 --windows-jsonl`, 238 windows; `cpu_avg=60.49%` / peak 90.22%, `rss=365.1` / peak 387.1 MiB, `ktable=2,048/1,302`, `sample_ok=3,935,450` / `fail=4,809,604` (45.0%), `new=12,299,723` / `ign=54,781,432`, `gp_ok=21,845,245`, `meta_ok=1,416,380/10,743,893`, `rev_sched=1,174,147`, `rev_pop=1,022,880`, `rev_drop=85`, `rev_q=151,267/200k`, `kanban` 106→652, `ip_rot=16`, `ig_rot=0`, `meta_rot=0`, `bp=2`, `hdrop=0`, `peer_busy=0`, `raw_drop=0`, `udp_err=393,971 / 35.43M pkts` (1.11%), raw `/var/tmp/bench_rm8_p42b_4h*.json*`, compact `docs/data/phase42b-4h.json`) | **98.36** (1,416,380 unique, dup=0; hourly 118.2→110.6→92.5→72.5, last 5m 34.14) | kept (+2.75% vs Phase 4.1 95.73, +47.6% vs Phase 4 66.66, 7.67× v0.2.12) |
| 2026-12-25 | `c00cfff` (Phase 4.3 passive `get_peers` + Stage G cleanup) | 120s ×2 | same (low-water passive `inbound_get_peers` harvesting + Stage G `failed_peers` prefilter with immediate depth-1 fallthrough + adaptive $\tau_{\text{gp}}^*$ + Stage M retry gate `<=10%` + 1-strike whale grace; `cpu_avg=82.58% / 82.79%`, `cpu_peak=87.39% / 91.85%`, `rss_peak=259.0 / 248.1 MiB`, `meta_ok/proc=18.00% / 18.02%`, `no_peers=350 / 419`, `dead_pre_filt=115.5k / 116.7k`, `in_gp_enq=14,732 / 6,017`, `tau_gp=1052ms`, `hdrop=0`, `raw_drop=0`, raw `/var/tmp/bench_rm9_p43_120_r{1,2}*.json*`) | **101.36** (12,185) / **107.51** (12,919) | kept (two consecutive passing runs; `meta_ok/proc` lifted 13.5% → 18.0%) |
| 2026-12-25 | `c00cfff` (Phase 4.3 passive `get_peers` + Stage G cleanup) | 30min | same (1800s, `--report-interval-secs 30 --windows-jsonl`, 59 windows; `cpu_avg=78.17%` / peak 93.5%, `rss=292.9` / peak 301.4 MiB, `ktable=2,048/1,190`, `sample_ok=211,318` / `fail=154,344` (57.8%), `new=2,285,398` / `ign=566,621` (80.1%), `gp_ok=3,844,899` (+6.7%), `meta_ok=218,779/1,164,151` (**18.79%**), `no_peers=6,681` (-98.2%, 1.64M dead peers pre-filtered), `retries=147,790` (-65.4%), `in_gp_enq=54,863`, `whale_grace=0`, `tau_gp=1025ms`, `rev_q=131,876/200k`, `ip_rot=2`, `meta_rot=0`, `ig_rot=0`, `bp=1`, `hdrop=0`, `raw_drop=0`, `udp_err=219,146` (4.22%), raw `/var/tmp/bench_rm9_p43_1800*.json*`) | **121.53** (218,779 unique, dup=0; 5m buckets 110.5→124.2→121.2→125.0→124.6→122.8) | kept (+2.16% vs Phase 4.2b 118.96, 5.49× `b57dc31` 22.12 gate) |
| 2026-12-26 | `c00cfff` (Phase 4.3 passive `get_peers` + Stage G cleanup) | 4h | same (14400s, `--report-interval-secs 60 --windows-jsonl`, 238 windows; `cpu_avg=61.53%` / peak 90.29%, `rss=380.6` / peak 398.0 MiB, `ktable=2,048/1,189`, `sample_ok=3,951,472` / `fail=4,481,243` (46.9%), `new=12,481,516` / `ign=54,222,645` (18.7%), `gp_ok=25,853,252` (+18.3%), `meta_ok=1,433,024/7,991,932` (**17.93%**, +4.75pp), `no_peers=16,257` (-99.44%, **8.73M** dead peers pre-filtered), `retries=3,805,331` (-31.6%), `in_gp_enq=1,231,354` (H1 141k→H4 +487k), `whale_grace=1,433`, `tau_gp=1025ms`, `rev_q=167,610/200k`, M8 `fq=1,273/1,578`, `kanban` 100→800, `ip_rot=16`, `ig_rot=0`, `meta_rot=0`, `bp=0`, `hdrop=0`, `raw_drop=0`, `udp_err=567,963` (1.45%), raw `/var/tmp/bench_rm9_p43_4h*.json*`, compact `docs/data/phase43-4h.json`) | **99.51** (1,433,024 unique, dup=0; hourly 115.2→108.6→95.2→79.5, last 30m **76.55**, last 5m **69.50**) | **kept (current best 4h baseline, +1.17% vs Phase 4.2b 98.36, H4 +9.6%, last 5m 2.04×, 7.76× v0.2.12)** |
| 2026-12-26 | `0d55629` (Phase 5c virtual NodeIDs + lock-free Responder + XOR sort, branch) | 120s ×2 / 30min / 4h | same (16-bit zone virtual IDs + closed-loop `passive_promote` + lock-free batching Responder + `res_nodes` XOR sort; 120s: `105.12 / 107.11`; 30m: `122.10` (`219,805` unique, `meta_ok/proc=19.77%`, `q_drop=0`); 4h: `cpu_avg=62.74%` / peak 92.88%, `rss_peak=391.3 MiB`, `gp_fail=7,482,351` (24.4%, +75.7%), `gp_ok=23.15M`, `valid_ann=102,962`, `in_gp=8.10M`, `q_drop=0`, `udp_err=503,871` (1.30%), raw `/var/tmp/bench_rm10_p5c_*`) | 30m: **122.10**; 4h: **95.24** (1,371,463 unique, dup=0; hourly 115.9→102.1→92.7→70.8, last 5m 37.27) | **not merged (4h regressed -4.27/s: XOR-sorting `res_nodes` prioritized Sybil/dead nodes, inflating `gp_fail +75.7%`)** |
| 2026-12-26 | `1acd379` (Phase 5d revert XOR sort + lifted thermostat ceiling, branch) | 120s ×2 / 30min / 4h | same (reverted `res_nodes` XOR sort, `passive_promote` QPS gate `900/1200`; 120s: `102.98 / 99.33`; 30m: `117.13` (`210,847` unique, `gp_fail=17.2%`, `rss_peak=284.9 MiB`); 4h: `cpu_avg=59.23%` / peak 89.93%, `rss_peak=363.1 MiB`, `gp_fail=4,591,293` (15.0%, fixed), `valid_ann=144,920` (5.23×, `dir_ok=5,596`), `in_gp=11.06M` (2.44×), `q_drop=0`, `udp_err=802,258` (1.73%, +41%), Kanban `Ls` suppressed to `100→153→290→582`, `samp_ok=3.15M` (-20.3%), `new=10.78M` (-13.6%), raw `/var/tmp/bench_rm10_p5d_*`) | 30m: **117.13**; 4h: **86.01** (1,238,518 unique, dup=0; hourly 106.6→85.7→78.9→73.2, last 5m 68.32) | **not merged (falsified on 1 vCPU single-socket: virtual IDs attracted +7.6M inbound packets, raising kernel UDP drops +41% and halving active `Ls` for `-54:1` net ROI; only lock-free Responder & throttled `put_hash` were pure wins)** |
| 2026-12-27 | `c00cfff` (Phase 4.3 `main` 24h long-run validation) | 24h | same (86400s, `--report-interval-secs 60 --windows-jsonl`, 1,427 windows; `cpu_avg=36.72%`, `rss=432.5` / peak `463.1 MiB` (flat 429.7–432.5 MiB H09–H24, zero leak), `ktable=2,095/1,218`, `sample_ok=29,589,728` / `fail=36,008,746`, `new=31,958,134` / `ign=493,662,822` (6.08%), `in_gp_enq=14,009,801` (157–240/s counter-cyclical floor in H13–H24), `gp_ok=95,188,035`, `dead_pre_filt=21.43M`, `meta_ok=2,692,946/17,131,081` (**15.72%**), `no_peers=33,021`, `whale_grace=54,443`, `ig_rot=5`, `meta_rot=1` (at H24), `bp=4`, `hdrop=0`, `raw_drop=0`, `peer_busy=0`, `udp_err=807,621`, raw `/var/tmp/bench_rm9_p43_24h*.json*`, compact `docs/data/phase43-24h.json`) | **31.17** (2,692,946 unique, dup=0; H1–H4 99.49/s, H5–H8 47.7→21.0, H9–H24 9.3–18.7, last 6h **13.07**, last 1h **10.38**) | **kept (new all-time 24h record, +57.8% vs Phase 2 19.75/s, 4.60× v0.2.9 6.78/s; empirically confirms Section 7.1 stock→birth phase transition)** |
| 2026-12-27 | `e57edb3` | 120s | Phase 6 · `120-r1` · `--observe-recovery` | **105.69/s** (12,703 unique) | Passive observation |
| 2026-12-27 | `e57edb3` | 120s | Phase 6 · `120-r2` · `--observe-recovery` | **106.80/s** (12,827 unique) | Passive observation |
| 2026-12-28 | `e57edb3` | 86400s | Phase 6 · `24h` · `--observe-recovery` | **31.42/s** (2,714,664 unique) | Passive observation |
| 2026-12-29 | `0835ea9` | 86400s | Phase 6 Detail · 24h | **31.07/s** (2,684,171 unique) | Passive observation |
| 2026-12-29 | `7baf567` | 120s | Phase 6.1 · 120-r1 | **86.03/s** (10,340 unique) | Throughput check |
| 2026-12-29 | `7baf567` | 120s | Phase 6.1 · 120-r2 | **89.05/s** (10,702 unique) | Throughput check |
| 2026-12-29 | `7baf567` | 660s | Phase 6.1 · 660 | **110.62/s** (73,025 unique) | Throughput check |
| 2026-12-29 | `7baf567` | 1800s | Phase 6.1 · 1800 | **117.84/s** (212,131 unique) | Throughput check |
| 2026-12-30 | `7baf567` | 86400s | Phase 6.1 · 24h | **31.18/s** (2,693,832 unique) | Randomized |
| 2026-12-31 | `755de67` | 120s | Phase 6.2 · 120-r1 | **99.52/s** (11,955 unique) | Throughput check |
| 2026-12-31 | `755de67` | 120s | Phase 6.2 · 120-r2 | **101.84/s** (12,232 unique) | Throughput check |
| 2026-12-31 | `755de67` | 660s | Phase 6.2 · 660 | **114.35/s** (75,482 unique) | Throughput check |
| 2026-12-31 | `755de67` | 1800s | Phase 6.2 · 1800 | **116.73/s** (210,139 unique) | Throughput check |
| 2026-12-31 | `755de67` | 18000s | Phase 6.2 · 5h | **80.94/s** (1,456,868 unique) | Randomized |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R1 | **57.86/s** (6,980 unique) | Accelerated check |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R2 | **59.12/s** (7,175 unique) | Accelerated check |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R3 | **11.28/s** (1,357 unique) | Accelerated check |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R4 | **11.72/s** (1,410 unique) | Accelerated check |
| 2027-01-01 | `fcc598e` | 120s | Phase 6.4 HK · R1 · A | **49.23/s** (5,923 unique) | Same-host baseline |
| 2027-01-01 | `fcc598e` | 120s | Phase 6.4 HK · R2 · B | **46.17/s** (5,555 unique) | Paired trial |
| 2027-01-01 | `fcc598e` | 120s | Phase 6.4 HK · R3 · B | **42.95/s** (5,172 unique) | Paired trial |
| 2027-01-01 | `fcc598e` | 120s | Phase 6.4 HK · R4 · A | **63.78/s** (7,673 unique) | Same-host baseline |
| 2027-01-01 | `60ac516` | 120s | Phase 6.5 HK · R1 · A | **53.84/s** (6,476 unique) | Same-host baseline |
| 2027-01-01 | `60ac516` | 120s | Phase 6.5 HK · R2 · B | **61.89/s** (7,447 unique) | Paired trial |
| 2027-01-01 | `60ac516` | 120s | Phase 6.5 HK · R3 · B | **60.37/s** (7,264 unique) | Paired trial |
| 2027-01-01 | `60ac516` | 120s | Phase 6.5 HK · R4 · A | **75.69/s** (9,104 unique) | Same-host baseline |
| 2027-01-01 | `2960ae9` | 120s | Phase 6.6 HK · 120-r1 | **54.19/s** (6,515 unique) | Preflight |
| 2027-01-01 | `2960ae9` | 120s | Phase 6.6 HK · 120-r2 | **47.57/s** (5,729 unique) | Preflight |
| 2027-01-01 | `2960ae9` | 660s | Phase 6.6 HK · 660 | **54.20/s** (35,781 unique) | Switchback |
| 2027-01-01 | `2960ae9` | 1800s | Phase 6.6 HK · 1800 | **59.05/s** (106,314 unique) | Independent switchback |
| 2027-01-01 | `16ec5ef` | 120s | PR #2 HK · 120-r1 A | **55.35/s** (6,658 unique) | Main |
| 2027-01-01 | `f9812e5` | 120s | PR #2 HK · 120-r2 B | **59.71/s** (7,176 unique) | Revised |
| 2027-01-01 | `f9812e5` | 120s | PR #2 HK · 120-r3 B | **78.20/s** (9,396 unique) | Revised |
| 2027-01-01 | `16ec5ef` | 120s | PR #2 HK · 120-r4 A | **70.97/s** (8,535 unique) | Main |
| 2027-01-01 | `f9812e5` | 660s | PR #2 HK · 660-r1 B | **67.70/s** (44,693 unique) | Revised |
| 2027-01-01 | `16ec5ef` | 660s | PR #2 HK · 660-r2 A | **57.57/s** (38,022 unique) | Main |
| 2027-01-01 | `f9812e5` | 1800s | PR #2 HK · 1800 B | **62.24/s** (112,047 unique) | Revised |
| 2027-01-01 | `755de67` | 86400s | Phase 6.2 · 24h | **30.37/s** (2,624,077 unique) | Randomized trial |
| 2027-01-01 | `16ec5ef` | 1800s | PR #2 Bench · 1800-r1 A | **114.10/s** (205,409 unique) | Main |
| 2027-01-01 | `f9812e5` | 1800s | PR #2 Bench · 1800-r2 B | **112.88/s** (203,214 unique) | Revised |
| 2027-01-01 | `16ec5ef` | 1800s | HK CPU 40% · 1800 A | **21.61/s** (38,920 unique) | Quota diagnostic |
| 2027-01-01 | `11050be` | 120s | Phase 6.7 · 120-r1 A | **102.20/s** (12,275 unique) | Short test |
| 2027-01-01 | `f591750` | 120s | Phase 6.7 · 120-r2 B | **94.67/s** (11,368 unique) | Short test |
| 2027-01-01 | `f591750` | 120s | Phase 6.7 · 120-r3 B | **104.75/s** (12,578 unique) | Short test |
| 2027-01-01 | `11050be` | 120s | Phase 6.7 · 120-r4 A | **96.65/s** (11,607 unique) | Short test |
| 2027-01-01 | `f591750` | 660s | Phase 6.7 · 660-r1 B | **114.11/s** (75,314 unique) | Single pair |
| 2027-01-01 | `11050be` | 660s | Phase 6.7 · 660-r2 A | **115.19/s** (76,028 unique) | Single pair |
| 2027-01-01 | `a943223` | 120s | Phase 6.8 · 120-r1 | 100.16/s (12039 unique) | switchback |
| 2027-01-01 | `a943223` | 120s | Phase 6.8 · 120-r2 | 101.22/s (12151 unique) | switchback |
| 2027-01-01 | `a943223` | 660s | Phase 6.8 · 660 | 116.61/s (76968 unique) | switchback |
| 2027-01-01 | `a943223` | 1800s | Phase 6.8 · 1800 | 119.15/s (214471 unique) | switchback |
| 2027-01-02 | `a943223` | 21600s | Phase 6.8 · 21600 | 77.50/s (1673970 unique) | switchback |
| 2027-01-02 | `cfa3e58` | 660s | [77,706 unique · 117.71/s](https://dhtrawl.github.io/page/continuous/#experiment) | CPU 78.86% / 90.82%, RSS 280.34 / 295.30 MiB | warm-up |
| 2027-01-02 | `cfa3e58` | 120s | Phase 6.9 · 120-r1 | 99.06/s (11897 unique) | warm-up |
| 2027-01-02 | `cfa3e58` | 120s | Phase 6.9 · 120-r2 | 104.96/s (12598 unique) | warm-up |

> Every future benchmark round must add a new row to this table and update the corresponding charts and `optimization-history` docs.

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

All runs use `scaling_factor=10` · `--allow-ipv6 --get-peers-timeout-ms 2000` · 6 Detail `--observe-recovery` · 6.1 `--recovery-trial` · 6.2 `--early-recovery-trial`.

Total, unique and metadata_success coincide in every row, with zero duplicates. CPU shows mean and maximum reporting window. RSS shows final and peak values.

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

Raw directories on the bench host in version order, with files named `<run>.summary.json` / `<run>.jsonl`

- `/var/tmp/phase6-detail-0835ea9-20261228/`
- `/var/tmp/phase61-7baf567-20261229/`
- `/var/tmp/phase62-8e86460-20261231/`

## Phase 6 passive recovery observations

Use distinct torrents delivered in 24h as the primary outcome. Comparing the first and last four hours of both runs, lower metadata completions per second account for about 81–82% of the log throughput decline. See [yield accounting and cross-run replay](./math-model-and-optimization.en.md), §1.1.

[Offline replay](./observability-math.en.md) of the original 24h file confirmed 4,637,457 dedup skips and 147,375 existing retry successes. The log lacks untried endpoint history.

Pure crawl on bench-host used one Tokio worker. Both short runs reported every 30 seconds and only checked sampling, as they ended before the 300-second threshold. The 24h run reported every 60 seconds from 2026-12-27 22:42:26 to 2026-12-28 22:42:26 (UTC+8).

| Metric | 120-r1 | 120-r2 | 24h |
|---|---:|---:|---:|
| Total / unique | 12,703 / 12,703 | 12,827 / 12,827 | 2,714,664 / 2,714,664 |
| CPU mean / window peak (%) | 79.33 / 86.00 | 84.25 / 93.62 | 37.88 / 89.23 |
| RSS final / peak (MiB) | 237.87 / 237.87 | 240.38 / 240.38 | 438.63 / 463.86 |
| KTable nodes / hashes | 2,048 / 1,140 | 2,052 / 815 | 2,048 / 1,255 |
| sample_ok / sample_fail | 12,154 / 9,179 | 11,913 / 8,396 | 29,900,939 / 36,752,139 |
| sample_hashes_new / ignored | 160,996 / 12,746 | 161,231 / 13,683 | 32,686,635 / 499,425,606 |
| get_peers_ok | 267,267 | 263,461 | 100,484,280 |
| metadata_success / processed | 12,703 / 70,092 | 12,827 / 70,165 | 2,714,664 / 17,217,449 |
| recovery_sampled_hashes / first_failed | 77 / 63 | 73 / 56 | 15,101 / 12,651 |
| recovery_later_success | 0 | 0 | 158 |
| recovery_blocked / blocked_then_success | 0 / 0 | 0 / 0 | 2,840 / 0 |
| recovery_blocked_values / blocked_announce | 0 / 0 | 0 / 0 | 2,802 / 42 |
| recovery_overflow_events | 0 | 0 | 0 |

Of 12,651 sampled hashes that failed initially over 24h, 2,840 (22.45%) hit metadata deduplication at least 300 seconds later. Query results accounted for 2,802 and announcements for 42, with four in both groups. None succeeded after a block during the run. The 158 later successes after initial failure include immediate retries. Candidates can include previously seen peers. Late arrivals had shorter follow-up. Net gains from extra retries need a controlled test.

The 24h rate was 31.42/s versus 31.17/s for Phase 4.3 (+0.81%), with zero duplicates in both runs. One comparison on the public DHT cannot isolate probe overhead from network variation.

Raw directory `/var/tmp/phase6-e57edb3-20261227/` · `{120-r1,120-r2,24h}.summary.json` / `{120-r1,120-r2,24h}.jsonl` · [Configuration and results](./data/phase6.json)

## Test conditions

Unless stated otherwise, pure DHT crawler benchmarks were run in this environment:

- Remote test host: `<bench-host>` (Proxmox VM)
- Spec: 1 vCPU / 512 MiB RAM / Debian 12
- No database, no HTTP/WebUI, no classifier: pure DHT crawl
- Real public DHT network
- `scaling_factor=10`
- Standard duration: **120s**

About 90s vs 120s: during optimization iterations, many 90s runs were used for fast feedback. A 90s run is more affected by warm-up and short-term network/DHT variance, so the same configuration can produce noticeably different torrents/s at 90s and 120s; do not compare or mix them directly. Acceptance and side-by-side comparison should use a fresh 120s run. Even 120s results fluctuate with DHT nodes, peer reachability, and network conditions; compare only with the same command, host, and configuration.

## Standard command

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 120 \
  --scaling-factor 10 \
  --report-interval-secs 20 \
  --json
```

Common options:

| Option | Default | Description |
|---|---:|---|
| `--duration-secs` | `120` | Crawl benchmark duration in seconds |
| `--scaling-factor` | `10` | Crawler concurrency scaling factor |
| `--report-interval-secs` | `10` | Time-series sampling interval in seconds |
| `--listen` | `0.0.0.0:3334` | DHT UDP listen address |
| `--allow-ipv6` | off | Enable IPv6 nodes/peers |
| `--bootstrap` | built-in list | Comma-separated bootstrap nodes overriding defaults |
| `--metadata-timeout-ms` | `6000` | Per-peer metadata request timeout |
| `--meta-info-timeout-ms` | `15000` | Total metadata budget per info_hash |
| `--dht-query-timeout-ms` | `4000` | DHT query timeout |
| `--json` | off | Emit full JSON with counters, samples, and time series |

`dhtrawl-bench` does not embed Web frontend assets and never requests `/webui/assets`, so it measures core crawler throughput without browser/frontend overhead.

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

See [optimization-history.en.md](./optimization-history.en.md) for detailed notes and ineffective/rollback directions.

## Long-running (steady state) test — 660 seconds

Test conditions: `<bench-host>` (1 vCPU / 512 MiB / Debian 12), no database, no HTTP/WebUI, real DHT, `scaling_factor=10`.

Standard command:

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 660 \
  --scaling-factor 10 \
  --report-interval-secs 60 \
  --json
```

### Before fix (baseline, 660s)

- Total: **12,023 torrents**
- Average: **18.22 torrents/s (1,093 torrents/min)**
- Final buckets fell to **7 torrents/s**

| Bucket | 60s | 120s | 180s | 240s | 300s | 360s | 420s | 480s | 540s | 600s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Rate (torrents/s) | 31.5 | 33.1 | 32.0 | 22.1 | 19.9 | 13.2 | 11.9 | 11.0 | 10.0 | 7.4 |

Root cause: `sample_hashes_new` dropped from **316/s → 75/s**, while `sample_hashes_ignored` rose from **17/s → 200–296/s**; the KTable node pool declined from **9,344 → 8,838** and new nodes were rejected (`k_rej` 600+/s). Re-sampling the same old nodes and exhausting the node pool caused new-hash supply to decay.

### After fix (commit `115b125`, 660s window)

- Total: **18,748 unique torrents**
- Average: **28.41 torrents/s (1,704 torrents/min)**
- Within the **660s window**, final buckets stayed at **22–28 torrents/s**; however, a follow-up 30-minute validation dropped sharply at about t≈671s (29.7 → 7.8 torrents/s) and was later addressed by `3665fa0` (sample claim, low-water fallback, stale-node eviction) and `b57dc31` (fallback fills the whole batch). Do not interpret this 660s result as an indefinitely sustainable steady state; see the 5-hour test below.
- Resources: CPU **57.7%**, RSS **118 MB**, peak **127.8 MB**, no OOM, no panic

| Bucket | 60s | 120s | 180s | 240s | 300s | 360s | 420s | 480s | 540s | 600s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Before rate (torrents/s) | 31.5 | 33.1 | 32.0 | 22.1 | 19.9 | 13.2 | 11.9 | 11.0 | 10.0 | 7.4 |
| After rate (torrents/s) | 29.8 | 31.7 | 38.7 | 30.6 | 29.4 | 27.4 | 27.3 | 22.7 | 23.2 | 27.7 |
| After new/s | 289 | 294 | 309 | 272 | 244 | 254 | 242 | 194 | 219 | 241 |
| After ignored/s | 20 | 37 | 66 | 58 | 67 | 71 | 67 | 87 | 82 | 90 |
| After KTable nodes | 8,083 | 11,511 | 12,868 | 13,310 | 13,507 | 13,628 | 13,688 | 13,760 | 13,836 | 13,891 |

Key fixes:

- Sampling node scheduling: track `last_sampled_at` / `last_new_hash_at` / `no_new_samples`; exponentially back off nodes that return no new hashes **300s → 6h**; obey the node's returned `interval` (**60s–6h**); prioritize the least-recently sampled nodes.
- KTable: `NODES_K` increased **640 → 1280**, growing the node pool from about **9k → about 13.9k**.
- Discovery flow: check whether KTable can accept a node before writing to the seen cache, so rejected nodes do not poison deduplication.
- Sampling backpressure: reduce the sample batch from **60 → 10** when queues become shallow.

## 5-hour long-run test (18000s)

Test conditions: `bench-host` (1 vCPU / 512 MiB / Debian 12, Proxmox VM), no database, no HTTP/WebUI, real DHT, `scaling_factor=10`; 30s buckets, **588 samples**. Run with the bench3 binary built from `b57dc31`.

Command:

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 18000 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

### Overall metrics

- Total: **210,421 torrents** (unique 210,421, duplicate 0)
- Average: **11.69 torrents/s = 701 torrents/min**
- Average CPU: **32.6%**
- Peak RSS: **198.85 MB** (about 130 MB at start → about 196 MB at end)
- Network: rx total **16.26 GB** (average about **903 KB/s**)
- Sampling did not starve: `sample_ok` stayed stable at **36–39/s**
- Dedup saturation: `sample_hashes_new` **164 → 79/s**, `sample_hashes_ignored` **208 → 291/s**
- Downstream: `get_peers_ok` **333 → 154/s**, `metadata_success` **18 → 8.7/s**
- KTable nodes: **13.4k → 9.8k** (ending at **9,903**)

### Hourly data

| Period | Torrents | Rate (torrents/s) | Rate (torrents/min) |
|---|---:|---:|---:|
| 0–60 min | 64,635 | 17.95 | 1,077 |
| 60–120 min | 42,280 | 11.74 | 704 |
| 120–180 min | 37,592 | 10.44 | 626 |
| 180–240 min | 34,485 | 9.58 | 575 |
| 240–300 min | 31,359 | 8.71 | 523 |

### Trend and cause

- First 10 minutes peaked at about **35.4 torrents/s**, then gradually declined; final buckets were **7.9–8.8 torrents/s**, and the fifth hour averaged **8.7 torrents/s (523 torrents/min)**.
- This was **not sampling starvation**: `sample_ok` stayed stable at 36–39/s and sampling tasks kept running.
- The cause was **rising duplicate hash share (dedup saturation)**: `sample_hashes_new` fell from 164/s to 79/s while `ignored` rose from 208/s to 291/s, reducing useful `get_peers`/`metadata` output; the node pool also declined from 13.4k to 9.8k under eviction.
- Follow-up node-pool refresh commit `f3fd18e` (stale TTL eviction, high-water gating, dedicated `find_node` semaphore) regressed in the bench4 30-minute validation (**14.48 torrents/s**, dropping to 3–6 torrents/s at t≈489s; bench3/`b57dc31` was 22.12 torrents/s), so it has been **reverted**; the current baseline remains `b57dc31`.

## 24-hour ultra-long test (86400s)

Test conditions: `bench-host` (1 vCPU / 512 MiB / Debian 12, Proxmox VM), no database, no HTTP/WebUI, real DHT, `scaling_factor=10`; 60s buckets, **1,426 samples**, 24 continuous hours from 2026-12-17 07:06 to 2026-12-18 07:06 (CST). Build `0.2.9`.

Command:

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 86400 \
  --scaling-factor 10 \
  --report-interval-secs 60 \
  --json > long24h.json
```

Raw data: [`docs/data/long24h.json`](./data/long24h.json) (60s series + final `crawl_stats`).

> Note: the 24h test was run on `bitmagnet-rs` v0.2.9. The crawler core of `dhtrawl` (`src/dhtcrawler`, `src/dht`, `src/protocol`) is identical to that build (only `pre_classify` was removed and the bench was renamed to `dhtrawl-bench`), so the results apply directly to `dhtrawl`.

### Overall metrics

- Total: **585,936 torrents** (unique 585,936, duplicate 0)
- Average: **6.78/s = 407/min**
- First-minute peak **38.8/s**; highest 1-minute value **47.3/s**; last-hour average **4.2/s**
- CPU average: **25.9%**
- RSS: **273 MiB** at the end, peak **292.6 MiB**
- Network: rx **45.3 GB** (~525 KB/s average), tx **5.8 GB**
- Files **22,516,094**; metadata 24.6 GB
- KTable at the end: **9,485** nodes / **1,019** hashes; no panic / OOM

### Hourly data

| Window | torrents | rate (t/s) | rate (t/min) |
|---:|---:|---:|---:|
| 00–01 h | 62,443 | 17.35 | 1041 |
| 01–02 h | 40,500 | 11.25 | 675 |
| 02–03 h | 36,440 | 10.12 | 607 |
| 03–04 h | 32,044 | 8.90 | 534 |
| 04–05 h | 28,879 | 8.02 | 481 |
| 05–06 h | 26,334 | 7.32 | 439 |
| 06–07 h | 24,114 | 6.70 | 402 |
| 07–08 h | 23,563 | 6.55 | 393 |
| 08–09 h | 22,503 | 6.25 | 375 |
| 09–10 h | 22,825 | 6.34 | 380 |
| 10–11 h | 23,902 | 6.64 | 398 |
| 11–12 h | 21,511 | 5.98 | 359 |
| 12–13 h | 20,677 | 5.74 | 345 |
| 13–14 h | 20,871 | 5.80 | 348 |
| 14–15 h | 18,910 | 5.25 | 315 |
| 15–16 h | 18,900 | 5.25 | 315 |
| 16–17 h | 18,802 | 5.22 | 313 |
| 17–18 h | 17,768 | 4.94 | 296 |
| 18–19 h | 17,751 | 4.93 | 296 |
| 19–20 h | 17,893 | 4.97 | 298 |
| 20–21 h | 18,520 | 5.14 | 309 |
| 21–22 h | 18,223 | 5.06 | 304 |
| 22–23 h | 17,185 | 4.77 | 286 |
| 23–24 h | 15,292 | 4.25 | 255 |

### Trend and cause

- Sampling never starved: `sample_ok` stayed at **36–41/s** throughout, the same as the 5h run.
- The decay comes from a rising share of duplicate hashes (dedup saturation): `sample_hashes_new` drops from **157/s (h00) to ~59–64/s**, `sample_hashes_ignored` rises from **225/s to ~300/s**; downstream `get_peers_ok` falls 316/s → 114/s and `metadata_success` 17.1/s → 4.2/s.
- Resources are stable (CPU, RSS, KTable nodes all normal), so this is not resource exhaustion. The tail still holds ~4.2/s (255/min), below the 120s short run's 32.95/s; long-run dedup saturation remains an open optimization target (node pool churn / duplicate hash filtering).

### Phase 0 observation probe (zero behavior change)

On top of `f5d699f`, this adds only read-only diagnostic counters/snapshots (`node_sem_skipped` split by source, `sample_fail` split into timeout/KRPC/other, `sample_empty_responses`, `sample_fallback_*`, `ignore_hashes_rotations`, inbound RPC counters, `ktable_diag`, `udp_rcvbuf_errors_delta`) with no change to crawl/scheduling behavior.

- 120s ×2: **39.81 torrents/s (4,777)** and **41.77 torrents/s (5,015)**; peak RSS 114.6 / 125.6 MiB; `udp_rcvbuf_errors_delta=0`.
- 1800s: **23.29 torrents/s (41,925 unique, duplicate 0)**, CPU 53.4%, peak RSS 167.0 MiB, `ktable_nodes` end 12,113, `udp_rcvbuf_errors_delta=0`. At t≈605s it shows the same cliff as the 24h run (40.09 → 9.28 torrents/s), then recovers to about 15 torrents/s in the second half.
- Key 1800s diagnostic distribution (whole-window totals):
  - `node_sem_skipped` 148,867: `discovered` 148,556 (99.8%), `find_node` 311, `old_ping` 0, `bootstrap` 0; `sample_sem_skipped` 0.
  - `sample_ok` 64,081, `sample_fail` 14,376: `timeout` 12,294 (85.5%), `krpc` 2,082 (14.5%), `other` 0.
  - `sample_empty_responses` 30,365 / 64,081 = **47.4%** (nearly half of successful responses return empty samples).
  - Fallback sampling 27,237 / 78,480 = **34.7%**; `sample_fallback_zero_new` 23,347 (85.7% of fallback), `sample_fallback_hashes_new` 47,930, `sample_fallback_hashes_ignored` 183,035.
  - `sample_hashes_new` 378,563; `sample_hashes_ignored` 291,983; `metadata_duplicate_skipped` 12,789; `ignore_hashes_rotations` 0.
  - `ktable_diag_end`: `bep51_yes=10,183`, `bep51_no=1,862` (15.4%), `bep51_unknown=68`, `unproductive_nodes=1,691`, `full_buckets=6`, `unique_slash24=10,529`, `max_slash24_nodes=86`.
  - Inbound RPC over 1800s: `inbound_announce_peer=59` (valid 52, ~0.03/s), `inbound_get_peers=1,381`, `inbound_find_node=567`, `inbound_ping=803`, `inbound_sample_infohashes=1,002`.
- Conclusions: `sample_fail` is mostly timeout; empty responses and fallback early-resample zero-new-hash rates are high; `Bep51::No` already holds 15.4%; inbound `announce_peer` is ~0.03/s, below the Phase 4 trigger (≥5/s); `old_ping` never contended for permits; no UDP receive-buffer drops.

### Phase 1 structural stabilization (`6ecd03d`, `ca30ab2`, `b30b1c2`)

- **Phase 1a (`6ecd03d`)**: Replaced the unbounded `DashMap<Id, ()>` `metadata_seen` with a 2-generation rotating Bloom filter (6M @ 0.1% FP, 24h rotation, ~21.6 MiB cap) reusing the previous buffer in-place on rotation (eliminating 3-generation memory spikes), raised `IgnoreHashes` defaults to 4M / 12h (~14.4 MiB cap), and added `metadata_seen_rotations`. Measured 120s ×2 **34.45 / 36.83 torrents/s**; 1800s **23.14 torrents/s (41,649 unique)**, CPU 54.6%, peak RSS 170.8 MiB.
- **Phase 1b (reverted experiment)**: Combined skipping `no_new_samples` increments on fallback zero-new responses with `Bep51Support::No` eviction. 120s ×2 reached 38.47 / 32.83 torrents/s, but 1800s dropped to **16.31 torrents/s (tail 2.87/s)** and was reverted. Root cause: `sample_empty_responses` reached 58,876/80,269 (73.3%); disabling fallback `no_new_samples` halved evictions (11,078 vs 22,806) and locked KTable full of empty-sample nodes after t=795s.
- **Phase 1b-v2 (`ca30ab2`)**: Kept only prioritized `Bep51Support::No` eviction (preserving fallback turnover). 120s ×2 **37.32 / 37.82 torrents/s**; 1800s **23.90 torrents/s (43,012 unique, tail 16.04/s)**, `sample_hashes_new` rose to 416,444 (+10.0%), `bep51_no` dropped from 1,845 to **1**, CPU 55.8%, peak RSS 175.7 MiB.
- **Phase 1c (`b30b1c2`)**: Capped `old_nodes_ping_loop` batch size from unbounded to `64`. 120s ×2 **33.64 / 36.51 torrents/s**; 1800s **23.51 torrents/s (42,322 unique, tail 15.47/s)**, CPU 56.0%, peak RSS 175.3 MiB, `old_ping_skip=0`.

### Phase 2 cross-keyspace `SampleFrontier` + direct sampling + Splider prefix targets (`78309ad`)

Decoupled the KTable routing table from the BEP-51 cross-keyspace sampling frontier: added `SampleFrontier` (bounded 32,768-node FIFO queue + 8,192-node revisit min-heap + 4M/6h in-place rotating IP Bloom filter ~14.4 MiB), bypassed pre-sampling `ping` and single-origin `KTable::would_accept` to send `sample_infohashes` directly to fresh nodes (one UDP RPC for liveness + sampling + routing expansion), and used 16-bit bit-reversal `SpliderTargetGen` to sweep the entire 160-bit keyspace uniformly. KTable remains lightweight (≤2,048 nodes) for `get_peers` and low-water refill.

- **120s ×2**: **42.07 torrents/s (5,053 unique, peak RSS 123.9 MiB)** and **43.14 torrents/s (5,177 unique, peak RSS 144.4 MiB)**; **93.0%** new-hash rate, 90% fewer pings, `udp_rcvbuf_errors` delta **0**.
- **1800s**: **46.66 torrents/s (83,988 unique, +110.9% vs 22.12/s baseline)**, tail holding **44.84 torrents/s** (eliminated the t≈600s cliff; **2.9×** the previous 15.47/s tail); `sample_ok=70,311`, `sample_hashes_new=770,617` (84.6% new), `get_peers_ok=1,512,127`, `ping=6,426/785` (**96.5%** reduction); CPU 75.7%, peak RSS **163.3 MiB** (ending 147.4 MiB, flat ~150 MiB), `udp_rcvbuf_errors` delta **0**.
- **4h** (raw data [`docs/data/phase2-4h.json`](./data/phase2-4h.json)): **39.35 torrents/s (566,650 unique, 3.07× v0.2.12 4h 12.83)**; hourly 44.4 → 44.9 → 37.5 → 30.8, last 5 min 27.9; CPU 62.0%, peak RSS 188.7 MiB; `sample_fallback_total=0`, `ktable_rejected=889`.
- **24h** (raw data [`docs/data/phase2-24h.json`](./data/phase2-24h.json)): **19.75 torrents/s (1,706,336 unique, 2.91× v0.2.9's 6.78)**; hourly 50.6 → 41.1 → 33.5 → 27.8 → … → 9.6 (hour 24), last 5 min 9.05; CPU 37.2%, peak RSS 239.2 MiB. `sample_ok` 2,153,701 / dispatched 6,199,960 (34.7%), `sample_fail_timeout` 3,967,182 (98% of failures), `metadata_success` 1,706,336 / processed 11,876,660, `IgnoreHashes` rotations 4, `frontier_dropped_full` 177,638,447, `sample_fallback_total` still 0.
- **Decay remains**: 4h falls 44.9 → 30.8 and 24h 50.6 → 9.6 — upstream `sample_ok/s` erosion (4s timeouts pinning `sample_sem=200` 86%→89%) plus falling per-sample freshness (4.5M new hashes in the first 4h). Phase 2.5 targets this with a 2s sampling short timeout and a shallower Frontier queue.

### Phase 2.5: 2s Sampling Short Timeout + 4,096 LIFO Frontier + KTable/Bloom Fixes (`9d59dab` / `5dc10be` / `ccdf85f` / `095f3c8`)

Landed via strict per-item A/B commits on `nathk1` (120s ×2 → 1800s gate ≥ 46.66 torrents/s → 4h gate ≥ 39.35 torrents/s):

- **Item 1 (`9d59dab`): Independent 2s timeout for Frontier direct `sample_infohashes`** (configurable via `--frontier-sample-timeout-ms`, preserving default 4s `query_timeout` for other RPCs; non-pressured tick `max_batch` 40 → 64):
  - 120s ×2: **46.51 / 49.16 torrents/s** (`sample_ok` 49.8 / 49.1 /s, CPU 71.8% / 72.8%);
  - 1800s: **53.93 torrents/s (97,070 unique, +15.6% vs 46.66)**, `sample_ok=88,688` (49.3/s), `sample_fail_timeout=77,669`, `sample_sem_skipped=0`, `sample_hashes_new=976,891`, CPU 76.9%, peak RSS 160.8 MiB.
- **Item 2 (`5dc10be`): Shrink Frontier queue 32,768 → 4,096 + LIFO pop order** (eliminates ~6.6 min FIFO queue aging; 120s ×2 A/B: `4096 LIFO` 48.80 / 47.65 mean 48.23 edged out `4096 FIFO` 45.68 / 50.67 mean 48.18 with lower variance):
  - 1800s (4096 LIFO): **55.16 torrents/s (99,290 unique, +18.2% vs 46.66)**, `sample_ok=89,515` (49.7/s), `sample_fail_timeout=80,110`, `sample_sem_skipped=0`, `sample_hashes_new=987,737`, CPU 79.1%, peak RSS **150.7 MiB**.
- **Item 3a (`ccdf85f`): Cap `get_peers_request` KTable writes to `< 2,048` in frontier mode**:
  - 120s ×2: **48.33 / 47.04 torrents/s**, `ktable_nodes_end` reduced from 6.6k–12.9k down to **2,048 / 2,065**, eliminating ~628/s unnecessary KTable write locks.
- **Item 3b (`095f3c8`): Expand `IgnoreHashes` default Bloom filter to 16M / 0.5% FP / 24h** (~22.1 MiB per generation, eliminating 4–6 rotations per 24h):
  - Full Phase 2.5 120s ×2: **48.40 / 51.72 torrents/s** (`ktable=2,048`, peak RSS 123.0 / 123.2 MiB);
  - Full Phase 2.5 1800s: **54.92 torrents/s (98,858 unique, +17.7% vs 46.66)**, `sample_ok=87,520` (48.6/s), `sample_fail_timeout=79,005`, `sample_sem_skipped=0`, `sample_hashes_new=968,783`, CPU 78.1%, peak RSS **159.8 MiB**, `ktable=2,048`, `ignore_hashes_rotations=0`.
- **Full Phase 2.5 4h long run** (raw data [`docs/data/phase25-4h.json`](./data/phase25-4h.json)):
  - **50.91 torrents/s (733,125 unique, +29.4% vs Phase 2 4h 39.35, 3.97× v0.2.12 4h 12.83 — 4-hour yield now exceeds legacy v0.2.9's entire 24-hour total by 25%)**;
  - Hourly: **50.26 → 57.72 → 51.91 → 43.85**, last 5 min **40.89 torrents/s** (**+47.7%** vs Phase 2's 27.68);
  - `disp=1,695,434` (117.7/s, +42.5%), `sample_ok=696,319` (48.4/s, +26.7%), `sample_fail_timeout=967,443`, `sample_sem_skipped=10`, `sample_hashes_new=5,656,268` (392.8/s), `get_peers_ok=11,091,752`, CPU **70.2%**, peak RSS **191.4 MiB** (ending 168.8 MiB), `ktable=2,048`, `ignore_hashes_rotations=0`.
  - **Remaining unexplained 24h decay**: even with LIFO removing queue aging and 2s timeout raising `disp/s` to 130/s, `ok%` still declines 50.2% → 34.3% over 4h (connectivity stratification as high-degree live IPs are absorbed by `visited_ips`, leaving more NATed/stale routing-table entries), alongside natural pool depletion (`new%` 76.2% → 51.7%); a Phase 2.5 24h run is pending validation.

### Phase 3 Step 1: Dual-stack IPv4+IPv6 `DhtServer` + Inbound `announce_peer` Direct-Peer Wiring + 2s `get_peers` Timeout (`dfa6745`)

Fixed single-socket `DhtServer` failing cross-family UDP sends (`EAFNOSUPPORT`) by binding independent `0.0.0.0:3334` and `[::]:3334` (`IPV6_V6ONLY=1`) sockets when `--allow-ipv6` is enabled and routing packets by address family. Wired validated inbound `Responder` `announce_peer` events through a bounded non-blocking channel into the `direct_peer` metadata pipeline, added IPv6/passive diagnostic counters, and exposed `--get-peers-timeout-ms`.

- **120s Probe A (`--allow-ipv6`, `gp=4000ms`)**: **46.93 torrents/s (5,632 unique)**, `listen_v6=[::]:3334`, `v6_metadata_success=946` (16.8%), IPv6 peer yield 6.99% vs IPv4 2.92% (2.40×), `hash_queue_dropped=15,170`, CPU 75.6%, peak RSS 125.3 MiB, `udp_rcvbuf_errors_delta=0`.
- **120s Probe B (`--allow-ipv6 --get-peers-timeout-ms 2000`)**: **49.89 torrents/s (5,988 unique, +6.3% vs A)**, `v6_metadata_success=1,024` (17.1%), IPv6 peer yield 7.03% vs IPv4 2.87% (2.45×), `get_peers_ok` 915.2 → **1,008.4/s (+10.2%)**, `hash_queue_dropped` 15,170 → **9,637 (-36.5%)**, confirmed inbound IPv6 (`inbound_direct_peer_v6_enqueued=1`), CPU 78.7%, peak RSS 136.2 MiB.
- **4h long run (`--allow-ipv6 --get-peers-timeout-ms 2000`)** (raw data [`docs/data/step1-v6-4h.json`](./data/step1-v6-4h.json)):
  - **55.31 torrents/s (796,483 unique, duplicate=0, +8.64% / +63,358 torrents vs Phase 2.5 4h 50.91, 4.31× v0.2.12 4h 12.83)**;
  - Hourly: **54.81 → 59.82 → 57.86 → 48.31** (hour 4 **+11.0%** vs Phase 2.5's 43.54), last 5 min **43.68 torrents/s** (+6.8%);
  - IPv6 contribution: `v6_sample_ok=142,432 / 330,140`, `v6_get_peers_ok=1,338,657`, `v6_get_peers_values=1,757,702` (10.6% of returned peers), **`v6_metadata_success=144,391` (18.1% of all torrents; 8.21% per-peer yield vs IPv4 4.39% = 1.87×)**;
  - Public IPv6 inbound surge: `inbound_ping=140,907` (12.4×), `inbound_find_node=51,758` (6.8×), `inbound_get_peers=235,990` (5.4×), `inbound_announce_peer=6,026` (valid 5,819, 2.5×); `inbound_direct_peer_enqueued=2,677` (v6 1,188) → **`inbound_direct_peer_success=710` (26.5% conversion)**;
  - Pipeline & resources: `sample_ok=810,783` (56.3/s, +16.4%), `sample_hashes_new=6,482,741` (450.2/s, +14.6%), `get_peers_ok=12,067,004` (838.0/s), `hash_queue_dropped=376,213`, CPU **76.6%**, peak RSS **194.8 MiB** (ending 165.9 MiB), `ktable=2,048`, `ignore_hashes_rotations=0`, `udp_rcvbuf_errors_delta=0`; 24h validation pending.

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

## Performance Charts

<div class="chart-grid" markdown="0">
  <div class="chart-card wide">
    <h3>Optimization milestones: throughput trend by duration (torrents/s)</h3>
    <div class="chart-box"><canvas id="milestoneChart"></canvas></div>
    <p class="chart-note">Real-DHT runs on the same 1 vCPU remote host; plotted as separate series per test duration (120s / 30min / 4h) so different durations are never mixed. Click any legend entry to isolate or compare.</p>
  </div>
  <div class="chart-card wide">
    <h3>660s long-run: before vs after fix (torrents/s)</h3>
    <div class="chart-box"><canvas id="longrunChart"></canvas></div>
    <p class="chart-note">Before fix fell to 7.4 torrents/s; after fix stayed at 22–28 torrents/s in the final buckets.</p>
  </div>
  <div class="chart-card wide">
    <h3>5-hour long run: 5-minute average throughput (torrents/s)</h3>
    <div class="chart-box tall"><canvas id="long5hChart"></canvas></div>
    <p class="chart-note">x axis 0–300 minutes, 60 points (5-minute averages); after the early peak, throughput slowly decays as dedup saturates.</p>
  </div>
  <div class="chart-card wide">
    <h3>24-hour run: hourly average throughput (torrents/s)</h3>
    <div class="chart-box tall"><canvas id="long24hHourlyChart"></canvas></div>
    <p class="chart-note">24h average 6.78 torrents/s, last hour 4.2 torrents/s; long-run dedup saturation — see the 24-hour long-run section. Hourly values are computed from docs/data/long24h.json and match the hourly table above.</p>
  </div>
  <div class="chart-card wide">
    <h3>24-hour per-minute throughput and 15-minute moving average (torrents/s)</h3>
    <div class="chart-box tall"><canvas id="long24hRawChart"></canvas></div>
    <p class="chart-note">First-minute peak 38.8 torrents/s, highest 1-minute value 47.3 torrents/s; then hourly decay to a 4–5 torrents/s plateau, with occasional spikes but no prolonged zeros. Thin line: all 1,426 per-minute samples; gold line: 15-minute moving average.</p>
  </div>
  <div class="chart-card wide">
    <h3>Duration comparison: average vs tail (torrents/s)</h3>
    <div class="chart-box tall"><canvas id="durationCompareChart"></canvas></div>
    <p class="chart-note">120s average 32.95, 30min 22.12, 5h 11.69 (last hour 8.7), 24h 6.78 (last hour 4.2); 120s / 30min only have an overall average and no separately reported tail value.</p>
  </div>
  <div class="chart-card wide">
    <h3>Public data comparison (torrents/s, log scale)</h3>
    <div class="chart-box tall"><canvas id="publicCompareChart"></canvas></div>
    <p class="chart-note">Hardware, network, and counting methodology differ; compare magnitudes only.</p>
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
        'Original',
        'v0.2.x 120s Opt',
        'b57dc31 / v0.2.12',
        'Phase 1b-v2',
        'Phase 2',
        'Phase 2.5',
        'Phase 3 Step 1',
        'Phase 4',
        'Phase 4.1',
        'Phase 4.2',
        'Phase 4.2b',
        'Phase 4.3'
      ],
      datasets: [
        {
          label: '30min (1800s)',
          data: [null, null, 22.12, 23.90, 46.66, 54.92, null, 117.95, 122.17, 124.82, 118.96, 121.53],
          borderColor: '#38bdf8',
          backgroundColor: 'rgba(56,189,248,0.18)',
          pointBackgroundColor: '#38bdf8',
          pointRadius: 4,
          pointHoverRadius: 6,
          borderWidth: 2.5,
          spanGaps: true,
          tension: 0.2,
          fill: false
        },
        {
          label: '4h (14400s)',
          data: [null, null, 12.83, null, 39.35, 50.91, 55.31, 66.66, 95.73, 90.69, 98.36, 99.51],
          borderColor: '#f59e0b',
          backgroundColor: 'rgba(245,158,11,0.18)',
          pointBackgroundColor: '#f59e0b',
          pointRadius: 4,
          pointHoverRadius: 6,
          borderWidth: 2.5,
          spanGaps: true,
          tension: 0.2,
          fill: false
        },
        {
          label: '120s short run (2-run avg)',
          data: [2.16, 32.95, null, 37.57, 42.61, 50.06, 49.89, 101.42, 112.46, 104.66, 103.81, 104.44],
          borderColor: '#34d399',
          backgroundColor: 'rgba(52,211,153,0.15)',
          pointBackgroundColor: '#34d399',
          pointRadius: 3.5,
          pointHoverRadius: 5,
          borderWidth: 2,
          borderDash: [5, 4],
          spanGaps: true,
          tension: 0.2,
          fill: false
        }
      ]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      interaction: { mode: 'index', intersect: false },
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: { label: function (ctx) { return ctx.parsed.y === null ? null : ctx.dataset.label + ': ' + ctx.parsed.y.toFixed(2) + ' torrents/s'; } }
        }
      },
      scales: {
        x: { ticks: { color: text, maxRotation: 35, minRotation: 0 }, grid: { color: grid } },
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
<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  new Chart(document.getElementById('longrunChart'), {
    type: 'line',
    data: {
      labels: ['60s', '120s', '180s', '240s', '300s', '360s', '420s', '480s', '540s', '600s'],
      datasets: [
        {
          label: 'Before fix (baseline)',
          data: [31.5, 33.1, 32.0, 22.1, 19.9, 13.2, 11.9, 11.0, 10.0, 7.4],
          borderColor: '#f87171',
          backgroundColor: 'rgba(248,113,113,0.15)',
          pointBackgroundColor: '#f87171',
          pointRadius: 3,
          tension: 0.25,
          fill: false
        },
        {
          label: 'After fix (115b125)',
          data: [29.8, 31.7, 38.7, 30.6, 29.4, 27.4, 27.3, 22.7, 23.2, 27.7],
          borderColor: '#34d399',
          backgroundColor: 'rgba(52,211,153,0.15)',
          pointBackgroundColor: '#34d399',
          pointRadius: 3,
          tension: 0.25,
          fill: false
        }
      ]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: { label: function (ctx) { return ctx.dataset.label + ': ' + ctx.parsed.y.toFixed(1) + ' torrents/s'; } }
        }
      },
      scales: {
        x: { title: { display: true, text: 'Bucket', color: text }, ticks: { color: text }, grid: { color: grid } },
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
<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  const values = [34.3,36.5,18.4,18.0,14.7,11.7,14.5,15.6,15.1,12.2,11.2,13.4,13.2,12.1,12.7,11.1,12.5,12.1,11.1,12.0,10.9,10.8,10.8,11.5,10.8,10.2,11.8,11.0,10.6,10.7,10.1,11.0,10.5,9.8,9.8,9.2,9.6,9.5,11.1,9.9,10.4,8.8,9.8,9.2,10.5,9.5,9.1,7.6,9.7,10.1,8.2,9.5,7.3,9.1,8.7,8.6,8.9,8.7,8.7,7.0];
  new Chart(document.getElementById('long5hChart'), {
    type: 'line',
    data: {
      datasets: [{
        label: 'torrents/s (5-minute average)',
        data: values.map(function (v, i) { return { x: (i + 1) * 5, y: v }; }),
        borderColor: '#fbbf24',
        backgroundColor: 'rgba(251,191,36,0.15)',
        pointBackgroundColor: '#fbbf24',
        pointRadius: 1.5,
        borderWidth: 2,
        tension: 0.2,
        fill: false
      }]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: {
            title: function (items) { return 'Minute ' + items[0].parsed.x; },
            label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; }
          }
        }
      },
      scales: {
        x: {
          type: 'linear',
          min: 0,
          max: 300,
          title: { display: true, text: 'Time (minutes)', color: text },
          ticks: { color: text, stepSize: 30 },
          grid: { color: grid }
        },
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
<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  const colors = ['#38bdf8', '#60a5fa', '#93c5fd', '#818cf8', '#a78bfa', '#f472b6', '#34d399', '#2dd4bf', '#facc15'];
  new Chart(document.getElementById('publicCompareChart'), {
    type: 'bar',
    data: {
      labels: [
      'bitmagnet FAQ upper bound (1,000/min)',
      'bitmagnet author (5k/hour)',
      'HN community (1–2/s, midpoint)',
      'Reddit r/homelab (2M/week)',
      'MagnetDB (5.75 years)',
      'IEEE Sybil (32,768 nodes)',
      'bitmagnet-rs 120s run (32.95)',
      'bitmagnet-rs 5h average (11.69)',
      'bitmagnet-rs 5h last hour (8.72)'
      ],
      datasets: [{
        label: 'torrents/s (log scale)',
        data: [16.7, 1.4, 1.5, 3.3, 0.16, 13.5, 32.95, 11.69, 8.72],
        backgroundColor: colors,
        borderRadius: 5
      }]
    },
    options: {
      indexAxis: 'y',
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: { label: function (ctx) { return ctx.parsed.x + ' torrents/s'; } }
        }
      },
      scales: {
        x: {
          type: 'logarithmic',
          title: { display: true, text: 'torrents/s (log scale)', color: text },
          ticks: { color: text },
          grid: { color: grid }
        },
        y: { ticks: { color: text }, grid: { color: grid } }
      }
    }
  });
})();
</script>

<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  new Chart(document.getElementById('durationCompareChart'), {
    type: 'bar',
    data: {
      labels: ['120s run', '30min', '5h', '24h'],
      datasets: [
        { label: 'Average (torrents/s)', data: [32.95, 22.12, 11.69, 6.78], backgroundColor: '#38bdf8', borderRadius: 5 },
        { label: 'Tail (torrents/s)', data: [null, null, 8.7, 4.2], backgroundColor: '#fbbf24', borderRadius: 5 }
      ]
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { labels: { color: text } },
        tooltip: {
          callbacks: { label: function (ctx) { return ctx.dataset.label + ': ' + (ctx.parsed.y === null ? 'n/a' : ctx.parsed.y.toFixed(2) + ' torrents/s'); } }
        }
      },
      scales: {
        x: { ticks: { color: text }, grid: { color: grid } },
        y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } }
      }
    }
  });
})();
</script>
<script>
(function () {
  if (typeof Chart === 'undefined') return;
  Chart.defaults.color = '#cbd5e1';
  Chart.defaults.borderColor = 'rgba(148,163,184,0.16)';
  const grid = 'rgba(148,163,184,0.16)';
  const text = '#cbd5e1';
  (async function () {
    try {
      const response = await fetch('./data/long24h.json');
      if (!response.ok) throw new Error('HTTP ' + response.status);
      const data = await response.json();
      const samples = data.samples || [];
      if (!samples.length) throw new Error('no samples');
      // Hourly total rate: sum(interval_torrents) per hour bucket / 3600s.
      // This matches the documented hourly table exactly.
      const hourlyTotals = new Array(24).fill(0);
      for (const s of samples) {
        const h = Math.min(23, Math.max(0, Math.floor(s.elapsed_s / 3600)));
        hourlyTotals[h] += s.interval_torrents;
      }
      const hourlyRates = hourlyTotals.map(v => +(v / 3600).toFixed(2));
      new Chart(document.getElementById('long24hHourlyChart'), {
        type: 'line',
        data: {
          labels: Array.from({length: 24}, (_, i) => 'h' + String(i).padStart(2, '0')),
          datasets: [{
            label: 'Hourly average throughput (computed from docs/data/long24h.json)',
            data: hourlyRates,
            borderColor: '#38bdf8',
            backgroundColor: 'rgba(56,189,248,0.16)',
            pointBackgroundColor: '#38bdf8',
            pointRadius: 3,
            borderWidth: 2,
            tension: 0.2,
            fill: false
          }]
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          plugins: {
            legend: { labels: { color: text } },
            tooltip: { callbacks: { title: function (items) { return items[0].label; }, label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; } } }
          },
          scales: {
            x: { ticks: { color: text, maxRotation: 45 }, grid: { color: grid }, title: { display: true, text: 'Hour', color: text } },
            y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } }
          }
        }
      });
      const raw = samples.map(s => ({ x: s.elapsed_s / 3600, y: s.interval_torrents_per_sec }));
      const ma = [];
      let left = 0;
      let windowSum = 0;
      for (let i = 0; i < samples.length; i++) {
        windowSum += samples[i].interval_torrents_per_sec;
        while (samples[i].elapsed_s - samples[left].elapsed_s > 900) {
          windowSum -= samples[left].interval_torrents_per_sec;
          left++;
        }
        ma.push({ x: samples[i].elapsed_s / 3600, y: +(windowSum / (i - left + 1)).toFixed(2) });
      }
      new Chart(document.getElementById('long24hRawChart'), {
        type: 'line',
        data: {
          datasets: [
            { label: 'Per-minute sample (1,426 samples)', data: raw, borderColor: 'rgba(96,165,250,0.35)', backgroundColor: 'rgba(96,165,250,0.05)', borderWidth: 1, pointRadius: 0, tension: 0, fill: false },
            { label: '15-minute moving average', data: ma, borderColor: '#fbbf24', backgroundColor: 'rgba(251,191,36,0.15)', borderWidth: 2.5, pointRadius: 0, tension: 0.2, fill: false }
          ]
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
          interaction: { mode: 'index', intersect: false },
          plugins: {
            legend: { labels: { color: text } },
            tooltip: {
              callbacks: {
                title: function (items) { return 'Elapsed ' + Number(items[0].parsed.x).toFixed(2) + ' h'; },
                label: function (ctx) { return ctx.dataset.label + ': ' + Number(ctx.parsed.y).toFixed(2) + ' torrents/s'; }
              }
            }
          },
          scales: {
            x: { type: 'linear', min: 0, max: 24, title: { display: true, text: 'Elapsed time (hours)', color: text }, ticks: { color: text, stepSize: 2 }, grid: { color: grid } },
            y: { beginAtZero: true, title: { display: true, text: 'torrents/s', color: text }, ticks: { color: text }, grid: { color: grid } }
          }
        }
      });
    } catch (err) {
      console.error('long24h chart load failed', err);
    }
  })();
})();
</script>

## Comparison with public data (including methodology differences)

| Source / approach | Reported data | Rate | Methodology / notes | Link |
|---|---|---:|---|---|
| bitmagnet official FAQ | Typical **100–1,000 torrents/min** | 1.7–16.7 torrents/s | Official notes that performance slows as the index grows; varies by deployment | https://bitmagnet.io/faq.html |
| bitmagnet author | **5k torrents/hour**, M2 Mac Mini at 2–10% CPU | ≈1.4 torrents/s | Author-reported figure | — |
| Hacker News user | **4,000 torrents in 30–60 minutes**, <100 KB/s, 6% CPU | ≈1–2 torrents/s | Community single-host measurement | https://news.ycombinator.com/item?id=37777347 |
| Reddit r/homelab | About **2 million torrents/week** | ≈3.3 torrents/s | Community long-running report | — |
| MagnetDB (arXiv 2501.09275) | magnetico **28,606,694 torrents over 5.75 years** | ≈0.16 torrents/s (about 13.6k/day) | Long-term average including index growth and operational variance | https://arxiv.org/abs/2501.09275 |
| IEEE DSC 2016, *A Measurement Study on Mainline DHT and Magnet Link* | **10,149,649 magnet links over 10 days** | ≈13.5 torrents/s | Used **32,768 Sybil nodes** passively receiving `get_peers` (Sybil attack, not a sampling crawler) | https://ieeexplore.ieee.org/document/7866102 |
| bitmagnet-rs 120s run (pure crawl) | **3,954 / 120s** | **32.95 torrents/s (1,977 torrents/min)** | Single 1 vCPU / 512 MiB host, short-window methodology | — |
| bitmagnet-rs 5h run (bench3, `b57dc31`) | **210,421 unique / 5h** | **11.69 torrents/s (701 torrents/min)**; last hour **523 torrents/min (≈8.72/s)** | Same 1 vCPU / 512 MiB host; gradual decay from dedup saturation | — |

Conclusion: the **120s** run reached **32.95 torrents/s (1,977 torrents/min)**, above the bitmagnet FAQ upper bound of 1,000 torrents/min. The **5-hour long run** averaged **11.69 torrents/s (701 torrents/min)**, which falls within the FAQ's typical **100–1,000 torrents/min** range; its last hour was **523 torrents/min**, and the 5h average is about **42k/hour**, above the author's reported ~5k/hour. Over longer horizons, new-hash output still decays as dedup saturates and is nowhere near the steady-state magnitude of MagnetDB's 5.75-year average (~0.16/s). Sources differ in hardware, network, whether database/HTTP is included, node strategy, and counting methodology, so they are not strict benchmark reproductions.

## Caveats

- Do not compare 90s and 120s results directly: 90s results are more sensitive to the first 15–30s warm-up ramp and short-term DHT fluctuations.
- Single runs can vary noticeably; the same configuration may differ by several torrents/s at different times. At least two consecutive 120s runs give a better stability indication.
- These figures are **pure crawl** numbers and exclude end-to-end costs of PostgreSQL writes, HTTP/GraphQL/Torznab serving, embedded WebUI, classifier, and queue processing.
- Real DHT throughput depends on public connectivity, upstream node responsiveness, peer liveness, and carrier NAT/rate limits; different hosts, IPs, and times of day can differ substantially.

## Full application end-to-end test (1C/512M)

The full stack was tested natively (no Docker) on the same `<bench-host>` host (1 vCPU / 512 MiB / Debian 12):

- PostgreSQL 15 installed via apt, tuned down (`shared_buffers`, etc.) for 512 MiB
- `bitmagnet worker run --keys=http_server,dht_crawler`
- Embedded WebUI + HTTP API + DHT crawler

Results:

- Startup about **5.1s** (including 30 migrations and HTTP listener ready)
- `/webui/`, `/status`, `/metrics`, `/graphql` (POST health), and `/torznab/api?t=caps` all returned **HTTP 200**
- About **3,963 torrents** ingested in **~4 minutes** (plus tens of thousands of torrent files)
- The single vCPU was effectively saturated once PostgreSQL/autovacuum were included
- Application RSS went from about **74 MB to 196 MB**; minimum host available memory was about 190–230 MB; no OOM occurred
- PostgreSQL slow-statement warnings appeared (1–2.7s); end-to-end throughput is clearly lower than the pure-crawl benchmark

### Full-application long-run stability observations

- **2026-12-16 21:57 restart (pre-fix build)**: first 7 minutes reached **500–1,470 torrents/min**; after 14:05 UTC it dropped to **50–134 torrents/min** (average about **75 torrents/min**) — the same root cause as the long-running benchmark drop.
- **After fix (commit `115b125`, 23:10 restart)**: during the first 5 minutes after restart, torrents grew from **17,138 → 23,173** (about **1,150 torrents/min**).

## Benchmark scripts

Both scripts live in `scripts/` and are executable. See [optimization-history.en.md](./optimization-history.en.md#test-and-observation-scripts) for more usage.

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
BITMAGNET_BENCH=/path/to/dhtrawl-bench scripts/dht-bench.sh
```

### `scripts/dht-bench-observe.sh`

Samples CPU, RSS, fd count, and network bytes for the target process from `/proc` every N seconds and writes a CSV time series:

```bash
# Observe a specific PID every 5s for 130s
scripts/dht-bench-observe.sh --pid <pid> --interval 5 --duration 130

# Auto-detect a running dhtrawl-bench crawl / bitmagnet process
scripts/dht-bench-observe.sh --interval 5 --duration 130

# Run bench in the background while observing it
./dist/dhtrawl-bench-linux-amd64 crawl \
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

## Offline core microbenchmarks and HTTP observability benchmark

`dhtrawl-bench` also offers offline protocol microbenchmarks that do not touch the public DHT, and an HTTP API/observability benchmark that does not fetch frontend assets.

Offline core microbenchmarks:

```bash
./dist/dhtrawl-bench-linux-amd64 protocol --iterations 2000
./dist/dhtrawl-bench-linux-amd64 protocol --iterations 2000 --json
```

HTTP observability/API benchmark (only `/status`, `/metrics`, `/torznab/api?t=caps`, `/graphql`; never `/webui/`):

```bash
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --requests 200 --concurrency 16
# Optionally sample peak RSS for a target PID and emit JSON
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --pid <bitmagnet_pid> --json
# Provide a session token when authentication is required
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --token <session-token>
```

Building `dhtrawl-bench`:

```bash
cargo build --release --bin dhtrawl-bench
cp target/release/dhtrawl-bench dist/dhtrawl-bench-linux-amd64
```

## References

- [bitmagnet FAQ](https://bitmagnet.io/faq.html)
- [upstream bitmagnet repository](https://github.com/bitmagnet-io/bitmagnet)
- [GitHub issue #433: node deduplication (+80%)](https://github.com/bitmagnet-io/bitmagnet/issues/433)
- [Hacker News discussion](https://news.ycombinator.com/item?id=37777347)
- [MagnetDB: arXiv 2501.09275](https://arxiv.org/abs/2501.09275)
- [IEEE DSC 2016: A Measurement Study on Mainline DHT and Magnet Link](https://ieeexplore.ieee.org/document/7866102)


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
