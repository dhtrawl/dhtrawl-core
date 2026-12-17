# dhtrawl Crawler Core Contract

[简体中文](./crawler-core.md) | [English](./crawler-core.en.md)

**Contract Version:** v1  
**Status:** Draft  
**Applies to:** `src/dhtcrawler/*`, `src/protocol/*`, and the `dhtrawl-bench` crawl/protocol subcommands.

This document defines the boundaries, I/O, dedup semantics, and validation rules of the DHT crawler algorithm core. Future optimizations to sampling, node pools, KTable, concurrency, retries, and dedup MUST comply with this contract.

## 1. Core Positioning

- The crawler core is a **pure algorithm and protocol layer**: DHT KRPC encoding/decoding, KTable, node discovery, `sample_infohashes`, `find_node`, `get_peers`, BEP 9 metadata requests, peer filtering, retries, and caches.
- The crawler core MUST NOT depend on `sqlx`, `axum`, OIDC, WebUI, the classifier, scraping plugins, or business queues.
- The crawler core emits `DiscoveredTorrent` events; an outer persistence consumer writes them into PostgreSQL.

## 2. Public Interfaces

### 2.1 `Crawler`

- `Crawler::bind(config: CrawlerConfig) -> Result<(Crawler, mpsc::Receiver<DiscoveredTorrent>), io::Error>`
  - Binds the DHT UDP listener and initializes KTable, metadata requester, caches, and internal channels;
  - Returns the crawler and the torrent output receiver.
- `Crawler::start(&self, shutdown: CancellationToken) -> Vec<JoinHandle<()>>`
  - Starts the DHT server, discovered-node processing, get_peers workers, metadata workers, etc.;
  - All tasks MUST exit after `shutdown.cancel()`.
- Helpers `node_id()`, `ktable()`, `counters()`, `server()`, `client()` are for observability, tests, and benchmarks.

### 2.2 `CrawlerConfig`

Core configuration covered by this contract:

- `scaling_factor`: concurrency scaling factor (workers, semaphores, channel capacities);
- `bootstrap_nodes`, `reseed_bootstrap_nodes_interval`: bootstrap nodes and re-resolution interval;
- `allow_ipv6`: whether IPv6 nodes/peers are allowed;
- `dht_server`: UDP listen address, query concurrency, query queue, timeouts;
- `metadata_requester_timeout`, `meta_info_timeout`: per-peer/total metadata budgets;
- `old_peer_threshold`, `get_oldest_nodes_interval`: old-node refresh policy;
- `reseed_bootstrap_nodes_interval`, `rescrape_threshold`: refresh/re-scrape thresholds;
- `save_files_threshold` and `save_pieces` belong to persistence; they MUST NOT change crawler core behavior.

`pre_classify_enabled` has been removed and MUST NOT be reintroduced into crawler configuration.

### 2.3 `DiscoveredTorrent`

The output event MUST contain at least:

| Field | Type | Meaning |
|---|---|---|
| `info_hash` | `Id` (20 bytes) | Torrent info hash |
| `meta_info` | `Info` | Parsed BEP 9 metadata (name, length, files, piece_length, pieces, private, etc.) |
| `metadata_size` | `usize` | Received metadata size in bytes |
| `node` | `Option<SocketAddr>` | DHT node that discovered this torrent, if any |
| `scrape` | `Option<ScrapeStats>` | Optional seeders/leechers estimate |

`DiscoveredTorrent` is the only data contract between the crawler and persistence; new fields MUST be backward compatible and consumers MUST tolerate unknown/missing fields.

### 2.4 Bounded Output and Backpressure

- The `DiscoveredTorrent` output channel MUST be bounded (currently capacity 1000).
- When a slow persistence consumer fills the channel, metadata workers MUST apply backpressure through `send().await` and MUST NOT accumulate unbounded memory.
- Internal channels (`discovered_nodes`, `get_peers`, `metadata`) MUST stay bounded; when full, they drop according to existing policy and increment the corresponding counters (such as `hash_queue_dropped`).
- Benchmarks MAY use a null sink (immediate consumption) to measure the algorithm upper bound, or a slow/real PostgreSQL sink to measure end-to-end backpressure; the two result classes MUST be recorded separately.

## 3. Dedup Semantics

The crawler core MUST maintain the following in-memory dedup state and MUST NOT query the network or database per hash on the hot path:

| Mechanism | Purpose | Key constraints |
|---|---|---|
| `IgnoreHashes` | `sample_infohashes` hash dedup | Two-generation Bloom filter; defaults: capacity 2,000,000, false-positive rate 0.001, rotation interval 6h; `test_and_add` reports whether the hash was already seen |
| `metadata_seen` | Avoid duplicate metadata requests for one info_hash | Currently `DashMap<Id, ()>`; optimizations may add TTL/capacity but MUST preserve duplicate-skip semantics and `metadata_duplicate_skipped` accounting |
| `KTable::put_hash` | Merge/dedup peers for one hash | Peer count limit and node update semantics MUST be explicit to avoid unbounded growth |
| `SeenNodesFilter` | Node discovery dedup | Currently IP-level cache with capacity 100,000 and TTL 10 minutes |
| `FailedPeersCache` | Failed peer dedup | Current capacity 50,000 and TTL 5 minutes |
| Persistence `ON CONFLICT` | Exact DB-level dedup/idempotent upsert | Only in the batch persistence layer, never on the crawler hot path |

### 3.1 Dedup Interface Evolution

- The core MAY introduce internal traits/interfaces such as `DedupIndex` so algorithm tests can use in-memory implementations while production uses PostgreSQL/external storage;
- Any persistent dedup implementation MUST NOT block per hash on network/database calls in `sample_infohashes`, `get_peers`, or metadata hot paths;
- Cross-restart or cross-instance dedup with external storage MUST use batched/asynchronous interfaces and be benchmarked separately for long-running crawler impact.

## 4. Metrics Contract

`CrawlerCounters` / `CrawlerStats` MUST cover at least the following observable dimensions with stable field semantics:

- Node/discovery: `ping_ok`, `ping_fail`, `find_node_ok`, `find_node_fail`, `find_node_new_nodes`, `ktable_rejected`, `nodes_evicted`;
- Sampling: `sample_ok`, `sample_fail`, `sample_samples`, `sample_hashes_new`, `sample_hashes_ignored`, `sample_ticks`, `sample_eligible_total`, `sample_fallback_total`, `sample_dispatched_total`;
- get_peers: `get_peers_ok`, `get_peers_empty`, `get_peers_with_values`, `get_peers_fail`, `get_peers_values`, `get_peers_fail_fallback`, `values_filtered`;
- Metadata: `metadata_processed`, `metadata_success`, `metadata_failed`, `metadata_no_peers`, `metadata_banned`, `metadata_budget_timeout`, `metadata_all_peers_failed`, `metadata_duplicate_skipped`, `metadata_retries_sent`, `metadata_retry_success`;
- Peer failure classes: `peer_timeout`, `peer_busy`, `peer_io`, `peer_no_extension`, `peer_handshake`, `peer_rejected`, `peer_metadata_error`, `peer_other_error`;
- Queue pressure: `hash_queue_dropped`, `node_sem_skipped`.

Adding or renaming metrics MUST be documented in this contract and benchmark docs and MUST NOT silently change the meaning of existing fields.

## 5. Benchmark and Algorithm Validation Contract

- `dhtrawl-bench protocol`: offline codec/KTable/metainfo microbenchmarks; MUST NOT include classifier cases.
- `dhtrawl-bench crawl`: real public-DHT crawl benchmark; MUST use the same production `Crawler` core code and MUST NOT include database, HTTP, WebUI, classifier, or plugins.
- `crawl` JSON output MUST contain: `torrents`, `unique_torrents`, `torrents_per_sec`, `unique_torrents_per_sec`, `metadata_bytes`, CPU, RSS/peak RSS, `ktable_nodes_end`, `ktable_hashes_end`, `crawl_stats`, and time-series samples.
- Metric definitions:
  - `torrents` / `torrents_per_sec` count all outputs;
  - `unique_torrents` / `unique_torrents_per_sec` count distinct info_hashes within the process;
  - Both MUST be reported and MUST NOT be mixed.
- Performance tests MUST follow `AGENTS.md`:
  - Run real-DHT benchmarks only on `bench-host`;
  - Never run concurrent benchmarks and never kill an in-progress long run;
  - 120s runs need two consecutive passing runs; long runs progress 660s → 30min → 5h → 24h;
  - The 30-minute regression gate MUST NOT fall below the current best baseline (currently `b57dc31` at 22.12 torrents/s; always use the latest record in the benchmark docs);
  - All real results MUST be written into `docs/benchmark*.md` and `docs/optimization-history*.md` in both languages; never fabricate, estimate, or extrapolate unmeasured results.

## 6. Optimization Constraints

- Every algorithm optimization MUST first preserve dedup correctness, bounded queues, and backpressure semantics.
- New/modified sampling, node pool, KTable eviction, retry, or concurrency policies MUST pass deterministic simulation tests (when available) and real-DHT benchmarks.
- Do not describe an optimization as confirmed until `bench-host` validation is complete.
