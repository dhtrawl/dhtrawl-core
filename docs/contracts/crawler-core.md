# dhtrawl 爬虫核心契约

[简体中文](./crawler-core.md) | [English](./crawler-core.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** `src/dhtcrawler/*`, `src/protocol/*`, and `dhtrawl-bench` crawl/protocol subcommands.

本文定义 DHT 爬虫算法核心的边界、输入输出、去重语义和验证方式。后续优化采样策略、节点池、KTable、并发、重试和去重算法时 MUST 遵守本契约。

## 1. 核心定位

- 爬虫核心是**纯算法与协议层**：DHT KRPC 编解码、KTable、节点发现、`sample_infohashes`、`find_node`、`get_peers`、BEP 9 metadata 请求、peer 过滤、重试与缓存。
- 爬虫核心 MUST NOT 依赖 `sqlx`、`axum`、OIDC、WebUI、分类器、刮削插件或业务队列。
- 爬虫核心通过 `DiscoveredTorrent` 输出事件，由外层持久化消费者写入 PostgreSQL。

## 2. 公开接口

### 2.1 `Crawler`

- `Crawler::bind(config: CrawlerConfig) -> Result<(Crawler, mpsc::Receiver<DiscoveredTorrent>), io::Error>`
  - 绑定 DHT UDP listener 并初始化 KTable、请求器、缓存和内部通道；
  - 返回爬虫实例和 torrent 输出接收端。
- `Crawler::start(&self, shutdown: CancellationToken) -> Vec<JoinHandle<()>>`
  - 启动 DHT server、discovered node 处理、get_peers worker、metadata worker 等任务；
  - `shutdown.cancel()` 后所有任务 MUST 能退出。
- 辅助访问器：`node_id()`、`ktable()`、`counters()`、`server()`、`client()` 用于观测、测试和基准。

### 2.2 `CrawlerConfig`

当前契约中的核心配置项包括：

- `scaling_factor`：并发扩展系数（worker、semaphore、通道容量）；
- `bootstrap_nodes`、`reseed_bootstrap_nodes_interval`：bootstrap 节点及重解析间隔；
- `allow_ipv6`：是否允许 IPv6 节点/peer；
- `dht_server`：UDP 监听地址、query 并发、query 队列、超时；
- `metadata_requester_timeout`、`meta_info_timeout`：metadata 单 peer/总预算超时；
- `old_peer_threshold`、`get_oldest_nodes_interval`：旧节点刷新策略；
- `reseed_bootstrap_nodes_interval`、`rescrape_threshold`：刷新/重抓阈值；
- `save_files_threshold`、`save_pieces` 属于持久化侧配置；MUST NOT 改变爬虫核心行为。

`pre_classify_enabled` 已移除，不得重新引入到爬虫配置中。

### 2.3 `DiscoveredTorrent`

输出事件 MUST 至少包含：

| 字段 | 类型 | 含义 |
|---|---|---|
| `info_hash` | `Id` (20 bytes) | torrent info hash |
| `meta_info` | `Info` | 解析后的 BEP 9 元数据（name、length、files、piece_length、pieces、private 等） |
| `metadata_size` | `usize` | 接收到的 metadata 字节数 |
| `node` | `Option<SocketAddr>` | 发现该 torrent 的 DHT 节点（如有） |
| `scrape` | `Option<ScrapeStats>` | 可选的 seeders/leechers 估算 |

`DiscoveredTorrent` 是爬虫与持久化之间的唯一数据契约；新增字段 MUST 向后兼容，消费方 MUST 容忍未知/缺失字段。

### 2.4 有界输出与背压

- 爬虫输出通道（`DiscoveredTorrent`）MUST 是有界通道（当前 capacity 1000）。
- 当持久化消费端变慢导致通道满时，metadata worker MUST 通过 `send().await` 反压，MUST NOT 无界堆积内存。
- 内部通道（`discovered_nodes`、`get_peers`、`metadata`）MUST 保持有界；队列满时按既有策略丢弃并记录对应 counters（如 `hash_queue_dropped`）。
- 基准工具可以使用 null sink（立即消费）测量算法上限，也可以使用慢速/真实 PostgreSQL sink 测量端到端背压行为；两种结果 MUST 分开记录。

## 3. 去重语义

爬虫核心 MUST 在内存中维护以下去重状态，热路径不得逐 hash 查询网络或数据库：

| 机制 | 作用 | 关键约束 |
|---|---|---|
| `IgnoreHashes` | `sample_infohashes` 哈希去重 | 两代 Bloom filter，当前默认容量 2,000,000、误判率 0.001、轮换间隔 6h；`test_and_add` 返回是否已见过 |
| `metadata_seen` | 避免同一 info_hash 重复进入 metadata 请求 | 当前 `DashMap<Id, ()>`；优化时可加 TTL/容量，但 MUST 保留重复跳过语义与 `metadata_duplicate_skipped` 统计 |
| `KTable::put_hash` | 同 hash 的 peer 列表合并与去重 | hash 的 peer 数量上限与节点更新语义 MUST 明确，避免无界增长 |
| `SeenNodesFilter` | 节点发现去重 | 当前 IP 级缓存，容量 100,000、TTL 10 分钟 |
| `FailedPeersCache` | peer 失败去重 | 当前容量 50,000、TTL 5 分钟 |
| 持久化 `ON CONFLICT` | 数据库层精确去重/幂等 upsert | 只发生在批量持久化层，不进入爬虫热路径 |

### 3.1 去重接口演进

- 核心 MAY 引入 `DedupIndex` 等内部 trait/接口，以便算法测试使用内存实现、生产使用 PostgreSQL/外部存储实现；
- 任何持久化去重实现 MUST NOT 在 `sample_infohashes` / `get_peers` / metadata 热路径上逐 hash 阻塞调用网络或数据库；
- 跨重启或跨实例去重如采用外部存储，MUST 通过批量/异步接口实现，并单独基准验证对长期爬虫的影响。

## 4. 指标契约

`CrawlerCounters` / `CrawlerStats` MUST 至少覆盖以下可观测维度，并保持字段语义稳定：

- 节点与发现：`ping_ok`、`ping_fail`、`find_node_ok`、`find_node_fail`、`find_node_new_nodes`、`ktable_rejected`、`nodes_evicted`；
- 采样：`sample_ok`、`sample_fail`、`sample_samples`、`sample_hashes_new`、`sample_hashes_ignored`、`sample_ticks`、`sample_eligible_total`、`sample_fallback_total`、`sample_dispatched_total`；
- get_peers：`get_peers_ok`、`get_peers_empty`、`get_peers_with_values`、`get_peers_fail`、`get_peers_values`、`get_peers_fail_fallback`、`values_filtered`；
- metadata：`metadata_processed`、`metadata_success`、`metadata_failed`、`metadata_no_peers`、`metadata_banned`、`metadata_budget_timeout`、`metadata_all_peers_failed`、`metadata_duplicate_skipped`、`metadata_retries_sent`、`metadata_retry_success`；
- peer 失败分类：`peer_timeout`、`peer_busy`、`peer_io`、`peer_no_extension`、`peer_handshake`、`peer_rejected`、`peer_metadata_error`、`peer_other_error`；
- 队列压力：`hash_queue_dropped`、`node_sem_skipped`。

新增或重命名指标 MUST 在契约和 benchmark 文档中说明，不得悄悄改变旧字段含义。

## 5. 基准与算法验证契约

- `dhtrawl-bench protocol`：协议 codec/KTable/metainfo 离线微基准；MUST 不包含分类器用例。
- `dhtrawl-bench crawl`：真实公网 DHT 爬虫基准，MUST 使用与生产相同的 `Crawler` 核心代码，不包含数据库、HTTP、WebUI、分类器或插件。
- `crawl` JSON 结果 MUST 包含：`torrents`、`unique_torrents`、`torrents_per_sec`、`unique_torrents_per_sec`、`metadata_bytes`、CPU、RSS/peak RSS、`k_table_nodes_end`、`ktable_hashes_end`、`crawl_stats` 与时间序列 samples。
- 指标定义：
  - `torrents` / `torrents_per_sec` 按总输出计数；
  - `unique_torrents` / `unique_torrents_per_sec` 按进程内唯一 info_hash 计数；
  - 两者 MUST 同时报告，不得混用。
- 性能测试 MUST 遵守 `AGENTS.md`：
  - 只在 `bench-host` 运行真实 DHT bench；
  - 不并发运行多个 bench，不 kill 正在运行的长测；
  - 120s 需连续两次达标，长跑按 660s → 30min → 5h → 24h 递进；
  - 30 分钟回归门槛不得低于当前最佳基线（当前基准 `b57dc31` 的 22.12 条/s，须以 benchmark 文档最新记录为准）；
  - 所有真实结果写入 `docs/benchmark*.md` 与 `docs/optimization-history*.md`，中英文同步，不编造/估算/外推未实测结论。

## 6. 优化约束

- 所有算法优化 MUST 先保证去重正确性、队列有界和背压语义不被破坏。
- 新增/修改的采样、节点池、KTable 淘汰、retry 或并发策略 MUST 能通过确定性模拟测试（如有）与真实 DHT bench 双重验证。
- 在未完成 bench-host 验证前，不得把优化描述为已确认收益。
