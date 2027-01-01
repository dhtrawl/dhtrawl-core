# 可观测性数学定义与不变量

本文定义 crawler 可观测性字段的数学语义。计数器是进程生命周期内的累计值，`*_rate` 与 `queue_utilization` 是由当前快照计算的窗口无关比例。两者不能混用。

## 比例字段

- `frontier_admission_drop_rate = D/(E+D)`，其中 `D >= 0` 是 fresh frontier 满而丢弃的入队尝试，`E >= 0` 是 fresh 成功入队数。若 `E+D=0`，JSON 为 `null`。由于 `0 <= D <= E+D`，值域为 `[0,1]`。固定 `E` 时随 `D` 单调不减，固定 `D` 时随 `E` 单调不增。累计计数的比值是生命周期累计比率，不能解释为 60 秒窗口比率。
- `sample_timeout_rate = T/S`，`T` 为 timeout 数，`S` 为 dispatched 数。`S=0` 时为 `null`。在 `T<=S` 不变量下值域为 `[0,1]`，否则暴露 `null` 表示计数不一致。
- `sample_new_ratio = N/(N+I)`，`N` 为 new hashes，`I` 为 ignored hashes。`N+I=0` 时为 `null`。在两者非负且分类完备时值域为 `[0,1]`。
- `sample_zero_new_rate = Z/O`，`Z` 为 zero-new 事件，`O` 为成功 sample 响应数。`O=0` 时为 `null`，并要求 `Z<=O`。

比例计算不截断异常值。当前实现对分子大于分母的情况返回 `null`，用于暴露不变量破坏。

## 队列利用率

`queue_utilization = Q/C`。兼容累计字段的 `Q` 是 frontier queue 的 peak（生命周期峰值），`C` 是 `DEFAULT_FRONTIER_QUEUE_CAP` 编译期容量 4096。只有 `Q<=C` 不变量成立时值域才是 `[0,1]`。若 `Q>C`，`queue_utilization` 为 `null`，并设置 `queue_utilization_overflow=true`，不能把异常值截断为 `1`。该兼容字段保留原分母，使用自定义容量的运行应读取 `observation.queues.frontier.configured_utilization_current/configured_utilization_peak` 或窗口 `state.frontier` 中同名字段，以及 `constraints.queue_utilization_current/peak/overflow`。实际容量由 frontier 锁内读取；`legacy_utilization_capacity` 与 `legacy_queue_utilization_capacity` 标出旧分母。peak 为采样得到的生命周期高水位。

## IPv4/IPv6 合计

对同一计数器、同一时间范围、互斥且完备的地址归属，必须满足 `total = v4 + v6 + unknown`。IPv4-mapped IPv6 地址、协议层 canonicalization 或重复观察可能破坏互斥性。实现必须先定义 canonical address 归属，再声称可加总，不能仅凭字段名称相加。

## 窗口差值

60 秒窗口差值应定义为 `delta_60s(t)=cumulative(t)-cumulative(t-1)`，要求 counter 单调递增。若观察到下降，通常表示重启、进程 rotation 或计数器重置，此时应丢弃该窗口或标记 reset，不能产生负 delta。当前真实爬虫窗口使用相邻快照差值，延迟分位数使用固定桶累积直方图的差值。

## `observability_window` 契约

`observability_window` 是离散时间记录，包含 `window_start`、`window_end`、`duration`、`duration_secs`、`counter_reset`、`cumulative`、`delta`、`state`、`actions`、`transitions`、`reward`、`constraints` 与 `node_observation`。差值由相邻累计快照计算。计数回退时对应差值为零并标记 `counter_reset=true`。队列状态包含当前占用、峰值和容量。该观测对象中的 CPU、RSS、UDP 接收缓冲区错误仍不可用。窗口收益比例的分母为零时返回 null。

## Bench JSON 序列
`observability_windows` 是按 `report_interval_secs` 追加的窗口序列，每个元素包含 `window_start`、`window_end`、`duration_secs`、累计 `cumulative` 与相邻快照差值 `delta`。`samples` 保留为兼容字段，并继续携带对应的 `observability_window`。bench 在启动 crawler 前建立基线，首次窗口也包含真实事件差值。计数器回退时标记 `counter_reset=true` 且 delta 不为负。无法采集的运行时指标使用 JSON null，并在 `constraints.unavailable` 说明原因。

### 流式 JSONL（12 小时采集）

可选 `crawl --windows-jsonl <path>` 创建新文件；文件已存在则返回错误，避免覆盖历史证据。首行 `record_type=header` 含 `schema=dhtrawl.crawl.windows.v1`、`source=live_dht_crawl`、版本和有效配置，包括报告周期、地址族、frontier 模式、容量与 timeout。之后每个报告窗口立即写入一条 `record_type=window`，包含 `elapsed_s`、`crawl_stats` 累计计数、`observability_window`、总量与窗口吞吐、unique、RSS 及 socket/UDP/KTable/responder 诊断。每条记录写完换行并 flush。文件打开、写入或 flush 错误会终止采集并明确返回错误。

结束行 `record_type=final` 含 `stop_reason`、末段窗口、累计量、最终观测及进程/主机指标。到期、输出通道结束及进入采集循环后收到 SIGINT/SIGTERM 时生成 final，`snapshot_phase=before_shutdown_cancel` 标明 `crawler_state`、inflight 和尾段快照在停机取消前读取，已请求取消并 abort worker，未等待排空；bind 失败生成带错误的 final，观测为 null。强制终止、断电、文件写入失败可能没有 final，恢复时逐行解析已完成且以换行结尾的记录，丢弃不完整尾行。flush 将数据交给操作系统，未执行每行 fsync。

JSONL 启用时，stdout `--json` 仍有最终摘要、`observability_final_window` 和 `windows_jsonl` 路径，`window_storage=jsonl_only` 表示窗口序列存于文件，兼容数组 `samples` 和 `observability_windows` 为空。关闭 JSONL 时，原有 stdout JSON 序列继续提供，无文件写入。默认 `--json` 模式下，`samples[*].observability_window` 与 `observability_windows[*]` 各自保留一份序列化后的报告对象，其中单节点事件及淘汰记录可能较大。即使单次真实观测快照有界，报告序列的内存占用仍随窗口数线性增长。长测推荐使用 `--windows-jsonl <path>`，如需 stdout 摘要可同时指定 `--json`。JSONL 避免报告序列累积，原有 unique hash 集合仍随 unique 数增长。进程 CPU 近似值按 Linux /proc tick（100 Hz 假设）和窗口时长计算，窗口值可用于报告周期粒度的 CPU 峰值分析；网络值为非 loopback 主机接口累计字节差值，包含主机其他流量。JSONL CPU/网络读取失败或计数回退时相应窗口值为 null。全局 RSS 为采集时点和进程生命周期峰值。所有这些全局成本均不可直接按地址族分配。

## 真实爬虫观测字段

### 时间边界与兼容性

- `window_start`、`window_end` 为 bench 计时开始（启动前基线快照之前）的单调时钟秒数。duration deadline 在 crawler 启动及初始采集准备后设置。报告时间戳在组件快照读取前取得，最终 elapsed 在采集循环退出后、最终快照及停机取消前取得。异步 select 中到期与接收/报告分支竞争，报告采样或序列化可能延迟处理到期信号，因此临近到期的报告后可能还有短尾窗。这些时间戳标记采集边界，快照读取期间 crawler 仍可能更新计数。各组件独立读取，整个快照没有全局事务锁，截止或报告边界附近的事件可能在不同计数器中落入相邻窗口，最终快照仍可能存在在途工作和未消费的输出。
- `observability_windows` 与原有 `samples[*].observability_window` 保持逐报告对应关系；新增 `observability_final_window` 保存最后一次报告至退出采集时的尾窗口，停机取消前读取。累计值与窗口差值保留原有 JSON 字段。旧 `*_peak` 差值表示生命周期峰值的增长量。
- `GET /api/v1/crawler/stats` 与 `GET /api/v1/crawler/status` 新增 `observation`，包含当前状态、累计阶段事件及 `latency_since_bind`。HTTP 读取无需重置计数器，多个读者互不影响。
- 保留 main 与 v5 原有 JSON 字段名称及计数语义。Rust 源码兼容性有限，移植为 `CrawlerStats`、`FrontierNode`、`PushOutcome` 和 `SampleInfoHashesResult` 增加了 public 字段。下游穷举式 struct literal 或解构模式可能需要更新（支持 Default 时可使用 `..Default::default()`，或补齐新增字段；解构时可使用 `..`）。

### 队列与阶段

| 字段 | 定义 |
| --- | --- |
| `state.frontier` | fresh frontier 当前条数及实际配置容量，peak 为旧生命周期采样峰值。 |
| `state.revisit_queue` | revisit heap 全部定时条目（含未到期条目），与 fresh frontier 独立。 |
| `hash_queue`、`metadata_queue`、`discovered_queue`、`announce_queue`、`output_queue` | 实际 Tokio channel 已占用槽位（max_capacity − capacity），包括极短的发送预留；`closed` 表示接收端关闭。 |
| `state.inflight` | 分阶段当前已开始且尚未结束的工作数。HTTP 对应 `observation.inflight`。 |
| `transitions.stages.<stage>.cumulative/delta` | 按 canonical IPv4、IPv6、unknown 分组的 started、completed、success、timeout、other_failure、cancelled；delta 中的 inflight 仍为窗口结束时的 gauge。 |

`ping_rpc`、`find_node_rpc`、`sample_rpc`、`get_peers_rpc`、`scrape_rpc` 从客户端调用开始到返回或 future 被丢弃，含本地编码、调度及解析，代表实际调用次数而非确认发上网络的 UDP 包数。RPC success 表示客户端返回 Ok。ping 后续 ID 校验仍由旧 ping 计数负责。任务阶段 `sample_work`、`get_peers_work`、`metadata_work` 覆盖响应处理、下游发送等待与重试安排；`announce_work` 覆盖已通过过滤的 announce 入 metadata 队列尝试。尚未首次 poll 的 spawned task 不计入阶段 gauge。RPC、peer attempt、work 可嵌套，不应相加；status 顶层 inflight 仅汇总互不嵌套的 ping/find RPC 及各 work 阶段。四种 work 阶段统一归入 unknown，因为一次任务可能涉及多个目标；DHT 调用目标、TCP peer 尝试及最后一次 get_peers 目标分别按族记录。UDP server 流水线沿用现有诊断计数。

每个阶段通过作用域 guard 记录进入、退出和 drop，包含任务 abort 和 race loser 等取消路径。scrape RPC 的剩余预算 timeout 在 guard 内转换成 Timeout，任务外部 drop 仍计 cancelled。metadata peer race 的整体预算到期会取消在途 peer attempt，由旧 `metadata_budget_timeout` 单独记录整体超时。单个阶段/地址族累计满足 started = completed + cancelled + inflight。work 的 completed 表示任务执行结束，不评价业务成功；网络与 metadata resolution 的 completed 按结果分类。窗口 sample_timeout_rate 与 peer_timeout_rate 分别以同窗口 sample RPC 和 metadata peer attempt 的已完成次数为分母，取消单列，分母为零返回 null。new_hashes_per_sample、new_hashes_per_request 与 new_nodes_per_find_node 使用真实 started 数；跨窗口完成时这些吞吐比值不代表单请求成功概率。timeout_cost 为 sample/get_peers RPC 与 metadata peer attempt 的超时事件数，`timeout_cost_dht_rpc` 则汇总五类 DHT RPC timeout（含 scrape）。`reward.ratio_semantics` 标明事件吞吐比的跨窗口径。fresh 满队列仍计旧 `frontier_dropped_full`；`frontier_dropped_full_revisit` 单独记录 revisit 调度失败（heap 满或禁用），`revisit_admission_drop_rate` 使用 revisit 成功与失败为分母，fresh drop rate 保留原口径。

兼容预留计数 `frontier_expired` 在当前 Frontier 策略下保持为零，现有策略没有过期淘汰操作。

### Fresh frontier 与 revisit heap 对账

`transitions.frontier` 为 legacy 视图。`enqueue` = fresh 入队成功（`frontier_enqueued`），`pop` = fresh 与 revisit 移除数之和（`frontier_popped_fresh + frontier_popped_revisit`），`drop` = fresh 满队列拒绝（`frontier_dropped_full`），`dedupe` = fresh 发现 IP filter 命中（`frontier_deduped`）。新增 `transitions.frontier_legacy_semantics` 标明该口径。两类队列占用分别使用以下窗口计数对账。

| 字段 | 定义 |
| --- | --- |
| `transitions.fresh_frontier.admitted/popped/dropped_full/deduped` | 分别为 `frontier_enqueued`、`frontier_popped_fresh`、`frontier_dropped_full_fresh`、`frontier_deduped` 的差值。容量检查先于 visited-IP filter，满队列拒绝的输入也可能曾被访问。 |
| `fresh_frontier.admission_attempts/rejected_invalid_or_filtered` | 恒为 null。零 ID/端口、不允许 IPv6、非公网 IP 等检查可在已计数的结果之前跳过输入，输入总数及这类过滤拒绝均未观测。 |
| `transitions.revisit_heap.scheduled/admitted` | 同为成功插入 heap 数（`frontier_revisit_scheduled`），只计一次。Frontier sample 响应产生新 hash 且 `num` 为正时尝试调度。 |
| `revisit_heap.popped/dropped_full_or_disabled` | 到期条目从 heap 移除（`frontier_popped_revisit`），以及调度失败（`frontier_dropped_full_revisit`）。 |
| `revisit_heap.schedule_attempts` | 成功与失败的调度调用次数之和，两者差值均可用时提供。 |
| `revisit_heap.dropped_full/dropped_disabled` | 单独返回 null，因为调度失败计数合并了 heap 满与禁用两种原因。 |

新拆分计数在缺少基线或对应计数器回退时为 null。旧 `delta`、`actions` 和 `transitions.frontier` 保留原零差值约定。实测计数未变化时为 0。`state.frontier.current_at_start` 与 `state.revisit_queue.current_at_start` 为前一次 live 快照的长度，缺失时为 null。仅使用累计计数构造窗口时无起始占用和 revisit 占用。revisit 的 `peak` 与 `ready_current` 为 null，因为没有采集 heap 峰值及当前已到期条目数。现有策略没有过期移除操作，兼容预留 `frontier_expired` 保持为零。

在一致快照及现有移除策略下，fresh 结束长度 = fresh 起始长度 + admitted − popped，revisit 结束长度 = revisit 起始长度 + scheduled − popped。满队列拒绝和 dedupe 均未入队。pop 计整个已移除批次，包括之后可能未能取得 sample permit 的条目；实际 RPC 开始另有计数。两类占用在 frontier 同一锁内读取，push/pop/schedule 释放锁后才更新累计原子计数，且各计数分别读取。因此占用变化与计数差值可能在任一边界出现偏差。对账可使用有符号残差诊断，需考虑采样时序误差，残差不能推断队列丢弃量。reset 或缺失视为 unknown。

### Sample 延迟

`state.latency` 下每组包含 `samples`、`p50_ms`、`p95_ms`、`overflow_samples`、`counter_reset`、`bucket_upper_bounds_ms`、`bucket_counts` 和 `sum_micros`。最后一个计数桶无上界。

- `frontier_ready_to_sample_start`：fresh 从实际入队时刻、revisit 从计划可采样时刻起，直到客户端 sample 调用开始；计划休眠时间不计入。按开始事件记入窗口，旧 `frontier_queue_wait` 记录这类样本累计数。`frontier_fresh_ready_to_sample_start` 和 `frontier_revisit_ready_to_sample_start` 分开采集，聚合值由同一锁内快照相加。
- `ktable_claim_to_sample_start`：非 frontier 路径从 claim 调用开始至实际 sample 调用开始；没有可观测的长期 FIFO 入队时刻。
- `sample_success_rtt`：两条路径的客户端 sample 调用开始至成功解析返回的实测单调时钟耗时。包含请求构造、编码、本地发包、接收调度和响应解码/解析，是应用层耗时，非 wire RTT。排除响应后 hash 队列处理及错误、超时、取消。按成功返回事件记入窗口。`sample_success_rtt_by_dht_family.ipv4/ipv6/unknown` 单列分族摘要，aggregate 由同一快照的分族直方图相加；sample 目标为 SocketAddr，unknown 样本数为 0。timeout/cancel 从 `transitions.stages.sample_rpc` 按地址族读取。

每组维护固定 35 桶累计直方图，使用相邻桶计数差值计算 nearest-rank 分位数，返回所落桶的毫秒上界，属于有界分辨率的近似分位数。无样本、计数回退或所选分位落入开放尾桶时返回 null；开放尾桶阈值为 4194304 ms。窗口不复用历史分位数。无样本或 reset 时 `sum_micros` 为 null。直方图按桶累积差值计算，若任一分族回退，合并摘要也标记 reset 且分位数/加总为 null；阶段、节点桶与来源计数另有 reset 标记。

### 节点桶与归属

`node_observation.entries` 固定 32 个进程随机种子哈希桶，对 sample 请求目标节点 ID 和 canonical endpoint 哈希；冲突合并，桶本身不保留节点地址或 ID。`top_k` 为旧字段兼容别名，`aggregation=fixed_hash_buckets` 指明真实算法。每桶含 dispatched、success、timeout、other_failure、new_hashes（通过 ignore filter 的事件）、interval_present/missing/nonpositive。interval 取原始 BEP-51 秒数，未提供与明确 0/负值区分。`last_interval_secs` 为最后一个成功响应中的原值，缺失为 null，`last_present_interval_secs` 为最后一个明确提供的值；窗口内无对应事件时 delta 中为 null。`interval_buckets` 的七个桶依次为负数、0、1–60、61–300、301–900、901–3600、>3600 秒，缺失单独计数。`success_rtt_cumulative/success_rtt_delta` 使用同一实测成功应用层耗时和 35 桶，包含加总、样本数与分位数。新 hash 在响应处理时计数，即使后续入队失败。对兼容桶，已开始后取消的 sample 由阶段取消计数体现，桶内派发与响应差额可包含在途或取消。单节点建模应使用下述独立样本。

IPv4-mapped IPv6 按 IPv4 归属。DHT RPC 阶段按实际调用目标地址归属，`sample_hashes_by_dht_family` 按 sample 请求目标计 new/ignored。metadata_peer_attempt 按连接 peer 地址归属，可能含 requester semaphore 等待及被取消的竞速请求；success 表示 peer 返回有效 metadata 请求结果，尚未做后续 banning。metadata_resolution 按该 metadata 请求关联的最后一个 get_peers 目标归属，直接 announce 为 unknown；success 对应 metadata 解析、过滤及可选 scrape 阶段结束后返回 torrent。旧窗口 `v4_metadata_success/v6_metadata_success` 保留 null，`unknown_metadata_success` 仍表示全部旧 metadata_success 增量，因为旧字段没有因果归属。新增 `metadata_source.metadata_winning_peer_success.ipv4/ipv6` 直接按成功返回 torrent 的 canonical winning TCP peer 分类，独立于 DHT 来源。旧累计 `v6_metadata_success` 保留原语义。每地址族 CPU 和字节成本尚不可归属，返回 null 与原因；各 RPC/peer attempt 的调用、超时及取消仍按族提供。

### 匿名单节点样本

bench 窗口读取 `node_observation.individual_nodes`，HTTP 读取 `observation.node_observation.individual_nodes`。每个观测实例创建随机秘密哈希种子及独立随机 `session`。一行的身份为 `(session, anonymous_id)`，后者为单调分配的入样编号。内部活跃键由请求目标 ID 和 canonical IP/port 组成，rank 冲突时查验完整键；对象输出不含真实节点 ID、地址及单节点选样哈希值。KTable 与 Frontier 两条 sample 路径共用样本。请求 ID 是目标标签，成功响应的返回 ID 可能不同，`response_id_mismatch` 和事件 `response_id_matches_target` 标记此情况，RPC 验收逻辑保持原样。

- **选择策略**。每个 canonical 地址族累计保留自初始化以来 sample 派发时见到的最小 128 个不同节点的带盐 64 位 rank。满时只有 rank 小于当前最大留存 rank 的新键才入样，并淘汰最大者；留存键跨窗口保持同一身份和计数。与留存不同键的 rank 冲突会拒绝并计数。同 ID 同 canonical endpoint 的 native IPv4 与 IPv4-mapped IPv6 共用一行。`dispatched_by_family` 与事件 `address_family` 区分调用处的 `ipv4`、`ipv6`、`ipv4_mapped` 和 `unknown`；若此前已经 canonicalize，mapped 原始形式可能不可恢复。缺失 endpoint、零 ID 或零端口排除在单节点样本之外，由 `unknown_identity_dispatches` 按调用处地址族计数。
- **覆盖范围**。`strata.*.size/empty/capacity_reached/cutoff_fraction` 展示占用、是否为空/已满和小于当前阈值的均匀 rank 空间比例（未满为 1）。在当前阈值和秘密哈希均匀的条件下，新不同合格键入样概率近似该比例，同 rank 冲突不入样。未保留不同节点总量及完整冲突历史，因此精确选中概率为 `exact_inclusion_probability=null`。`counts/delta` 记录派发、选中派发、阈值拒绝、冲突、入样、淘汰、淘汰时在途 RPC/处理及淘汰后的终结/处理事件。样本来自实例生命周期内实际派发目标，受已有调度与发现偏差影响。长期留存 rank 可在高 churn 时保留序列，也可能留存已经不活跃的节点。可通过 `last_dispatch_epoch` 检查留存节点最后派发的 epoch。空/稀疏及重复观测过少会限制统计能力。覆盖范围仅为实际观测到的派发目标。
- **节点计数**。每个条目的 `cumulative` 包含派发、RPC 成功、超时、其他失败、取消、interval 统计及成功 RTT 直方图。`rpc_inflight = dispatched - success - timeout - other_failure - cancelled`。`success_rate_completed_rpc` 和 `success_rate_completed_rpc_delta` 为 success/(success+timeout+other_failure)，分母为零时 null，取消与在途单列。窗口成功率是终结事件口径，不能作为本窗派发 cohort 的成功率。RTT 沿用成功客户端解析返回的实测应用层耗时，不含其后的 hash 处理。
- **响应新 hash**。成功解析后的 hash 处理可能因入队而 await。每个完整响应产生一个 `processing_completed` 事件记录通过 ignore filter 的 new hash 数，含后续入队失败；循环中被取消产生 `processing_cancelled` 并保留部分计数。`new_hashes` 包含部分计数，`partial_new_hashes` 单列该子集。`processing_inflight = success - processing_completed - processing_cancelled`。未处理完或部分处理的响应不能判定为 zero-new。窗口 cumulative/delta 已提供全局队列丢弃计数。这是受并发处理次序与 filter rotation 影响的实际边际 filter miss 数，不能推断 metadata 成功或全局因果贡献。
- **事件和窗口**。`events` 为 4096 条有界近期 FIFO 环形队列。每个选中 RPC 的终结 `kind` 为 success、timeout、other_failure 或 cancelled。success 记录精确 `interval_secs`（包括负值、明确 0，缺失为 null）、成功 `elapsed_micros`、响应 ID 是否一致；第二条事件记录处理收益。以 session 和 `request_id` 跨窗关联。`dispatch_epoch`、`event_epoch`、`response_epoch` 及 `cross_window` 可判断延时返回及处理跨窗。bench 快照在样本锁内推进 epoch；HTTP 不推进。`bench_boundary_available` 标记是否存在报告 epoch。`event_sequence`、`events_overwritten_cumulative` 与 `events_missing_in_range` 标记原始记录丢失。窗口输出上次快照序号后的可留存事件，HTTP 输出近期留存事件。
- **样本更换**。delta 按相同 session 内匿名身份比较。`new_in_window` 标记本窗新入样，计数从入样起；`left_truncated=true` 表示入样前历史不可用。`rpc_inflight_at_start` 与 `processing_inflight_at_start` 支持跨窗对账；`cross_window_terminals` 统计派发后跨 epoch 终结/取消，`cross_window_processing` 统计 RPC 返回后跨 epoch 的处理完成/取消。reset 时条目 delta 无效。`retired_entries` 输出淘汰时冻结快照、同身份 delta、`retired_epoch` 和淘汰序号，两个 canonical 地址族共用最多 4096 条记录的有界 FIFO 淘汰环，容量由 `retired_capacity` 报告。环满时覆盖最旧记录，报告间淘汰过多仍可能造成记录缺失。`retired_overwritten_cumulative` 为会话内累计覆盖数（包含此前已导出的记录），`retired_missing_in_range` 为当前快照序号范围内缺失的淘汰记录数（正常窗口为相邻快照间），`previous_entries_missing_retirement` 列出上次快照仍活跃、本次已不活跃且缺失淘汰记录的匿名身份。12h 建模应按窗口检查缺失数，并标记缺失历史。淘汰后的 RPC 终结/处理事件仍携带原匿名身份并标记 `retained_at_event=false`；冻结累计计数在淘汰处右截断，迟到事件数进入选样诊断，禁止归到替换节点。
- **快照时序**。单节点表的计数、事件及淘汰记录在同一锁内取快照，HTTP 非消费式读取。阶段、兼容桶、队列、来源、单节点样本快照边界各自独立，在报告边界附近允许偏差。bench 最后快照仍可能含未终结请求。原有派发、超时、filter、入队、revisit 及 KTable 决策均保持原样。

### Metadata hash 来源标签

窗口路径 `transitions.address_family.metadata_source`，HTTP 路径 `observation.metadata_source`。64K（65536）槽位的随机哈希直接映射表保存完整 info hash、generation、首次观察 sample 请求目标族、已见目标族位图、首次观察时间、rotation 计数及重复标记。忽略过滤命中也更新表；业务入队、去重、重试仍由现有逻辑决定。仅通过 ignore filter 并尝试入队的 sample hash 请求携带 generation，沿 get_peers follow-up、metadata 请求和重试传递。成功事件查验完整 hash 与 generation，避免碰撞或淘汰后复用标签。这里的首次是当前缓存留存期内该 hash 的首次观测，可能在 ignore filter 命中时建立；按 hash 实际处理顺序观察截至成功时的留存证据，无法证明全生命周期首次发现。

- `counts.first_touch_ipv4/first_touch_ipv6`：成功时留存期内只观察到单一 sample 请求目标族的事件。
- `counts.ambiguous`：同一留存期内两族均观察到该 hash；`counts.unknown`：无法可靠关联，包含 `unknown_direct`（直接 announce/peer 路径）与 `unknown_cache_miss`（淘汰、generation 不匹配或无 token）。
- 四个互斥主类别之和等于 `total_classified_successes`，同锁快照的 winning peer IPv4/IPv6/unknown 合计也等于该值（实际 peer 为 SocketAddr，unknown 为 0）。按 metadata 解析、过滤及可选 scrape 后返回 torrent 的成功事件计数，是 DHT 请求的 hash 来源标签，无法推断因果奖励、全链路每跳地址族或唯一 torrent 数。与旧 metadata_success 分别读取，边界附近可能出现在相邻窗口。
- `evictions` 记录不同 hash 覆盖槽位；`repeated_observations`、`successes_with_repeated_sample`、`repeated_successes`、`retry_successes` 描述留存期重复观测/成功及业务重试。淘汰后无法判断全生命周期重复成功，直链与 unknown 无来源年龄。
- `successes_after_ignore_rotation` 与 `successes_after_metadata_seen_rotation` 以首次观测和成功时读取的全局轮换计数是否变化为准，轮换不清空观测表。计数器与业务 filter 独立读取，轮换临界处存在时间偏差。Frontier IP rotation 继续使用旧计数。
- bench 在来源表锁内推进报告 epoch，`cross_window_successes` 统计首次留存观测早于当前来源表窗口边界的成功事件。HTTP 读取不推进 epoch；没有 bench 报告边界时该值为 null。淘汰或无 token 无法判断跨窗，`source_age_at_success` 提供留存来源年龄的有界直方图。来源归属按成功窗口计数，不能以本窗口请求发起作为同 cohort 分母。

### 开销与验证

单节点选样每次派发增加带盐 hash 与有界有序表查找，RPC 终结及处理完成/取消各一次锁内聚合更新；该样本的每 hash 增量仅在请求局部累计。活跃表至多 256 个节点，额外保存最多 4096 条淘汰快照和 4096 条近期事件，与运行时长无关。快照复制及 JSON 序列化受上述上限约束，输出体积增加。32 个兼容固定桶保留；每个 sample hash 增加一次短临界区哈希查表，缓存占用固定 65536 槽而不会随 12h 时长增长，业务请求携带一个 generation。JSONL 每个窗口增加一次 JSON 序列化、写入和 flush，窗口序列不在内存中累积；bench 原有 unique hash 集合仍随 unique 数增长。迁移分支的实际 CPU、RSS、吞吐开销待验证。

本轮修改源码和文档并进行 `git diff --check` 与离线 `cargo check --locked --offline --tests`（仅类型检查），新增单元测试代码涵盖阶段分族守恒、直方图窗口差值及 reset、BEP-51 解析与 interval 0/缺失、缓存覆盖/代数/重复/轮换/跨窗、timeout/cancel、队列容量、fresh/revisit 独立对账及窗口缺失/reset、JSONL 完整行恢复及写入/flush 错误。移植的单节点测试代码覆盖 rank 冲突、bottom-k 留存、canonical 地址族、跨窗原始 interval/收益、取消、窗内淘汰和迟到事件、有界环形队列溢出、reset。未运行任何测试、DHT、仿真或 benchmark；运行正确性与性能开销待验证 / pending validation。

## 抓取量诊断与恢复探针

已有两轮长测没有记录去重时的完整状态。新版沿用默认关闭的 `--observe-recovery`。只在指定空闲测试机上用新输出目录采集，命令见[配置](./deployment.md)。将完整的 `24h.jsonl` 放到分析机后，在仓库根目录离线执行。

```bash
python3 scripts/observe_yield.py 24h.jsonl --reference docs/data/yield-24h.json > yield.json
python3 scripts/observe_yield.py 24h.jsonl --interval-secs 14400 > yield-4h.json
python3 -B scripts/test_observe_yield.py
```

脚本逐行读取一个进程的窗口文件，使用实际时间和最接近分段边界的累计值做差。查看 `warnings`、全程 `total` 和各段 `windows`。旧版缺少详细探针时 `sampled` 为 null。分母为零时比例也为 null。计数回退或不完整 JSON 行会报错。对提前结束的完整行文件标记 `incomplete_run`。仅对完整 24 小时、每个整点附近都有报告的记录使用 `--reference`，输出 `phase43_wape` 小数比例。它固定 Phase 4.3 系数，用已知任务完成量回放每小时产量，不能估计策略净收益。

### 指标与分母

每个进程按 Hash 一致抽样约 1/1024。以下原始计数均在 `crawl_stats` 下，带 `recovery_` 前缀。

| 计数 | 单位与用途 |
|---|---|
| `queries_after_success / queries` | 已成功后启动的 get_peers 调用占比，含失败调用。一个 Hash 可贡献多次。 |
| `skips_*` | 每次抽中的去重跳过只分一类，优先级为已成功、元数据处理活跃、状态未知、未满 300 秒、端点历史截断、至少一个未试端点、全部端点已试。排队等待的任务不算活跃。 |
| `untried_values + untried_announce` | 首败至少 300 秒后、尚未成功且无活跃处理的 Hash，按首次出现未试端点的受阻事件来源计入。后续出现其他来源不重复计。 |
| `untried_followed_success / untried_followed` | 从首次符合条件起完整观察 30 分钟的 Hash 中，在这 30 分钟内自然成功的比例。分段按随访到期归属，分母不含随访不足的样本。 |
| `history_overflow`、`overflow_events` | 任一非零即存在容量截断。不可据此对总体外推。 |

`total.sampled.short_follow_up` 是未满 30 分钟的候选数。候选历史最多保留 32,768 个 Hash，每个记录最多 16 个实际调用 requester 的不同规范化 IP 与端口组合。第 17 个不同端点起，该 Hash 后续符合条件的事件归为 `skips_truncated`。地址只在进程内保存。未试端点可能已离线，甚至从未发出过成功的 TCP 连接。查询响应已过滤失败地址，宣告只经过入口校验。探针增加采样、内存与快照扫描开销，实际影响待验证。

先比较已成功后查询占比与未试端点候选数量，选择下一项单变量对照。即使某个候选在随后 30 分钟没有成功，也不能认定额外尝试必然成功。只用独立配对长测的全局去重产量判断是否保留优化。
