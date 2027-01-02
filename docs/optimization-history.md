# 优化历程与测试脚本

[简体中文](./optimization-history.md) | [English](./optimization-history.en.md)

本文记录 `bitmagnet-rs` DHT 爬虫的 11 个优化里程碑、无效/回退方向，以及测试与观测脚本用法。测试环境、标准命令与完整数据见 [benchmark.md](./benchmark.md)。

## 香港机 · 40% CPU 限额诊断

主线 `16ec5ef` 单独完成 30 分钟。服务 CPU 配额为单核的 40%，345 次采样的服务平均 CPU 为 39.02%。限流 16,522 / 18,047 个周期，累计 754.3 秒。最低可用内存 283.0 MiB，内存完全阻塞累计 0.000 秒。容器与服务的 OOM 杀进程计数分别增加 0 和 0。

限流由本轮主动配置。上一次容器中断缺少宿主机事件记录，CPU 过载和 OOM 均未确认。本轮仅诊断受限运行，单独归档，不参与正常吞吐量比较。 表内 CPU 为进程平均值和窗口峰值，RSS 为结束值和峰值。

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [1800 A](https://dhtrawl.github.io/page/#pr2diag-1800) | 38,920 / 38,920 | 21.61 | 38.15 / 41.23 | 187.05 / 190.48 | 2,048 / 842 | 25,424 / 23,025 | 386,586 / 60,567 | 693,447 | 0 / 0 |

`TOKIO_WORKER_THREADS=1` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `--duration-secs 1800` · `CPUQuota=40%` · `/var/tmp/pr2diag-16ec5ef-20270101/1800.{summary.json,jsonl}` · `resources.csv` · `quota.log` · `lifecycle.log`

## Phase 6.9 · 启动验证

两轮 120 秒串行启动测试全程使用主线选择规则。预热 30 分钟后，相邻 30 秒窗口按对随机分组。在常规重访名额已用满、有重访到期且有新节点排队时，实验组再提供一个重访名额。两组首次调度均使用主线评分。

| Run | Total / unique | Unique/s | CPU mean / peak % | RSS end / peak MiB | KTable nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / drops | Marked dispatches |
|---|---|---|---|---|---|---|---|---|
| [120-r1](https://dhtrawl.github.io/page/#phase69-120-r1) | 11897 / 11897 | 99.06 | 78.26 / 88.80 | 231.38 / 236.92 | 2048 / 873 | 11172 / 150719 / 12701 | 248446 / 11897 / 0 | 0 |
| [120-r2](https://dhtrawl.github.io/page/#phase69-120-r2) | 12598 / 12598 | 104.96 | 78.84 / 85.69 | 238.61 / 238.61 | 2050 / 762 | 12056 / 165518 / 12516 | 271672 / 12598 / 0 | 0 |

`/var/tmp/phase69-256d83a-20270102/120-r{1,2}.{summary.json,jsonl}` · `--revisit-budget-trial --allow-ipv6 --scaling-factor 10 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · 首次调度节点选择

每对相邻 30 秒窗口随机决定顺序。对照组使用主线评分，实验组只用首次调度的数据估计每 RPC 秒的新哈希收益。两种策略观察相同流量。分组均速按前四个窗口的去重元数据交付时间计算，延迟可能使结果跨组。全程指标包含末尾零散时间，长期收益待验证。

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [120-r1](https://dhtrawl.github.io/page/#phase68-120-r1) | 95.05 / 105.05 | 12039 / 100.16 | 86.20 / 92.89 | 239.7 / 241.8 | 2048 / 1091 | 11872 / 157473 / 10558 | 245692 / 12039 / 0 |
| [120-r2](https://dhtrawl.github.io/page/#phase68-120-r2) | 92.95 / 109.42 | 12151 / 101.22 | 86.35 / 89.68 | 244.1 / 245.0 | 2049 / 931 | 11211 / 154710 / 10308 | 240992 / 12151 / 0 |

`/var/tmp/phase68-488189e-20270101/120-r{1,2}.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · 11 与 30 分钟对照

每对相邻 30 秒窗口随机决定顺序。对照组使用主线评分，实验组只用首次调度的数据估计每 RPC 秒的新哈希收益。两种策略观察相同流量。分组均速按完整配对窗口的去重元数据交付时间计算，延迟可能使结果跨组。全程指标包含末尾零散时间，长期收益待验证。

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [660](https://dhtrawl.github.io/page/#phase68-660) | 117.03 / 116.16 | 76968 / 116.61 | 89.24 / 94.25 | 262.1 / 275.1 | 2048 / 1216 | 71731 / 840121 / 155956 | 1356133 / 76968 / 0 |
| [1800](https://dhtrawl.github.io/page/#phase68-1800) | 119.42 / 118.88 | 214471 / 119.15 | 87.66 / 93.43 | 284.0 / 314.1 | 2050 / 1300 | 198351 / 2177475 / 520298 | 3580946 / 214471 / 0 |

`/var/tmp/phase68-488189e-20270101/{660,1800}.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.8 · 6 小时对照

每对相邻 30 秒窗口随机决定顺序。对照组使用主线评分，实验组只用首次调度的数据估计每 RPC 秒的新哈希收益。两种策略观察相同流量。分组均速按完整配对窗口的去重元数据交付时间计算，延迟可能使结果跨组。全程指标包含末尾零散时间，第 4–6 小时，首次调度每 RPC 秒新哈希为主线 0.846、实验组 0.854，去重产出为 44.29 和 43.69 条/秒。逐小时新增哈希为 1073.50、822.94、768.18、661.56、469.06、367.15 条/秒。

| Run | Control / candidate unique/s | Unique / rate | CPU mean / peak % | RSS end / peak MiB | Nodes / hashes | Sample OK / new / ignored | Get peers OK / metadata OK / queue drops |
|---|---|---|---|---|---|---|---|
| [21600](https://dhtrawl.github.io/page/#phase68-21600) | 78.25 / 76.75 | 1673970 / 77.50 | 59.01 / 94.73 | 394.1 / 394.1 | 2050 / 1187 | 6518942 / 14984334 / 96901658 | 33517244 / 1673970 / 0 |

`/var/tmp/phase68-488189e-20270101/21600.{jsonl,summary.json}` · `--novelty-trial --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30`

## Phase 6.7 · 660 秒同机对照

先运行 B（`f591750`），再运行主线 A（`11050be`）。按 A → B 列示，去重均速 **115.19 → 114.11 条/秒（-0.94%）**。以最接近 120 秒的完整窗口为界，其后至结束为 119.01 → 119.10 条/秒。每 CPU 秒产出 126.84 → 132.43 条。

B 的调度决策中，偏向 IPv4、偏向 IPv6 和等权各 24、4、27 次。恢复对照组 0 个，处理组 0 个，预算拒绝 0 个，额外 TCP 连接 0 次，验证 0 个。尚无满 30 分钟的随访，无法评价恢复净增益。单轮顺序对照受网络时段影响，长期效果待验证。CPU 列为平均与窗口峰值，RSS 为结束与峰值。

前约 122 秒，A 为 98.35 条/秒，B 为 92.12 条/秒，差距集中在启动阶段。B 平均 CPU 低 4.65 个百分点，峰值 RSS 高 9.27 MiB。两档对照没有一致的提速证据，保留实验分支。下一步应单独对照启动阶段的调度权重，并分开评估延迟恢复。

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [660-r1 B](https://dhtrawl.github.io/page/#phase67-660-r1) | 75,314 / 75,314 | 114.11 | 86.17 / 92.29 | 277.83 / 284.35 | 2,055 / 1,155 | 69,019 / 56,624 | 809,455 / 141,869 | 1,363,077 | 0 / 74,088 |
| [660-r2 A](https://dhtrawl.github.io/page/#phase67-660-r2) | 76,028 / 76,028 | 115.19 | 90.82 / 94.30 | 256.71 / 275.08 | 2,048 / 1,193 | 68,875 / 50,414 | 832,733 / 130,445 | 1,320,025 | 0 / 97,477 |

`TOKIO_WORKER_THREADS=1` · `--duration-secs 660 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · B `--adaptive-yield --recovery-trial` · `/var/tmp/phase67-c0b7e19-20270101/660-r{1,2}.{summary.json,jsonl}`

## Phase 6.7 · 合并 PR #2 后的双栈调度与定向恢复

原基准机按 ABBA 串行冷启动。A 为合并后的 `11050be`，B 为实验分支 `f591750`。按实际秒数合并去重均速 **99.43 → 99.71 条/秒（+0.28%）**。

两组相邻对照的差值为 −7.37% 和 +8.37%。平均进程 CPU 从 82.89% 升到 85.50%，每 CPU 秒产出从 119.95 条降至 116.62 条。尚无可复现的提速或效率收益，两个开关仅在[实验分支](https://github.com/dhtrawl/dhtrawl-core/commit/f591750)提供，默认关闭。

B 每 15 秒以发现来源的首次验证数和新哈希数调整采样权重。历史半衰期 60 秒，权重范围 0.75–1.25。保留 5% 探索。120 秒尚未到 300 秒恢复冷却期，仅测冷启动、调度及观测开销。恢复净增益须按入组后 30 分钟完整随访计算。30 分钟、全天及跨时段复现待验证。表内 CPU 为进程平均值和窗口峰值，RSS 为结束值和峰值。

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

### 为什么用两种时间尺度

[6.1 的 24 小时分段](https://dhtrawl.github.io/page/#phase61-24h)按离 4 小时边界最近的窗口取差。首段与末段成功采样为 249.81 → 415.40 次/秒，新哈希占比 19.55% → 4.90%，完成的元数据任务为 515.51 → 117.62 次/秒，去重产出为 95.07 → 14.34 条/秒。末段成功采样更多，重复哈希也更多。这个对照说明只按响应量打分会遗漏什么，无法确定协议栈是衰减原因。

短时保留主线每个采样槽秒的回报打分，再用发现来源的首次验证数校正。令每个协议栈最近的新哈希数为 N、首次验证数为 C，每次更新把旧计数乘以 `2^(-Δt/60)` 再加窗口增量。两侧共同均值为 `p=(C4+C6)/(N4+N6)`，收缩后的比率为 `rᵢ=min(1,(Cᵢ+128p)/(Nᵢ+128))`。验证有延迟，分子分母可能跨窗口，因此它是反馈信号，不能解释为同批成功概率。

令 `z=(r6−r4)/(r6+r4)`。差距小于 0.03 时目标取零，其余情况目标限制在 ±0.25。每步从上次偏移最多移动 0.08，得到 `x`，乘数为 `(1−x,1+x)`。该更新在步长约束内最小化与目标的平方距离。证明很直接，平方距离在目标左侧递减、右侧递增，故区间内最近点就是最优解。此结论仅适用于这个局部目标。网络供给、延迟和队列会随策略变化，无法由此证明全天产出最优。

至少一侧本期没有新哈希、任一侧折扣后的新哈希少于 128、两侧验证数合计少于 32 或队列触发压力保护时恢复等权。恢复请求沿用 6.1 的 1/1024 哈希抽样和分层配对随机分组，只有可用资源充足时才试一个新 Peer。总产出中已包含直接恢复验证，不能重复相加。按完整随访的分组差评估恢复，按匹配时长的首段、后 12 小时及全天去重均速评估调度。

## PR #2 · 原基准机 30 分钟复测

在原基准机上，主线 A（`16ec5ef`）与修订版 B（`f9812e5`）先后各跑 30 分钟。去重均速 **114.10 → 112.88 条/秒（-1.07%）**，平均 CPU 变化 -3.17 个百分点，峰值 RSS 变化 -9.82 MiB。每 CPU 秒产出 123.87 → 126.91 条（+2.45%）。

两版均按默认方式启动，连续抓取，均未触发暂停。单次串行对照受公网时段和资源热度影响，无法证明零开销。历史 4.3 在更早日期测得 121.53 条/秒。香港机另列。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

| Run | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok / fail | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| [1800-r1 A](https://dhtrawl.github.io/page/#pr2main-1800-r1) | 205,409 / 205,409 | 114.10 | 92.12 / 96.63 | 297.25 / 312.16 | 2,048 / 1,465 | 193,319 / 153,847 | 2,124,034 / 506,806 | 3,693,519 | 0 / 295,397 |
| [1800-r2 B](https://dhtrawl.github.io/page/#pr2main-1800-r2) | 203,214 / 203,225 | 112.88 | 88.95 / 94.69 | 295.12 / 302.34 | 2,052 / 1,519 | 191,146 / 153,887 | 2,085,518 / 509,970 | 3,600,658 | 0 / 236,920 |

`TOKIO_WORKER_THREADS=1` · `--duration-secs 1800 --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/pr2main-fa9e286-20270101/1800-r{1,2}.{summary.json,jsonl}`

## PR #2 · 暂停功能对正常抓取的影响

香港原测试机串行运行 A–B–B–A，每轮冷启动 120 秒。A 为主线 `16ec5ef`，B 为修订版 `f9812e5`。两组都自动启动，全程不暂停。实测均速按组内去重总数除以实际总时长计算。

去重均速 **63.16 → 68.96 条/秒（+9.17%）**。平均 CPU 87.59% → 88.11%（+0.52 个百分点），每 CPU 秒约 72.11 → 78.26 条，最大 RSS 206.48 → 196.68 MiB。

660 秒对照先跑 B，后跑 A。按主线 → 修订版列出，去重均速 **57.57 → 67.70 条/秒（+17.58%）**，平均 CPU 87.56% → 89.01%，每 CPU 秒约 65.75 → 76.05 条。

修订版 30 分钟去重 **112,047** 条，均速 **62.24 条/秒**，达到仓库 22.12 条/秒门槛。香港主线 30 分钟对照中断，不计算该轮相对变化。

**香港机两档完整短测未观察到正常抓取降速。** 660 秒对照中，修订版平均 CPU 高 1.45 个百分点、峰值 RSS 高 2.85 MiB，每 CPU 秒的去重产出也更高。两轮修订版短测自身就相差 18.49 条/秒。公网节点、资源热度和冷启动都会造成波动，不能把差值全部归因于暂停机制，也不能证明零开销。测试覆盖自动启动下的纯抓取。HTTP 暂停、恢复、TCP 取消、UDP 静默和写出背压另用本地回归测试验证。

30 分钟抓取过程。历史 4.3 与香港机使用不同测试环境，只用于解释绝对速度的差异。近期两版在同一台香港机串行运行，仍受时段影响。转化率为去重产出除以完成的元数据任务。

| 版本 | 新 Hash/s | get_peers 成功/s | 元数据完成/s | 转化率 | 去重/s |
|---|---:|---:|---:|---:|---:|
| 4.3 · c00cfff | 1,269.56 | 2,135.87 | 646.70 | 18.79% | 121.53 |
| HK · PR #2 | 623.04 | 1,059.15 | 294.13 | 21.16% | 62.24 |

暂停通知由每个工作任务订阅一次。正常抓取不为每次请求另加互斥锁或克隆取消令牌。暂停时取消在途 TCP、清理待响应 UDP 查询，保留队列及等待写出的已验证结果。采样周期、并发上限和重试策略沿用主线。

总量等于去重数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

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

### 香港机主线复测中断

主线 `16ec5ef`（`/tmp/bitmagnet-bench13`，PID 143383）计划运行 1,800 秒。北京时间 2027-01-01 15:31:41 启动，15:50:07 落盘最后一个完整窗口。共 36 个窗口，覆盖 1,105.24 秒，实际终止时刻未知。容器于 16:18:32 重新启动，汇总文件为空，没有 final 记录。上次启动的容器日志未发现 OOM kill，宿主机内核日志不可见，原因未确认。进程 RSS 无法代表整个容器占用。保留原始窗口并排除出完整时长排名、相对增幅和验收。

| 已记录秒数 | 总量 = 去重 = metadata_success | /s | CPU 均值 / 窗口峰值 % | RSS 末值 / 峰值 MiB | KTable 节点 / Hash | sample_ok / fail | 新增 / 忽略 | get_peers_ok | 队列丢弃 |
|---|---|---|---|---|---|---|---|---|---|
| 1,105.24 | 63,957 | 57.87 | 86.66 / 91.94 | 211.60 / 218.00 | 2,048 / 984 | 47,604 / 33,729 | 652,506 / 88,254 | 1,097,166 | 0 |

[36 个窗口及 JSON](https://dhtrawl.github.io/page/#pr2hk-1800) · `/var/tmp/pr2hk-fa9e286-20270101/1800-r2.jsonl`。后续应同时保留宿主机内存事件和容器内存指标，避免从 SSH 断线推断 OOM。

## Phase 6.6 · 30 分钟独立复验

[复验结果和方法](family-switchback.md) · [HK 1800s](https://dhtrawl.github.io/page/#phase66hk-1800)

单独检验 29 对，每段后 15 秒。原调度 A 为 **57.15/s**，自适应 B 为 **60.93/s**，相对差 **+6.61%**，B 在 17 对中领先。双侧精确随机化 p = 0.0529921。660 秒筛选的 10 对未并入。

**复验未通过预设门槛。** 主指标超过 +5%，但双侧 p = 0.0530 高于 0.05。计入整个 30 秒段时提升仅为 +3.97%（p = 0.1194）。短测的 +21.22% 未在本轮复现，不能据此默认开启新调度。延迟回报、共享队列和时段差异都可能影响估计。应重新预先固定时长，并用更长分段验证跨段影响。交替运行的总均速不能替代单一策略的 30 分钟验收。

计入切换后的等待期，预热后两组各占 870 秒，A 共 50,671 条，B 共 52,681 条，相对差 +3.97%。舍弃前 10 或 20 秒分别得到 +6.33%、+10.52%。IPv6 采样占比 A 24.99%，B 49.00%。按顺序分组的描述性差异为 AB (n=17) +6.29% · BA (n=12) +7.07%。

本轮每分钟配对差标准差为 10.18 条/秒。用下方模型重新规划，识别 5%、10%、15% 提升的参考时长分别为 101、26、13 分钟。波动随时段改变，这些值仅用于规划。

全程均速包括预热和两种策略。总量等于去重数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| 1800 | 106,314 / 106,314 | 59.05 | 86.61 / 92.36 | 221.95 / 232.45 | 2,048 / 1,075 | 77,835 | 1,039,467 / 200,600 | 1,777,313 | 0 / 0 |

`2960ae9` · `--duration-secs 1800 --family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/1800.{summary.json,jsonl}`

## Phase 6.6 · 双栈调度需要测多久？

[推导、时长与逐对计数](family-switchback.md) · [HK 660s](https://dhtrawl.github.io/page/#phase66hk-660)

香港原测试机，双栈采样权重是唯一切换项，Peer 沿用原顺序。两轮 120 秒检查单独报告。660 秒预热 60 秒后，逐分钟随机选择 AB 或 BA。10 对各取每段后 15 秒，原调度 A 为 **50.17/s**，自适应 B 为 **60.82/s**，差异 **+21.22%**，双侧精确随机化 p = 0.00195。

10 对均由 B 领先。若每段开头分别舍弃 10 秒或 20 秒，相对差为 +15.88% 和 +18.97%。预热后全部 600 秒的补充比较中，A 与 B 各占 300 秒，去重总数分别为 15,285 和 17,148（+12.19%）。这个差别表明切换时的延迟会影响收益幅度。本轮跨过继续验证门槛。独立复验使用相同的 60 秒预热、29 对随机交替和后 15 秒口径，按单次双侧检验判断，不把首次筛选数据并入复验。仍需单一策略回归测试。

每分钟配对差的样本标准差为 8.83 条/秒。若相邻对独立、波动恒定，双侧 5% 显著性、80% 功效，识别 5%、10%、15% 相对提升的正态近似规划时长分别为 **99、26、12 分钟**，含一次预热。仅供选时，不是已完成的测试。

全程按每轮独立去重，总数等于唯一数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。每一轮都包括两种调度，整轮均速只描述这一次混合运行。

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok | Hash drops / UDP errors |
|---|---|---|---|---|---|---|---|---|---|
| 120-r1 | 6,515 / 6,515 | 54.19 | 79.84 / 84.50 | 198.06 / 199.11 | 2,098 / 776 | 4,104 | 69,279 / 4,712 | 120,871 | 0 / 0 |
| 120-r2 | 5,729 / 5,729 | 47.57 | 78.75 / 83.80 | 190.45 / 190.47 | 2,048 / 926 | 4,079 | 63,405 / 3,333 | 105,671 | 0 / 0 |
| 660 | 35,781 / 35,781 | 54.20 | 82.31 / 90.10 | 198.71 / 199.50 | 2,048 / 798 | 24,193 | 362,579 / 39,591 | 617,153 | 0 / 0 |

| 轮次 | 对数 | A / B 每秒 | 主差异 | 跳过 10 / 20 秒 | IPv6 采样占比 A / B |
|---|---|---|---|---|---|
| 120-r1 | 1 | 61.20 / 69.40 | +13.40% | +17.21% / +3.92% | 82.98% / 97.18% |
| 120-r2 | 1 | 54.80 / 43.07 | -21.41% | -25.13% / -13.32% | 48.65% / 43.10% |
| 660 | 10 | 50.17 / 60.82 | +21.22% | +15.88% / +18.97% | 29.65% / 55.49% |

`--family-switchback --scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase66hk-5e27caf-20270101/{120-r1,120-r2,660}.{summary.json,jsonl}`

## Phase 6.5 · 固定预算下的在线排序与双栈调度

[推导、协议、论文和复算方法](adaptive-peers.md) · [HK ABBA](https://dhtrawl.github.io/page/#phase65hk-120-r2)

两轮 B 共完成 24,184 对 20 秒随访。实验排序成功 6,207 次，原排序成功 6,141 次。仅实验成功 4,425 对，仅原排序成功 4,359 对。配对差 **+0.27 个百分点**，双侧精确检验 p = 0.48798。假设配对间独立，配对差的近似 95% 区间为 [-0.49, +1.03] 个百分点。

整机去重均速按组内总产出和实测时间计算。基线 A 为 64.76 条/秒，实验 B 为 61.13 条/秒（-5.61%）。等权 ABBA 差值为 -3.63 条/秒。每 CPU 秒产出 75.04 → 70.51。

B 中两组共用自适应双栈调度，只有实验组重排和替换。配对差衡量首次任务成功率。替换胜出数包含未满 20 秒的任务，不能直接当作增量。整机对比受网络变化影响。两轮基线相差 21.86 条/秒，整机未见增益，排序差的区间跨零，保留实验开关，暂不升级长测。下一轮应单独切换双栈调度，固定原排序，比较同机重复时段内的有效产出和 CPU 成本。

每轮独立去重，输出总量等于唯一数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 · A | 6,476 / 6,476 | 53.84 | 85.96 / 87.15 | 196.06 / 201.66 | 2,108 / 978 | 4,592 | 72,234 / 2,920 | 116,097 |
| R2 · B | 7,447 / 7,447 | 61.89 | 87.16 / 91.25 | 199.60 / 199.60 | 2,095 / 587 | 4,080 | 71,867 / 5,409 | 129,673 |
| R3 · B | 7,264 / 7,264 | 60.37 | 86.25 / 90.36 | 202.84 / 202.84 | 2,097 / 766 | 4,047 | 68,160 / 6,107 | 117,317 |
| R4 · A | 9,104 / 9,104 | 75.69 | 86.65 / 89.22 | 197.98 / 199.65 | 2,078 / 724 | 4,234 | 71,311 / 8,061 | 120,623 |

| 轮次 | 分配 实验/原 | 实验 TCP/上限 | 原 TCP/上限 | 完整对 | 仅实验/仅原 | 差值 pp | 尾部胜出/入选 | 后续回复胜出/入选 |
|---|---|---|---|---|---|---|---|---|
| R2 · B | 14373 / 14371 | 34,841 / 36,737 | 35,033 / 36,519 | 12,280 | 2,266 / 2,261 | +0.04 | 17 / 57 | 1 / 9 |
| R3 · B | 14576 / 14576 | 35,763 / 37,517 | 35,805 / 37,556 | 11,904 | 2,159 / 2,098 | +0.51 | 22 / 64 | 6 / 27 |

同一二进制，A 使用默认逻辑，B 增加 `--adaptive-peer-trial` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase65hk-6a8ebbb-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

## Phase 6.4 · 合并任务进行中的重复回复

[推导、协议、论文和复算方法](peer-merge.md) · [HK ABBA](https://dhtrawl.github.io/page/#phase64hk-120-r2)

两轮实验内完成 466 对随机随访。30 秒内仅实验组成功 18 对，仅对照组成功 0 对。配对恢复率差 **+3.86 个百分点**，双侧精确检验 p = 7.6294e-06。全部 593 次补试直接校验成功 22 次，含随访不足的样本。

整机去重均速按组内总产出和实测时间计算。基线 A 为 56.50 条/秒，实验 B 为 44.56 条/秒（-21.13%）。等权 ABBA 差值为 -11.94 条/秒。每 CPU 秒产出 72.17 → 56.13。

两轮 B 仅对合格失败任务中的一半开放补试。配对结果衡量局部恢复机会。整机吞吐还受并发任务和实时网络影响。仅有两轮独立基线，无法确认全天净收益或全局最优。

**不升级长测。** 这两轮 B 与两轮 A 相比少输出 2,869 条。按最终成功 Peer 的地址族拆分，IPv6 从 9,583 降到 5,280（−4,303），IPv4 从 4,013 升到 5,447（+1,434）。单轮 IPv6 成功数在 1,906 到 6,241 之间。该分解只描述产出构成，不能从四轮数据判定网络波动与算法各自的因果贡献。两组均无 Hash 队列丢弃和 UDP 接收缓冲区错误。保留实验分支，默认关闭，未进入 30 分钟验收。

每轮独立去重，输出总量等于唯一数。CPU 为平均值和窗口峰值，RSS 为结束值和峰值。

| HK | Total = unique / metadata_success | /s | CPU % | RSS MiB | KTable nodes / hashes | sample_ok | sample_hashes_new / ignored | get_peers_ok |
|---|---|---|---|---|---|---|---|---|
| R1 · A | 5,923 / 5,923 | 49.23 | 73.29 / 77.20 | 188.62 / 188.71 | 2,064 / 1,006 | 3,492 | 57,869 / 3,014 | 95,129 |
| R2 · B | 5,555 / 5,555 | 46.17 | 78.87 / 81.42 | 192.43 / 192.43 | 2,077 / 937 | 3,684 | 59,265 / 3,006 | 106,160 |
| R3 · B | 5,172 / 5,172 | 42.95 | 79.90 / 83.42 | 185.72 / 193.39 | 2,048 / 1,018 | 3,970 | 61,136 / 2,547 | 100,375 |
| R4 · A | 7,673 / 7,673 | 63.78 | 83.28 / 84.64 | 194.77 / 195.42 | 2,059 / 1,099 | 3,694 | 63,744 / 4,688 | 109,426 |

| 轮次 | 活跃时重复回复 | 失败有新 Peer | 无剩余次数 | 分配实验 / 对照 | 拒绝 | TCP / 校验 | 完整对数 | 仅实验 / 仅对照 |
|---|---|---|---|---|---|---|---|---|
| R2 · B | 1,394 | 668 | 97 | 285 / 286 | 4 | 281 / 18 | 220 | 15 / 0 |
| R3 · B | 1,591 | 761 | 86 | 338 / 337 | 26 | 312 / 4 | 246 | 3 / 0 |

同一二进制，A 使用默认逻辑，B 增加 `--peer-merge-trial` · `--scaling-factor 10 --allow-ipv6 --get-peers-timeout-ms 2000 --report-interval-secs 30` · `/var/tmp/phase64hk-23b2548-20270101/120-r{1,2,3,4}.{summary.json,jsonl}`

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

[交互数据与完整窗口](https://dhtrawl.github.io/page/#phase62-24h) · 两次 120 秒运行均短于 300 秒冷却，仅验证吞吐和采集。

Phase 6.2 的 660 秒测试中，实验组 5 个 Hash 全部受预算限制。30 分钟均速为 116.73 条/秒，通过 22.12 条/秒回归门槛，比 Phase 6.1 同时长单次结果低 0.94%。实验组与对照组各 23 个 Hash，预算限制阻止了 22 次尝试，另一次查询收到回复但未返回可用 Peer。两轮均未发起额外 TCP 连接，均无完整 30 分钟随访，恢复率待验证。

**Phase 6.2 · 24 小时**　实验组与对照组分别入组 5,515 和 5,513 个 Hash。完成 30 分钟随访的恢复率分别为 **50/5,454 (0.92%)** 与 **0/5,454 (0.00%)**。预算拒绝 1,590 次，保留原始分组。额外查询 3,934 次，其中 3,866 次收到回复，2,455 次返回可用 Peer，1,035 次含未试过的 Peer。共额外尝试 TCP 1,026 次，校验成功 50 次，包含未满随访期的任务。哈希队列丢弃 0 次，UDP 缓冲错误 954,191 次。

每 100 次额外 TCP 尝试，6.2 校验成功 4.87 次，6.1 为 6.90 次。6.2 与 6.1 的全天去重均速分别为 30.37 和 31.18 条/秒。入组条件和运行日期不同，不能据此判定提前查询提升了整机吞吐。恢复数只适用于已抽样并完成随访的资源。

**Phase 6.2 · 5 小时**　实验组 2,370 个 Hash，对照组 2,369 个。完整随访 30 分钟后，实验组恢复 14/2223 (0.63%)，对照组 0/2222 (0.00%)。预算拒绝 1,115 次，仍按原分组统计。额外查询 1,267 次，其中 1,247 次收到回复，784 次返回可用 Peer，342 次包含未尝试的 Peer。额外 TCP 连接 330 次，校验成功 17 次。校验总数包含随访不足的尝试。

按最接近整点的累计窗口差分，Phase 6.2 第 5 小时为 36.53 条/秒，Phase 6.1 的 24 小时测试同段为 53.35 条/秒。每秒新 Hash 数分别为 329.11 和 495.19，每秒完成的元数据任务分别为 229.43 和 326.40，唯一产出与完成任务之比分别为 15.92% 和 16.34%。不同日期的单次对比无法确定吞吐差异的原因。

Phase 6 Detail 观察到 1,876 个失败后出现未尝试 Peer 的抽样 Hash，其中 1,766 个完成了 30 分钟随访，成功数为 0。

Phase 6.1 在第二层去重时按来源和运行时段随机分组。在完成 30 分钟随访的 Hash 中，实验组恢复 61/957（6.37%），对照组恢复 0/963。共分配 1,008 / 1,012 个 Hash，随访不足的 51 / 49 个不进入该比率。预算拒绝 95 次，仍按原分组统计。额外 TCP 尝试 913 次，校验成功 63 次。这个计数不要求完整随访。不同日期的全机吞吐差异不能归因于恢复操作。

Phase 6.2 将随机分组提前到第一层采样去重，沿用 1/1024 抽样和 300 秒冷却。实验组只向本次采样来源额外查询一次，最多连接一个未试过的 Peer。对照组保留常规抓取流程。两轮的入组条件不同，分别比较每轮内两组的 30 分钟恢复率。全天整机净收益仍需同期对照。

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
| 6.2 · 24h | 2,624,077 | 30.37 | 38.50 / 95.80 | 426.07 / 460.49 | 2,048 / 1,285 | 28,074,855 | 30,574,965 / 470,237,301 | 92,939,216 |

[实验条件和原始文件](./benchmark.md)

## 优化里程碑

以下均为同一台远端测试机上的真实 DHT 抓取结果（`scaling_factor=10`）：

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

最终 120s 实测关键资源：1 vCPU 上 CPU 约 63%，进程峰值 RSS 约 113 MB，主机网络接收约 2.7 MiB/s；`unique_torrents=3954`，没有重复计数。

## 长跑稳态修复（660s）

完整实例在长跑约 8–10 分钟后出现掉速；用 `bitmagnet-bench crawl --duration-secs 660 --report-interval-secs 60 --json` 在同一台 1C/512M 远端机上复现了该问题。

- **修复前（baseline，660s）**：12,023 torrents，均速 **18.22 条/s（1,093 条/分）**，末段跌至 **7 条/s**；根因是 `sample_hashes_new` 316/s→75/s、`sample_hashes_ignored` 17/s→200–296/s，KTable 节点池 9,344→8,838 且新节点被拒。
- **修复（commit `115b125`）**：
  - 采样节点调度：记录 `last_sampled_at` / `last_new_hash_at` / `no_new_samples`；无新 hash 节点指数退避 300s→6h；遵守节点返回的 interval（60s–6h）；优先最久未采样节点。
  - KTable `NODES_K` 640→1280，节点池约 9k→约 13.9k。
  - 发现流程先判断 KTable 可接收再写 seen 缓存。
  - 采样背压：队列变浅时采样批次 60→10。
- **修复后（660s）**：18,748 unique torrents，均速 **28.41 条/s（1,704 条/分）**，在 660s 窗口内末段保持 22–28 条/s；CPU 57.7%，RSS 118 MB，峰值 127.8 MB，无 OOM/panic。该结果仅代表 660s 窗口，后续 30 分钟验证在约 t≈671s 再次出现断崖（29.7 → 7.8 条/s）。

按分钟分桶的完整前后对比以及外部公开数据对比见 [benchmark.md](./benchmark.md#长跑steady-state测试--660-秒)。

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

## 5 小时长跑与后续修复

660s 结果并不能代表长期稳态；后续 30 分钟验证（bench2）在 t≈671s 再次掉速，随后依次修复：

- `3665fa0`：限制采样 interval/backoff 上限、采样 claim lease、低水位 fallback 与旧无产节点淘汰。
- `b57dc31`：fallback 补满完整 batch，并增加每 tick 采样诊断计数。
- `f3fd18e`：节点池换血（10 分钟 stale TTL 淘汰、高水位门控、`find_node` 独立信号量与 40/s 随机目标发现、bootstrap 5 分钟重播种）；后续 bench4 30 分钟验证中出现回归（均速 **14.48 条/s**，t≈489s 掉到 3–6 条/s；bench3/`b57dc31` 为 **22.12 条/s**），已 **revert**；当前基准仍为 `b57dc31`。

5 小时长跑（bench3，`b57dc31` 构建，18000s，30s 桶）：

- 总量 **210,421 unique torrents**（duplicate 0），均速 **11.69 条/s = 701 条/分**，CPU 平均 32.6%，峰值 RSS 198.85 MB，网络 rx 16.26 GB（均 903 KB/s）。
- 每小时：0–60min 17.95/s、60–120min 11.74/s、120–180min 10.44/s、180–240min 9.58/s、240–300min 8.71/s（523 条/分）。
- 前 10 分钟峰值约 35.4 条/s，随后缓慢下降；`sample_ok` 稳定 36–39/s（不是采样饿死），但 `sample_hashes_new` 164→79/s、`ignored` 208→291/s，说明新 hash 产出受去重饱和限制；KTable 节点 13.4k→9.8k。

完整每小时数据、5 分钟曲线、内部指标与外部公开数据对比见 [benchmark.md](./benchmark.md)。

## 优化里程碑图表

<div class="chart-grid" markdown="0">
  <div class="chart-card wide">
    <h3>优化里程碑：吞吐趋势（torrents/s）</h3>
    <div class="chart-box"><canvas id="milestoneChart"></canvas></div>
    <p class="chart-note">11 个优化里程碑，数据与上方表格一致；长跑修复对比见 <a href="./benchmark.md">benchmark.md</a>。</p>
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
    '2.16 原始版本',
    '5.74 send_hash 非阻塞+并发扩容',
    '6.18 采样独立信号量+节点IP去重',
    '13.44 全链路并发扩展',
    '17.00 并发850',
    '17.45 peer过滤+计数',
    '19.61 缓存排序/采样间隔/NODES_K320',
    '23.87 metadata重试/去重+回退深度',
    '28.13 UDP 接收缓冲8MB',
    '31.25 NODES_K 640',
    '32.95 采样间隔收紧，120s 实测',
    '43.14 Phase 2 Frontier 120s',
    '46.66 Phase 2 Frontier 30min',
    '54.92 Phase 2.5 30min',
    '50.91 Phase 2.5 4h',
    '55.31 Phase 3 Step 1 4h (IPv6+gp2s)',
    '117.95 Phase 4 30min (四层控制+流体配平)',
    '66.66 Phase 4 4h (959k unique)',
    '122.17 Phase 4.1 30min (200k复采池+Kanban护栏)',
    '95.73 Phase 4.1 4h (1.38M unique)',
    '124.82 Phase 4.2 30min (100ms补槽+Lmax1000)',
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

## Phase 0 观测探针（零行为改动）

在不改变爬虫调度与行为的前提下，补齐只读诊断计数器与快照：

- `src/dhtcrawler/crawler.rs`：拆分 `node_sem_skipped`（bootstrap / find_node / old_ping / discovered）与 `sample_sem_skipped`；拆分 `sample_fail`（timeout / krpc / other）；新增 `sample_empty_responses`、`sample_zero_new`、`sample_fallback_*`、`ignore_hashes_rotations`。
- `src/protocol/dht/ktable/mod.rs`、`btree.rs`：新增 `diag_stats()`（BEP-51 yes/no/unknown、unproductive、满桶、/24 分布）与 `full_bucket_count()`；`NodeSnapshot.is_fallback` 标记 fallback 采样。
- `src/protocol/dht/responder.rs`：新增入站 `ping/find_node/get_peers/announce_peer/sample_infohashes/other` 计数。
- `src/bin/dhtrawl-bench.rs`：样本与汇总输出带上上述诊断字段及 `udp_rcvbuf_errors_delta`。

实测结果（详见 [benchmark.md](./benchmark.md)）：120s ×2 **39.81 / 41.77 条/s**；1800s **23.29 条/s（41,925 unique）**，通过 ≥ 22.12 回归门槛。关键发现：`sample_fail` 85.5% 为 timeout；`sample_ok` 中 47.4% 返回空 samples；fallback 采样占 34.7%，其中 85.7% 零新 hash；`Bep51::No` 节点占 15.4%；入站 `announce_peer` 仅约 0.03/s（NAT 环境，Phase 4 不触发）；`udp_rcvbuf_errors_delta=0`。4h 对照基线（v0.2.12）为 **12.83 条/s（184,701 unique，末小时 9.9）**。

## Phase 1 低风险结构止血（`6ecd03d`、`ca30ab2`、`b30b1c2`）

- **有界化 `metadata_seen` 与 `IgnoreHashes` 对齐（`6ecd03d`）**：将无界 `DashMap<Id, ()>` 替换为 2 代旋转 Bloom Filter（6M @ 0.1% FP，24h 轮换，~21.6 MiB 封顶），轮换时原地复用上一代缓冲杜绝 3 代峰值；`IgnoreHashes` 默认扩至 4M / 12h（~14.4 MiB 封顶）；1800s **23.14 条/s（41,649 unique）**。
- **优先淘汰 `Bep51Support::No` 节点（`ca30ab2`）**：`evict_unproductive_nodes` 优先淘汰确认不支持 BEP-51 的节点，`bep51_no` 从 1,845 降至 **1**；1800s 升至 **23.90 条/s（43,012 unique，末段 16.04/s）**。注：同期 A/B 测试“fallback 早采得 0 新 hash 不累加 `no_new_samples`”导致空样本节点（73.3%）无法换血、1800s 跌至 **16.31 条/s**，已回滚。
- **`old_nodes_ping_loop` 限批（`b30b1c2`）**：将 `get_oldest_nodes(cutoff, 0)` 改为 `64`，消除 10s 无界 permit 洪峰；1800s **23.51 条/s（42,322 unique）**。

## Phase 2 跨键空间 `SampleFrontier` + 直采 + Splider 前缀轮巡（`78309ad`）

彻底解决单原点 KTable 锁死新节点流入（`ktable_rejected > 1,000/s`）与 10 分钟后重复采样断崖：

- 新建 `src/dhtcrawler/frontier.rs`：`SampleFrontier`（32,768 有界队列 + 8,192 BEP-51 复采最小堆 + 4M/6h 原地复用 IP Bloom Filter ~14.4 MiB）与 `SpliderTargetGen`（16-bit 位反转前缀轮巡）。
- 所有响应带回的新节点绕过 `KTable::would_accept` 直接入队，跳过前置 `ping` 直发 `sample_infohashes`（一包三用），KTable 维持轻量（≤2,048）服务 `get_peers` 与低水位补给；保留 `--legacy-ktable-mode` 对照开关。
- 实测：120s ×2 **42.07 / 43.14 条/s**；1800s **46.66 条/s（83,988 unique，+110.9% vs 22.12 基线，末段 44.84/s，彻底消除 t≈600s 断崖）**，峰值 RSS **163.3 MiB**（平稳 ~150 MiB），`ping` 削减 96.5%，`udp_rcvbuf_errors` 增量 0。
- 长跑验证：4h **39.35 条/s（566,650 unique，逐小时 44.4→44.9→37.5→30.8）**；24h **19.75 条/s（1,706,336 unique，2.91× v0.2.9，逐小时 50.6→…→9.6，末 5 分钟 9.05）**，CPU 37.2%，峰值 RSS 239.2 MiB，`sample_fallback_total=0`。衰减尚未消除（上游 `sample_ok/s` 与单样本新鲜度下滑），下一步 Phase 2.5。原始数据：`docs/data/phase2-4h.json`、`docs/data/phase2-24h.json`。

### 阶段五（Phase 2.5）：2s 采样短超时 + 4,096 LIFO Frontier + KTable/Bloom 修复（`9d59dab`、`5dc10be`、`ccdf85f`、`095f3c8`）

针对 Phase 2 4h/24h 暴露的 `sample_sem` 超时占坑、32k FIFO 排队老化以及两处隐性损耗，按严格单 commit A/B 落地：

- `9d59dab`（Item 1）：新增 `DhtClient::sample_infohashes_with_timeout` 与可配置 `frontier_sample_timeout=2s`（保留 4s 默认 `query_timeout`），非拥塞 tick 批限 40 → 64。1800s **53.93 条/s（+15.6% vs 46.66）**，`sample_ok` 39.1 → **49.3/s**。
- `5dc10be`（Item 2）：Frontier 队列从 32,768 缩至 **4,096** 并默认 **LIFO** 出队（120s ×2 A/B 胜过 4096 FIFO），消除 ~6.6 分钟排队老化。1800s **55.16 条/s（+18.2% vs 46.66）**，峰值 RSS 降至 **150.7 MiB**。
- `ccdf85f`（Item 3a）：修复 `get_peers_request` 在 Frontier 模式下无条件写 KTable，将节点数限制在 `< 2,048`（实测 12.9k → **2,048**）。
- `095f3c8`（Item 3b）：`IgnoreHashes` 默认 Bloom 扩至 **16M / 0.5% FP / 24h**（单代 ~22.1 MiB），消除 24h 内 4–6 次轮换穿透。全量 1800s **54.92 条/s（+17.7%）**；**4h 长跑 50.91 条/s（733,125 unique，+29.4% vs Phase 2 39.35，末 5m 40.89，CPU 70.2%，峰值 RSS 191.4 MiB，`ktable=2,048`，`ig_rot=0`）**。原始数据：`docs/data/phase25-4h.json`。

### 阶段六（Phase 3 Step 1）：双栈 IPv4+IPv6 `DhtServer` + 入站 `announce_peer` 直连 + `get_peers` 2s 短超时（`dfa6745`）

打通公网 IPv6 双栈主动/被动发现通道，并解除 `get_peers` 4s 超时占坑反压：

- `DhtServer` 在 `allow_ipv6=true` 时独立绑定 `0.0.0.0:port` 与 `[::]:port`（`IPV6_V6ONLY=1`），按目标地址族路由 UDP 收发，彻底消除单 socket 跨族 `EAFNOSUPPORT`；
- 将 `Responder` 校验通过的入站 `announce_peer` 经有界非阻塞通道接通至 `direct_peer` metadata 流水线，并新增 `v6_*` / `inbound_direct_peer_*` 诊断计数器及 `--get-peers-timeout-ms` 参数；
- 实测：120s 探针 A（`--allow-ipv6`, `gp=4s`）**46.93 条/s（v6 946 / 16.8%）** → 探针 B（`--allow-ipv6 --get-peers-timeout-ms 2000`）**49.89 条/s（v6 1,024 / 17.1%，`hash_queue_dropped` 降 36.5%）**；**4h 长跑 55.31 条/s（796,483 unique，+8.64% vs Phase 2.5 50.91，4.31× v0.2.12，逐小时 54.8→59.8→57.9→48.3，末 5m 43.68，v6 贡献 144,391 条 / 18.1%，入站 `direct_peer` 转化 710/2,677 = 26.5%，CPU 76.6%，峰值 RSS 194.8 MiB，`udp_rcvbuf_errors_delta=0`）**。原始数据：`docs/data/step1-v6-4h.json`。

### 阶段七（Phase 4 / Roadmap 全量）：四层近似最优控制与三阶段流体配平（`cdfe66e`、`da34098`、`774fade`、`8b8ada9`、`2c69130`）

按 [roadmap.md](./roadmap.md) 逐阶段独立 commit 落地四层工程控制模型：

- **P0（`cdfe66e`）**：新增 `src/dhtcrawler/control.rs`，基于 `sample_rtt` 分族直方图在线求解截断更新回报最优超时（自动收敛至 `v4/v6 ≈ 769ms`）+ 下游队列/CPU/UDP 护栏驱动的 Kanban 动态采样并发控制；
- **P1（`da34098`）**：`SampleFrontier` 升级为 5s 年龄门控 Drop-Oldest Ring-LIFO，并将 `visited_ips` 写入延迟至 `pop_batch`（消除栈底 4,032 死木与 Bloom 误烧，淘汰 992k 老化条目，队首等待 p50/p95 降至 24/128ms）；
- **P2（`774fade`）**：`requester.semaphore` 扩容至 1,600 消除 4× 内部排队、800ms 有界/可选 `get_peers_scrape`、Metadata 交错对冲（$K_0=1\text{–}2 \to K_{\max}=2\text{–}4$，200ms hedge）+ 队列感知贝叶斯最优停止 $f_{\max}(q_M)$ + 低收益重试门控；
- **P3 + P3c（`8b8ada9`、`2c69130`）**：32 桶分层 Ring-LIFO + 折扣单位槽秒 UCB Bandit（5% 探索保底 + `SourceObservations` P4 延迟 verified-unique 归因奖励）+ Revisit 机会成本门槛过滤 + `get_peers_workers` 扩容至 `140*scaling=1400` 完成三阶段流体配平；
- **实测（远端 1 vCPU / Debian 13，`--allow-ipv6 --get-peers-timeout-ms 2000`）**：
  - **120s ×2**：**102.46 / 100.38 条/s**（同期基线 64.26 → +56%–59%）；
  - **30 分钟（1800s）**：**117.95 条/s**（212,319 unique，dup=0，5.33× `b57dc31` 22.12 回归门槛，2.15× Phase 2.5 54.92），六个 5 分钟分桶全程无衰减（`114.3→121.6→115.4→119.9→121.9→112.8`），CPU 均值 63.18%（窗口峰值 78.44%），峰值 RSS 273.0 MiB；
  - **4 小时（14400s）**：**66.66 条/s（959,927 unique，dup=0，+20.5% vs Phase 3 Step 1 55.31，5.20× v0.2.12）**，逐小时 `102.76→59.12→54.70→50.77`，末 5 分钟 **51.84 条/s**（+18.7% vs Phase 3 Step 1 43.68），CPU 均值仅 **35.24%**（不到 Phase 3 Step 1 76.6% 的一半，单位 CPU 产出 2.6×），峰值 RSS 312.3 MiB，`backpressure_pause=0`、`hash_queue_dropped=0`、`peer_busy=0`、三次 Bloom 轮换均为 0，Kanban 在 2–4h 自动从 `100` 扩至 `210`（前 2 个 peer 贡献 79.4% metadata 成功；主机 `udp_rcvbuf_errors_delta=99,129`）。紧凑数据：`docs/data/phase4-4h.json`。

### 阶段八（Phase 4.1 抗衰减优化）：Kanban 丢包率护栏 + 200k 价值感知 Revisit 池 + 非对称 IP 冷却（`ff64fe2`）

基于 Phase 4 4h 数据的乘法归因分解（第 2–4 小时掉速中约一半来自物理新颖度耗尽 $\nu: 82.7\%\to 42.7\%$，另一半来自可避免的工程损耗：`8,192` Revisit 堆在 20 分钟锁死叠加 `visited_ips` 6–12h 封禁存活节点导致 `v4_ok` 从 `57.6%` 跌至 `27.3%`；以及 Kanban 因单包主机 `RcvbufErrors` 过早刹车使 CPU 闲置在 28–30%），落地三项定向修复：

- **Kanban 丢包率护栏与响应度（`control.rs`、`crawler.rs`）**：将主机内核 `udp_rcvbuf_errors` 退避条件改为 `>= 25 且丢包率 > 0.5%`（保留进程内 `raw_udp_drops > 0` 立即退避），预填充饱和判据放宽至 `50%`，步长升至 `(3*scaling).clamp(12, 40)`，tick 批上限放宽至 `(target/2).clamp(64, 320)`；
- **200k 价值感知双堆 Revisit 池 + 60% 份额上限（`frontier.rs`）**：`DEFAULT_REVISIT_HEAP_CAP` 从 `8,192` 扩至 **`200,000`**，采用时间最小堆 + 预期收益最小堆双索引（满时按 `expected_yield` 淘汰最低价值节点而非 Drop-New）与 `revisit_ips` 去重，并在新鲜队列非空时限制单批复采不超过 60% 以防新鲜探索饿死；
- **非对称存活/死节点 IP 冷却（`frontier.rs`、`crawler.rs`）**：将 `visited_ips`（弹出冷却）设为 `45m / 2M`，同时新增 `dead_ips`（`6h / 4M`）专用于超时、KRPC 拒绝与空存量节点，避免误封确认存活的 BEP-51 节点；
- **实测（远端 1 vCPU / Debian 13，`--allow-ipv6 --get-peers-timeout-ms 2000`，123/123 单测通过）**：
  - **120s ×2**：**116.17 / 108.74 条/s**（13,955 / 13,059 unique，dup=0，超 Phase 4 `102.46 / 100.38` **+8.3%–+13.4%**），CPU `74.98% / 73.21%`，`bp=0`、`raw_drop=0`、`rev_drop=0`；
  - **30 分钟（1800s）**：**122.17 条/s（219,920 unique，dup=0，新最佳 30min 基线，+3.6% vs Phase 4 117.95，5.52× `b57dc31` 22.12 回归门槛）**，六个 5 分钟分桶 `118.8→124.7→122.1→129.0→116.2→121.8`，`v4_ok` 稳在 `58.3%–61.8%`，`rev_q` 平滑累积至 **`117,814 / 200,000`**（`rev_drop=0`），CPU 均值 70.52% / 峰 87.50%，峰值 RSS 293.5 MiB，`bp=0`、`hdrop=0`、`peer_busy=0`；
  - **4 小时（14400s）**：**95.73 条/s（1,378,592 unique，dup=0，新最佳 4h 基线，+43.6% vs Phase 4 66.66，+73.1% vs Phase 3 Step 1 55.31，7.46× v0.2.12）**，逐小时 `112.09→97.30→96.41→77.11`（第 2–3 小时基本拉平近 100/s，较 Phase 4 分别提升 **+64.6% / +76.3% / +51.9%**），末 5 分钟 **64.68 条/s**；`rev_pop=918,791`（占 14.6%，`rev_drop=46`），`v4_ok` 前 2 小时稳居 `58%–66%`，Kanban 随新颖度下降平滑从 `103 → 578` 扩至 4.3× 派发速率（`λ_S: 178→758/s`），CPU 均值仅 **53.04%**（窗峰 83.17%），峰值 RSS 360.1 MiB，`raw_drop=0`、`hdrop=0`、`peer_busy=0`、`bp=1`。紧凑数据：`docs/data/phase41-4h.json`。

### 阶段九（Phase 4.2 细粒度补槽与高上限）：Kanban `L_max=1000` + `100ms` 补槽 + 低水位 `find_node` 补给 + 16M `metadata_seen`（`e5774a1`）

针对 Phase 4.1 4h 末段（210–240m）暴露的四处剩余工程瓶颈——Kanban 顶到 `600` 上限而 CPU 仅 `41.4%`、`250ms` 补槽周期造成 `~21%` 槽位空转、`fq` 跌至 `1,958` 时 `find_node` 仅 20/s 补给以及 `metadata_seen`（6M）在第 2.5 小时触发轮换：

- **Kanban 上限与步长（`control.rs`）**：`max_target` 扩至 `(100*scaling).clamp(initial, 1000)`，`step_up` 升至 `(4*scaling).clamp(16, 50)`，保留全部 CPU/UDP/队列护栏；
- **100ms 细粒度补槽 + 低水位 `find_node` + 16M `metadata_seen`（`crawler.rs`）**：采样循环周期从 `250ms` 缩至 `100ms` 并平滑批限至 `(target/3).clamp(32, 240)`；`FRONTIER_LOW_WATER` 提至 `3,000` 并分级提升低水位 `find_node`（`<3000 → 48/s`、`<1500 → 96/s`）；`metadata_seen` 对齐为 `16M / 0.5% FP / 24h`；
- **实测（远端 1 vCPU / Debian 13，123/123 单测通过）**：
  - **120s ×2**：**104.90 / 104.41 条/s**（12,605 / 12,537 unique，`infS/kb` 跃升至 84%–96%，`bp=0`、`raw_drop=0`）；
  - **30 分钟（1800s）**：**124.82 条/s（224,693 unique，dup=0，新最佳 30min 基线，+2.2% vs Phase 4.1 122.17，5.64× `b57dc31` 22.12 门槛）**，六个 5 分钟分桶 `121.0→127.8→127.1→125.7→122.1→126.2`，`infS/kb` 稳在 `82.1%–87.4%`，`udp_err` 丢包率从 `2.70%` 降至 **`2.36%`**（UDP 收包量反增 +9.1%），CPU 均值 75.46% / 峰 86.25%，峰值 RSS 315.2 MiB，`rev_q=132,467/200k`（`rev_drop=0`、`meta_rot=0`、`bp=0`、`hdrop=0`）；
  - **4 小时（14400s，Phase 4.2 `e5774a1` 中间态）**：**90.69 条/s（1,305,901 unique，逐小时 `119.8→110.0→91.2→42.2`）**——前 2h 领先 Phase 4.1 +74k 条，但第 4h 因 `L_max=1000` 过快抽干存活池并撞上 `45m` `visited_ips` 轮换时钟，导致 `fq→0` 锯齿饥饿（由 Phase 4.2b 修复）；
- **Phase 4.2b 根治修复（`5af6fa3`）**：将存活节点弹出冷却 `DEFAULT_VISITED_IP_ROTATION` 从 `45m/2M` 缩至 **`15m/1M`**（死节点 `dead_ips` 仍保持 `6h/4M` 封禁不变），并将 Kanban 收敛至 `L_max=800` 且增加 `frontier_util >= 25%` 扩容门控；
  - **120s ×2**：**100.04 / 107.57 条/s**（12,018 / 12,917 unique，`sample_ok` 56.8%/58.5%，峰值 RSS 242.8/248.0 MiB）；
  - **30 分钟（1800s）**：**118.96 条/s（214,150 unique，5.38× `22.12` 门槛，`sample_hashes_new=2,283,516` @ 81.3% 新颖度）**；
  - **4 小时（14400s）**：**98.36 条/s（1,416,380 unique，dup=0，+2.75% vs Phase 4.1 95.73，+47.6% vs Phase 4 66.66，7.67× v0.2.12）**，逐小时 `118.23→110.56→92.46→72.51`（彻底消除第 4h 断崖，较 Phase 4.2 第 4h 抬升 +71.7%），累计新 hash 达 **12.30M**，`rev_q` 平滑增长至 `151,267/200k`（`rev_drop=85`），`meta_rot=0`、`ig_rot=0`、`raw_drop=0`、`hdrop=0`、`peer_busy=0`，CPU 均值 60.49% / 窗峰 90.22%，峰值 RSS 387.1 MiB。紧凑数据：`docs/data/phase42b-4h.json`。

### Phase 4.3（`c00cfff`）：被动 `get_peers` 旁听补给 + Stage G 净化与自适应超时 + 大户宽限重访

针对 Phase 4.2b 4 小时法医日志暴露出的 4 项结构损耗（4.56M 入站 `get_peers` 被直接丢弃、2.89M `metadata_no_peers` 空转占坑、5.56M 低回报重试仅赢 2.16%、3.24M Stage G 跑满 2s 超时、以及第 3–4 小时 67.9% 的 `0-new` 抽样误杀高存量大户节点），实施 5 项协同优化：

- **低水位被动 `inbound_get_peers` 补给（`responder.rs` + `crawler.rs`）**：非阻塞旁听入站 `Q_GET_PEERS` info_hash，仅在 `hash_queue < hash_low/2` 且 `metadata_queue < metadata_low/2` 时向最近 KTable 节点（排除请求来源 `ev.from`）发起 `get_peers`，实现零 Stage S 成本的逆周期补给；
- **Stage G 死 peer 前置过滤 + 立即 depth-1 下探（`crawler.rs`）**：在 `get_peers_request` 阶段先用 `failed_peers` 过滤并去重，若 depth-0 返回的 peer 全部已死，不再写入 `metadata_seen` 或空占 `metadata_tx`，而是直接触发 depth-1 更近节点下探；
- **Stage G 自适应 Renewal-Reward 超时（`control.rs` + `crawler.rs`）**：基于 `get_peers_rtt` 直方图实时求解最优超时 $\tau_{\text{gp}}^* \in [800\text{ms}, 2000\text{ms}]$；
- **Stage M 重试门槛收紧（`control.rs` + `crawler.rs`）**：将 `alt_nodes` 兜底重试门槛收紧至 `meta_util <= 0.10 && hash_util <= 0.10 && peers_attempted <= 3`；
- **大户 1-strike 宽限重访（`control.rs` + `frontier.rs` + `crawler.rs`）**：在 `FrontierNode` / `RevisitRecord` 追踪 `zero_streak`，对 `num >= 200` 且首次遇到 `0 new` 的确认大户按保守 Laplace 收缩 `0.5/(m+2)` 计算预期收益，仍须通过 `revisit_opportunity_gate` 方可重排；
- **实测（远端 1 vCPU / Debian 13，123/123 单测通过）**：
  - **120s ×2**：**101.36 / 107.51 条/s**（12,185 / 12,919 unique，`meta_ok/proc` 从 13.5% 跃升至 **18.00% / 18.02%**，`no_peers` 从 ~25k 降至 350 / 419，$\tau_{\text{gp}}^*$ 收敛至 1052ms）；
  - **30 分钟（1800s）**：**121.53 条/s（218,779 unique，dup=0，+2.16% vs Phase 4.2b 118.96，5.49× `b57dc31` 22.12 门槛）**，5 分钟分桶 `110.5→124.2→121.2→125.0→124.6→122.8`，`meta_ok/proc` 升至 **18.79%**（+4.51pp），`no_peers` 暴跌 **-98.2%**（373k → 6,681），`retries` 降 **-65.4%**，`gp_ok` 增 **+6.7%**，$\tau_{\text{gp}}^* = 1025\text{ms}$；
  - **4 小时（14400s）**：**99.51 条/s（1,433,024 unique，dup=0，当前最佳 4h 基线，+1.17% vs Phase 4.2b 98.36，+3.95% vs Phase 4.1 95.73，+49.3% vs Phase 4 66.66，7.76× v0.2.12）**，逐小时 `115.20→108.56→95.17→79.45`（第 4 小时 **+9.6%**，末 30 分钟 **76.55 vs 66.13**，末 5 分钟 **69.50 vs 34.14 = 2.04×**，末段 `fq` 保持 `1,273/1,578` 无塌陷）；被动 `inbound_get_peers_enqueued` 累计 **1,231,354**（`H1 141k → H2 +215k → H3 +389k → H4 +487k` 逆周期放大），Stage G 前置过滤 **8.73M** 死 peer 使 `metadata_no_peers` 暴跌 **-99.44%**（2.89M → 16,257）、`meta_ok/proc` 升至 **17.93%**（+4.75pp）、`gp_ok` 增 **+18.3%**（25.85M），`whale_grace` 在低新颖度后期自动触发 **1,433** 次，全程 **`bp=0`、`hdrop=0`、`raw_drop=0`、`meta_rot=0`、`ig_rot=0`**，CPU 均值 61.53% / 窗峰 90.29%，峰值 RSS 398.0 MiB。紧凑数据：`docs/data/phase43-4h.json`；
  - **24 小时（86400s）**：**31.17 条/s（2,692,946 unique，dup=0，全历史 24h 新纪录，+57.8% / +986,610 条 vs Phase 2 19.75/s，4.60× v0.2.9 6.78/s）**。前 4h 复现性极佳（`115.34→106.91→96.99→78.68`，合计 `1,432,607` = `99.49/s`，与独立 4h 误差仅 `0.02%`），H05–H08 完成存量耗尽过渡（`47.7→38.0→27.8→21.0/s`），H09–H24 进入外生新种出生/回流稳态平台（`9.3–18.7/s`，末 6h 均值 **`13.07/s`**，末 1h **`10.38/s`**）；被动 `inbound_get_peers_enqueued` 24h 累计 **`14.01M`**（H13–H24 稳定提供 `157–240/s` 零 Stage S 成本补给），Stage G 前置过滤 **`21.43M`** 死 peer、`meta_ok/proc = 15.72%`、`whale_grace = 54,443`；24h 平均 CPU **`36.72%`**，峰值 RSS **`463.1 MiB`**（H09–H24 稳定在 `429.7–432.5 MiB` 零内存泄漏），`hdrop=0`、`raw_drop=0`、`peer_busy=0`、`meta_rot=1`（H24 触发）、`ig_rot=5`（累计写入 45.97M 超过 16M 容量按预期轮转）。紧凑数据：`docs/data/phase43-24h.json`。

### Phase 5 实验分支（`0d55629` / `1acd379`，未合入 `main`）：分区虚拟 NodeID 证伪与执行面经验沉淀

在独立分支 `feat/phase5-multi-id-passive-dht` 上系统测试了单端口 16-bit 分区虚拟 NodeID（65,536 分区）、闭环 `passive_promote` 温控、无锁单任务批处理 Responder 与 `res_nodes` XOR 排序：

- **Phase 5a/5b（120s/30m 探针）**：常开 16-bit 虚拟 ID 仅 90 秒即把有效 `announce_peer` 放大 **50×**（`1.9 → 97/s`），但入站总查询破 `1,000/s` 打满单核（`97.5%`）致 `q_drop=12.9k–33.9k`；引入单任务 `recv_many(32)` + `try_send_to` 无锁批处理 Responder、单轮 SHA-256 零分配 token 与 1/16 采样 `KTable::put_hash` 后，`q_drop` 彻底清零；
- **Phase 5c（`0d55629`，未合入）**：30m 达 `122.10/s`（`meta_ok/proc = 19.77%`），但 4h 跌至 **`95.24 条/s`**（1,371,463 unique，-4.27/s vs Phase 4.3）——根因为对 `res_nodes` 按 `n.id XOR info_hash` 重排把公网 Sybil/蜜罐/失活节点排到前排，导致 `gp_fail` 暴涨 **+75.7%**（`4.26M → 7.48M`，失败率 `14.1% → 24.4%`）；
- **Phase 5d（`1acd379`，未合入）**：撤销 XOR 排序并将闭环 `passive_promote` QPS 门槛放宽至 `900/1200` 后，`gp_fail` 率如期回落至 `15.0%`（与 Phase 4.3 对齐），且 `q_drop=0`、峰值 RSS 降至 `363.1 MiB`（-35 MiB）；但 4h 均速反而降至 **`86.01 条/s`**（1,238,518 unique，-13.50/s vs Phase 4.3）。
  - **关键证伪结论**：仅 7/238 窗口开启虚拟 ID 脉冲就招来 **`+760 万` 额外入站包**（`in_gp=11.06M` 为 2.44×、`valid_ann=144,920` 为 5.23×），但仅换来 **`+3,549` 条直连成种（`+0.25/s`）**，却把 `212 KiB` 内核 `rmem_max` 下的 `udp_rcvbuf_errors` 推高 **+41%**（`568k → 802k`），触发 Kanban 将 H2–H3 主动并发 `Ls` 腰斩（`306→153`、`663→290`），净损失 `-170 万` 主动新 hash（`-13.50/s`），单核单 socket 净 ROI 为 **`-54:1`**。因此分区虚拟 ID 仅适合独立多核/独立 UDP 端口的纯被动监听节点，不合入 `main`。

### Phase 6 被动恢复观测 (`e57edb3`, 2026-12-27–28)

以 24 小时内抓到的不同种子数验收。两轮长测首末四小时对比中，每秒完成的元数据任务数下降对应约 81%–82% 的对数吞吐降幅。详见[抓取率分解与跨轮回放](./math-model-and-optimization.md)第 1.1 节。

原始 24h 文件的[离线回放](./observability-math.md)核对到 4,637,457 次去重跳过和 147,375 次原有重试成功。旧日志缺少未试端点信息。

两次 120 秒测试分别为 105.69/s（12,703）和 106.80/s（12,827）。24 小时共获得 2,714,664 个唯一结果。 24 小时均速从 Phase 4.3 的 31.17/s 到本轮的 31.42/s（+0.81%），两轮均无重复。单次公网对比无法分离探针开销和网络变化。

24 小时样本中，首次失败的 12,651 个 Hash 有 2,840 个（22.45%）在至少 300 秒后遇到元数据去重拦截，其中 2,802 个来自查询结果，42 个来自宣告，4 个两者都有。受阻后在本轮内成功的为 0。首次失败后成功的 158 个包含即时重试。 候选可能包含旧 Peer，晚入组的观察期较短。额外重试的净收益待对照验证。

[配置与测试数据](./data/phase6.json) · [Benchmark](./benchmark.md)

## 无效与回退方向

以下方向在迭代中已被验证收益有限或会引入负收益，不建议回退到这些做法：

- **未解决底层瓶颈前盲目加并发**：UDP 接收缓冲、缓存、节点池与调度瓶颈未修复时，继续提高 `scaling_factor` 或 metadata 并发收益很小，甚至会放大丢包与排队。
- **未扩大 UDP 接收缓冲时堆并发**：`SO_RCVBUF=8MB` 之前，接收缓冲溢出导致 `RcvbufErrors` 丢包；此时增加并发只会增加无效发送。
- **回退节点去重 / peer 过滤**：KTable 节点去重、采样节点去重以及私有/非法/IPv6 peer 过滤可减少重复采样和无效 peer 请求，回退会明显降低吞吐。
- **把 90s 结果作为验收口径**：90s 受前 15–30s 冷启动爬升和短时波动影响大，不能与 120s 结果混用或横向比较。
- **关闭 metadata 重试与连接超时管理**：会降低 peer 连接失败后的恢复效率，导致有效元数据产出下降。
- **只做纯 crawl 结果并类推端到端性能**：完整应用还包含 PostgreSQL 写入、HTTP/API、WebUI 与分类处理，端到端吞吐明显低于纯 crawl；优化时需区分口径分别观测。
- **对 `get_peers` 返回的 `res_nodes` 按 XOR 距离重排（Phase 5c 证伪）**：公网 DHT 中 Sybil/蜜罐/失活爬虫扎堆贴近热门 hash 前缀，破坏远端节点原有的“活性优先”返回顺序会导致 `get_peers_fail` 暴涨 `+75.7%`（`14.1% → 24.4%`），并间接切断 `SampleFrontier` 的新节点补给。
- **在 1 vCPU / `212 KiB rmem_max` 单 UDP socket 主动爬虫上启用分区虚拟 NodeID（Phase 5d 证伪）**：虽然能将有效 `announce_peer` 放大 5×–50×，但直连成种仅增 `+0.25/s`，却招来 `+760 万` 额外入站包导致内核 UDP 丢包飙升 `+41%`、Kanban 主动采样并发被腰斩，净亏损 `-13.50/s`（ROI `-54:1`）。虚拟 ID 仅适用于独立端口/独立节点的纯被动监听服务。

## 测试与观测脚本

两个脚本都在 `scripts/`，并已加可执行权限。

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
BITMAGNET_BENCH=/path/to/bitmagnet-bench scripts/dht-bench.sh
```

### `scripts/dht-bench-observe.sh`

在 bench 运行期间从 `/proc` 每 N 秒采样目标进程的 CPU、RSS、fd 数和网络收发，输出 CSV 时间序列：

```bash
# 观察指定 PID，每 5 秒采样，持续 130 秒
scripts/dht-bench-observe.sh --pid <pid> --interval 5 --duration 130

# 自动探测正在运行的 bitmagnet-bench crawl / bitmagnet 进程
scripts/dht-bench-observe.sh --interval 5 --duration 130

# 后台运行 bench 并同时观测
./dist/bitmagnet-bench-linux-amd64 crawl \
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


## Phase 6.9 · 660 秒

已校验 [77,706 unique · 117.71/s](https://dhtrawl.github.io/page/continuous/#experiment)


## 持续基准测试记录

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
