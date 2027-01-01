# 性能测试

[简体中文](./benchmark.md) | [English](./benchmark.en.md)

本文记录 `dhtrawl` 的真实 DHT 抓取性能测试条件、方法、结果与注意事项。优化历程见 [optimization-history.md](./optimization-history.md)。

## 测试记录（Benchmark history）

| 日期 | commit | 时长 | 条件 | 结果（条/s） | 结论 |
|---|---|---|---|---:|---|
| 2026-12-16 | `3dd4670` | 120s | bench-host 1C/512M 纯 crawl，scaling_factor=10 | **32.95**（3,954 条） | kept |
| 2026-12-16 | `115b125` | 660s | 同上 | 修复前 18.22 → 修复后 **28.41**（18,748 unique） | kept（仅 660s 窗口） |
| 2026-12-17 | `3665fa0` | 30min | 同上 | **18.33**（32,992 条；t≈671s 后掉速） | kept（中间修复，后续由 `b57dc31` 补全） |
| 2026-12-17 | `b57dc31` | 30min | 同上 | **22.12**（39,821 条） | **kept（当前最佳基准）** |
| 2026-12-17 | `f3fd18e` | 30min | 同上（bench4） | **14.48**（26,058 条；t≈489s 掉到 3–6 条/s） | **reverted** |
| 2026-12-17 | `b57dc31` | 5h | 同上（bench3） | **11.69**（210,421 unique；701 条/分） | kept（长期记录） |
| 2026-12-18 | v0.2.9 | 24h | 同上（86400s，60s 分桶 1426 样本） | **6.78**（585,936 条）；末小时 4.2 | kept（长期基线，去重饱和待修复） |
| 2026-12-18 | v0.2.12 (`f5d699f`) | 4h | 同上（14400s，60s 分桶 237 样本） | **12.83**（184,701 unique）；末小时 9.9 | kept（Phase 0 前 4h 对照基线） |
| 2026-12-18 | Phase 0 probe | 120s #1 | 同上 | **39.81**（4,777 条） | kept（零行为改动，观测探针） |
| 2026-12-18 | Phase 0 probe | 120s #2 | 同上 | **41.77**（5,015 条） | kept（零行为改动，观测探针） |
| 2026-12-18 | Phase 0 probe (`381a5a1`) | 30min | 同上（1800s，60s 分桶 29 样本） | **23.29**（41,925 条，unique 41,925） | kept（≥ 22.12 基线；零行为改动，观测探针） |
| 2026-12-18 | `6ecd03d` (Phase 1a) | 120s ×2 | 同上 | **34.45**（4,134） / **36.83**（4,420） | kept（`metadata_seen` 有界双代 Bloom + 原地复用 + `IgnoreHashes` 4M/12h） |
| 2026-12-18 | `6ecd03d` (Phase 1a) | 30min | 同上（1800s） | **23.14**（41,649 unique，末段 14.59） | kept（≥ 22.12 基线；去重内存封顶） |
| 2026-12-18 | Phase 1b (fallback 不计 `no_new_samples`) | 30min | 同上（1800s） | **16.31**（29,367 unique，末段 2.87） | **reverted**（空样本节点 73.3% 滞留无法换血） |
| 2026-12-18 | `ca30ab2` (Phase 1b-v2) | 120s ×2 | 同上 | **37.32**（4,479） / **37.82**（4,539） | kept（仅优先淘汰 `Bep51Support::No`） |
| 2026-12-18 | `ca30ab2` (Phase 1b-v2) | 30min | 同上（1800s） | **23.90**（43,012 unique，末段 16.04） | kept（+8.0% vs 22.12 基线，`bep51_no` 1,845→1） |
| 2026-12-18 | `b30b1c2` (Phase 1c) | 120s ×2 | 同上 | **33.64**（4,037） / **36.51**（4,382） | kept（`old_nodes_ping_loop` 限批 64） |
| 2026-12-18 | `b30b1c2` (Phase 1c) | 30min | 同上（1800s） | **23.51**（42,322 unique，末段 15.47） | kept（≥ 22.12 基线，`old_ping_skip=0`） |
| 2026-12-18 | `78309ad` (Phase 2) | 120s ×2 | 同上（SampleFrontier + 直采 + Splider） | **42.07**（5,053） / **43.14**（5,177） | kept（新 hash 占比 93.0%，`udp_rcvbuf_errors` 增量 0） |
| 2026-12-18 | `78309ad` (Phase 2) | 30min | 同上（1800s） | **46.66**（83,988 unique，末段 44.84） | **kept（新最佳 30min 基线，+110.9% vs 22.12）** |
| 2026-12-19 | `78309ad` (Phase 2) | 4h | 同上（14400s） | **39.35**（566,650 unique；末小时 30.8） | kept（v0.2.12 4h 的 3.07×） |
| 2026-12-19 | `78309ad` (Phase 2) | 24h | 同上（86400s，60s 分桶 1426 样本） | **19.75**（1,706,336 unique；末小时 9.6） | **kept（新最佳 24h 基线，2.91× v0.2.9）** |
| 2026-12-20 | `9d59dab` (Phase 2.5 Item 1) | 120s ×2 / 30min | 同上（Frontier 采样短超时 2s + 批限 64） | 120s: **46.51** / **49.16**；30m: **53.93**（97,070 unique） | kept（+15.6% vs 46.66，`sample_ok` 49.3/s，`sem_skip=0`） |
| 2026-12-20 | `5dc10be` (Phase 2.5 Item 2) | 120s ×2 / 30min | 同上（Frontier 队列 4,096 + LIFO） | 120s LIFO: **48.80** / **47.65**（FIFO: 45.68 / 50.67）；30m: **55.16**（99,290 unique） | kept（+18.2% vs 46.66，峰值 RSS 150.7 MiB） |
| 2026-12-20 | `ccdf85f` (Phase 2.5 Item 3a) | 120s ×2 | 同上（`get_peers` 写入 KTable 限 2,048） | **48.33** / **47.04** | kept（`ktable_nodes_end` 12.9k → 2,048） |
| 2026-12-20 | `095f3c8` (Phase 2.5 全量) | 120s ×2 / 30min | 同上（+ `IgnoreHashes` 16M/0.5%/24h） | 120s: **48.40** / **51.72**；30m: **54.92**（98,858 unique） | **kept（新最佳 30min 全量基线，+17.7% vs 46.66）** |
| 2026-12-20 | `095f3c8` (Phase 2.5 全量) | 4h | 同上（14400s，60s 分桶 237 样本） | **50.91**（733,125 unique；逐小时 50.3→57.7→51.9→43.9，末 5m 40.89） | kept（+29.4% vs Phase 2，3.97× v0.2.12） |
| 2026-12-20 | `dfa6745` (Phase 3 Step 1) | 120s ×2 | 同上（双栈 IPv4+IPv6 + `announce_peer` 直连 + `gp=4s/2s` 探针） | gp=4s: **46.93**（5,632，v6 946）；gp=2s: **49.89**（5,988，v6 1,024） | kept（IPv6 peer 转化率 2.45×，入站畅通） |
| 2026-12-20 | `dfa6745` (Phase 3 Step 1) | 4h | 同上（14400s，60s 分桶 237 样本，`--allow-ipv6 --get-peers-timeout-ms 2000`） | **55.31**（796,483 unique；逐小时 54.8→59.8→57.9→48.3，末 5m 43.68） | **kept（新最佳 4h 基线，+8.64% vs Phase 2.5，4.31× v0.2.12）** |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap 全量) | 120s ×2 | 远端 bench-host 1 vCPU / Debian 13 纯 crawl，`scaling_factor=10`，`--allow-ipv6 --get-peers-timeout-ms 2000`（P0–P3c：分族自适应超时 + Kanban + 5s 年龄门控 32 桶 Ring-LIFO/Bandit + Metadata 交错对冲/最优停止 + 1600/1400 配平） | **102.46**（12,312） / **100.38**（12,056） | kept（同期 120s 基线 64.26 → +56%–59%，`bp_pause=0`，`sample_ok` 57.3–58.7%） |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap 全量) | 30min | 同上（1800s，`--report-interval-secs 30 --windows-jsonl`，58 窗口；`cpu_avg=63.18%` / 窗口峰值 78.44%，`rss=240.0` / 峰值 273.0 MiB，`ktable=2,048/1,531`，`sample_ok=172,139`，`new=1,923,380` / `ignored=399,164`，`gp_ok=3,416,681`，`meta_ok=212,319/1,450,838`，`udp_err=61,035`，原始文件 `/tmp/bench_rm5_full_1800*.json*`） | **117.95**（212,319 unique，dup=0；5 分钟分桶 114.3→121.6→115.4→119.9→121.9→112.8） | **kept（新最佳 30min 基线，5.33× `b57dc31` 22.12 门槛，2.15× Phase 2.5 54.92）** |
| 2026-12-24 | `2c69130` (Phase 4 Roadmap 全量) | 4h | 同上（14400s，`--report-interval-secs 60 --windows-jsonl`，237 窗口；`cpu_avg=35.24%` / 窗口峰值 77.25%，`rss=291.4` / 峰值 312.3 MiB，`ktable=2,048/1,228`，`sample_ok=997,318/2,626,932` (38.0%)，`new=7,700,113` / `ignored=5,541,618` (58.2%)，`gp_ok=14,485,113`，`meta_ok=959,927/6,733,338` (14.26%)，`bp_pause=0`，`peer_busy=0`，`kanban` 100→130→170→210，`udp_err=99,129`，原始 `/tmp/bench_rm5_full_4h*.json*`，紧凑时序 `docs/data/phase4-4h.json`） | **66.66**（959,927 unique，dup=0；逐小时 102.8→59.1→54.7→50.8，末 5m **51.84**） | **kept（当前 4h 基线，+20.5% vs Phase 3 Step 1 55.31，5.20× v0.2.12，CPU 降半）** |
| 2026-12-24 | `ff64fe2` (Phase 4.1 抗衰减优化) | 120s ×2 | 同上（Kanban 内核 UDP 丢包率护栏 ≥25 & >0.5% + 50% 预填充饱和 + 200k 价值感知双堆 Revisit 池 + 60% 复采份额上限 + 非对称 45m/6h IP 冷却；`cpu_avg=74.98% / 73.21%`，`cpu_peak=75.87% / 83.63%`，`rss_peak=241.5 / 244.6 MiB`，`ktable=2,048/927` & `2,050/1,120`，`sample_ok=11,980 / 11,203`，`new=165,193 / 153,030`，`ign=11,829 / 11,512`，`gp_ok=244,474 / 235,732`，`bp=0`，`raw_drop=0`，`rev_drop=0`，原始 `/tmp/bench_rm6_p41_120_r{1,2}*.json*`） | **116.17**（13,955） / **108.74**（13,059） | kept（连续两次超越 Phase 4 `102.46 / 100.38` +8.3%–+13.4%） |
| 2026-12-24 | `ff64fe2` (Phase 4.1 抗衰减优化) | 30min | 同上（1800s，`--report-interval-secs 30 --windows-jsonl`，59 窗口；`cpu_avg=70.52%` / 窗口峰值 87.50%，`rss=293.5` / 峰值 293.5 MiB，`ktable=2,048/1,360`，`sample_ok=184,649` / `fail=130,757`，`new=2,061,610` / `ignored=468,765`，`gp_ok=3,417,577`，`meta_ok=219,920/1,462,073`，`rev_q=117,814/200,000`，`rev_drop=0`，`bp=0`，`hdrop=0`，`peer_busy=0`，`raw_drop=0`，`udp_err=112,905`，原始 `/var/tmp/bench-archive/bench_rm6_p41_1800*.json*`） | **122.17**（219,920 unique，dup=0；5 分钟分桶 118.8→124.7→122.1→129.0→116.2→121.8） | **kept（新最佳 30min 基线，+3.6% vs Phase 4 117.95，5.52× `b57dc31` 22.12 门槛）** |
| 2026-12-25 | `ff64fe2` (Phase 4.1 抗衰减优化) | 4h | 同上（14400s，`--report-interval-secs 60 --windows-jsonl`，238 窗口；`cpu_avg=53.04%` / 窗口峰值 83.17%，`rss=339.2` / 峰值 360.1 MiB，`ktable=2,048/1,230`，`sample_ok=2,765,016` / `fail=3,513,826` (44.0%)，`new=11,452,924` / `ignored=33,644,601`，`gp_ok=21,355,918`，`meta_ok=1,378,592/9,922,811`，`rev_sched=1,057,118`，`rev_pop=918,791` (14.6%)，`rev_drop=46`，`rev_q` 稳态 101k–142k/200k，`kanban` 103→578，`bp=1`，`hdrop=0`，`peer_busy=0`，`raw_drop=0`，`udp_err=294,547 / 33.25M pkts` (0.89%)，原始 `/var/tmp/bench_rm6_p41_4h_r2*.json*`，紧凑时序 `docs/data/phase41-4h.json`） | **95.73**（1,378,592 unique，dup=0；逐小时 112.1→97.3→96.4→77.1，末 5m **64.68**） | **kept（当前 4h 基线，+43.6% vs Phase 4 66.66，+73.1% vs Phase 3 Step 1 55.31，7.46× v0.2.12）** |
| 2026-12-25 | `e5774a1` (Phase 4.2 细粒度补槽与高上限) | 120s ×2 | 同上（Kanban `L_max=1000` + `100ms` 补槽 + 低水位 `find_node` 48/96 补给 + `metadata_seen` 16M/0.5%；`cpu_avg=75.02% / 74.31%`，`cpu_peak=82.26% / 86.83%`，`rss_peak=263.9 / 247.9 MiB`，`ktable=2,051/901` & `2,048/1,053`，`sample_ok=11,455 / 11,745`，`new=149,030 / 155,768`，`ign=12,047 / 11,833`，`gp_ok=251,926 / 249,803`，`infS/kb` 84%–96%，`bp=0`，`hdrop=0`，`raw_drop=0`，`rev_drop=0`，原始 `/var/tmp/bench_rm7_p42_120_r{1,2}*.json*`） | **104.90**（12,605） / **104.41**（12,537） | kept（两次极稳差值 <0.5%，槽位利用率大幅提升） |
| 2026-12-25 | `e5774a1` (Phase 4.2 细粒度补槽与高上限) | 30min | 同上（1800s，`--report-interval-secs 30 --windows-jsonl`，59 窗口；`cpu_avg=75.46%` / 窗口峰值 86.25%，`rss=313.0` / 峰值 315.2 MiB，`ktable=2,048/1,468`，`sample_ok=208,628` / `fail=177,352`，`new=2,250,437` / `ignored=555,361`，`gp_ok=3,776,730`，`meta_ok=224,693/1,548,611`，`infS/kb` 82.1%–87.4%，`rev_q=132,467/200,000`，`rev_drop=0`，`meta_rot=0`，`bp=0`，`hdrop=0`，`peer_busy=0`，`raw_drop=0`，`udp_err=107,841 / 4.56M pkts` (2.36%)，原始 `/var/tmp/bench_rm7_p42_1800*.json*`） | **124.82**（224,693 unique，dup=0；5 分钟分桶 121.0→127.8→127.1→125.7→122.1→126.2） | kept（新最佳 30min 基线，+2.2% vs Phase 4.1 122.17，5.64× `b57dc31` 22.12 门槛） |
| 2026-12-25 | `e5774a1` (Phase 4.2 细粒度补槽与高上限) | 4h | 同上（14400s，`--report-interval-secs 60 --windows-jsonl`，238 窗口；`cpu_avg=55.93%` / 峰 83.61%，`rss=356.1` / 峰 377.8 MiB，`ktable=2,048/1,249`，`sample_ok=2,901,785` / `fail=5,026,420`，`new=11,398,462` / `ign=37,401,810`，`gp_ok=20,241,811`，`meta_ok=1,305,901/9,926,287`，`meta_rot=0`，`bp=1`，原始 `/var/tmp/bench_rm7_p42_4h*.json*`） | **90.69**（1,305,901 unique，dup=0；逐小时 119.8→110.0→91.2→42.2，末 5m 18.64） | **superseded（前 2h 大幅领先，但 `L_max=1000` 过快抽干存活池并撞上 45m `visited_ips` 轮换锯齿饥饿，`fq→0`，由 Phase 4.2b 修复）** |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m 存活冷却 + `fq` 护栏) | 120s ×2 | 同上（`visited_ips` 15m/1M + `dead_ips` 6h/4M + Kanban `L_max=800` & `fq>=25%` 扩容门控；`cpu_avg=81.55% / 77.04%`，`cpu_peak=85.79% / 79.26%`，`rss_peak=242.8 / 248.0 MiB`，`ktable=2,048/1,068` & `2,048/796`，`sample_ok=11,698 / 12,298` (56.8%/58.5%)，`new=155,375 / 169,723`，`ign=11,468 / 11,185`，`gp_ok=236,509 / 251,649`，`bp=0`，`raw_drop=0`，`rev_drop=0`，原始 `/var/tmp/bench_rm8_p42b_120_r{1,2}*.json*`） | **100.04**（12,018） / **107.57**（12,917） | kept（连续两次达标，峰值 RSS 降 16 MiB） |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m 存活冷却 + `fq` 护栏) | 30min | 同上（1800s，`--report-interval-secs 30 --windows-jsonl`，59 窗口；`cpu_avg=76.73%` / 峰 86.93%，`rss=293.3` / 峰 295.2 MiB，`ktable=2,048/1,363`，`sample_ok=207,025` / `fail=158,188` (56.7%)，`new=2,283,516` / `ign=526,840` (81.3%)，`gp_ok=3,603,874`，`meta_ok=214,151/1,499,204`，`rev_q=130,723/200k`，`ip_rot=2`，`meta_rot=0`，`bp=0`，`hdrop=0`，`raw_drop=0`，原始 `/var/tmp/bench_rm8_p42b_1800*.json*`） | **118.96**（214,150 unique，dup=0；5 分钟分桶 109.0→122.4→122.4→123.3→119.5→119.0） | kept（5.38× `b57dc31` 22.12 门槛，`sample_hashes_new` 与新颖度均创 30m 新高） |
| 2026-12-25 | `5af6fa3` (Phase 4.2b 15m 存活冷却 + `fq` 护栏) | 4h | 同上（14400s，`--report-interval-secs 60 --windows-jsonl`，238 窗口；`cpu_avg=60.49%` / 窗峰 90.22%，`rss=365.1` / 峰 387.1 MiB，`ktable=2,048/1,302`，`sample_ok=3,935,450` / `fail=4,809,604` (45.0%)，`new=12,299,723` / `ign=54,781,432`，`gp_ok=21,845,245`，`meta_ok=1,416,380/10,743,893`，`rev_sched=1,174,147`，`rev_pop=1,022,880`，`rev_drop=85`，`rev_q=151,267/200k`，`kanban` 106→652，`ip_rot=16`，`ig_rot=0`，`meta_rot=0`，`bp=2`，`hdrop=0`，`peer_busy=0`，`raw_drop=0`，`udp_err=393,971 / 35.43M pkts` (1.11%)，原始 `/var/tmp/bench_rm8_p42b_4h*.json*`，紧凑时序 `docs/data/phase42b-4h.json`） | **98.36**（1,416,380 unique，dup=0；逐小时 118.2→110.6→92.5→72.5，末 5m 34.14） | kept（+2.75% vs Phase 4.1 95.73，+47.6% vs Phase 4 66.66，7.67× v0.2.12） |
| 2026-12-25 | `c00cfff` (Phase 4.3 被动 `get_peers` + Stage G 净化) | 120s ×2 | 同上（低水位被动 `inbound_get_peers` 补位 + Stage G `failed_peers` 前置过滤立即 depth-1 下探 + 自适应 $\tau_{\text{gp}}^*$ + Stage M 重试收紧 `<=10%` + 大户 1-strike 宽限重访；`cpu_avg=82.58% / 82.79%`，`cpu_peak=87.39% / 91.85%`，`rss_peak=259.0 / 248.1 MiB`，`meta_ok/proc=18.00% / 18.02%`，`no_peers=350 / 419`，`dead_pre_filt=115.5k / 116.7k`，`in_gp_enq=14,732 / 6,017`，`tau_gp=1052ms`，`hdrop=0`，`raw_drop=0`，原始 `/var/tmp/bench_rm9_p43_120_r{1,2}*.json*`） | **101.36**（12,185） / **107.51**（12,919） | kept（连续两次达标，`meta_ok/proc` 从 13.5% 跃升至 18.0%） |
| 2026-12-25 | `c00cfff` (Phase 4.3 被动 `get_peers` + Stage G 净化) | 30min | 同上（1800s，`--report-interval-secs 30 --windows-jsonl`，59 窗口；`cpu_avg=78.17%` / 窗峰 93.5%，`rss=292.9` / 峰 301.4 MiB，`ktable=2,048/1,190`，`sample_ok=211,318` / `fail=154,344` (57.8%)，`new=2,285,398` / `ign=566,621` (80.1%)，`gp_ok=3,844,899` (+6.7%)，`meta_ok=218,779/1,164,151` (**18.79%**)，`no_peers=6,681` (-98.2%，前置过滤 1.64M 死 peer)，`retries=147,790` (-65.4%)，`in_gp_enq=54,863`，`whale_grace=0`，`tau_gp=1025ms`，`rev_q=131,876/200k`，`ip_rot=2`，`meta_rot=0`，`ig_rot=0`，`bp=1`，`hdrop=0`，`raw_drop=0`，`udp_err=219,146` (4.22%)，原始 `/var/tmp/bench_rm9_p43_1800*.json*`） | **121.53**（218,779 unique，dup=0；5 分钟分桶 110.5→124.2→121.2→125.0→124.6→122.8） | kept（+2.16% vs Phase 4.2b 118.96，5.49× `b57dc31` 22.12 门槛） |
| 2026-12-26 | `c00cfff` (Phase 4.3 被动 `get_peers` + Stage G 净化) | 4h | 同上（14400s，`--report-interval-secs 60 --windows-jsonl`，238 窗口；`cpu_avg=61.53%` / 窗峰 90.29%，`rss=380.6` / 峰 398.0 MiB，`ktable=2,048/1,189`，`sample_ok=3,951,472` / `fail=4,481,243` (46.9%)，`new=12,481,516` / `ign=54,222,645` (18.7%)，`gp_ok=25,853,252` (+18.3%)，`meta_ok=1,433,024/7,991,932` (**17.93%**，+4.75pp)，`no_peers=16,257` (-99.44%，前置过滤 **8.73M** 死 peer)，`retries=3,805,331` (-31.6%)，`in_gp_enq=1,231,354`（H1 141k→H4 +487k），`whale_grace=1,433`，`tau_gp=1025ms`，`rev_q=167,610/200k`，末 30m `fq=1,273/1,578`，`kanban` 100→800，`ip_rot=16`，`ig_rot=0`，`meta_rot=0`，`bp=0`，`hdrop=0`，`raw_drop=0`，`udp_err=567,963` (1.45%)，原始 `/var/tmp/bench_rm9_p43_4h*.json*`，紧凑时序 `docs/data/phase43-4h.json`） | **99.51**（1,433,024 unique，dup=0；逐小时 115.2→108.6→95.2→79.5，末 30m **76.55**，末 5m **69.50**） | **kept（当前最佳 4h 基线，+1.17% vs Phase 4.2b 98.36，H4 +9.6%，末 5m 2.04×，7.76× v0.2.12）** |
| 2026-12-26 | `0d55629` (Phase 5c 分区虚拟 NodeID + 无锁 Responder + XOR 排序，分支实验) | 120s ×2 / 30min / 4h | 同上（16-bit 分区虚拟 ID + 闭环 `passive_promote` + 无锁批处理 Responder + `res_nodes` XOR 排序；120s: `105.12 / 107.11`；30m: `122.10` (`219,805` unique，`meta_ok/proc=19.77%`，`q_drop=0`)；4h: `cpu_avg=62.74%` / 峰 92.88%，`rss_peak=391.3 MiB`，`gp_fail=7,482,351` (24.4%，+75.7%)，`gp_ok=23.15M`，`valid_ann=102,962`，`in_gp=8.10M`，`q_drop=0`，`udp_err=503,871` (1.30%)，原始 `/var/tmp/bench_rm10_p5c_*`） | 30m: **122.10**；4h: **95.24**（1,371,463 unique，dup=0；逐小时 115.9→102.1→92.7→70.8，末 5m 37.27） | **not merged（4h 退化 -4.27/s：XOR 重排将 Sybil/失活节点排到前排导致 `gp_fail +75.7%`）** |
| 2026-12-26 | `1acd379` (Phase 5d 撤销 XOR 排序 + 放宽闭环温控，分支实验) | 120s ×2 / 30min / 4h | 同上（撤销 `res_nodes` XOR 重排，`passive_promote` QPS 门槛 `900/1200`；120s: `102.98 / 99.33`；30m: `117.13` (`210,847` unique，`gp_fail=17.2%`，`rss_peak=284.9 MiB`)；4h: `cpu_avg=59.23%` / 峰 89.93%，`rss_peak=363.1 MiB`，`gp_fail=4,591,293` (15.0%，已修复)，`valid_ann=144,920` (5.23×，`dir_ok=5,596`)，`in_gp=11.06M` (2.44×)，`q_drop=0`，`udp_err=802,258` (1.73%，+41%)，Kanban `Ls` 被压至 `100→153→290→582`，`samp_ok=3.15M` (-20.3%)，`new=10.78M` (-13.6%)，原始 `/var/tmp/bench_rm10_p5d_*`） | 30m: **117.13**；4h: **86.01**（1,238,518 unique，dup=0；逐小时 106.6→85.7→78.9→73.2，末 5m 68.32） | **not merged（单核单 socket 证伪：虚拟 ID 招来 +760 万入站包致内核 UDP 丢包 +41% 并腰斩主动 `Ls`，净 ROI 为 `-54:1`；仅无锁 Responder 与降频 `put_hash` 为正收益）** |
| 2026-12-27 | `c00cfff` (Phase 4.3 `main` 24h 超长跑验证) | 24h | 同上（86400s，`--report-interval-secs 60 --windows-jsonl`，1,427 窗口；`cpu_avg=36.72%`，`rss=432.5` / 峰 `463.1 MiB`（H09–H24 稳定 429.7–432.5 MiB 零泄漏），`ktable=2,095/1,218`，`sample_ok=29,589,728` / `fail=36,008,746`，`new=31,958,134` / `ign=493,662,822` (6.08%)，`in_gp_enq=14,009,801`（H13–H24 达 157–240/s 逆周期托底），`gp_ok=95,188,035`，`dead_pre_filt=21.43M`，`meta_ok=2,692,946/17,131,081` (**15.72%**)，`no_peers=33,021`，`whale_grace=54,443`，`ig_rot=5`，`meta_rot=1`（H24 触发），`bp=4`，`hdrop=0`，`raw_drop=0`，`peer_busy=0`，`udp_err=807,621`，原始 `/var/tmp/bench_rm9_p43_24h*.json*`，紧凑时序 `docs/data/phase43-24h.json`） | **31.17**（2,692,946 unique，dup=0；前 4h 99.49/s，H05–H08 47.7→21.0，H09–H24 9.3–18.7，末 6h **13.07**，末 1h **10.38**） | **kept（新全历史 24h 纪录，+57.8% vs Phase 2 19.75/s，4.60× v0.2.9 6.78/s；实证 Section 7.1 存量→出生率相变）** |
| 2026-12-27 | `e57edb3` | 120s | Phase 6 · `120-r1` · `--observe-recovery` | **105.69/s** (12,703 unique) | 被动观测 |
| 2026-12-27 | `e57edb3` | 120s | Phase 6 · `120-r2` · `--observe-recovery` | **106.80/s** (12,827 unique) | 被动观测 |
| 2026-12-28 | `e57edb3` | 86400s | Phase 6 · `24h` · `--observe-recovery` | **31.42/s** (2,714,664 unique) | 被动观测 |
| 2026-12-29 | `0835ea9` | 86400s | Phase 6 Detail · 24h | **31.07/s** (2,684,171 unique) | 被动观测 |
| 2026-12-29 | `7baf567` | 120s | Phase 6.1 · 120-r1 | **86.03/s** (10,340 unique) | 吞吐检查 |
| 2026-12-29 | `7baf567` | 120s | Phase 6.1 · 120-r2 | **89.05/s** (10,702 unique) | 吞吐检查 |
| 2026-12-29 | `7baf567` | 660s | Phase 6.1 · 660 | **110.62/s** (73,025 unique) | 吞吐检查 |
| 2026-12-29 | `7baf567` | 1800s | Phase 6.1 · 1800 | **117.84/s** (212,131 unique) | 吞吐检查 |
| 2026-12-30 | `7baf567` | 86400s | Phase 6.1 · 24h | **31.18/s** (2,693,832 unique) | 随机对照 |
| 2026-12-31 | `755de67` | 120s | Phase 6.2 · 120-r1 | **99.52/s** (11,955 unique) | 吞吐检查 |
| 2026-12-31 | `755de67` | 120s | Phase 6.2 · 120-r2 | **101.84/s** (12,232 unique) | 吞吐检查 |
| 2026-12-31 | `755de67` | 660s | Phase 6.2 · 660 | **114.35/s** (75,482 unique) | 吞吐检查 |
| 2026-12-31 | `755de67` | 1800s | Phase 6.2 · 1800 | **116.73/s** (210,139 unique) | 吞吐检查 |
| 2026-12-31 | `755de67` | 18000s | Phase 6.2 · 5h | **80.94/s** (1,456,868 unique) | 随机对照 |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R1 | **57.86/s** (6,980 unique) | 加速验证 |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R2 | **59.12/s** (7,175 unique) | 加速验证 |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R3 | **11.28/s** (1,357 unique) | 加速验证 |
| 2027-01-01 | `3350bc9` | 120s | Phase 6.3 HK · R4 | **11.72/s** (1,410 unique) | 加速验证 |

> 以后每轮测试都必须往这张表追加新行，并同步更新对应图表和 `optimization-history` 文档。

## Phase 6.3 · HK 加速验证

在有来源节点和真实 TCP 尝试的抽样 Hash 首次失败时随机分组。两组均可在冷却后再次遇到 Hash 时查询一次。实验组额外定时复查，每轮只连接一个未尝试的 Peer，成功即停止。未收到再次出现信号的 Hash 也有机会被复查。

原测试机使用 10 秒冷却，在失败后 20、40 秒复查，随访 60 秒。正式版为 5、10、20、30 分钟。短测只验证流程，不能与主机的正式结果直接排名，全天净增益待验证。

总量等于去重数。metadata_success 在输出前计数，可能高于截止时收到的条数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

R1、R2 使用默认节点队列容量 4096，共 37 次预算拒绝，额外查询为零。R3、R4 单独将队列容量限制为 2，保留原有资源保护，仅用于排查调度。 `--frontier-queue-cap 2`

12 次定时查询全部收到回复，只有一次返回未试过的 Peer，随后发起的 TCP 连接未取得校验成功的元数据。当前仅验证调度流程。**经验** · 分别核对可用预算、有效新 Peer 和最终产出，再决定是否扩大重试。缩小队列仅用于诊断。

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 | 6,980 / 6,980 | 57.86 | 86.11 / 87.07 | 182.67 / 194.60 | 2,109 / 876 | 4,588 | 75,979 / 5,117 | 135,140 |
| R2 | 7,175 / 7,199 | 59.12 | 85.93 / 90.48 | 200.76 / 200.76 | 2,084 / 725 | 4,744 | 76,440 / 5,959 | 137,030 |
| R3 | 1,357 / 1,357 | 11.28 | 34.82 / 38.17 | 140.23 / 140.23 | 2,048 / 711 | 1,058 | 14,123 / 481 | 28,503 |
| R4 | 1,410 / 1,410 | 11.72 | 40.62 / 44.33 | 148.30 / 148.30 | 2,071 / 636 | 1,128 | 15,389 / 499 | 30,415 |

| 轮次 | 分配实验 / 对照 | 实验成功 / 随访 | 对照成功 / 随访 | 预算拒绝 | 定时查询 | 定时 TCP | 定时成功 | 其中先于常规补抓 |
|---|---|---|---|---|---|---|---|---|
| R1 | 9 / 10 | 0 / 6 | 0 / 6 | 16 | 0 | 0 | 0 | 0 |
| R2 | 14 / 14 | 0 / 8 | 0 / 8 | 21 | 0 | 0 | 0 | 0 |
| R3 | 3 / 2 | 0 / 1 | 0 / 1 | 0 | 5 | 0 | 0 | 0 |
| R4 | 6 / 5 | 0 / 3 | 0 / 3 | 0 | 7 | 1 | 0 | 0 |

原始文件 · `/var/tmp/phase63hk-f7fe0d2-20270101/120-r{1,2,3,4}.{summary.json,jsonl}` · `--scheduled-recovery-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · [HK 时间参数补丁](data/phase63-hk-smoke.patch) · [R1](https://dhtrawl.github.io/page/#phase63hk-120-r1) · [R2](https://dhtrawl.github.io/page/#phase63hk-120-r2) · [R3](https://dhtrawl.github.io/page/#phase63hk-120-r3) · [R4](https://dhtrawl.github.io/page/#phase63hk-120-r4)

## 资源恢复实验

[交互数据与完整窗口](https://dhtrawl.github.io/page/#phase62-5h) · 两次 120 秒运行均短于 300 秒冷却，仅验证吞吐和采集。

Phase 6.2 的 660 秒测试中，实验组 5 个 Hash 全部受预算限制。30 分钟均速为 116.73 条/秒，通过 22.12 条/秒回归门槛，比 Phase 6.1 同时长单次结果低 0.94%。实验组与对照组各 23 个 Hash，预算限制阻止了 22 次尝试，另一次查询收到回复但未返回可用 Peer。两轮均未发起额外 TCP 连接，均无完整 30 分钟随访，恢复率待验证。

**Phase 6.2 · 5 小时**　实验组 2,370 个 Hash，对照组 2,369 个。完整随访 30 分钟后，实验组恢复 14/2223 (0.63%)，对照组 0/2222 (0.00%)。预算拒绝 1,115 次，仍按原分组统计。额外查询 1,267 次，其中 1,247 次收到回复，784 次返回可用 Peer，342 次包含未尝试的 Peer。额外 TCP 连接 330 次，校验成功 17 次。校验总数包含随访不足的尝试。

按最接近整点的累计窗口差分，Phase 6.2 第 5 小时为 36.53 条/秒，Phase 6.1 的 24 小时测试同段为 53.35 条/秒。每秒新 Hash 数分别为 329.11 和 495.19，每秒完成的元数据任务分别为 229.43 和 326.40，唯一产出与完成任务之比分别为 15.92% 和 16.34%。不同日期的单次对比无法确定吞吐差异的原因。

Phase 6 Detail 观察到 1,876 个失败后出现未尝试 Peer 的抽样 Hash，其中 1,766 个完成了 30 分钟随访，成功数为 0。

Phase 6.1 在第二层去重时按来源和运行时段随机分组。在完成 30 分钟随访的 Hash 中，实验组恢复 61/957（6.37%），对照组恢复 0/963。共分配 1,008 / 1,012 个 Hash，随访不足的 51 / 49 个不进入该比率。预算拒绝 95 次，仍按原分组统计。额外 TCP 尝试 913 次，校验成功 63 次。这个计数不要求完整随访。不同日期的全机吞吐差异不能归因于恢复操作。

Phase 6.2 将随机分组提前到第一层采样去重，沿用 1/1024 抽样和 300 秒冷却。实验组只向本次采样来源额外查询一次，最多连接一个未试过的 Peer。对照组保留常规抓取流程。两轮的入组条件不同，分别比较每轮内两组的 30 分钟恢复率。全天收益待验证。

各轮均为 `scaling_factor=10` · `--allow-ipv6 --get-peers-timeout-ms 2000` · 6 Detail `--observe-recovery` · 6.1 `--recovery-trial` · 6.2 `--early-recovery-trial`.

下表各轮总量、去重数及 metadata_success 相同，重复数均为 0。CPU 为均值和窗口峰值，RSS 为结束值和峰值。

| Phase · run | 总量 = 去重 = metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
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

测试机上的原始目录按版本排列，文件名为 `<run>.summary.json` / `<run>.jsonl`

- `/var/tmp/phase6-detail-0835ea9-20261228/`
- `/var/tmp/phase61-7baf567-20261229/`
- `/var/tmp/phase62-8e86460-20261231/`

## Phase 6 被动恢复观测

以 24 小时内抓到的不同种子数验收。两轮长测首末四小时对比中，每秒完成的元数据任务数下降对应约 81%–82% 的对数吞吐降幅。详见[抓取率分解与跨轮回放](./math-model-and-optimization.md)第 1.1 节。

原始 24h 文件的[离线回放](./observability-math.md)核对到 4,637,457 次去重跳过和 147,375 次原有重试成功。旧日志缺少未试端点信息。

测试机上的纯抓取任务使用单 Tokio 工作线程。两次短测每 30 秒报告一次，仅检查采样，均短于 300 秒门槛。24 小时任务于北京时间 2026-12-27 22:42:26 至 12-28 22:42:26 运行，每 60 秒报告一次。

| 指标 | 120-r1 | 120-r2 | 24h |
|---|---:|---:|---:|
| 总数 / 去重数 | 12,703 / 12,703 | 12,827 / 12,827 | 2,714,664 / 2,714,664 |
| CPU 均值 / 窗口峰值 (%) | 79.33 / 86.00 | 84.25 / 93.62 | 37.88 / 89.23 |
| RSS 末值 / 峰值 (MiB) | 237.87 / 237.87 | 240.38 / 240.38 | 438.63 / 463.86 |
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

24 小时样本中，首次失败的 12,651 个 Hash 有 2,840 个（22.45%）在至少 300 秒后遇到元数据去重拦截，其中 2,802 个来自查询结果，42 个来自宣告，4 个两者都有。受阻后在本轮内成功的为 0。首次失败后成功的 158 个包含即时重试。 候选可能包含旧 Peer，晚入组的观察期较短。额外重试的净收益待对照验证。

24 小时均速从 Phase 4.3 的 31.17/s 到本轮的 31.42/s（+0.81%），两轮均无重复。单次公网对比无法分离探针开销和网络变化。

原始目录 `/var/tmp/phase6-e57edb3-20261227/` · `{120-r1,120-r2,24h}.summary.json` / `{120-r1,120-r2,24h}.jsonl` · [配置与测试数据](./data/phase6.json)

## 测试条件

除特别说明外，DHT 纯爬虫基准均在该环境执行：

- 远端测试机：`<bench-host>`（Proxmox 虚拟机）
- 规格：1 vCPU / 512 MiB 内存 / Debian 12
- 无数据库、无 HTTP/WebUI、无分类器，纯 DHT crawl
- 真实公网 DHT 网络
- `scaling_factor=10`
- 标准时长：**120s**

关于 90s 与 120s 的差别：迭代过程中为了快速反馈大量使用了 90s 测试；90s 结果受启动爬升、短时网络波动影响更大，同一个配置下 90s 与 120s 的条/s 可能明显不同，不能直接混用。验收和横向比较统一使用新的 120s 实测；即使是 120s，单次结果也会随 DHT 节点、peer 可达性和网络状况波动，比较时应保持相同命令、相同主机和相同配置。

## 标准命令

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 120 \
  --scaling-factor 10 \
  --report-interval-secs 20 \
  --json
```

常用参数：

| 参数 | 默认值 | 说明 |
|---|---:|---|
| `--duration-secs` | `120` | 抓取测试时长（秒） |
| `--scaling-factor` | `10` | 爬虫并发扩展系数 |
| `--report-interval-secs` | `10` | 时间序列采样间隔（秒） |
| `--listen` | `0.0.0.0:3334` | DHT UDP 监听地址 |
| `--allow-ipv6` | 关闭 | 是否启用 IPv6 节点/peer |
| `--bootstrap` | 内置节点 | 逗号分隔的 bootstrap 节点，覆盖默认列表 |
| `--metadata-timeout-ms` | `6000` | 元数据 peer 请求超时 |
| `--meta-info-timeout-ms` | `15000` | 单个 info_hash 元数据总预算 |
| `--dht-query-timeout-ms` | `4000` | DHT 查询超时 |
| `--json` | 关闭 | 输出完整 JSON（包含计数器、样本和时间序列） |

`dhtrawl-bench` 不内嵌 Web 前端资源，不会请求 `/webui/assets`，因此测到的是核心爬虫吞吐，不包含浏览器/前端开销。

## 优化历程里程碑

以下是同一台远端测试机上的真实 DHT 抓取结果（`scaling_factor=10`）：

| 阶段 | 主要改动 | 时长 | 速率（条/s） | 备注 |
|---|---|---:|---:|---|
| 基线 | 完整应用前的初始真实基线 | 120s | 2.16 | 起始基线 |
| 1 | metadata 并发、get_peers 回退、非阻塞 hash 投递 | 90s | 5.74 | 首批优化 |
| 2 | 独立采样信号量、KTable 节点去重、满表前置检查 | 90s | 6.18 | 发现节点池/调度瓶颈 |
| 3 | 全链路并发扩展与 metadata 并发提升 | 90s | 13.44 | 吞吐大幅提升 |
| 4 | 并发提升到 850 级、缓存/队列扩容 | 90s | 17.00 | 接近 1,000 条/分 |
| 5 | 私有/非法/IPv6 peer 过滤与阶段计数器 | 90s | 17.45 | 继续稳定提升 |
| 6 | 缓存排序修复、采样间隔与节点池调整 | 120s | 19.61 | 首次 120s 超过 1,000 条/分 |
| 7 | peer connect timeout 800ms、metadata 重试、去重统计 | 90s | 23.87 | peer 连接失败管理 |
| 8 | UDP `SO_RCVBUF=8MB` 消除接收缓冲丢包、启动爬升优化 | 90s | 28.13 | 发现并修复 RcvbufErrors |
| 9 | KTable `NODES_K=640`、采样节点池扩大、间隔调整 | 90s | 31.25 | 减少重复采样 |
| 10 | 最终 120s 验收 | **120s** | **32.95** | **3,954 条 / 120s ≈ 1,977 条/分，CPU 63%，RSS 113 MB** |

最终 120s 实测的关键资源：1 vCPU 上 CPU 约 63%，进程峰值 RSS 约 113 MB，主机网络接收约 2.7 MiB/s；结果中 `unique_torrents=3954`，没有重复计数。

详细优化说明与无效/回退方向见 [optimization-history.md](./optimization-history.md)。

## 长跑（steady state）测试 —— 660 秒

测试条件：`<bench-host>`（1 vCPU / 512 MiB / Debian 12），无数据库、无 HTTP/WebUI，真实 DHT，`scaling_factor=10`。

标准命令：

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 660 \
  --scaling-factor 10 \
  --report-interval-secs 60 \
  --json
```

### 修复前（baseline，660s）

- 总量：**12,023 torrents**
- 均速：**18.22 条/s（1,093 条/分）**
- 末段跌到 **7 条/s**

| 时间桶 | 60s | 120s | 180s | 240s | 300s | 360s | 420s | 480s | 540s | 600s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 速率（条/s） | 31.5 | 33.1 | 32.0 | 22.1 | 19.9 | 13.2 | 11.9 | 11.0 | 10.0 | 7.4 |

根因：`sample_hashes_new` 从 **316/s → 75/s**，`sample_hashes_ignored` 从 **17/s → 200–296/s**；KTable 节点池在 **9,344 → 8,838** 之间回落，且新节点被拒（`k_rej` 600+/s）。重复采样旧节点和节点池枯竭导致新 hash 供给衰减。

### 修复后（commit `115b125`，660s 窗口）

- 总量：**18,748 unique torrents**
- 均速：**28.41 条/s（1,704 条/分）**
- 在 **660s 窗口内**末段保持 **22–28 条/s**；但后续 30 分钟验证在约 t≈671s 再次出现断崖（29.7 → 7.8 条/s），随后由 `3665fa0`（采样 claim、低水位 fallback、旧节点淘汰）与 `b57dc31`（fallback 补满 batch）修复。不要把这 660s 结果理解为可无限持续的稳态；更长期结果见下方「5 小时超长测试」。
- 资源：CPU **57.7%**，RSS **118 MB**，峰值 **127.8 MB**，无 OOM、无 panic

| 时间桶 | 60s | 120s | 180s | 240s | 300s | 360s | 420s | 480s | 540s | 600s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 修复前速率（条/s） | 31.5 | 33.1 | 32.0 | 22.1 | 19.9 | 13.2 | 11.9 | 11.0 | 10.0 | 7.4 |
| 修复后速率（条/s） | 29.8 | 31.7 | 38.7 | 30.6 | 29.4 | 27.4 | 27.3 | 22.7 | 23.2 | 27.7 |
| 修复后 new/s | 289 | 294 | 309 | 272 | 244 | 254 | 242 | 194 | 219 | 241 |
| 修复后 ignored/s | 20 | 37 | 66 | 58 | 67 | 71 | 67 | 87 | 82 | 90 |
| 修复后 KTable 节点 | 8,083 | 11,511 | 12,868 | 13,310 | 13,507 | 13,628 | 13,688 | 13,760 | 13,836 | 13,891 |

修复内容要点：

- 采样节点调度：记录 `last_sampled_at` / `last_new_hash_at` / `no_new_samples`；无新 hash 节点指数退避 **300s → 6h**；遵守节点返回的 `interval`（**60s–6h**）；优先最久未采样节点。
- KTable：`NODES_K` 从 **640 → 1280**，节点池从约 **9k → 约 13.9k**。
- 发现流程：先判断 KTable 是否可接收，再写入 seen 缓存，避免被拒绝节点污染去重集合。
- 采样背压：队列变浅时采样批次从 **60 → 10**。

## 5 小时超长测试（18000s）

测试条件：`bench-host`（1 vCPU / 512 MiB / Debian 12，Proxmox 虚拟机），无数据库、无 HTTP/WebUI，真实 DHT，`scaling_factor=10`；30s 分桶共 **588 个 samples**。使用 `b57dc31` 构建的 bench3。

命令：

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 18000 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

### 整体指标

- 总量：**210,421 torrents**（unique 210,421，duplicate 0）
- 均速：**11.69 条/s = 701 条/分**
- CPU 平均：**32.6%**
- 峰值 RSS：**198.85 MB**（起始约 130 MB → 结束约 196 MB）
- 网络：rx 总 **16.26 GB**（平均约 **903 KB/s**）
- 采样未饿死：`sample_ok` 稳定 **36–39/s**
- 去重饱和：`sample_hashes_new` **164 → 79/s**，`sample_hashes_ignored` **208 → 291/s**
- 下游：`get_peers_ok` **333 → 154/s**，`metadata_success` **18 → 8.7/s**
- KTable 节点：**13.4k → 9.8k**（末尾 **9,903**）

### 每小时数据

| 时段 | torrents | 速率（条/s） | 速率（条/分） |
|---|---:|---:|---:|
| 0–60 min | 64,635 | 17.95 | 1,077 |
| 60–120 min | 42,280 | 11.74 | 704 |
| 120–180 min | 37,592 | 10.44 | 626 |
| 180–240 min | 34,485 | 9.58 | 575 |
| 240–300 min | 31,359 | 8.71 | 523 |

### 趋势与原因

- 前 10 分钟峰值约 **35.4 条/s**，随后缓慢递减；末段在 **7.9–8.8 条/s**，第 5 小时平均 **8.7 条/s（523 条/分）**。
- 递减**不是采样调度饿死**：`sample_ok` 始终稳定在 36–39/s，采样任务一直在运行。
- 原因是**重复 hash 占比升高（去重饱和）**：`sample_hashes_new` 从 164/s 降到 79/s，`ignored` 从 208/s 升到 291/s，导致 `get_peers`/`metadata` 有效产出下降；节点池也随淘汰从 13.4k 降到 9.8k。
- 后续针对节点池换血的 `f3fd18e`（stale TTL 淘汰、高水位门控、`find_node` 独立信号量）在 bench4 30 分钟验证中回归（**14.48 条/s**，t≈489s 掉到 3–6 条/s；bench3/`b57dc31` 为 22.12 条/s），已 **revert**；当前基准仍为 `b57dc31`。

## 24 小时超长测试（86400s）

测试条件：`bench-host`（1 vCPU / 512 MiB / Debian 12，Proxmox 虚拟机），无数据库、无 HTTP/WebUI，真实 DHT，`scaling_factor=10`；60s 分桶共 **1,426 个 samples**，2026-12-17 07:06 → 2026-12-18 07:06（CST）连续运行 24 小时。构建版本 `0.2.9`。

命令：

```bash
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 86400 \
  --scaling-factor 10 \
  --report-interval-secs 60 \
  --json > long24h.json
```

原始数据：[`docs/data/long24h.json`](./data/long24h.json)（逐 60s 时序 + 最终 `crawl_stats`）。

> 说明：24h 测试在 `bitmagnet-rs` v0.2.9 上完成；`dhtrawl` 的爬虫核心（`src/dhtcrawler`、`src/dht`、`src/protocol`）与该版本一致（仅移除 `pre_classify`、bench 改名为 `dhtrawl-bench`），因此本结果直接适用于 `dhtrawl`。

### 整体指标

- 总量：**585,936 torrents**（unique 585,936，duplicate 0）
- 均速：**6.78 条/s = 407 条/分**
- 首分钟峰值 **38.8 条/s**，单分钟最高 **47.3 条/s**；末小时平均 **4.2 条/s**
- CPU 平均：**25.9%**
- RSS：结束 **273 MiB**，峰值 **292.6 MiB**
- 网络：rx **45.3 GB**（平均约 525 KB/s），tx **5.8 GB**
- 文件 **22,516,094** 个；metadata 24.6 GB
- KTable 末尾节点 **9,485** / hash **1,019**；全程无 panic / OOM

### 每小时数据

| 时段 | torrents | 速率（条/s） | 速率（条/分） |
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

### 趋势与原因

- 采样始终没有饿死：`sample_ok` 全程 **36–41/s**，与 5h 一致。
- 衰减来自重复 hash 占比升高（去重饱和）：`sample_hashes_new` 从 **157/s（h00）降到约 59–64/s**，`sample_hashes_ignored` 从 **225/s 升到约 300/s**；下游 `get_peers_ok` 316/s → 114/s，`metadata_success` 17.1/s → 4.2/s。
- 资源侧稳定（CPU、RSS、KTable 节点都在正常区间），不是资源耗尽；24h 末段仍维持约 4.2 条/s（255 条/分），低于 120s 短测的 32.95 条/s，长期去重饱和问题仍在，后续需要继续优化节点池换血 / 重复 hash 过滤。

### Phase 0 观测探针（零行为改动）

在 `f5d699f` 基础上仅新增只读诊断计数器与快照（`node_sem_skipped` 分来源、`sample_fail` 分 timeout/KRPC/other、`sample_empty_responses`、`sample_fallback_*`、`ignore_hashes_rotations`、入站 RPC 计数、`ktable_diag`、`udp_rcvbuf_errors_delta`），不改变抓取/调度行为。

- 120s ×2：**39.81 条/s（4,777 条）**、**41.77 条/s（5,015 条）**；峰值 RSS 114.6 / 125.6 MiB；`udp_rcvbuf_errors_delta=0`。
- 1800s：**23.29 条/s（41,925 unique，duplicate 0）**，CPU 53.4%，峰值 RSS 167.0 MiB，`ktable_nodes` 末尾 12,113，`udp_rcvbuf_errors_delta=0`。t≈605s 出现与 24h 一致的断崖（40.09 → 9.28 条/s），后半程回升到约 15 条/s。
- 1800s 关键诊断分布（全窗口累计）：
  - `node_sem_skipped` 148,867：`discovered` 148,556（99.8%）、`find_node` 311、`old_ping` 0、`bootstrap` 0；`sample_sem_skipped` 0。
  - `sample_ok` 64,081，`sample_fail` 14,376：`timeout` 12,294（85.5%）、`krpc` 2,082（14.5%）、`other` 0。
  - `sample_empty_responses` 30,365 / 64,081 = **47.4%**（近半数成功响应 samples 为空）。
  - fallback 采样 27,237 / 78,480 = **34.7%**；其中 `sample_fallback_zero_new` 23,347（占 fallback 85.7%），`sample_fallback_hashes_new` 47,930，`sample_fallback_hashes_ignored` 183,035。
  - `sample_hashes_new` 378,563；`sample_hashes_ignored` 291,983；`metadata_duplicate_skipped` 12,789；`ignore_hashes_rotations` 0。
  - `ktable_diag_end`：`bep51_yes=10,183`、`bep51_no=1,862`（15.4%）、`bep51_unknown=68`、`unproductive_nodes=1,691`、`full_buckets=6`、`unique_slash24=10,529`、`max_slash24_nodes=86`。
  - 入站 RPC 1800s：`inbound_announce_peer=59`（valid 52，约 0.03/s）、`inbound_get_peers=1,381`、`inbound_find_node=567`、`inbound_ping=803`、`inbound_sample_infohashes=1,002`。
- 结论：`sample_fail` 以 timeout 为主；空响应与 fallback 早采零新 hash 比例很高，`Bep51::No` 已占 15.4%；入站 `announce_peer` 约 0.03/s，未达到 Phase 4 触发门槛（≥5/s）；`old_ping` 未触发 permit 争抢；无 UDP 接收缓冲丢包。

### Phase 1 结构止血（`6ecd03d`、`ca30ab2`、`b30b1c2`）

- **Phase 1a（`6ecd03d`）**：将无界 `DashMap<Id, ()>` `metadata_seen` 替换为 2 代旋转 Bloom Filter（6M @ 0.1% FP，24h 轮换，~21.6 MiB 封顶），轮换时原地复用上一代缓冲避免 3 代内存尖峰，并将 `IgnoreHashes` 默认扩至 4M / 12h（~14.4 MiB 封顶），新增 `metadata_seen_rotations` 计数。实测 120s ×2 **34.45 / 36.83 条/s**，1800s **23.14 条/s（41,649 unique）**，CPU 54.6%，峰值 RSS 170.8 MiB。
- **Phase 1b（回退实验）**：同时尝试“fallback 早采得 0 新 hash 不累加 `no_new_samples`”与“优先淘汰 `Bep51Support::No`”。120s ×2 为 38.47 / 32.83 条/s，但 1800s 跌至 **16.31 条/s（末段 2.87 条/s）**，已回滚。根因：`sample_empty_responses` 高达 58,876/80,269（73.3%），禁用 fallback 惩罚后空样本节点无法淘汰（`evict` 从 22,806 腰斩至 11,078），t=795s 后池子被空节点锁死。
- **Phase 1b-v2（`ca30ab2`）**：仅保留优先淘汰 `Bep51Support::No` 节点（保留 fallback 换血）。120s ×2 **37.32 / 37.82 条/s**；1800s **23.90 条/s（43,012 unique，末段 16.04/s）**，`sample_hashes_new` 增至 416,444（+10.0%），`bep51_no` 从 1,845 降至 **1**，CPU 55.8%，峰值 RSS 175.7 MiB。
- **Phase 1c（`b30b1c2`）**：`old_nodes_ping_loop` 单批上限从无界改为 `64`。120s ×2 **33.64 / 36.51 条/s**；1800s **23.51 条/s（42,322 unique，末段 15.47/s）**，CPU 56.0%，峰值 RSS 175.3 MiB，`old_ping_skip=0`。

### Phase 2 跨键空间 `SampleFrontier` + 直采 + Splider 前缀轮巡（`78309ad`）

彻底解耦「KTable 路由表」与「BEP-51 全网采样 Frontier」：新建 `SampleFrontier`（有界 32,768 FIFO 队列 + 8,192 复采最小堆 + 4M/6h 原地复用旋转 IP Bloom Filter ~14.4 MiB），跳过前置 `ping` 与单原点 `KTable::would_accept` 直接对新鲜节点发 `sample_infohashes`（一包三用），并采用 16-bit 位反转前缀 `SpliderTargetGen` 均匀扫遍全 160-bit 键空间；KTable 保持轻量（≤2,048 节点）仅用于 `get_peers` 与低水位补给。

- **120s ×2**：**42.07 条/s（5,053 unique，峰值 RSS 123.9 MiB）**、**43.14 条/s（5,177 unique，峰值 RSS 144.4 MiB）**；新 hash 占比 **93.0%**，`ping` 削减 90%，`udp_rcvbuf_errors` 增量 **0**。
- **1800s**：**46.66 条/s（83,988 unique，较 22.12/s 基线 +110.9%）**，末段维持 **44.84 条/s**（消除 t≈600s 断崖，为旧版末段 15.47/s 的 **2.9 倍**）；`sample_ok=70,311`，`sample_hashes_new=770,617`（新 hash 占比 84.6%），`get_peers_ok=1,512,127`，`ping=6,426/785`（削减 **96.5%**）；CPU 75.7%，峰值 RSS **163.3 MiB**（结束 147.4 MiB，后半程平稳 ~150 MiB），`udp_rcvbuf_errors` 增量 **0**。
- **4h**（原始数据 [`docs/data/phase2-4h.json`](./data/phase2-4h.json)）：**39.35 条/s（566,650 unique，为 v0.2.12 4h 12.83 的 3.07×）**；逐小时 44.4 → 44.9 → 37.5 → 30.8，末 5 分钟 27.9；CPU 62.0%，峰值 RSS 188.7 MiB；`sample_fallback_total=0`，`ktable_rejected=889`。
- **24h**（原始数据 [`docs/data/phase2-24h.json`](./data/phase2-24h.json)）：**19.75 条/s（1,706,336 unique，2.91× v0.2.9 的 6.78）**；逐小时 50.6 → 41.1 → 33.5 → 27.8 → … → 9.6（第 24 小时），末 5 分钟 9.05；CPU 37.2%，峰值 RSS 239.2 MiB。`sample_ok` 2,153,701 / 派发 6,199,960（34.7%），`sample_fail_timeout` 3,967,182（占 fail 98%），`metadata_success` 1,706,336 / processed 11,876,660，`IgnoreHashes` 轮换 4 次，`frontier_dropped_full` 177,638,447，`sample_fallback_total` 仍为 0。
- **衰减仍在**：4h 从 44.9 掉到 30.8、24h 从 50.6 掉到 9.6 —— 上游 `sample_ok/s` 滑坡（4s 超时把 `sample_sem=200` 占满 86%→89%）叠加单样本新鲜度下降（前 4h 采出 450 万新 hash）。下一步 Phase 2.5 计划用 2s 采样短超时 + 更浅的 Frontier 队列针对修复。

### Phase 2.5：2s 采样短超时 + 4,096 LIFO Frontier + KTable/Bloom 隐性瑕疵修复（`9d59dab` / `5dc10be` / `ccdf85f` / `095f3c8`）

按严格逐项 A/B（每项独立 commit，120s ×2 → 1800s 门禁 ≥ 46.66 条/s → 4h 长跑 ≥ 39.35 条/s）在 `nathk1` 实测落地：

- **Item 1（`9d59dab`）：Frontier 直采 `sample_infohashes` 独立短超时 4s → 2s**（可配置 `--frontier-sample-timeout-ms`，保留默认 4s `query_timeout` 供其他请求使用；非拥塞 tick `max_batch` 40 → 64）：
  - 120s ×2：**46.51 / 49.16 条/s**（`sample_ok` 49.8 / 49.1 /s，CPU 71.8% / 72.8%）；
  - 1800s：**53.93 条/s（97,070 unique，+15.6% vs 46.66）**，`sample_ok=88,688`（49.3/s），`sample_fail_timeout=77,669`，`sample_sem_skipped=0`，`sample_hashes_new=976,891`，CPU 76.9%，峰值 RSS 160.8 MiB。
- **Item 2（`5dc10be`）：Frontier 队列 32,768 → 4,096 + LIFO 出队**（消除 ~6.6 分钟 FIFO 排队老化；120s ×2 A/B：`4096 LIFO` 48.80 / 47.65 均值 48.23 略优于 `4096 FIFO` 45.68 / 50.67 均值 48.18 且方差更小）：
  - 1800s（4096 LIFO）：**55.16 条/s（99,290 unique，+18.2% vs 46.66）**，`sample_ok=89,515`（49.7/s），`sample_fail_timeout=80,110`，`sample_sem_skipped=0`，`sample_hashes_new=987,737`，CPU 79.1%，峰值 RSS **150.7 MiB**。
- **Item 3a（`ccdf85f`）：`get_peers_request` 在 Frontier 模式下限写 KTable（`< 2,048`）**：
  - 120s ×2：**48.33 / 47.04 条/s**，`ktable_nodes_end` 从 6.6k–12.9k 稳定回落至 **2,048 / 2,065**，消除 ~628/s 无效 KTable 写锁。
- **Item 3b（`095f3c8`）：`IgnoreHashes` 默认 Bloom 扩至 16M / 0.5% FP / 24h**（单代 ~22.1 MiB，消除 24h 内 4–6 次轮换穿透）：
  - 全量 Phase 2.5 120s ×2：**48.40 / 51.72 条/s**（`ktable=2,048`，峰值 RSS 123.0 / 123.2 MiB）；
  - 全量 Phase 2.5 1800s：**54.92 条/s（98,858 unique，+17.7% vs 46.66）**，`sample_ok=87,520`（48.6/s），`sample_fail_timeout=79,005`，`sample_sem_skipped=0`，`sample_hashes_new=968,783`，CPU 78.1%，峰值 RSS **159.8 MiB**，`ktable=2,048`，`ignore_hashes_rotations=0`。
- **全量 Phase 2.5 4h 长跑**（原始数据 [`docs/data/phase25-4h.json`](./data/phase25-4h.json)）：
  - **50.91 条/s（733,125 unique，较 Phase 2 4h 39.35 +29.4%，为 v0.2.12 4h 12.83 的 3.97×，4 小时单机产出已超老版 v0.2.9 24 小时总量的 25%）**；
  - 逐小时：**50.26 → 57.72 → 51.91 → 43.85**，末 5 分钟 **40.89 条/s**（较 Phase 2 末 5 分钟 27.68 **+47.7%**）；
  - `disp=1,695,434`（117.7/s，+42.5%），`sample_ok=696,319`（48.4/s，+26.7%），`sample_fail_timeout=967,443`，`sample_sem_skipped=10`，`sample_hashes_new=5,656,268`（392.8/s），`get_peers_ok=11,091,752`，CPU **70.2%**，峰值 RSS **191.4 MiB**（结束 168.8 MiB），`ktable=2,048`，`ignore_hashes_rotations=0`。
  - **24h 衰减剩余未解部分**：即使 LIFO 消除排队老化、2s 超时让 `disp/s` 爬升至 130/s，4h 内 `ok%` 仍从 50.2% 降至 34.3%（高连通超节点先被 `visited_ips` 消耗后，剩余未访 IP 中 NAT/失活路由表项占比自然上升），叠加全网存量自然去重（`new%` 76.2% → 51.7%）；Phase 2.5 的 24h 实测待验证。

### Phase 3 Step 1：双栈 IPv4+IPv6 `DhtServer` + 入站 `announce_peer` 直连 + `get_peers` 2s 短超时（`dfa6745`）

修复单 socket `DhtServer` 无法同时收发 IPv4 与 IPv6 UDP 的缺陷（在 `--allow-ipv6` 时分别绑定 `0.0.0.0:3334` 与 `[::]:3334` 且设置 `IPV6_V6ONLY=1`，按地址族路由收发），将 `Responder` 校验通过的入站 `announce_peer` 通过有界非阻塞通道接通至 `direct_peer` metadata 抓取，并新增 IPv6/被动诊断计数器与 `--get-peers-timeout-ms` 参数。

- **120s 探针 A（`--allow-ipv6`，`gp=4000ms`）**：**46.93 条/s（5,632 unique）**，`listen_v6=[::]:3334`，`v6_metadata_success=946`（16.8%），IPv6 peer 转化率 6.99% vs IPv4 2.92%（2.40×），`hash_queue_dropped=15,170`，CPU 75.6%，峰值 RSS 125.3 MiB，`udp_rcvbuf_errors_delta=0`。
- **120s 探针 B（`--allow-ipv6 --get-peers-timeout-ms 2000`）**：**49.89 条/s（5,988 unique，+6.3% vs A）**，`v6_metadata_success=1,024`（17.1%），IPv6 peer 转化率 7.03% vs IPv4 2.87%（2.45×），`get_peers_ok` 915.2 → **1,008.4/s（+10.2%）**，`hash_queue_dropped` 15,170 → **9,637（-36.5%）**，首次在 120s 内观测到 `inbound_direct_peer_v6_enqueued=1`，CPU 78.7%，峰值 RSS 136.2 MiB。
- **4h 长跑（`--allow-ipv6 --get-peers-timeout-ms 2000`）**（原始数据 [`docs/data/step1-v6-4h.json`](./data/step1-v6-4h.json)）：
  - **55.31 条/s（796,483 unique，duplicate=0，较 Phase 2.5 4h 50.91 +8.64%，+63,358 条，为 v0.2.12 4h 12.83 的 4.31×）**；
  - 逐小时：**54.81 → 59.82 → 57.86 → 48.31**（第 4 小时较 Phase 2.5 的 43.54 **+11.0%**），末 5 分钟 **43.68 条/s**（+6.8%）；
  - IPv6 贡献：`v6_sample_ok=142,432 / 330,140`、`v6_get_peers_ok=1,338,657`、`v6_get_peers_values=1,757,702`（占全部 peer 10.6%）、**`v6_metadata_success=144,391`（占总产出 18.1%，单 peer 转化率 8.21% vs IPv4 4.39% = 1.87×）**；
  - 公网 IPv6 入站放量：`inbound_ping=140,907`（12.4×）、`inbound_find_node=51,758`（6.8×）、`inbound_get_peers=235,990`（5.4×）、`inbound_announce_peer=6,026`（valid 5,819，2.5×）；`inbound_direct_peer_enqueued=2,677`（v6 1,188）→ **`inbound_direct_peer_success=710`（转化率 26.5%）**；
  - 全链路与资源：`sample_ok=810,783`（56.3/s，+16.4%）、`sample_hashes_new=6,482,741`（450.2/s，+14.6%）、`get_peers_ok=12,067,004`（838.0/s）、`hash_queue_dropped=376,213`、CPU **76.6%**、峰值 RSS **194.8 MiB**（结束 165.9 MiB）、`ktable=2,048`、`ignore_hashes_rotations=0`、`udp_rcvbuf_errors_delta=0`；24h 实测待验证。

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

## 性能图表

<div class="chart-grid" markdown="0">
  <div class="chart-card wide">
    <h3>优化里程碑：按相同测试时长分线趋势（torrents/s）</h3>
    <div class="chart-box"><canvas id="milestoneChart"></canvas></div>
    <p class="chart-note">数据来自同一台 1 vCPU 远端机的真实 DHT 抓取；按相同测试时长（120s / 30min / 4h）独立分线展示，避免不同口径混连。点击图例可单独筛选任意时长。</p>
  </div>
  <div class="chart-card wide">
    <h3>660 秒长跑修复前后对比（torrents/s）</h3>
    <div class="chart-box"><canvas id="longrunChart"></canvas></div>
    <p class="chart-note">修复前末段掉到 7.4 条/s；修复后末段保持 22–28 条/s。</p>
  </div>
  <div class="chart-card wide">
    <h3>5 小时超长测试：每 5 分钟平均吞吐（torrents/s）</h3>
    <div class="chart-box tall"><canvas id="long5hChart"></canvas></div>
    <p class="chart-note">x 轴 0–300 分钟，60 个点（每 5 分钟均值）；前段峰值后随去重饱和缓慢衰减。</p>
  </div>
  <div class="chart-card wide">
    <h3>24 小时超长测试：每小时平均吞吐（torrents/s）</h3>
    <div class="chart-box tall"><canvas id="long24hHourlyChart"></canvas></div>
    <p class="chart-note">24h 均速 6.78 条/s，末小时 4.2 条/s；长跑去重饱和，见 24 小时超长测试章节。每小时均值由 docs/data/long24h.json 计算并与正文每小时表一致。</p>
  </div>
  <div class="chart-card wide">
    <h3>24 小时逐分钟吞吐与 15 分钟滑动平均（torrents/s）</h3>
    <div class="chart-box tall"><canvas id="long24hRawChart"></canvas></div>
    <p class="chart-note">首分钟峰值 38.8 条/s、单分钟最高 47.3 条/s；之后逐小时衰减，末段在 4–5 条/s 平台；中间有突发尖峰但无长时间归零。细线为 1426 个逐分钟样本，金色粗线为 15 分钟滑动平均。</p>
  </div>
  <div class="chart-card wide">
    <h3>不同时长对比：均速与末段（torrents/s）</h3>
    <div class="chart-box tall"><canvas id="durationCompareChart"></canvas></div>
    <p class="chart-note">120s 均速 32.95、30min 22.12、5h 11.69（末小时 8.7）、24h 6.78（末小时 4.2）；120s / 30min 仅有均速记录，未单独统计末段。</p>
  </div>
  <div class="chart-card wide">
    <h3>公开数据对比（torrents/s，对数刻度）</h3>
    <div class="chart-box tall"><canvas id="publicCompareChart"></canvas></div>
    <p class="chart-note">不同来源的硬件、网络与统计口径不同，仅作量级参考。</p>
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
        '原始版本',
        'v0.2.x 120s 优化',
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
          label: '30 分钟 (1800s)',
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
          label: '4 小时 (14400s)',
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
          label: '120s 短测（两轮均值）',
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
        x: { title: { display: true, text: '时间桶', color: text }, ticks: { color: text }, grid: { color: grid } },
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
        label: 'torrents/s（5 分钟均值）',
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
            title: function (items) { return '第 ' + items[0].parsed.x + ' 分钟'; },
            label: function (ctx) { return ctx.parsed.y.toFixed(2) + ' torrents/s'; }
          }
        }
      },
      scales: {
        x: {
          type: 'linear',
          min: 0,
          max: 300,
          title: { display: true, text: '时间（分钟）', color: text },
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
      'bitmagnet FAQ 上限 (1,000 条/分)',
      'bitmagnet 作者 (5k/hour)',
      'HN 社区 (1–2/s，中值)',
      'Reddit r/homelab (200万/周)',
      'MagnetDB (5.75年)',
      'IEEE Sybil (32,768节点)',
      '本机 120s 实测 (32.95)',
      '本机 5h 均速 (11.69)',
      '本机 5h 末小时 (8.72)'
      ],
      datasets: [{
        label: 'torrents/s（对数刻度）',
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
      labels: ['120s 短测', '30min', '5h', '24h'],
      datasets: [
        { label: '均速（条/s）', data: [32.95, 22.12, 11.69, 6.78], backgroundColor: '#38bdf8', borderRadius: 5 },
        { label: '末段（条/s）', data: [null, null, 8.7, 4.2], backgroundColor: '#fbbf24', borderRadius: 5 }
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
            label: '每小时平均吞吐（由 docs/data/long24h.json 计算）',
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
            x: { ticks: { color: text, maxRotation: 45 }, grid: { color: grid }, title: { display: true, text: '小时', color: text } },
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
            { label: '逐分钟样本 (全部 1426 个样本)', data: raw, borderColor: 'rgba(96,165,250,0.35)', backgroundColor: 'rgba(96,165,250,0.05)', borderWidth: 1, pointRadius: 0, tension: 0, fill: false },
            { label: '15 分钟滑动平均', data: ma, borderColor: '#fbbf24', backgroundColor: 'rgba(251,191,36,0.15)', borderWidth: 2.5, pointRadius: 0, tension: 0.2, fill: false }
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
                title: function (items) { return '运行时间 ' + Number(items[0].parsed.x).toFixed(2) + ' h'; },
                label: function (ctx) { return ctx.dataset.label + ': ' + Number(ctx.parsed.y).toFixed(2) + ' torrents/s'; }
              }
            }
          },
          scales: {
            x: { type: 'linear', min: 0, max: 24, title: { display: true, text: '运行时间（小时）', color: text }, ticks: { color: text, stepSize: 2 }, grid: { color: grid } },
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

## 与公开数据对比（含口径差异）

| 来源 / 方案 | 公开数据 | 换算速率 | 口径与说明 | 链接 |
|---|---|---:|---|---|
| bitmagnet 官方 FAQ | 典型 **100–1,000 条/分** | 1.7–16.7 条/s | 官方说明索引越大越慢；不同部署差异大 | https://bitmagnet.io/faq.html |
| bitmagnet 作者 | **5k torrents/hour**，M2 Mac Mini 2–10% CPU | ≈1.4 条/s | 作者自述数据 | — |
| Hacker News 用户 | **30–60 分钟 4,000 条**，<100 KB/s，6% CPU | ≈1–2 条/s | 社区单机实测 | https://news.ycombinator.com/item?id=37777347 |
| Reddit r/homelab | 一周约 **200 万条** | ≈3.3 条/s | 社区长期运行数据 | — |
| MagnetDB（arXiv 2501.09275） | magnetico **5.75 年 28,606,694 条** | ≈0.16 条/s（约 1.36 万条/天） | 长期平均，包含索引增长和运行波动 | https://arxiv.org/abs/2501.09275 |
| IEEE DSC 2016《A Measurement Study on Mainline DHT and Magnet Link》 | **10 天 10,149,649 magnet link** | ≈13.5 条/s | 使用 **32,768 个 Sybil 节点被动接收 get_peers**（Sybil attack，非采样 crawler） | https://ieeexplore.ieee.org/document/7866102 |
| 本项目 120s 实测（纯 crawl） | **3,954 条 / 120s** | **32.95 条/s（1,977 条/分）** | 1 vCPU / 512 MiB 单机，短时口径 | — |
| 本项目 5h 超长实测（bench3, `b57dc31`） | **210,421 unique / 5h** | **11.69 条/s（701 条/分）**；末小时 **523 条/分（≈8.72 条/s）** | 同一 1 vCPU / 512 MiB 单机，去重饱和导致逐步衰减 | — |

结论：本项目 **120s** 实测 **32.95 条/s（1,977 条/分）** 高于 bitmagnet FAQ 的 1,000 条/分上限；而 **5 小时超长实测**均速 **11.69 条/s（701 条/分）** 落在 FAQ 典型区间 **100–1,000 条/分**内，末小时为 **523 条/分**，5h 均速约 **42k/h**，高于作者自述约 5k/h。长期看新 hash 产出仍随去重饱和下降，尚不能达到 MagnetDB 那种 5.75 年长期平均（~0.16/s）的稳态量级；不同来源的硬件、网络、是否包含数据库/HTTP、节点策略和统计口径不同，不能直接当作严格基准复现。

## 注意事项

- 90s 与 120s 结果不可直接比较：90s 更容易受到前 15–30s 冷启动爬升和短时 DHT 波动影响。
- 单次结果存在明显波动，同一配置在不同时间可能相差数条/s；至少连续两次 120s 才有较好的稳定性参考。
- 上述数字是**纯 crawl**结果，不包含 PostgreSQL 写入、HTTP/GraphQL/Torznab 服务、内嵌 WebUI、分类器和队列处理的端到端成本。
- 真实 DHT 结果取决于公网连通性、上游节点响应、peer 存活率、运营商 NAT/限流；不同主机、IP、时段差异会很大。

## 完整应用端到端实测（1C/512M）

在同一台 `<bench-host>`（1 vCPU / 512 MiB / Debian 12）上，不用 Docker，使用原生方式测试完整应用：

- PostgreSQL 15（apt 安装，调低 `shared_buffers` 等参数以适配 512 MiB）
- `bitmagnet worker run --keys=http_server,dht_crawler`
- 内嵌 WebUI + HTTP API + DHT crawler

结果为：

- 启动约 **5.1 秒**（含 30 个 migration 和 HTTP 监听就绪）
- `/webui/`、`/status`、`/metrics`、`/graphql`（POST health）、`/torznab/api?t=caps` 全部返回 **HTTP 200**
- 约 **4 分钟**入库 **3,963 torrents**（同时写入 tens of thousands torrent files）
- 1 vCPU 基本跑满，包含 PostgreSQL/autovacuum 后 CPU 饱和
- 应用 RSS 约 **74 MB → 196 MB**，主机可用内存最低约 190–230 MB，未发生 OOM
- 出现 PostgreSQL 慢语句告警（1–2.7s），端到端吞吐明显低于纯 crawl 基准

### 完整实例长跑稳定性观察

- **2026-12-16 21:57 重启（修复前版本）**：前 7 分钟 **500–1,470 条/分**；14:05 UTC 后掉到 **50–134 条/分**（均值约 **75 条/分**）——与长跑掉速同因。
- **修复后（commit `115b125`，23:10 重启）**：重启后前 5 分钟从 **17,138 → 23,173 条**（约 **1,150 条/分**）。

## 性能测试脚本

两个脚本都在 `scripts/`，并已加可执行权限。更多用法见 [optimization-history.md](./optimization-history.md#测试与观测脚本)。

### `scripts/dht-bench.sh`

按标准参数运行真实 DHT crawl 基准，默认：

```text
--duration-secs 120 --scaling-factor 10 --report-interval-secs 20 --json
```

结果同时打印到 stdout 并保存为 JSON（默认 `bench-results/dht-bench-<timestamp>.json`）：

```bash
# 标准 120s
scripts/dht-bench.sh

# 传参覆盖默认值
scripts/dht-bench.sh --duration-secs 90 --scaling-factor 10
scripts/dht-bench.sh --duration-secs 120 --metadata-timeout-ms 6000 --dht-query-timeout-ms 4000

# 指定输出文件或二进制
OUT_FILE=bench-results/run.json scripts/dht-bench.sh
BITMAGNET_BENCH=/path/to/dhtrawl-bench scripts/dht-bench.sh
```

### `scripts/dht-bench-observe.sh`

在 bench 运行期间从 `/proc` 每 N 秒采样目标进程的 CPU、RSS、fd 数和网络收发，输出 CSV 时间序列：

```bash
# 观察指定 PID，每 5 秒采样，持续 130 秒
scripts/dht-bench-observe.sh --pid <pid> --interval 5 --duration 130

# 自动探测正在运行的 dhtrawl-bench crawl / bitmagnet 进程
scripts/dht-bench-observe.sh --interval 5 --duration 130

# 后台运行 bench 并同时观测
./dist/dhtrawl-bench-linux-amd64 crawl \
  --duration-secs 120 --scaling-factor 10 --report-interval-secs 20 --json \
  > /tmp/dht-bench.json &
BENCH_PID=$!
scripts/dht-bench-observe.sh --pid "$BENCH_PID" --interval 5 --duration 130
wait "$BENCH_PID"
```

CSV 列：

```text
timestamp,elapsed_s,rss_kb,cpu_percent,fd_count,net_rx_bytes,net_tx_bytes,net_rx_bps,net_tx_bps
```

说明：CPU 来自 `/proc/<pid>/stat` 的 utime+stime 差值；RSS 来自 `/proc/<pid>/status` 的 `VmRSS`；fd 数统计 `/proc/<pid>/fd`；网络收发来自 `/proc/<pid>/net/dev` 非 loopback 接口汇总（属于网络命名空间总量，不是严格单进程网络流量）。

## 离线核心微基准与 HTTP 可观测性压测

`dhtrawl-bench` 还提供不访问公网 DHT 的离线协议微基准，以及不加载前端资源的 HTTP 可观测性/API 压测。

离线核心微基准：

```bash
./dist/dhtrawl-bench-linux-amd64 protocol --iterations 2000
./dist/dhtrawl-bench-linux-amd64 protocol --iterations 2000 --json
```

HTTP 可观测性/API 压测（仅请求 `/status`、`/metrics`、`/torznab/api?t=caps`、`/graphql`，不请求 `/webui/`）：

```bash
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --requests 200 --concurrency 16
# 可附带目标进程 PID 采集 RSS 峰值，或输出 JSON
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --pid <bitmagnet_pid> --json
# 需要登录态时
./dist/dhtrawl-bench-linux-amd64 api --url http://127.0.0.1:3333 --token <session-token>
```

构建 `dhtrawl-bench`：

```bash
cargo build --release --bin dhtrawl-bench
cp target/release/dhtrawl-bench dist/dhtrawl-bench-linux-amd64
```

## 参考链接

- [bitmagnet FAQ](https://bitmagnet.io/faq.html)
- [upstream bitmagnet repository](https://github.com/bitmagnet-io/bitmagnet)
- [GitHub issue #433: node deduplication (+80%)](https://github.com/bitmagnet-io/bitmagnet/issues/433)
- [Hacker News discussion](https://news.ycombinator.com/item?id=37777347)
- [MagnetDB: arXiv 2501.09275](https://arxiv.org/abs/2501.09275)
- [IEEE DSC 2016: A Measurement Study on Mainline DHT and Magnet Link](https://ieeexplore.ieee.org/document/7866102)
