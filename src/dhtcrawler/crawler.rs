use super::FamilySwitchback;
use crate::dhtcrawler::adaptive_peers::{AdaptivePeers, AdaptiveStats, Pool};
use crate::dhtcrawler::bootstrap::{canonical_ip, BootstrapResolver};
use crate::dhtcrawler::caches::{canonical_peer_addr, FailedPeersCache, SeenNodesFilter};
use crate::dhtcrawler::config::CrawlerConfig;
use crate::dhtcrawler::peer_merge::{MergeStats, PeerMerge};
use crate::dhtcrawler::recovery::{Event as RecoveryEvent, RecoveryProbe, RecoveryStats};
use crate::dhtcrawler::control::{
    metadata_race_plan, revisit_expected_yield, revisit_expected_yield_with_grace,
    AdaptiveSampleTimeout, BanditScheduler, KanbanInput, KanbanSampleController, MetadataRacePlan,
    NodeSource,
};
use crate::dhtcrawler::frontier::{FrontierNode, SampleFrontier, SpliderTargetGen, DEFAULT_FRONTIER_QUEUE_CAP};
use crate::dhtcrawler::ignore_hashes::IgnoreHashes;
use crate::dhtcrawler::observation::{
    FamilyHistograms, HistogramSnapshot, LatencyHistogram, NodeBucketSnapshot, NodeObservations,
    NodeSamples, NodeSampleSnapshot,
    Outcome, SourceCounts, SourceObservations, Stage, StageSnapshot, NODE_BUCKETS, SOURCE_SLOTS,
};
use crate::protocol::dht::client::DhtClient;
use crate::protocol::dht::ktable::{
    HashPeer, KTable, NodeOption, NodeSnapshot, MAX_SAMPLE_INTERVAL_SECS,
    MIN_SAMPLE_INTERVAL_SECS,
};
use crate::protocol::dht::responder::{AnnounceEvent, GetPeersQueryEvent, Responder};
use crate::protocol::dht::server::{ClientError, DhtServer};
use crate::protocol::id::Id;
use crate::protocol::metainfo::banning;
use crate::protocol::metainfo::requester::{MetadataRequester, RequesterConfig, RequesterError};
use crate::protocol::metainfo::Info;
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

const METADATA_SEEN_CAPACITY: usize = 16_000_000;
const METADATA_SEEN_FP_RATE: f64 = 0.005;
const METADATA_SEEN_ROTATION: Duration = Duration::from_secs(24 * 60 * 60);
const FRONTIER_KTABLE_TARGET: usize = 2_048;

fn bounded_ratio(numerator: u64, denominator: u64) -> Option<f64> {
    (denominator > 0 && numerator <= denominator).then(|| numerator as f64 / denominator as f64)
}
const FRONTIER_LOW_WATER: usize = 3_000;
const FRONTIER_CRITICAL_WATER: usize = 1_500;
const HASH_QUEUE_PER_SCALE: usize = 400;
const METADATA_QUEUE_PER_SCALE: usize = 200;
const HASH_HIGH_WATER_PCT: usize = 60;
const HASH_LOW_WATER_PCT: usize = 35;
const METADATA_HIGH_WATER_PCT: usize = 70;
const METADATA_LOW_WATER_PCT: usize = 40;
const NEW_HASH_SEND_TIMEOUT: Duration = Duration::from_secs(2);
const ANNOUNCE_SEND_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrawlerState {
    Running,
    Pausing,
    Paused,
    Resuming,
    Stopping,
    Stopped,
    Error,
}

impl CrawlerState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Pausing => "pausing",
            Self::Paused => "paused",
            Self::Resuming => "resuming",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WatermarkConfig {
    hash_high: usize,
    hash_low: usize,
    metadata_high: usize,
    metadata_low: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackpressureTransition {
    None,
    Paused,
    Resumed,
}

struct WatermarkBackpressure {
    config: WatermarkConfig,
    paused: AtomicBool,
}

impl WatermarkBackpressure {
    fn new(hash_cap: usize, metadata_cap: usize) -> Self {
        let hash_high = ((hash_cap * HASH_HIGH_WATER_PCT) / 100).max(1);
        let hash_low = ((hash_cap * HASH_LOW_WATER_PCT) / 100).min(hash_high.saturating_sub(1));
        let metadata_high = ((metadata_cap * METADATA_HIGH_WATER_PCT) / 100).max(1);
        let metadata_low =
            ((metadata_cap * METADATA_LOW_WATER_PCT) / 100).min(metadata_high.saturating_sub(1));
        Self {
            config: WatermarkConfig {
                hash_high,
                hash_low,
                metadata_high,
                metadata_low,
            },
            paused: AtomicBool::new(false),
        }
    }

    fn config(&self) -> WatermarkConfig {
        self.config
    }

    fn evaluate(&self, hash_len: usize, metadata_len: usize) -> (bool, BackpressureTransition) {
        let was_paused = self.paused.load(Ordering::Relaxed);
        if !was_paused {
            if hash_len >= self.config.hash_high || metadata_len >= self.config.metadata_high {
                self.paused.store(true, Ordering::Relaxed);
                return (true, BackpressureTransition::Paused);
            }
            (false, BackpressureTransition::None)
        } else if hash_len <= self.config.hash_low && metadata_len <= self.config.metadata_low {
            self.paused.store(false, Ordering::Relaxed);
            (false, BackpressureTransition::Resumed)
        } else {
            (true, BackpressureTransition::None)
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiscoveredNode {
    pub id: Id,
    pub addr: SocketAddr,
}

#[derive(Clone, Debug)]
struct HashRequest {
    early_lookup: bool,
    info_hash: Id,
    source_generation: Option<u64>,
    node: Option<SocketAddr>,
    direct_peer: Option<SocketAddr>,
    depth: u8,
    retries: u8,
}

#[derive(Clone, Debug)]
struct MetadataRequest {
    recovery: bool,
    info_hash: Id,
    source_generation: Option<u64>,
    node: Option<SocketAddr>,
    peers: Vec<SocketAddr>,
    alt_nodes: Vec<SocketAddr>,
    retries: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrapeStats {
    pub seeders: u32,
    pub leechers: u32,
}

#[derive(Clone, Debug)]
pub struct DiscoveredTorrent {
    pub info_hash: Id,
    pub meta_info: Info,
    pub metadata_size: usize,
    pub node: Option<SocketAddr>,
    pub scrape: Option<ScrapeStats>,
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(o[0] == 0
                || o[0] == 10
                || o[0] == 127
                || o[0] >= 224
                || (o[0] == 100 && (o[1] & 0xc0) == 64)
                || (o[0] == 169 && o[1] == 254)
                || (o[0] == 172 && (o[1] & 0xf0) == 16)
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 192 && o[1] == 0 && o[2] == 2)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113))
        }
        IpAddr::V6(v6) => {
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfe80)
        }
    }
}

fn valid_peer_addr(addr: SocketAddr, allow_ipv6: bool) -> bool {
    if addr.port() == 0 {
        return false;
    }
    #[cfg(test)]
    if addr.ip().is_loopback() {
        return true;
    }
    let ip = canonical_ip(addr.ip());
    if !allow_ipv6 && ip.is_ipv6() {
        return false;
    }
    is_public_ip(ip)
}

#[derive(Default)]
pub struct CrawlerCounters {
    recovery: Option<RecoveryProbe>,
    merge: Option<PeerMerge>,
    adaptive: Option<AdaptivePeers>,
    node_sem_skipped: AtomicU64,
    node_sem_skipped_bootstrap: AtomicU64,
    node_sem_skipped_find_node: AtomicU64,
    node_sem_skipped_old_ping: AtomicU64,
    node_sem_skipped_discovered: AtomicU64,
    sample_sem_skipped: AtomicU64,
    ktable_rejected: AtomicU64,
    ping_ok: AtomicU64,
    ping_fail: AtomicU64,
    find_node_ok: AtomicU64,
    find_node_fail: AtomicU64,
    find_node_new_nodes: AtomicU64,
    sample_ok: AtomicU64,
    sample_fail: AtomicU64,
    sample_fail_timeout: AtomicU64,
    sample_fail_krpc: AtomicU64,
    sample_fail_other: AtomicU64,
    sample_empty_responses: AtomicU64,
    sample_zero_new: AtomicU64,
    sample_fallback_zero_new: AtomicU64,
    sample_fallback_samples: AtomicU64,
    sample_fallback_hashes_new: AtomicU64,
    sample_fallback_hashes_ignored: AtomicU64,
    ignore_hashes_rotations: AtomicU64,
    metadata_seen_rotations: AtomicU64,
    sample_samples: AtomicU64,
    sample_hashes_new: AtomicU64,
    sample_hashes_ignored: AtomicU64,
    get_peers_ok: AtomicU64,
    get_peers_empty: AtomicU64,
    get_peers_with_values: AtomicU64,
    get_peers_fail: AtomicU64,
    get_peers_values: AtomicU64,
    metadata_processed: AtomicU64,
    metadata_success: AtomicU64,
    metadata_failed: AtomicU64,
    metadata_no_peers: AtomicU64,
    metadata_banned: AtomicU64,
    metadata_budget_timeout: AtomicU64,
    metadata_all_peers_failed: AtomicU64,
    metadata_early_stopped: AtomicU64,
    peer_timeout: AtomicU64,
    peer_busy: AtomicU64,
    peer_io: AtomicU64,
    peer_no_extension: AtomicU64,
    peer_handshake: AtomicU64,
    peer_rejected: AtomicU64,
    peer_metadata_error: AtomicU64,
    peer_other_error: AtomicU64,
    hash_queue_dropped: AtomicU64,
    hash_queue_new_dropped: AtomicU64,
    hash_queue_followup_dropped: AtomicU64,
    backpressure_pause: AtomicU64,
    backpressure_resume: AtomicU64,
    backpressure_sample_ticks_paused: AtomicU64,
    hash_queue_peak: AtomicU64,
    metadata_queue_peak: AtomicU64,
    frontier_queue_peak: AtomicU64,
    values_filtered: AtomicU64,
    get_peers_with_values_depth0: AtomicU64,
    get_peers_with_values_depth1: AtomicU64,
    get_peers_fail_fallback: AtomicU64,
    metadata_peers_filtered: AtomicU64,
    metadata_retries_sent: AtomicU64,
    metadata_retry_success: AtomicU64,
    metadata_duplicate_skipped: AtomicU64,
    nodes_evicted: AtomicU64,
    sample_ticks: AtomicU64,
    sample_eligible_total: AtomicU64,
    sample_fallback_total: AtomicU64,
    sample_dispatched_total: AtomicU64,
    frontier_enqueued: AtomicU64,
    frontier_deduped: AtomicU64,
    frontier_dropped_full: AtomicU64,
    frontier_dropped_full_fresh: AtomicU64,
    frontier_dropped_full_revisit: AtomicU64,
    frontier_expired: AtomicU64,
    frontier_queue_wait: AtomicU64,
    frontier_popped_fresh: AtomicU64,
    frontier_popped_revisit: AtomicU64,
    frontier_revisit_scheduled: AtomicU64,
    frontier_revisit_rejected_low_yield: AtomicU64,
    frontier_ip_rotations: AtomicU64,
    v6_sample_dispatched: AtomicU64,
    v6_sample_ok: AtomicU64,
    v6_sample_fail: AtomicU64,
    v6_sample_empty: AtomicU64,
    v6_sample_new: AtomicU64,
    v6_sample_ignored: AtomicU64,
    v6_get_peers_ok: AtomicU64,
    v6_get_peers_values: AtomicU64,
    v6_metadata_success: AtomicU64,
    inbound_direct_peer_enqueued: AtomicU64,
    inbound_direct_peer_v6_enqueued: AtomicU64,
    inbound_direct_peer_success: AtomicU64,
    inbound_get_peers_new: AtomicU64,
    inbound_get_peers_enqueued: AtomicU64,
    whale_grace_scheduled: AtomicU64,
    get_peers_dead_peers_filtered: AtomicU64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct CrawlerStats {
    #[serde(flatten)]
    pub recovery: Option<RecoveryStats>,
    #[serde(flatten)]
    pub merge: Option<MergeStats>,
    #[serde(flatten)]
    pub adaptive: Option<AdaptiveStats>,
    pub node_sem_skipped: u64,
    pub node_sem_skipped_bootstrap: u64,
    pub node_sem_skipped_find_node: u64,
    pub node_sem_skipped_old_ping: u64,
    pub node_sem_skipped_discovered: u64,
    pub sample_sem_skipped: u64,
    pub ktable_rejected: u64,
    pub ping_ok: u64,
    pub ping_fail: u64,
    pub find_node_ok: u64,
    pub find_node_fail: u64,
    pub find_node_new_nodes: u64,
    pub sample_ok: u64,
    pub sample_fail: u64,
    pub sample_fail_timeout: u64,
    pub sample_fail_krpc: u64,
    pub sample_fail_other: u64,
    pub sample_empty_responses: u64,
    pub sample_zero_new: u64,
    pub sample_fallback_zero_new: u64,
    pub sample_fallback_samples: u64,
    pub sample_fallback_hashes_new: u64,
    pub sample_fallback_hashes_ignored: u64,
    pub ignore_hashes_rotations: u64,
    pub metadata_seen_rotations: u64,
    pub sample_samples: u64,
    pub sample_hashes_new: u64,
    pub sample_hashes_ignored: u64,
    pub get_peers_ok: u64,
    pub get_peers_empty: u64,
    pub get_peers_with_values: u64,
    pub get_peers_fail: u64,
    pub get_peers_values: u64,
    pub metadata_processed: u64,
    pub metadata_success: u64,
    pub metadata_failed: u64,
    pub metadata_no_peers: u64,
    pub metadata_banned: u64,
    pub metadata_budget_timeout: u64,
    pub metadata_all_peers_failed: u64,
    pub metadata_early_stopped: u64,
    pub peer_timeout: u64,
    pub peer_busy: u64,
    pub peer_io: u64,
    pub peer_no_extension: u64,
    pub peer_handshake: u64,
    pub peer_rejected: u64,
    pub peer_metadata_error: u64,
    pub peer_other_error: u64,
    pub hash_queue_dropped: u64,
    pub hash_queue_new_dropped: u64,
    pub hash_queue_followup_dropped: u64,
    pub backpressure_pause: u64,
    pub backpressure_resume: u64,
    pub backpressure_sample_ticks_paused: u64,
    pub hash_queue_peak: u64,
    pub metadata_queue_peak: u64,
    pub frontier_queue_peak: u64,
    pub values_filtered: u64,
    pub get_peers_with_values_depth0: u64,
    pub get_peers_with_values_depth1: u64,
    pub get_peers_fail_fallback: u64,
    pub metadata_peers_filtered: u64,
    pub metadata_retries_sent: u64,
    pub metadata_retry_success: u64,
    pub metadata_duplicate_skipped: u64,
    pub nodes_evicted: u64,
    pub sample_ticks: u64,
    pub sample_eligible_total: u64,
    pub sample_fallback_total: u64,
    pub sample_dispatched_total: u64,
    pub frontier_enqueued: u64,
    pub frontier_deduped: u64,
    pub frontier_dropped_full: u64,
    pub frontier_dropped_full_fresh: u64,
    pub frontier_dropped_full_revisit: u64,
    pub frontier_expired: u64,
    pub frontier_queue_wait: u64,
    pub frontier_admission_drop_rate: Option<f64>,
    pub sample_timeout_rate: Option<f64>,
    pub sample_new_ratio: Option<f64>,
    pub sample_zero_new_rate: Option<f64>,
    pub queue_utilization: Option<f64>,
    pub queue_utilization_overflow: bool,
    pub frontier_popped_fresh: u64,
    pub frontier_popped_revisit: u64,
    pub frontier_revisit_scheduled: u64,
    pub frontier_revisit_rejected_low_yield: u64,
    pub frontier_ip_rotations: u64,
    pub v6_sample_dispatched: u64,
    pub v6_sample_ok: u64,
    pub v6_sample_fail: u64,
    pub v6_sample_empty: u64,
    pub v6_sample_new: u64,
    pub v6_sample_ignored: u64,
    pub v6_get_peers_ok: u64,
    pub v6_get_peers_values: u64,
    pub v6_metadata_success: u64,
    pub inbound_direct_peer_enqueued: u64,
    pub inbound_direct_peer_v6_enqueued: u64,
    pub inbound_direct_peer_success: u64,
    pub inbound_get_peers_new: u64,
    pub inbound_get_peers_enqueued: u64,
    pub whale_grace_scheduled: u64,
    pub get_peers_dead_peers_filtered: u64,
}

/// A bounded, machine-readable discrete-time observation.  `cumulative` keeps
/// the legacy counters intact while `delta` is always a non-negative window
/// difference (or zero after a counter reset).
#[derive(Clone, Debug, serde::Serialize)]
pub struct ObservabilityWindow {
    pub window_start: f64,
    pub window_end: f64,
    pub duration: f64,
    pub duration_secs: f64,
    pub counter_reset: bool,
    pub cumulative: serde_json::Value,
    pub delta: serde_json::Value,
    pub state: serde_json::Value,
    pub actions: serde_json::Value,
    pub transitions: serde_json::Value,
    pub reward: serde_json::Value,
    pub constraints: serde_json::Value,
    pub node_observation: serde_json::Value,
}

fn window_number_map(current: &CrawlerStats, previous: Option<&CrawlerStats>) -> (serde_json::Value, serde_json::Value, bool) {
    let now = serde_json::to_value(current).unwrap_or(serde_json::Value::Null);
    let old = previous.and_then(|p| serde_json::to_value(p).ok());
    let mut delta = serde_json::Map::new();
    let mut reset = false;
    if let Some(serde_json::Value::Object(old)) = old {
        if let serde_json::Value::Object(cur) = &now {
            for (key, value) in cur {
                if let Some(n) = value.as_u64() {
                    let o = old.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
                    if n < o { reset = true; delta.insert(key.clone(), serde_json::json!(0)); }
                    else { delta.insert(key.clone(), serde_json::json!(n - o)); }
                }
            }
        }
    } else if let serde_json::Value::Object(cur) = &now {
        for (key, value) in cur { if value.is_u64() { delta.insert(key.clone(), serde_json::json!(0)); } }
    }
    (now, serde_json::Value::Object(delta), reset)
}

pub fn observability_window(
    start: f64, end: f64, current: &CrawlerStats, previous: Option<&CrawlerStats>,
    frontier_current: Option<usize>, hash_current: Option<usize>, metadata_current: Option<usize>,
    frontier_cap: usize, hash_cap: usize, metadata_cap: usize,
    ktable_nodes: usize, ktable_hashes: usize, paused: bool,
) -> ObservabilityWindow {
    let (cumulative, delta, counter_reset) = window_number_map(current, previous);
    let d = |name: &str| delta.get(name).and_then(|v| v.as_u64()).unwrap_or(0);
    // Preserve the legacy zero-on-reset delta map, but distinguish unknown
    // window counts from observed zeros in the split queue accounting.
    let observed_delta = |counter: fn(&CrawlerStats) -> u64| {
        counter(current).checked_sub(counter(previous?))
    };
    let scheduled = observed_delta(|s| s.frontier_revisit_scheduled);
    let schedule_failed = observed_delta(|s| s.frontier_dropped_full_revisit);
    let ratio = |n: u64, q: u64| if q == 0 { serde_json::Value::Null } else { serde_json::json!(n as f64 / q as f64) };
    let actions = serde_json::json!({
        "sample_dispatched": d("sample_dispatched_total"), "get_peers_dispatched": null,
        "find_node_dispatched": null, "metadata_dispatched": null,
        "frontier_fresh_enqueued": d("frontier_enqueued"), "frontier_revisit_enqueued": d("frontier_revisit_scheduled"),
        "admission_full_drops_fresh": d("frontier_dropped_full_fresh"), "admission_full_drops_revisit": d("frontier_dropped_full_revisit"),
        "eviction": d("nodes_evicted"), "backpressure_pause": d("backpressure_pause"), "backpressure_resume": d("backpressure_resume")
    });
    let transitions = serde_json::json!({
        "frontier": {
            "enqueue": d("frontier_enqueued"),
            "pop": d("frontier_popped_fresh") + d("frontier_popped_revisit"),
            "drop": d("frontier_dropped_full"),
            "dedupe": d("frontier_deduped")
        },
        "frontier_legacy_semantics": "enqueue, drop and dedupe are fresh discovery counts; pop includes fresh and revisit removals",
        "fresh_frontier": {
            "admitted": observed_delta(|s| s.frontier_enqueued),
            "popped": observed_delta(|s| s.frontier_popped_fresh),
            "dropped_full": observed_delta(|s| s.frontier_dropped_full_fresh),
            "deduped": observed_delta(|s| s.frontier_deduped),
            "admission_attempts": null,
            "rejected_invalid_or_filtered": null
        },
        "revisit_heap": {
            "scheduled": scheduled,
            "admitted": scheduled,
            "popped": observed_delta(|s| s.frontier_popped_revisit),
            "dropped_full_or_disabled": schedule_failed,
            "schedule_attempts": scheduled.zip(schedule_failed).and_then(|(ok, fail)| ok.checked_add(fail)),
            "dropped_full": null,
            "dropped_disabled": null
        },
        "hash": {"new": d("sample_hashes_new"), "ignored": d("sample_hashes_ignored")},
        "sample": {"ok": d("sample_ok"), "timeout": d("sample_fail_timeout"), "empty": d("sample_empty_responses")},
        "get_peers": {"ok": d("get_peers_ok"), "timeout": null, "values": d("get_peers_values")},
        "metadata": {"success": d("metadata_success"), "fail": d("metadata_failed")},
        "address_family": {"v4_sample_ok": null, "v6_sample_ok": null, "v4_metadata_success": null, "v6_metadata_success": null, "reason": "requires live stage observation"}
    });
    let reward = serde_json::json!({ "new_hashes_per_sample": ratio(d("sample_hashes_new"), d("sample_dispatched_total")), "new_hashes_per_request": ratio(d("sample_hashes_new"), d("sample_dispatched_total") + d("get_peers_ok")), "new_nodes_per_find_node": ratio(d("find_node_new_nodes"), d("find_node_ok") + d("find_node_fail")), "metadata_success_per_request": ratio(d("metadata_success"), d("metadata_processed")), "unique_per_cpu_second": serde_json::Value::Null, "unique_per_udp_byte": serde_json::Value::Null, "timeout_cost": d("sample_fail_timeout") + d("peer_timeout"), "ratio_semantics": "window event throughput ratios; starts and completions can belong to different cohorts" });
    let util = |q: Option<usize>, cap: usize| match q { Some(q) if cap > 0 => serde_json::json!(q as f64 / cap as f64), _ => serde_json::Value::Null };
    let constraints = serde_json::json!({ "frontier_admission_drop_rate": ratio(d("frontier_dropped_full"), d("frontier_enqueued") + d("frontier_dropped_full")), "sample_timeout_rate": ratio(d("sample_fail_timeout"), d("sample_dispatched_total")), "sample_timeout_rate_semantics": "legacy timeout events divided by starts; may span different cohorts", "peer_timeout_rate": null, "udp_rcvbuf_errors_delta": serde_json::Value::Null, "unavailable": ["udp_rcvbuf_errors_delta", "cpu_percent", "rss_mib", "network_bytes"], "queue_utilization_current": util(frontier_current, frontier_cap), "queue_utilization_peak": util(Some(current.frontier_queue_peak as usize), frontier_cap), "queue_utilization_overflow": frontier_current.map(|q| q > frontier_cap).unwrap_or(false) || current.frontier_queue_peak as usize > frontier_cap, "rss_mib": serde_json::Value::Null, "cpu_percent": serde_json::Value::Null });
    ObservabilityWindow { window_start: start, window_end: end, duration: (end-start).max(0.0), duration_secs: (end-start).max(0.0), counter_reset, cumulative, delta, state: serde_json::json!({"frontier":{"current":frontier_current,"current_at_start":null,"peak":current.frontier_queue_peak,"cap":frontier_cap},"revisit_queue":{"current":null,"current_at_start":null,"cap":null,"peak":null,"ready_current":null},"hash_queue":{"current":hash_current,"peak":current.hash_queue_peak,"cap":hash_cap},"metadata_queue":{"current":metadata_current,"peak":current.metadata_queue_peak,"cap":metadata_cap},"inflight":null,"ktable":{"nodes":ktable_nodes,"hashes":ktable_hashes},"v4_v6_active":{"v4":null,"v6":null},"paused":paused,"backpressure":paused}), actions, transitions, reward, constraints, node_observation: serde_json::json!({"top_k":32,"entries":[],"anonymization":"live node observation unavailable","individual_nodes":null,"missing":["rtt","interval","individual_nodes"]}) }
}

impl CrawlerCounters {
    pub fn snapshot(&self) -> CrawlerStats {
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        CrawlerStats {
            recovery: self.recovery.as_ref().map(RecoveryProbe::snapshot),
            merge: self.merge.as_ref().map(PeerMerge::snapshot),
            adaptive: self.adaptive.as_ref().map(AdaptivePeers::snapshot),
            node_sem_skipped: get(&self.node_sem_skipped),
            node_sem_skipped_bootstrap: get(&self.node_sem_skipped_bootstrap),
            node_sem_skipped_find_node: get(&self.node_sem_skipped_find_node),
            node_sem_skipped_old_ping: get(&self.node_sem_skipped_old_ping),
            node_sem_skipped_discovered: get(&self.node_sem_skipped_discovered),
            sample_sem_skipped: get(&self.sample_sem_skipped),
            ktable_rejected: get(&self.ktable_rejected),
            ping_ok: get(&self.ping_ok),
            ping_fail: get(&self.ping_fail),
            find_node_ok: get(&self.find_node_ok),
            find_node_fail: get(&self.find_node_fail),
            find_node_new_nodes: get(&self.find_node_new_nodes),
            sample_ok: get(&self.sample_ok),
            sample_fail: get(&self.sample_fail),
            sample_fail_timeout: get(&self.sample_fail_timeout),
            sample_fail_krpc: get(&self.sample_fail_krpc),
            sample_fail_other: get(&self.sample_fail_other),
            sample_empty_responses: get(&self.sample_empty_responses),
            sample_zero_new: get(&self.sample_zero_new),
            sample_fallback_zero_new: get(&self.sample_fallback_zero_new),
            sample_fallback_samples: get(&self.sample_fallback_samples),
            sample_fallback_hashes_new: get(&self.sample_fallback_hashes_new),
            sample_fallback_hashes_ignored: get(&self.sample_fallback_hashes_ignored),
            ignore_hashes_rotations: get(&self.ignore_hashes_rotations),
            metadata_seen_rotations: get(&self.metadata_seen_rotations),
            sample_samples: get(&self.sample_samples),
            sample_hashes_new: get(&self.sample_hashes_new),
            sample_hashes_ignored: get(&self.sample_hashes_ignored),
            get_peers_ok: get(&self.get_peers_ok),
            get_peers_empty: get(&self.get_peers_empty),
            get_peers_with_values: get(&self.get_peers_with_values),
            get_peers_fail: get(&self.get_peers_fail),
            get_peers_values: get(&self.get_peers_values),
            metadata_processed: get(&self.metadata_processed),
            metadata_success: get(&self.metadata_success),
            metadata_failed: get(&self.metadata_failed),
            metadata_no_peers: get(&self.metadata_no_peers),
            metadata_banned: get(&self.metadata_banned),
            metadata_budget_timeout: get(&self.metadata_budget_timeout),
            metadata_all_peers_failed: get(&self.metadata_all_peers_failed),
            metadata_early_stopped: get(&self.metadata_early_stopped),
            peer_timeout: get(&self.peer_timeout),
            peer_busy: get(&self.peer_busy),
            peer_io: get(&self.peer_io),
            peer_no_extension: get(&self.peer_no_extension),
            peer_handshake: get(&self.peer_handshake),
            peer_rejected: get(&self.peer_rejected),
            peer_metadata_error: get(&self.peer_metadata_error),
            peer_other_error: get(&self.peer_other_error),
            hash_queue_dropped: get(&self.hash_queue_dropped),
            hash_queue_new_dropped: get(&self.hash_queue_new_dropped),
            hash_queue_followup_dropped: get(&self.hash_queue_followup_dropped),
            backpressure_pause: get(&self.backpressure_pause),
            backpressure_resume: get(&self.backpressure_resume),
            backpressure_sample_ticks_paused: get(&self.backpressure_sample_ticks_paused),
            hash_queue_peak: get(&self.hash_queue_peak),
            metadata_queue_peak: get(&self.metadata_queue_peak),
            frontier_queue_peak: get(&self.frontier_queue_peak),
            values_filtered: get(&self.values_filtered),
            get_peers_with_values_depth0: get(&self.get_peers_with_values_depth0),
            get_peers_with_values_depth1: get(&self.get_peers_with_values_depth1),
            get_peers_fail_fallback: get(&self.get_peers_fail_fallback),
            metadata_peers_filtered: get(&self.metadata_peers_filtered),
            metadata_retries_sent: get(&self.metadata_retries_sent),
            metadata_retry_success: get(&self.metadata_retry_success),
            metadata_duplicate_skipped: get(&self.metadata_duplicate_skipped),
            nodes_evicted: get(&self.nodes_evicted),
            sample_ticks: get(&self.sample_ticks),
            sample_eligible_total: get(&self.sample_eligible_total),
            sample_fallback_total: get(&self.sample_fallback_total),
            sample_dispatched_total: get(&self.sample_dispatched_total),
            frontier_enqueued: get(&self.frontier_enqueued),
            frontier_deduped: get(&self.frontier_deduped),
            frontier_dropped_full: get(&self.frontier_dropped_full),
            frontier_dropped_full_fresh: get(&self.frontier_dropped_full_fresh),
            frontier_dropped_full_revisit: get(&self.frontier_dropped_full_revisit),
            frontier_expired: get(&self.frontier_expired),
            frontier_queue_wait: get(&self.frontier_queue_wait),
            frontier_admission_drop_rate: bounded_ratio(get(&self.frontier_dropped_full), get(&self.frontier_enqueued).saturating_add(get(&self.frontier_dropped_full))),
            sample_timeout_rate: bounded_ratio(get(&self.sample_fail_timeout), get(&self.sample_dispatched_total)),
            sample_new_ratio: bounded_ratio(get(&self.sample_hashes_new), get(&self.sample_hashes_new).saturating_add(get(&self.sample_hashes_ignored))),
            sample_zero_new_rate: bounded_ratio(get(&self.sample_zero_new), get(&self.sample_ok)),
            queue_utilization: bounded_ratio(get(&self.frontier_queue_peak), DEFAULT_FRONTIER_QUEUE_CAP as u64),
            queue_utilization_overflow: get(&self.frontier_queue_peak) > DEFAULT_FRONTIER_QUEUE_CAP as u64,
            frontier_popped_fresh: get(&self.frontier_popped_fresh),
            frontier_popped_revisit: get(&self.frontier_popped_revisit),
            frontier_revisit_scheduled: get(&self.frontier_revisit_scheduled),
            frontier_revisit_rejected_low_yield: get(&self.frontier_revisit_rejected_low_yield),
            frontier_ip_rotations: get(&self.frontier_ip_rotations),
            v6_sample_dispatched: get(&self.v6_sample_dispatched),
            v6_sample_ok: get(&self.v6_sample_ok),
            v6_sample_fail: get(&self.v6_sample_fail),
            v6_sample_empty: get(&self.v6_sample_empty),
            v6_sample_new: get(&self.v6_sample_new),
            v6_sample_ignored: get(&self.v6_sample_ignored),
            v6_get_peers_ok: get(&self.v6_get_peers_ok),
            v6_get_peers_values: get(&self.v6_get_peers_values),
            v6_metadata_success: get(&self.v6_metadata_success),
            inbound_direct_peer_enqueued: get(&self.inbound_direct_peer_enqueued),
            inbound_direct_peer_v6_enqueued: get(&self.inbound_direct_peer_v6_enqueued),
            inbound_direct_peer_success: get(&self.inbound_direct_peer_success),
            inbound_get_peers_new: get(&self.inbound_get_peers_new),
            inbound_get_peers_enqueued: get(&self.inbound_get_peers_enqueued),
            whale_grace_scheduled: get(&self.whale_grace_scheduled),
            get_peers_dead_peers_filtered: get(&self.get_peers_dead_peers_filtered),
        }
    }
}

const STAGE_NAMES: [&str; 11] = [
    "ping_rpc", "find_node_rpc", "sample_rpc", "get_peers_rpc", "scrape_rpc",
    "metadata_peer_attempt", "sample_work", "get_peers_work", "metadata_work",
    "announce_work", "metadata_resolution",
];

#[derive(Default)]
struct LiveObservations {
    stages: [Stage; STAGE_NAMES.len()],
    claim_wait: LatencyHistogram,
    sample_rtt: FamilyHistograms,
    get_peers_rtt: FamilyHistograms,
    frontier_wait_by_class: FamilyHistograms,
    sources: SourceObservations,
    nodes: NodeObservations,
    node_samples: NodeSamples,
    sample_new_by_family: [AtomicU64; 2],
    sample_ignored_by_family: [AtomicU64; 2],
    metadata_success_by_attempt: [AtomicU64; 8],
}

const PING_RPC: usize = 0;
const FIND_NODE_RPC: usize = 1;
const SAMPLE_RPC: usize = 2;
const GET_PEERS_RPC: usize = 3;
const SCRAPE_RPC: usize = 4;
const PEER_ATTEMPT: usize = 5;
const SAMPLE_WORK: usize = 6;
const GET_PEERS_WORK: usize = 7;
const METADATA_WORK: usize = 8;
const ANNOUNCE_WORK: usize = 9;
const METADATA_RESOLUTION: usize = 10;

async fn observed_rpc<T>(
    stage: &Stage,
    addr: SocketAddr,
    request: impl std::future::Future<Output = Result<T, ClientError>>,
) -> Result<T, ClientError> {
    let guard = stage.begin(Some(addr));
    let result = request.await;
    guard.finish(match &result {
        Ok(_) => Outcome::Success,
        Err(ClientError::Timeout) => Outcome::Timeout,
        Err(_) => Outcome::OtherFailure,
    });
    result
}

async fn rpc_with_outer_timeout<T>(
    budget: Duration,
    request: impl std::future::Future<Output = Result<T, ClientError>>,
) -> Result<T, ClientError> {
    tokio::time::timeout(budget, request).await.unwrap_or(Err(ClientError::Timeout))
}

fn channel_queue_json<T>(tx: &mpsc::Sender<T>) -> serde_json::Value {
    serde_json::json!({
        "current": tx.max_capacity().saturating_sub(tx.capacity()),
        "cap": tx.max_capacity(),
        "closed": tx.is_closed()
    })
}

/// Independent snapshots for each reader; retaining one previous snapshot is sufficient.
pub struct CrawlerObservation {
    pub counters: CrawlerStats,
    queues: serde_json::Value,
    stages: [StageSnapshot; STAGE_NAMES.len()],
    claim_wait: HistogramSnapshot,
    sample_rtt: [HistogramSnapshot; 2],
    frontier_wait_by_class: [HistogramSnapshot; 2],
    sources: (SourceCounts, HistogramSnapshot, bool),
    nodes: [NodeBucketSnapshot; NODE_BUCKETS],
    node_samples: NodeSampleSnapshot,
    sample_new_by_family: [u64; 2],
    sample_ignored_by_family: [u64; 2],
    metadata_success_by_attempt: [u64; 8],
    adaptive_sample_timeout_ms: (u64, u64),
    adaptive_get_peers_timeout_ms: (u64, u64),
    kanban_sample_target: usize,
    bandit_fresh_yield_per_sec: f64,
    paused: bool,
    backpressure: bool,
}

impl CrawlerObservation {
    fn inflight(&self) -> serde_json::Value {
        STAGE_NAMES.iter().zip(self.stages.iter())
            .map(|(name, stage)| ((*name).to_string(), serde_json::json!(stage.inflight())))
            .collect::<serde_json::Map<_, _>>().into()
    }

    pub fn active_work(&self) -> u64 {
        [PING_RPC, FIND_NODE_RPC, SAMPLE_WORK, GET_PEERS_WORK, METADATA_WORK, ANNOUNCE_WORK]
            .iter().map(|&i| self.stages[i].inflight()).sum()
    }

    fn stage_json(&self, previous: Option<&Self>) -> serde_json::Value {
        STAGE_NAMES.iter().enumerate().map(|(i, name)| {
            let stage = self.stages[i];
            let delta = previous.map(|p| stage.delta(p.stages[i]));
            ((*name).to_string(), serde_json::json!({"cumulative": stage, "delta": delta, "counter_reset": previous.map(|p| stage.counter_reset(p.stages[i])).unwrap_or(false)}))
        }).collect::<serde_json::Map<_, _>>().into()
    }

    fn latency(&self, previous: Option<&Self>) -> serde_json::Value {
        let zero = HistogramSnapshot::default();
        let sample_old = previous.map(|p| p.sample_rtt).unwrap_or_default();
        let wait_old = previous.map(|p| p.frontier_wait_by_class).unwrap_or_default();
        serde_json::json!({
            "frontier_fresh_ready_to_sample_start": self.frontier_wait_by_class[0].summary(&wait_old[0]),
            "frontier_revisit_ready_to_sample_start": self.frontier_wait_by_class[1].summary(&wait_old[1]),
            "frontier_ready_to_sample_start": HistogramSnapshot::combined_summary(self.frontier_wait_by_class, wait_old),
            "ktable_claim_to_sample_start": self.claim_wait.summary(previous.map(|p| &p.claim_wait).unwrap_or(&zero)),
            "sample_success_rtt": HistogramSnapshot::combined_summary(self.sample_rtt, sample_old),
            "sample_success_rtt_by_dht_family": {
                "ipv4": self.sample_rtt[0].summary(&sample_old[0]),
                "ipv6": self.sample_rtt[1].summary(&sample_old[1]),
                "unknown": zero.summary(&zero)
            },
            "quantile_method": "nearest_rank_bucket_upper_bound_ms"
        })
    }

    fn node_json(&self, previous: Option<&Self>) -> serde_json::Value {
        let entries: Vec<_> = self.nodes.iter().enumerate().map(|(i, bucket)| {
            serde_json::json!({
                "bucket": i,
                "cumulative": bucket,
                "delta": previous.map(|p| bucket.delta(p.nodes[i])),
                "counter_reset": previous.map(|p| bucket.counter_reset(p.nodes[i])).unwrap_or(false),
                "success_rtt_cumulative": bucket.rtt.summary(&HistogramSnapshot::default()),
                "success_rtt_delta": previous.map(|p| bucket.rtt.summary(&p.nodes[i].rtt))
            })
        }).collect();
        serde_json::json!({
            "top_k": NODE_BUCKETS,
            "bucket_count": NODE_BUCKETS,
            "aggregation": "fixed_hash_buckets",
            "entries": entries,
            "anonymization": "process-random hash of node ID and canonical endpoint; collisions aggregate",
            "interval_bucket_upper_bounds_secs": [-1, 0, 60, 300, 900, 3600],
            "individual_nodes": self.node_samples.json(previous.map(|p| &p.node_samples)),
            "missing": ["full_network_node_inventory"]
        })
    }

    fn sample_hash_family_json(&self, previous: Option<&Self>) -> serde_json::Value {
        let new = |i: usize| self.sample_new_by_family[i].saturating_sub(previous.map(|p| p.sample_new_by_family[i]).unwrap_or(0));
        let ignored = |i: usize| self.sample_ignored_by_family[i].saturating_sub(previous.map(|p| p.sample_ignored_by_family[i]).unwrap_or(0));
        serde_json::json!({
            "ipv4": {"new": new(0), "ignored": ignored(0)},
            "ipv6": {"new": new(1), "ignored": ignored(1)},
            "unknown": {"new": 0, "ignored": 0}
        })
    }

    fn source_json(&self, previous: Option<&Self>) -> serde_json::Value {
        let old = previous.map(|p| p.sources).unwrap_or_default();
        let counts = self.sources.0.delta(old.0);
        let mut counts_json = serde_json::json!(counts);
        if !self.sources.2 {
            counts_json["cross_window_successes"] = serde_json::Value::Null;
        }
        serde_json::json!({
            "counts": counts_json,
            "source_age_at_success": self.sources.1.summary(&old.1),
            "capacity": SOURCE_SLOTS,
            "total_classified_successes": counts.total_successes(),
            "counter_reset": self.sources.0.counter_reset(old.0) || self.sources.1.counter_reset(&old.1),
            "semantics": "first retained observed sample hash source, completion-window counts; mixed families ambiguous; not causal",
            "cross_window": if self.sources.2 { "cross_window_successes counts retained sources observed before the current bench source snapshot boundary" } else { "unavailable: no bench reporting boundaries" },
            "metadata_winning_peer_success": {
                "ipv4": counts.winning_peer_success[0],
                "ipv6": counts.winning_peer_success[1],
                "unknown": 0
            }
        })
    }

    pub fn live_json(&self) -> serde_json::Value {
        serde_json::json!({
            "queues": self.queues,
            "inflight": self.inflight(),
            "stages": self.stage_json(None),
            "latency_since_bind": self.latency(None),
            "node_observation": self.node_json(None),
            "sample_hashes_by_dht_family": self.sample_hash_family_json(None),
            "metadata_source": self.source_json(None),
            "control": {
                "adaptive_sample_timeout_v4_ms": self.adaptive_sample_timeout_ms.0,
                "adaptive_sample_timeout_v6_ms": self.adaptive_sample_timeout_ms.1,
                "adaptive_get_peers_timeout_v4_ms": self.adaptive_get_peers_timeout_ms.0,
                "adaptive_get_peers_timeout_v6_ms": self.adaptive_get_peers_timeout_ms.1,
                "kanban_sample_target": self.kanban_sample_target
            },
            "paused": self.paused,
            "backpressure": self.backpressure
        })
    }

    pub fn window(&self, start: f64, end: f64, previous: &Self, nodes: usize, hashes: usize) -> ObservabilityWindow {
        let queue = |name: &str, field: &str| self.queues[name][field].as_u64().unwrap_or(0) as usize;
        let mut window = observability_window(
            start, end, &self.counters, Some(&previous.counters),
            Some(queue("frontier", "current")), Some(queue("hash_queue", "current")),
            Some(queue("metadata_queue", "current")), queue("frontier", "cap"),
            queue("hash_queue", "cap"), queue("metadata_queue", "cap"),
            nodes, hashes, self.paused,
        );
        for (name, value) in self.queues.as_object().expect("queue object") {
            if let Some(fields) = value.as_object() {
                for (key, value) in fields {
                    window.state[name.as_str()][key.as_str()] = value.clone();
                }
            }
        }
        // Queue lengths are read under the frontier lock; the corresponding
        // counter increments are published after that lock is released.
        for name in ["frontier", "revisit_queue"] {
            window.state[name]["current_at_start"] = previous.queues[name]["current"].clone();
        }
        window.state["revisit_queue"]["peak"] = serde_json::Value::Null;
        window.state["revisit_queue"]["ready_current"] = serde_json::Value::Null;
        window.node_observation = self.node_json(Some(previous));
        window.state["inflight"] = self.inflight();
        window.state["control"] = serde_json::json!({
            "adaptive_sample_timeout_v4_ms": self.adaptive_sample_timeout_ms.0,
            "adaptive_sample_timeout_v6_ms": self.adaptive_sample_timeout_ms.1,
            "adaptive_get_peers_timeout_v4_ms": self.adaptive_get_peers_timeout_ms.0,
            "adaptive_get_peers_timeout_v6_ms": self.adaptive_get_peers_timeout_ms.1,
            "kanban_sample_target": self.kanban_sample_target,
            "bandit_fresh_yield_per_sec": self.bandit_fresh_yield_per_sec,
            "metadata_success_by_attempt": self.metadata_success_by_attempt
        });
        window.state["backpressure"] = serde_json::json!(self.backpressure);
        let dht = &self.stages[..=SCRAPE_RPC];
        window.state["v4_v6_active"] = serde_json::json!({
            "v4": dht.iter().map(|s| s.ipv4.inflight).sum::<u64>(),
            "v6": dht.iter().map(|s| s.ipv6.inflight).sum::<u64>(),
            "unknown": dht.iter().map(|s| s.unknown.inflight).sum::<u64>()
        });
        window.state["latency"] = self.latency(Some(previous));
        window.counter_reset |= self.stages.iter().zip(previous.stages).any(|(now, old)| now.counter_reset(old))
            || self.nodes.iter().zip(previous.nodes).any(|(now, old)| now.counter_reset(old))
            || self.node_samples.counter_reset(&previous.node_samples)
            || self.sample_rtt.iter().zip(previous.sample_rtt).any(|(now, old)| now.counter_reset(&old))
            || self.frontier_wait_by_class.iter().zip(previous.frontier_wait_by_class).any(|(now, old)| now.counter_reset(&old))
            || self.claim_wait.counter_reset(&previous.claim_wait)
            || self.sources.0.counter_reset(previous.sources.0)
            || self.sources.1.counter_reset(&previous.sources.1)
            || self.sample_new_by_family.iter().zip(previous.sample_new_by_family).any(|(now, old)| *now < old)
            || self.sample_ignored_by_family.iter().zip(previous.sample_ignored_by_family).any(|(now, old)| *now < old);
        window.actions["revisit_admission_failure_reason"] = serde_json::json!("revisit heap full or disabled");
        window.constraints["legacy_queue_utilization_capacity"] = serde_json::json!(DEFAULT_FRONTIER_QUEUE_CAP);
        window.constraints["frontier_admission_drop_rate_scope"] = serde_json::json!("fresh discovery only");
        window.constraints["revisit_admission_drop_rate"] = serde_json::json!(bounded_ratio(
                window.delta["frontier_dropped_full_revisit"].as_u64().unwrap_or(0),
                window.delta["frontier_dropped_full_revisit"].as_u64().unwrap_or(0)
                    + window.delta["frontier_revisit_scheduled"].as_u64().unwrap_or(0)
            ));
        window.constraints["queue_utilization_semantics"] = serde_json::json!("fresh configured capacity; peak is sampled lifecycle high-water mark");
        window.transitions["stages"] = self.stage_json(Some(previous));
        let started = |i: usize| self.stages[i].delta(previous.stages[i]).started();
        window.actions["sample_dispatched"] = serde_json::json!(started(SAMPLE_RPC));
        window.actions["get_peers_dispatched"] = serde_json::json!(started(GET_PEERS_RPC));
        window.actions["find_node_dispatched"] = serde_json::json!(started(FIND_NODE_RPC));
        window.actions["metadata_dispatched"] = serde_json::json!(started(METADATA_WORK));
        window.actions["ping_dispatched"] = serde_json::json!(started(PING_RPC));
        window.actions["scrape_dispatched"] = serde_json::json!(started(SCRAPE_RPC));
        window.actions["metadata_peer_attempts"] = serde_json::json!(started(PEER_ATTEMPT));
        let sample = self.stages[SAMPLE_RPC].delta(previous.stages[SAMPLE_RPC]);
        let peers = self.stages[GET_PEERS_RPC].delta(previous.stages[GET_PEERS_RPC]);
        window.transitions["address_family"] = serde_json::json!({
            "v4_sample_ok": sample.ipv4.success,
            "v6_sample_ok": sample.ipv6.success,
            "unknown_sample_ok": sample.unknown.success,
            "v4_metadata_success": null,
            "v6_metadata_success": null,
            "unknown_metadata_success": window.delta["metadata_success"],
            "metadata_dht_attribution_reason": "legacy unknown_metadata_success is the entire metadata_success delta; no causal attribution; see metadata_source for source labels",
            "metadata_source": self.source_json(Some(previous)),
            "sample_hashes_by_dht_family": self.sample_hash_family_json(Some(previous)),
            "cost_cpu_seconds": null,
            "cost_network_bytes": null,
            "cost_unavailable_reason": "no per-family CPU or byte accounting",
            "metadata_peer_attempts": self.stages[PEER_ATTEMPT].delta(previous.stages[PEER_ATTEMPT]),
            "metadata_last_get_peers_target": self.stages[METADATA_RESOLUTION].delta(previous.stages[METADATA_RESOLUTION])
        });
        let peer_attempts = self.stages[PEER_ATTEMPT].delta(previous.stages[PEER_ATTEMPT]);
        let timeouts = |stage: StageSnapshot| stage.ipv4.timeout + stage.ipv6.timeout + stage.unknown.timeout;
        let completed = |stage: StageSnapshot| stage.ipv4.completed + stage.ipv6.completed + stage.unknown.completed;
        let ratio = |n: u64, d: u64| (d > 0).then(|| n as f64 / d as f64);
        let count = |name: &str| window.delta[name].as_u64().unwrap_or(0);
        window.transitions["get_peers"]["timeout"] = serde_json::json!(timeouts(peers));
        window.transitions["sample"]["timeout"] = serde_json::json!(timeouts(sample));
        window.constraints["sample_timeout_rate"] = serde_json::json!(ratio(timeouts(sample), completed(sample)));
        window.constraints["peer_timeout_rate"] = serde_json::json!(ratio(timeouts(peer_attempts), completed(peer_attempts)));
        window.constraints["sample_timeout_rate_semantics"] = serde_json::json!("timeout completions divided by all sample RPC completions in this window; cancellations excluded");
        window.reward["new_hashes_per_sample"] = serde_json::json!(ratio(count("sample_hashes_new"), started(SAMPLE_RPC)));
        window.reward["new_hashes_per_request"] = serde_json::json!(ratio(count("sample_hashes_new"), started(SAMPLE_RPC) + started(GET_PEERS_RPC)));
        window.reward["new_nodes_per_find_node"] = serde_json::json!(ratio(count("find_node_new_nodes"), started(FIND_NODE_RPC)));
        window.reward["timeout_cost"] = serde_json::json!(timeouts(sample) + timeouts(peers) + timeouts(peer_attempts));
        window.reward["timeout_cost_dht_rpc"] = serde_json::json!(
            (PING_RPC..=SCRAPE_RPC).map(|i| timeouts(self.stages[i].delta(previous.stages[i]))).sum::<u64>()
        );
        window
    }
}

struct Inner {
    config: CrawlerConfig,
    counters: Arc<CrawlerCounters>,
    ktable: Arc<KTable>,
    server: DhtServer,
    client: DhtClient,
    requester: MetadataRequester,
    bootstrap_resolver: Arc<BootstrapResolver>,
    seen_nodes: SeenNodesFilter,
    failed_peers: FailedPeersCache,
    ignore_hashes: IgnoreHashes,
    metadata_seen: IgnoreHashes,
    frontier: SampleFrontier,
    target_gen: SpliderTargetGen,
    output_tx: mpsc::Sender<DiscoveredTorrent>,
    discovered_tx: mpsc::Sender<DiscoveredNode>,
    get_peers_tx: mpsc::Sender<HashRequest>,
    metadata_tx: mpsc::Sender<MetadataRequest>,
    backpressure: WatermarkBackpressure,
    observations: LiveObservations,
    announce_tx: mpsc::Sender<AnnounceEvent>,
    node_sem: Arc<Semaphore>,
    sample_sem: Arc<Semaphore>,
    sample_sem_max: usize,
    adaptive_timeout: AdaptiveSampleTimeout,
    adaptive_get_peers_timeout: AdaptiveSampleTimeout,
    kanban: KanbanSampleController,
    bandit: BanditScheduler,
    switchback: std::sync::OnceLock<FamilySwitchback>,
    sought_node_id: RwLock<Id>,
    state: std::sync::atomic::AtomicU8,
    shutdown: CancellationToken,
    lifecycle: Mutex<LifecycleTimes>,
}

#[derive(Default, Clone, Copy)]
pub struct LifecycleTimes {
    pub started_at: Option<SystemTime>,
    pub paused_at: Option<SystemTime>,
    pub stopped_at: Option<SystemTime>,
}

#[derive(Clone)]
pub struct Crawler {
    inner: Arc<Inner>,
    discovered_rx: Arc<Mutex<Option<mpsc::Receiver<DiscoveredNode>>>>,
    get_peers_rx: Arc<Mutex<Option<mpsc::Receiver<HashRequest>>>>,
    metadata_rx: Arc<Mutex<Option<mpsc::Receiver<MetadataRequest>>>>,
    announce_rx: Arc<Mutex<Option<mpsc::Receiver<AnnounceEvent>>>>,
    inbound_get_peers_rx: Arc<Mutex<Option<mpsc::Receiver<GetPeersQueryEvent>>>>,
}

impl Crawler {
    /// Install before starting the workers. Peer ordering remains unchanged.
    pub fn family_switchback(&self, started: Instant, seconds: u64) -> Result<&FamilySwitchback, String> {
        let c = &self.inner.config;
        if !c.allow_ipv6 || !c.frontier_mode || !c.bandit_scheduling
            || c.adaptive_peer_trial || c.peer_merge_trial || c.recovery_trial {
            return Err("switchback requires dual-stack frontier scheduling alone".into());
        }
        self.inner.switchback.set(FamilySwitchback::new(started, seconds)?)
            .map_err(|_| "switchback already installed")?;
        Ok(self.inner.switchback.get().unwrap())
    }


    pub async fn bind(
        config: CrawlerConfig,
    ) -> Result<(Self, mpsc::Receiver<DiscoveredTorrent>), std::io::Error> {
        let node_id = Id::random_with_client_suffix();
        let ktable = Arc::new(KTable::new(node_id));
        let scaling = config.scaling_factor.max(1);
        let (announce_tx, announce_rx) = mpsc::channel(200 * scaling);
        let (inbound_get_peers_tx, inbound_get_peers_rx) = mpsc::channel(200 * scaling);
        let responder = Arc::new(
            Responder::new(node_id, Arc::clone(&ktable))
                .with_announce_sender(announce_tx.clone())
                .with_get_peers_sender(inbound_get_peers_tx),
        );
        let mut server_config = config.dht_server.clone();
        if config.allow_ipv6 {
            server_config.enable_ipv6 = true;
        }
        let server = DhtServer::bind(&server_config, responder).await?;
        let client = DhtClient::new(server.clone(), node_id, config.allow_ipv6);
        let requester = MetadataRequester::new(RequesterConfig {
            request_timeout: config.metadata_requester_timeout,
            max_concurrent_requests: (160 * scaling).clamp(128, 1600),
        });

        let (output_tx, output_rx) = mpsc::channel(1000);
        let (discovered_tx, discovered_rx) = mpsc::channel(100 * scaling);
        let hash_queue_cap = HASH_QUEUE_PER_SCALE * scaling;
        let metadata_queue_cap = METADATA_QUEUE_PER_SCALE * scaling;
        let (get_peers_tx, get_peers_rx) = mpsc::channel(hash_queue_cap);
        let (metadata_tx, metadata_rx) = mpsc::channel(metadata_queue_cap);
        let backpressure = WatermarkBackpressure::new(hash_queue_cap, metadata_queue_cap);

        let kanban = KanbanSampleController::new(config.kanban_sample_concurrency, scaling);
        let sample_sem_max = kanban.max_permits();
        let v6_timeout = config
            .frontier_sample_timeout_v6
            .unwrap_or(config.frontier_sample_timeout);
        let adaptive_timeout = AdaptiveSampleTimeout::new(
            config.adaptive_sample_timeout,
            config.frontier_sample_timeout,
            v6_timeout,
        );
        let gp_max_ms = (config.get_peers_timeout.as_millis() as u64).max(800);
        let adaptive_get_peers_timeout = AdaptiveSampleTimeout::new_bounded(
            config.adaptive_sample_timeout,
            config.get_peers_timeout,
            config.get_peers_timeout,
            800,
            gp_max_ms,
        );

        let inner = Arc::new(Inner {
            config: config.clone(),
            counters: Arc::new(CrawlerCounters {
                merge: config.peer_merge_trial.then(PeerMerge::default),
                adaptive: config.adaptive_peer_trial.then(AdaptivePeers::default),
                recovery: if config.scheduled_recovery_trial {
                    Some(RecoveryProbe::scheduled())
                } else if config.early_recovery_trial {
                    Some(RecoveryProbe::early())
                } else {
                    (config.observe_recovery || config.recovery_trial)
                        .then(|| RecoveryProbe::new(config.recovery_trial))
                },
                ..Default::default()
            }),
            ktable,
            server,
            client,
            requester,
            bootstrap_resolver: Arc::new(BootstrapResolver::new(config.allow_ipv6)),
            seen_nodes: SeenNodesFilter::new_default(),
            failed_peers: FailedPeersCache::new_default(),
            ignore_hashes: IgnoreHashes::new_default(),
            metadata_seen: IgnoreHashes::new(
                METADATA_SEEN_CAPACITY,
                METADATA_SEEN_FP_RATE,
                METADATA_SEEN_ROTATION,
                Box::new(Instant::now),
            ),
            frontier: SampleFrontier::new_configured(
                config.frontier_queue_cap,
                config.frontier_lifo,
            ),
            target_gen: SpliderTargetGen::new(),
            output_tx,
            discovered_tx,
            get_peers_tx,
            metadata_tx,
            backpressure,
            observations: LiveObservations::default(),
            announce_tx,
            node_sem: Arc::new(Semaphore::new((32 * scaling).clamp(64, 320))),
            sample_sem: Arc::new(Semaphore::new(sample_sem_max)),
            sample_sem_max,
            adaptive_timeout,
            adaptive_get_peers_timeout,
            kanban,
            switchback: Default::default(),
            bandit: BanditScheduler::new(config.bandit_scheduling),
            sought_node_id: RwLock::new(Id::random()),
            state: std::sync::atomic::AtomicU8::new(0),
            shutdown: CancellationToken::new(),
            lifecycle: Mutex::new(LifecycleTimes::default()),
        });

        Ok((
            Self {
                inner,
                discovered_rx: Arc::new(Mutex::new(Some(discovered_rx))),
                get_peers_rx: Arc::new(Mutex::new(Some(get_peers_rx))),
                metadata_rx: Arc::new(Mutex::new(Some(metadata_rx))),
                announce_rx: Arc::new(Mutex::new(Some(announce_rx))),
                inbound_get_peers_rx: Arc::new(Mutex::new(Some(inbound_get_peers_rx))),
            },
            output_rx,
        ))
    }

    pub fn observation_snapshot(&self) -> CrawlerObservation {
        self.observation_snapshot_inner(false)
    }

    /// Bench's sole reporting reader advances the source correlation boundary.
    /// HTTP snapshots remain read-only and cannot alter these boundaries.
    pub fn bench_observation_snapshot(&self) -> CrawlerObservation {
        self.observation_snapshot_inner(true)
    }

    fn observation_snapshot_inner(&self, advance_source_window: bool) -> CrawlerObservation {
        let inner = &self.inner;
        let (fresh, fresh_cap, revisit, revisit_cap) = inner.frontier.occupancy();
        CrawlerObservation {
            counters: inner.counters.snapshot(),
            queues: serde_json::json!({
                "frontier": {
                    "current": fresh, "cap": fresh_cap,
                    "configured_utilization_current": bounded_ratio(fresh as u64, fresh_cap as u64),
                    "configured_utilization_peak": bounded_ratio(inner.counters.frontier_queue_peak.load(Ordering::Relaxed), fresh_cap as u64),
                    "legacy_utilization_capacity": DEFAULT_FRONTIER_QUEUE_CAP
                },
                "revisit_queue": {"current": revisit, "cap": revisit_cap},
                "hash_queue": channel_queue_json(&inner.get_peers_tx),
                "metadata_queue": channel_queue_json(&inner.metadata_tx),
                "discovered_queue": channel_queue_json(&inner.discovered_tx),
                "announce_queue": channel_queue_json(&inner.announce_tx),
                "output_queue": channel_queue_json(&inner.output_tx)
            }),
            stages: std::array::from_fn(|i| inner.observations.stages[i].snapshot()),
            claim_wait: inner.observations.claim_wait.snapshot(),
            sample_rtt: inner.observations.sample_rtt.snapshot(),
            frontier_wait_by_class: inner.observations.frontier_wait_by_class.snapshot(),
            sources: inner.observations.sources.snapshot(advance_source_window),
            nodes: inner.observations.nodes.snapshot(),
            node_samples: inner.observations.node_samples.snapshot(advance_source_window),
            sample_new_by_family: std::array::from_fn(|i| inner.observations.sample_new_by_family[i].load(Ordering::Relaxed)),
            sample_ignored_by_family: std::array::from_fn(|i| inner.observations.sample_ignored_by_family[i].load(Ordering::Relaxed)),
            metadata_success_by_attempt: std::array::from_fn(|i| inner.observations.metadata_success_by_attempt[i].load(Ordering::Relaxed)),
            adaptive_sample_timeout_ms: inner.adaptive_timeout.current_ms(),
            adaptive_get_peers_timeout_ms: inner.adaptive_get_peers_timeout.current_ms(),
            kanban_sample_target: inner.kanban.target(),
            bandit_fresh_yield_per_sec: inner.bandit.fresh_yield_per_sec(),
            paused: self.is_paused(),
            backpressure: inner.backpressure.paused.load(Ordering::Relaxed),
        }
    }

    pub fn node_id(&self) -> Id {
        self.inner.ktable.origin()
    }

    pub fn ktable(&self) -> Arc<KTable> {
        Arc::clone(&self.inner.ktable)
    }

    /// The bench refreshes this lease every five seconds. Missing metrics fail closed.
    pub fn set_recovery_budget(&self, healthy: bool) {
        if let Some(probe) = &self.inner.counters.recovery {
            probe.update_budget(healthy);
        }
    }

    pub fn counters(&self) -> Arc<CrawlerCounters> {
        Arc::clone(&self.inner.counters)
    }

    pub fn server(&self) -> DhtServer {
        self.inner.server.clone()
    }

    pub fn client(&self) -> DhtClient {
        self.inner.client.clone()
    }

    pub fn start(&self, parent_shutdown: CancellationToken) -> Vec<JoinHandle<()>> {
        {
            let mut lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            if lifecycle.started_at.is_some() || self.inner.shutdown.is_cancelled() {
                return Vec::new();
            }
            lifecycle.started_at = Some(SystemTime::now());
        }
        let shutdown = self.inner.shutdown.clone();
        let discovered_rx = self
            .discovered_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let get_peers_rx = self
            .get_peers_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let metadata_rx = self
            .metadata_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let announce_rx = self
            .announce_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let inbound_get_peers_rx = self
            .inbound_get_peers_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let mut handles = Vec::new();
        let inner = Arc::clone(&self.inner);

        let server_handle = inner.start_server();
        if let Some(h) = server_handle {
            handles.push(h);
        }

        let node_capacity = inner.node_sem.available_permits() as u32;
        let sample_capacity = inner.sample_sem.available_permits() as u32;
        let mut node_handles = start_loops(Arc::clone(&inner), shutdown.clone());

        if let Some(rx) = discovered_rx {
            node_handles.push(spawn_discovered_nodes_loop(
                Arc::clone(&inner),
                rx,
                shutdown.clone(),
            ));
        }
        if let Some(rx) = get_peers_rx {
            handles.extend(spawn_get_peers_workers(
                Arc::clone(&inner),
                rx,
                shutdown.clone(),
            ));
        }
        if let Some(rx) = metadata_rx {
            handles.extend(spawn_metadata_workers(
                Arc::clone(&inner),
                rx,
                shutdown.clone(),
            ));
        }
        if let Some(rx) = announce_rx {
            handles.push(spawn_announce_loop(
                Arc::clone(&inner),
                rx,
                shutdown.clone(),
            ));
        }
        if let Some(rx) = inbound_get_peers_rx {
            handles.push(spawn_inbound_get_peers_loop(
                Arc::clone(&inner),
                rx,
                shutdown.clone(),
            ));
        }
        let crawler = self.clone();
        handles.push(tokio::spawn(async move {
            tokio::select! {
                _ = parent_shutdown.cancelled() => { crawler.stop(); }
                _ = shutdown.cancelled() => {}
            }
        }));
        handles.push(tokio::spawn(async move {
            for handle in node_handles {
                if let Err(error) = handle.await {
                    warn!(%error, "crawler node loop failed");
                }
            }
            // Each spawned node or sample request holds a permit for its entire lifetime.
            // After its producers exit, acquiring every permit waits for all requests.
            let _nodes = inner.node_sem.acquire_many(node_capacity).await;
            let _samples = inner.sample_sem.acquire_many(sample_capacity).await;
        }));
        handles
    }

    pub fn state(&self) -> CrawlerState {
        self.inner.state()
    }

    pub fn pause(&self) -> CrawlerState {
        let _lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(self.state(), CrawlerState::Running | CrawlerState::Resuming) {
            self.inner.state.store(1, Ordering::Release);
            let inner = Arc::clone(&self.inner);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let mut lifecycle = inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
                if inner.state() == CrawlerState::Pausing {
                    lifecycle.paused_at = Some(SystemTime::now());
                    inner.state.store(2, Ordering::Release);
                }
            });
        }
        self.state()
    }

    pub fn resume(&self) -> CrawlerState {
        let _lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(self.state(), CrawlerState::Paused | CrawlerState::Pausing) {
            self.inner.state.store(3, Ordering::Release);
            let inner = Arc::clone(&self.inner);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let _lifecycle = inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
                if inner.state() == CrawlerState::Resuming {
                    inner.state.store(0, Ordering::Release);
                }
            });
        }
        self.state()
    }

    pub fn stop(&self) -> CrawlerState {
        let _lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        let state = self.state();
        if matches!(
            state,
            CrawlerState::Stopped | CrawlerState::Stopping | CrawlerState::Error
        ) {
            return state;
        }
        self.inner.state.store(4, Ordering::Release);
        self.inner.server.stop();
        self.inner.shutdown.cancel();
        CrawlerState::Stopping
    }

    pub fn mark_stopped(&self) {
        let mut lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        if self.state() == CrawlerState::Stopping {
            lifecycle.stopped_at = Some(SystemTime::now());
            self.inner.state.store(5, Ordering::Release);
        }
    }

    pub fn mark_failed(&self) {
        let _lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        self.inner.state.store(6, Ordering::Release);
    }

    pub fn lifecycle_times(&self) -> LifecycleTimes {
        self.status().1
    }

    pub fn status(&self) -> (CrawlerState, LifecycleTimes) {
        let lifecycle = self.inner.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
        (self.state(), *lifecycle)
    }

    pub fn queue_status(&self) -> (usize, usize, usize) {
        (
            self.inner.get_peers_tx.capacity(),
            self.inner.metadata_tx.capacity(),
            self.inner.discovered_tx.capacity(),
        )
    }
    pub fn is_paused(&self) -> bool {
        matches!(
            self.state(),
            CrawlerState::Pausing | CrawlerState::Paused | CrawlerState::Resuming
        )
    }
}

impl Inner {
    fn family_model(&self) -> Option<&AdaptivePeers> {
        self.counters.adaptive.as_ref().or_else(|| self.switchback.get().map(|s| &s.model))
    }

    fn state(&self) -> CrawlerState {
        match self.state.load(Ordering::Acquire) {
            1 => CrawlerState::Pausing,
            2 => CrawlerState::Paused,
            3 => CrawlerState::Resuming,
            4 => CrawlerState::Stopping,
            5 => CrawlerState::Stopped,
            6 => CrawlerState::Error,
            _ => CrawlerState::Running,
        }
    }
    fn is_paused(&self) -> bool {
        matches!(
            self.state(),
            CrawlerState::Pausing | CrawlerState::Paused | CrawlerState::Resuming
        )
    }
    fn start_server(&self) -> Option<JoinHandle<()>> {
        self.server.start().map(|h| {
            tokio::spawn(async move {
                if let Err(err) = h.await {
                    debug!(error = %err, "dht server task ended");
                }
            })
        })
    }

    fn current_sought_id(&self) -> Id {
        if self.config.frontier_mode {
            return self.target_gen.next_target();
        }
        *self
            .sought_node_id
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }

    async fn send_discovered_node(&self, id: Id, addr: SocketAddr) {
        if addr.port() == 0 || id.is_zero() {
            return;
        }
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            self.discovered_tx.send(DiscoveredNode { id, addr }),
        )
        .await;
    }

    async fn send_discovered_nodes(
        &self,
        source: NodeSource,
        nodes: impl IntoIterator<Item = (Id, SocketAddr)>,
    ) {
        if self.config.frontier_mode {
            let allow_ipv6 = self.config.allow_ipv6;
            let need_ktable = self.ktable.node_count() < FRONTIER_KTABLE_TARGET;
            let collected: Vec<(Id, SocketAddr)> = nodes.into_iter().collect();
            if need_ktable {
                for &(id, addr) in collected.iter().take(4) {
                    if addr.port() != 0 && !id.is_zero() {
                        let _ = self.discovered_tx.try_send(DiscoveredNode { id, addr });
                    }
                }
            }
            let out = self
                .frontier
                .push_discovered_with_source(collected, source, allow_ipv6, is_public_ip);
            if out.enqueued > 0 {
                self.counters
                    .frontier_enqueued
                    .fetch_add(out.enqueued as u64, Ordering::Relaxed);
                self.counters
                    .frontier_queue_peak
                    .fetch_max(self.frontier.queue_len() as u64, Ordering::Relaxed);
            }
            if out.deduped > 0 {
                self.counters
                    .frontier_deduped
                    .fetch_add(out.deduped as u64, Ordering::Relaxed);
            }
            if out.dropped_full > 0 {
                self.counters
                    .frontier_dropped_full
                    .fetch_add(out.dropped_full as u64, Ordering::Relaxed);
                self.counters.frontier_dropped_full_fresh.fetch_add(out.dropped_full_fresh as u64, Ordering::Relaxed);
                self.counters.frontier_dropped_full_revisit.fetch_add(out.dropped_full_revisit as u64, Ordering::Relaxed);
            }
            if out.expired > 0 {
                self.counters.frontier_expired.fetch_add(out.expired as u64, Ordering::Relaxed);
            }
            if out.ip_rotations > 0 {
                self.counters
                    .frontier_ip_rotations
                    .fetch_add(out.ip_rotations as u64, Ordering::Relaxed);
            }
            return;
        }
        for (id, addr) in nodes {
            self.send_discovered_node(id, addr).await;
        }
    }

    fn hash_queue_len(&self) -> usize {
        self.get_peers_tx
            .max_capacity()
            .saturating_sub(self.get_peers_tx.capacity())
    }

    fn metadata_queue_len(&self) -> usize {
        self.metadata_tx
            .max_capacity()
            .saturating_sub(self.metadata_tx.capacity())
    }

    fn record_hash_queue_peak(&self) {
        self.counters
            .hash_queue_peak
            .fetch_max(self.hash_queue_len() as u64, Ordering::Relaxed);
    }

    fn record_metadata_queue_peak(&self) {
        self.counters
            .metadata_queue_peak
            .fetch_max(self.metadata_queue_len() as u64, Ordering::Relaxed);
    }

    fn record_queue_peaks(&self, frontier_len: usize, hash_len: usize, metadata_len: usize) {
        self.counters
            .frontier_queue_peak
            .fetch_max(frontier_len as u64, Ordering::Relaxed);
        self.counters
            .hash_queue_peak
            .fetch_max(hash_len as u64, Ordering::Relaxed);
        self.counters
            .metadata_queue_peak
            .fetch_max(metadata_len as u64, Ordering::Relaxed);
    }

    async fn send_new_hash(&self, req: HashRequest) {
        match self.get_peers_tx.try_send(req) {
            Ok(()) => {
                self.record_hash_queue_peak();
            }
            Err(mpsc::error::TrySendError::Full(req)) => {
                match tokio::time::timeout(NEW_HASH_SEND_TIMEOUT, self.get_peers_tx.send(req)).await
                {
                    Ok(Ok(())) => {
                        self.record_hash_queue_peak();
                    }
                    Ok(Err(_)) | Err(_) => {
                        self.counters
                            .hash_queue_dropped
                            .fetch_add(1, Ordering::Relaxed);
                        self.counters
                            .hash_queue_new_dropped
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                self.counters
                    .hash_queue_dropped
                    .fetch_add(1, Ordering::Relaxed);
                self.counters
                    .hash_queue_new_dropped
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn send_followup_hash(&self, req: HashRequest) {
        if self.get_peers_tx.try_send(req).is_err() {
            self.counters
                .hash_queue_dropped
                .fetch_add(1, Ordering::Relaxed);
            self.counters
                .hash_queue_followup_dropped
                .fetch_add(1, Ordering::Relaxed);
        } else {
            self.record_hash_queue_peak();
        }
    }

    fn recovery_idle(&self) -> bool {
        self.state() == CrawlerState::Running
            && !self.backpressure.paused.load(Ordering::Relaxed)
            && self.hash_queue_len() * 10 < self.get_peers_tx.max_capacity()
            && self.metadata_queue_len() * 10 < self.metadata_tx.max_capacity()
    }

    fn on_ignored_sample(&self, id: Id, node: SocketAddr) {
        if !self.config.early_recovery_trial && !self.config.scheduled_recovery_trial {
            return;
        }
        let Some(probe) = &self.counters.recovery else { return };
        if probe.ignored_sample(id, node) {
            self.queue_lookup(probe, id, node);
        }
    }

    fn queue_lookup(&self, probe: &RecoveryProbe, id: Id, node: SocketAddr) {
        let request = HashRequest {
            early_lookup: true,
            info_hash: id,
            source_generation: None,
            node: Some(node),
            direct_peer: None,
            depth: 0,
            retries: 0,
        };
        if !self.recovery_idle() || self.get_peers_tx.try_send(request).is_err() {
            probe.deny(id);
        } else {
            self.record_hash_queue_peak();
        }
    }

    fn on_blocked(&self, id: Id, event: RecoveryEvent, peers: &[SocketAddr]) {
        let Some(probe) = &self.counters.recovery else { return };
        let Some(peer) = probe.blocked(id, event, peers) else { return };
        self.queue_recovery(probe, id, peer);
    }

    fn queue_recovery(&self, probe: &RecoveryProbe, id: Id, peer: SocketAddr) {
        let request = MetadataRequest {
            recovery: true,
            info_hash: id,
            source_generation: None,
            node: None,
            peers: vec![peer],
            alt_nodes: Vec::new(),
            retries: 0,
        };
        if !self.recovery_idle() || self.metadata_tx.try_send(request).is_err() {
            probe.deny(id);
        } else {
            self.record_metadata_queue_peak();
        }
    }

    async fn send_metadata_request(&self, req: MetadataRequest) {
        if self.metadata_tx.send(req).await.is_ok() {
            self.record_metadata_queue_peak();
        }
    }
}

fn start_loops(inner: Arc<Inner>, shutdown: CancellationToken) -> Vec<JoinHandle<()>> {
    let mut handles = Vec::new();

    if inner.config.scheduled_recovery_trial {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            let Some(probe) = &inner.counters.recovery else { return };
            while !sleep_or_shutdown(Duration::from_millis(500), &shutdown).await {
                for (id, node) in probe.due() {
                    inner.queue_lookup(probe, id, node);
                }
            }
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            rotate_sought_node_id(inner, shutdown).await;
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            bootstrap_loop(inner, shutdown).await;
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            find_node_loop(inner, shutdown).await;
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            sample_infohashes_loop(inner, shutdown).await;
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            old_nodes_ping_loop(inner, shutdown).await;
        }));
    }
    {
        let inner = Arc::clone(&inner);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            node_refresh_loop(inner, shutdown).await;
        }));
    }
    handles
}

async fn sleep_or_shutdown(duration: Duration, shutdown: &CancellationToken) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(duration) => false,
        _ = shutdown.cancelled() => true,
    }
}

async fn rotate_sought_node_id(inner: Arc<Inner>, shutdown: CancellationToken) {
    loop {
        if sleep_or_shutdown(Duration::from_secs(10), &shutdown).await {
            return;
        }
        *inner
            .sought_node_id
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Id::random();
    }
}

async fn bootstrap_loop(inner: Arc<Inner>, shutdown: CancellationToken) {
    let mut interval = Duration::ZERO;
    loop {
        if inner.is_paused() {
            if sleep_or_shutdown(Duration::from_millis(200), &shutdown).await {
                return;
            }
            continue;
        }
        if sleep_or_shutdown(interval, &shutdown).await {
            return;
        }
        for raw in &inner.config.bootstrap_nodes {
            let result = tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                result = inner.bootstrap_resolver.resolve(raw) => result,
            };
            let addrs = match result {
                Ok(addrs) => addrs,
                Err(err) => {
                    warn!(node = %raw, error = %err, "failed to resolve bootstrap node");
                    continue;
                }
            };
            for addr in addrs {
                let Ok(permit) = inner.node_sem.clone().try_acquire_owned() else {
                    inner
                        .counters
                        .node_sem_skipped
                        .fetch_add(1, Ordering::Relaxed);
                    inner
                        .counters
                        .node_sem_skipped_bootstrap
                        .fetch_add(1, Ordering::Relaxed);
                    break;
                };
                let inner_clone = Arc::clone(&inner);
                tokio::spawn(async move {
                    let _permit = permit;
                    ping_node(inner_clone, Id::ZERO, addr).await;
                });
            }
        }
        interval = inner.config.reseed_bootstrap_nodes_interval;
    }
}

async fn ping_node(inner: Arc<Inner>, id: Id, addr: SocketAddr) {
    let res = observed_rpc(&inner.observations.stages[PING_RPC], addr, inner.client.ping(addr)).await;
    let mut node_id = id;
    let result = match res {
        Ok(response) => {
            if !id.is_zero() && id != response.id {
                Err("node responded with a mismatching ID".to_string())
            } else {
                node_id = response.id;
                Ok(())
            }
        }
        Err(err) => Err(err.to_string()),
    };
    match result {
        Ok(()) => {
            inner.counters.ping_ok.fetch_add(1, Ordering::Relaxed);
            inner
                .ktable
                .put_node(node_id, addr, &[NodeOption::Responded]);
        }
        Err(reason) => {
            inner.counters.ping_fail.fetch_add(1, Ordering::Relaxed);
            debug!(node_id = %node_id, %addr, %reason, "ping failed");
            if !id.is_zero() {
                inner.ktable.drop_node(id);
            } else {
                inner.ktable.drop_addr(addr.ip());
            }
        }
    }
}

async fn find_node(inner: Arc<Inner>, node: NodeSnapshot) {
    let target = inner.current_sought_id();
    match observed_rpc(&inner.observations.stages[FIND_NODE_RPC], node.addr, inner.client.find_node(node.addr, target)).await {
        Ok(res) => {
            inner.counters.find_node_ok.fetch_add(1, Ordering::Relaxed);
            inner
                .counters
                .find_node_new_nodes
                .fetch_add(res.nodes.len() as u64, Ordering::Relaxed);
            inner
                .ktable
                .put_node(node.id, node.addr, &[NodeOption::Responded]);
            inner
                .send_discovered_nodes(
                    NodeSource::FindNode,
                    res.nodes.into_iter().map(|n| (n.id, n.addr)),
                )
                .await;
        }
        Err(err) => {
            inner
                .counters
                .find_node_fail
                .fetch_add(1, Ordering::Relaxed);
            debug!(node_id = %node.id, addr = %node.addr, error = %err, "find_node failed");
            inner.ktable.drop_node(node.id);
        }
    }
}

async fn find_node_loop(inner: Arc<Inner>, shutdown: CancellationToken) {
    loop {
        if inner.is_paused() {
            if sleep_or_shutdown(Duration::from_millis(200), &shutdown).await {
                return;
            }
            continue;
        }
        if sleep_or_shutdown(Duration::from_secs(1), &shutdown).await {
            return;
        }
        let frontier_len = inner.frontier.queue_len();
        if inner.config.frontier_mode
            && frontier_len >= FRONTIER_LOW_WATER
            && inner.ktable.node_count() >= 512
        {
            continue;
        }
        let batch = if !inner.config.frontier_mode {
            20
        } else if frontier_len < FRONTIER_CRITICAL_WATER {
            96
        } else if frontier_len < FRONTIER_LOW_WATER {
            48
        } else {
            20
        };
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let nodes = inner.ktable.get_oldest_nodes(cutoff, batch);
        for node in nodes {
            let Ok(permit) = inner.node_sem.clone().try_acquire_owned() else {
                inner
                    .counters
                    .node_sem_skipped
                    .fetch_add(1, Ordering::Relaxed);
                inner
                    .counters
                    .node_sem_skipped_find_node
                    .fetch_add(1, Ordering::Relaxed);
                break;
            };
            let inner = Arc::clone(&inner);
            tokio::spawn(async move {
                let _permit = permit;
                find_node(inner, node).await;
            });
        }
    }
}

async fn sample_infohashes(inner: Arc<Inner>, node: NodeSnapshot, claimed_at: Instant) {
    if !node.is_sample_info_hashes_candidate(SystemTime::now()) {
        return;
    }
    let is_v6 = node.addr.is_ipv6();
    if is_v6 {
        inner
            .counters
            .v6_sample_dispatched
            .fetch_add(1, Ordering::Relaxed);
    }
    let target = inner.current_sought_id();
    let started = Instant::now();
    inner.observations.claim_wait.record(started.saturating_duration_since(claimed_at));
    let bucket = inner.observations.nodes.bucket(node.id, node.addr);
    let family = if canonical_ip(node.addr.ip()).is_ipv6() { 1 } else { 0 };
    bucket.dispatched();
    let mut node_sample = inner.observations.node_samples.begin(node.id, Some(node.addr));
    let request_started = Instant::now();
    let result = observed_rpc(
        &inner.observations.stages[SAMPLE_RPC], node.addr,
        inner.client.sample_infohashes(node.addr, target),
    ).await;
    let request_elapsed = request_started.elapsed();
    if result.is_ok() {
        inner.observations.sample_rtt.record(family, request_elapsed);
    }
    bucket.response(&result, request_elapsed);
    node_sample.response(&result, request_elapsed);
    match result {
        Ok(res) => {
            inner.counters.sample_ok.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner.counters.v6_sample_ok.fetch_add(1, Ordering::Relaxed);
            }
            let sample_len = res.samples.len() as u64;
            inner
                .counters
                .sample_samples
                .fetch_add(sample_len, Ordering::Relaxed);
            if node.is_fallback {
                inner
                    .counters
                    .sample_fallback_samples
                    .fetch_add(sample_len, Ordering::Relaxed);
            }
            if res.samples.is_empty() {
                if is_v6 { inner.counters.v6_sample_empty.fetch_add(1, Ordering::Relaxed); }
                inner
                    .counters
                    .sample_empty_responses
                    .fetch_add(1, Ordering::Relaxed);
                if res.num <= 0 {
                    inner.frontier.mark_dead_ip(node.addr.ip());
                }
            }
            let mut discovered_count = 0usize;
            for sample in &res.samples {
                let (ignored, rotated) = inner.ignore_hashes.test_and_add_with_rotation(*sample);
                if rotated {
                    inner
                        .counters
                        .ignore_hashes_rotations
                        .fetch_add(1, Ordering::Relaxed);
                }
                let source_generation = Some(inner.observations.sources.sample(
                    *sample, family, [
                        inner.counters.ignore_hashes_rotations.load(Ordering::Relaxed),
                        inner.counters.metadata_seen_rotations.load(Ordering::Relaxed),
                    ],
                ));
                if !ignored {
                    discovered_count += 1;
                    bucket.new_hash();
                    node_sample.new_hash();
                    inner.observations.sample_new_by_family[family].fetch_add(1, Ordering::Relaxed);
                    inner
                        .counters
                        .sample_hashes_new
                        .fetch_add(1, Ordering::Relaxed);
                    if is_v6 { inner.counters.v6_sample_new.fetch_add(1, Ordering::Relaxed); }
                    if node.is_fallback {
                        inner
                            .counters
                            .sample_fallback_hashes_new
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    inner
                        .send_new_hash(HashRequest {
                            early_lookup: false,
                            info_hash: *sample,
                            source_generation,
                            node: Some(node.addr),
                            direct_peer: None,
                            depth: 0,
                            retries: 0,
                        })
                        .await;
                } else {
                    inner.on_ignored_sample(*sample, node.addr);
                    inner.observations.sample_ignored_by_family[family].fetch_add(1, Ordering::Relaxed);
                    inner
                        .counters
                        .sample_hashes_ignored
                        .fetch_add(1, Ordering::Relaxed);
                    if is_v6 { inner.counters.v6_sample_ignored.fetch_add(1, Ordering::Relaxed); }
                    if node.is_fallback {
                        inner
                            .counters
                            .sample_fallback_hashes_ignored
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            node_sample.finish_processing();
            if discovered_count == 0 {
                inner
                    .counters
                    .sample_zero_new
                    .fetch_add(1, Ordering::Relaxed);
                if node.is_fallback {
                    inner
                        .counters
                        .sample_fallback_zero_new
                        .fetch_add(1, Ordering::Relaxed);
                }
            }
            let raw_interval = if res.interval <= 0 {
                300u64
            } else {
                res.interval as u64
            };
            let interval = raw_interval.clamp(MIN_SAMPLE_INTERVAL_SECS, MAX_SAMPLE_INTERVAL_SECS);
            let next = SystemTime::now() + Duration::from_secs(interval);
            inner.ktable.put_node(
                node.id,
                node.addr,
                &[
                    NodeOption::Responded,
                    NodeOption::Bep51Support(true),
                    NodeOption::SampleInfoHashesRes {
                        discovered_num: discovered_count,
                        total_num: res.num.max(0) as usize,
                        next_sample_time: next,
                    },
                ],
            );
            inner
                .send_discovered_nodes(
                    NodeSource::Sample,
                    res.nodes.into_iter().map(|n| (n.id, n.addr)),
                )
                .await;
        }
        Err(ClientError::Krpc(_)) => {
            inner.counters.sample_fail.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner
                    .counters
                    .v6_sample_fail
                    .fetch_add(1, Ordering::Relaxed);
            }
            inner
                .counters
                .sample_fail_krpc
                .fetch_add(1, Ordering::Relaxed);
            inner.ktable.put_node(
                node.id,
                node.addr,
                &[NodeOption::Responded, NodeOption::Bep51Support(false)],
            );
        }
        Err(err) => {
            inner.counters.sample_fail.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner
                    .counters
                    .v6_sample_fail
                    .fetch_add(1, Ordering::Relaxed);
            }
            if matches!(err, ClientError::Timeout) {
                inner
                    .counters
                    .sample_fail_timeout
                    .fetch_add(1, Ordering::Relaxed);
            } else {
                inner
                    .counters
                    .sample_fail_other
                    .fetch_add(1, Ordering::Relaxed);
            }
            debug!(node_id = %node.id, addr = %node.addr, error = %err, "sample_infohashes failed");
            inner.ktable.drop_node(node.id);
        }
    }
}

async fn sample_infohashes_frontier(inner: Arc<Inner>, node: FrontierNode) {
    let is_v6 = node.addr.is_ipv6();
    if is_v6 {
        inner
            .counters
            .v6_sample_dispatched
            .fetch_add(1, Ordering::Relaxed);
    }
    let target = inner.current_sought_id();
    let started = Instant::now();
    let wait = started.saturating_duration_since(node.ready_at);
    inner.observations.frontier_wait_by_class.record(node.is_revisit as usize, wait);
    inner.counters.frontier_queue_wait.fetch_add(1, Ordering::Relaxed);
    let bucket = inner.observations.nodes.bucket(node.id, node.addr);
    let family = if canonical_ip(node.addr.ip()).is_ipv6() { 1 } else { 0 };
    bucket.dispatched();
    let mut node_sample = inner.observations.node_samples.begin(node.id, Some(node.addr));
    let request_started = Instant::now();
    let sample_timeout = inner.adaptive_timeout.timeout_for_family(family == 1);
    let result = observed_rpc(
        &inner.observations.stages[SAMPLE_RPC], node.addr,
        inner.client.sample_infohashes_with_timeout(node.addr, target, sample_timeout),
    ).await;
    let request_elapsed = request_started.elapsed();
    if result.is_ok() {
        inner.observations.sample_rtt.record(family, request_elapsed);
    }
    bucket.response(&result, request_elapsed);
    node_sample.response(&result, request_elapsed);
    match result {
        Ok(res) => {
            inner.counters.sample_ok.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner.counters.v6_sample_ok.fetch_add(1, Ordering::Relaxed);
            }
            let sample_len = res.samples.len() as u64;
            inner
                .counters
                .sample_samples
                .fetch_add(sample_len, Ordering::Relaxed);
            if res.samples.is_empty() {
                if is_v6 { inner.counters.v6_sample_empty.fetch_add(1, Ordering::Relaxed); }
                inner
                    .counters
                    .sample_empty_responses
                    .fetch_add(1, Ordering::Relaxed);
                if res.num <= 0 {
                    inner.frontier.mark_dead_ip(node.addr.ip());
                }
            }
            let mut discovered_count = 0usize;
            for sample in &res.samples {
                let (ignored, rotated) = inner.ignore_hashes.test_and_add_with_rotation(*sample);
                if rotated {
                    inner
                        .counters
                        .ignore_hashes_rotations
                        .fetch_add(1, Ordering::Relaxed);
                }
                let source_generation = Some(inner.observations.sources.sample_with_bucket(
                    *sample, family, Some(node.context_bucket), [
                        inner.counters.ignore_hashes_rotations.load(Ordering::Relaxed),
                        inner.counters.metadata_seen_rotations.load(Ordering::Relaxed),
                    ],
                ));
                if !ignored {
                    discovered_count += 1;
                    bucket.new_hash();
                    node_sample.new_hash();
                    inner.observations.sample_new_by_family[family].fetch_add(1, Ordering::Relaxed);
                    inner
                        .counters
                        .sample_hashes_new
                        .fetch_add(1, Ordering::Relaxed);
                    if is_v6 { inner.counters.v6_sample_new.fetch_add(1, Ordering::Relaxed); }
                    inner
                        .send_new_hash(HashRequest {
                            early_lookup: false,
                            info_hash: *sample,
                            source_generation,
                            node: Some(node.addr),
                            direct_peer: None,
                            depth: 0,
                            retries: 0,
                        })
                        .await;
                } else {
                    inner.on_ignored_sample(*sample, node.addr);
                    inner.observations.sample_ignored_by_family[family].fetch_add(1, Ordering::Relaxed);
                    inner
                        .counters
                        .sample_hashes_ignored
                        .fetch_add(1, Ordering::Relaxed);
                    if is_v6 { inner.counters.v6_sample_ignored.fetch_add(1, Ordering::Relaxed); }
                }
            }
            node_sample.finish_processing();
            if let Some(policy) = inner.family_model() {
                policy.sampled(family, discovered_count as u64);
            }
            inner.bandit.record_sample(
                node.context_bucket,
                discovered_count as u64,
                request_elapsed.as_secs_f64(),
                !node.is_revisit,
            );
            if discovered_count == 0 {
                inner
                    .counters
                    .sample_zero_new
                    .fetch_add(1, Ordering::Relaxed);
                // 1-strike Bayesian grace for confirmed high-inventory BEP-51 whales:
                // in low-novelty regimes (nov ~8-15%), a single 0-new draw happens ~45% by chance.
                if node.zero_streak == 0 && res.num >= 200 && !res.samples.is_empty() {
                    let raw_interval = if res.interval <= 0 {
                        300u64
                    } else {
                        res.interval as u64
                    };
                    let interval =
                        raw_interval.clamp(MIN_SAMPLE_INTERVAL_SECS, MAX_SAMPLE_INTERVAL_SECS);
                    let expected_yield = revisit_expected_yield_with_grace(
                        0,
                        res.samples.len(),
                        res.num,
                        interval,
                        request_elapsed.as_secs_f64(),
                        sample_timeout.as_secs_f64(),
                        true,
                    );
                    let admit_grace = if inner.config.revisit_opportunity_gate {
                        expected_yield > 0.0
                            && expected_yield >= 0.85 * inner.bandit.fresh_yield_per_sec().max(1.0)
                    } else {
                        true
                    };
                    if admit_grace
                        && inner.frontier.schedule_revisit_scored_with_streak(
                            node.id,
                            node.addr,
                            Duration::from_secs(interval),
                            node.context_bucket,
                            expected_yield,
                            1,
                        )
                    {
                        inner
                            .counters
                            .frontier_revisit_scheduled
                            .fetch_add(1, Ordering::Relaxed);
                        inner
                            .counters
                            .whale_grace_scheduled
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
            } else if res.num > 0 {
                let raw_interval = if res.interval <= 0 {
                    300u64
                } else {
                    res.interval as u64
                };
                let interval =
                    raw_interval.clamp(MIN_SAMPLE_INTERVAL_SECS, MAX_SAMPLE_INTERVAL_SECS);
                let expected_yield = revisit_expected_yield(
                    discovered_count,
                    res.samples.len(),
                    res.num,
                    interval,
                    request_elapsed.as_secs_f64(),
                    sample_timeout.as_secs_f64(),
                );
                let admit_revisit = if inner.config.revisit_opportunity_gate {
                    expected_yield > 0.0
                        && expected_yield >= 0.85 * inner.bandit.fresh_yield_per_sec().max(1.0)
                } else {
                    true
                };
                if !admit_revisit {
                    inner
                        .counters
                        .frontier_revisit_rejected_low_yield
                        .fetch_add(1, Ordering::Relaxed);
                } else if inner.frontier.schedule_revisit_scored_with_streak(
                    node.id,
                    node.addr,
                    Duration::from_secs(interval),
                    node.context_bucket,
                    expected_yield,
                    0,
                ) {
                    inner
                        .counters
                        .frontier_revisit_scheduled
                        .fetch_add(1, Ordering::Relaxed);
                } else {
                    inner.counters.frontier_dropped_full_revisit.fetch_add(1, Ordering::Relaxed);
                }
            }
            if inner.ktable.node_count() < FRONTIER_KTABLE_TARGET {
                inner.ktable.put_node(
                    node.id,
                    node.addr,
                    &[NodeOption::Responded, NodeOption::Bep51Support(true)],
                );
            }
            inner
                .send_discovered_nodes(
                    NodeSource::Sample,
                    res.nodes.into_iter().map(|n| (n.id, n.addr)),
                )
                .await;
        }
        Err(ClientError::Krpc(_)) => {
            inner.frontier.mark_dead_ip(node.addr.ip());
            if let Some(policy) = inner.family_model() {
                policy.sampled(family, 0);
            }
            inner.bandit.record_sample(
                node.context_bucket,
                0,
                request_elapsed.as_secs_f64(),
                !node.is_revisit,
            );
            inner.counters.sample_fail.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner
                    .counters
                    .v6_sample_fail
                    .fetch_add(1, Ordering::Relaxed);
            }
            inner
                .counters
                .sample_fail_krpc
                .fetch_add(1, Ordering::Relaxed);
        }
        Err(err) => {
            inner.frontier.mark_dead_ip(node.addr.ip());
            if let Some(policy) = inner.family_model() {
                policy.sampled(family, 0);
            }
            inner.bandit.record_sample(
                node.context_bucket,
                0,
                request_elapsed.as_secs_f64(),
                !node.is_revisit,
            );
            inner.counters.sample_fail.fetch_add(1, Ordering::Relaxed);
            if is_v6 {
                inner
                    .counters
                    .v6_sample_fail
                    .fetch_add(1, Ordering::Relaxed);
            }
            if matches!(err, ClientError::Timeout) {
                inner
                    .counters
                    .sample_fail_timeout
                    .fetch_add(1, Ordering::Relaxed);
            } else {
                inner
                    .counters
                    .sample_fail_other
                    .fetch_add(1, Ordering::Relaxed);
            }
            debug!(node_id = %node.id, addr = %node.addr, error = %err, "frontier sample_infohashes failed");
        }
    }
}

async fn sample_infohashes_loop(inner: Arc<Inner>, shutdown: CancellationToken) {
    if inner.config.frontier_mode {
        loop {
            if sleep_or_shutdown(Duration::from_millis(100), &shutdown).await {
                return;
            }
            let hash_len = inner.hash_queue_len();
            let meta_len = inner.metadata_queue_len();
            let frontier_len = inner.frontier.queue_len();
            inner.record_queue_peaks(frontier_len, hash_len, meta_len);

            let (paused, transition) = inner.backpressure.evaluate(hash_len, meta_len);
            match transition {
                BackpressureTransition::Paused => {
                    inner
                        .counters
                        .backpressure_pause
                        .fetch_add(1, Ordering::Relaxed);
                }
                BackpressureTransition::Resumed => {
                    inner
                        .counters
                        .backpressure_resume
                        .fetch_add(1, Ordering::Relaxed);
                }
                BackpressureTransition::None => {}
            }
            if paused {
                inner
                    .counters
                    .backpressure_sample_ticks_paused
                    .fetch_add(1, Ordering::Relaxed);
                continue;
            }

            let now = Instant::now();
            let active_samples = inner
                .sample_sem_max
                .saturating_sub(inner.sample_sem.available_permits());
            let udp_stats = inner.server.udp_stats();
            let target_concurrency = inner.kanban.maybe_update(KanbanInput {
                now,
                active_samples,
                frontier_len,
                frontier_cap: inner.config.frontier_queue_cap,
                hash_len,
                hash_cap: inner.get_peers_tx.max_capacity(),
                meta_len,
                meta_cap: inner.metadata_tx.max_capacity(),
                raw_udp_drops: udp_stats.raw_queue_dropped,
                udp_packets_received: udp_stats.packets_received,
            });
            inner.adaptive_timeout.maybe_update(
                now,
                inner.observations.sample_rtt.snapshot(),
                inner.observations.stages[SAMPLE_RPC].snapshot(),
            );
            inner.adaptive_get_peers_timeout.maybe_update(
                now,
                inner.observations.get_peers_rtt.snapshot(),
                inner.observations.stages[GET_PEERS_RPC].snapshot(),
            );

            let wm = inner.backpressure.config();
            let soft_throttle = hash_len >= wm.hash_low || meta_len >= wm.metadata_low;
            let max_batch = if soft_throttle {
                16
            } else {
                (target_concurrency / 3).clamp(32, 240)
            };
            let avail = target_concurrency
                .saturating_sub(active_samples)
                .min(inner.sample_sem.available_permits());
            let batch_size = avail.min(max_batch);
            if batch_size == 0 {
                inner
                    .counters
                    .sample_sem_skipped
                    .fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let experiment = if let Some(trial) = inner.switchback.get() {
                let (index, weights) = trial.decision(Instant::now());
                inner.bandit.set_family_weights(weights);
                index.map(|i| (trial, i))
            } else {
                if let Some(policy) = &inner.counters.adaptive {
                    inner.bandit.set_family_weights(policy.weights());
                }
                None
            };
            let batch = inner
                .frontier
                .pop_batch_scored(batch_size, Some(&inner.bandit));
            inner.counters.sample_ticks.fetch_add(1, Ordering::Relaxed);
            inner
                .counters
                .sample_eligible_total
                .fetch_add(batch.nodes.len() as u64, Ordering::Relaxed);
            if batch.fresh > 0 {
                inner
                    .counters
                    .frontier_popped_fresh
                    .fetch_add(batch.fresh as u64, Ordering::Relaxed);
            }
            if batch.revisit > 0 {
                inner
                    .counters
                    .frontier_popped_revisit
                    .fetch_add(batch.revisit as u64, Ordering::Relaxed);
            }
            if batch.ip_rotations > 0 {
                inner
                    .counters
                    .frontier_ip_rotations
                    .fetch_add(batch.ip_rotations as u64, Ordering::Relaxed);
            }
            for node in batch.nodes {
                let Ok(permit) = inner.sample_sem.clone().try_acquire_owned() else {
                    inner
                        .counters
                        .sample_sem_skipped
                        .fetch_add(1, Ordering::Relaxed);
                    break;
                };
                inner
                    .counters
                    .sample_dispatched_total
                    .fetch_add(1, Ordering::Relaxed);
                if let Some((trial, i)) = experiment {
                    trial.dispatch(i, node.addr.is_ipv6());
                }
                let inner = Arc::clone(&inner);
                tokio::spawn(async move {
                    let _permit = permit;
                    inner.observations.stages[SAMPLE_WORK]
                        .work(sample_infohashes_frontier(Arc::clone(&inner), node)).await;
                });
            }
        }
    }
    loop {
        if inner.is_paused() {
            if sleep_or_shutdown(Duration::from_millis(200), &shutdown).await {
                return;
            }
            continue;
        }
        if sleep_or_shutdown(Duration::from_secs(1), &shutdown).await {
            return;
        }
        let hash_len = inner.hash_queue_len();
        let meta_len = inner.metadata_queue_len();
        inner.record_queue_peaks(0, hash_len, meta_len);

        let (paused, transition) = inner.backpressure.evaluate(hash_len, meta_len);
        match transition {
            BackpressureTransition::Paused => {
                inner
                    .counters
                    .backpressure_pause
                    .fetch_add(1, Ordering::Relaxed);
            }
            BackpressureTransition::Resumed => {
                inner
                    .counters
                    .backpressure_resume
                    .fetch_add(1, Ordering::Relaxed);
            }
            BackpressureTransition::None => {}
        }
        if paused {
            inner
                .counters
                .backpressure_sample_ticks_paused
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }

        let wm = inner.backpressure.config();
        let soft_throttle = hash_len >= wm.hash_low || meta_len >= wm.metadata_low;
        let batch = if soft_throttle { 30 } else { 60 };
        let fallback_floor = if soft_throttle { 10 } else { 20 };
        let claimed_at = Instant::now();
        let claim = inner
            .ktable
            .claim_nodes_for_sample_info_hashes(batch, fallback_floor);
        inner.counters.sample_ticks.fetch_add(1, Ordering::Relaxed);
        inner
            .counters
            .sample_eligible_total
            .fetch_add(claim.eligible as u64, Ordering::Relaxed);
        inner
            .counters
            .sample_fallback_total
            .fetch_add(claim.fallback as u64, Ordering::Relaxed);
        for node in claim.nodes {
            let Ok(permit) = inner.sample_sem.clone().try_acquire_owned() else {
                inner
                    .counters
                    .sample_sem_skipped
                    .fetch_add(1, Ordering::Relaxed);
                break;
            };
            inner
                .counters
                .sample_dispatched_total
                .fetch_add(1, Ordering::Relaxed);
            let inner = Arc::clone(&inner);
            tokio::spawn(async move {
                let _permit = permit;
                inner.observations.stages[SAMPLE_WORK]
                    .work(sample_infohashes(Arc::clone(&inner), node, claimed_at)).await;
            });
        }
    }
}

async fn node_refresh_loop(inner: Arc<Inner>, shutdown: CancellationToken) {
    if inner.config.frontier_mode {
        return;
    }
    loop {
        if sleep_or_shutdown(Duration::from_secs(2), &shutdown).await {
            return;
        }
        if inner.ktable.node_count() > 4096 {
            let dropped = inner.ktable.evict_unproductive_nodes(32);
            if dropped > 0 {
                inner
                    .counters
                    .nodes_evicted
                    .fetch_add(dropped as u64, Ordering::Relaxed);
            }
        }
    }
}

async fn old_nodes_ping_loop(inner: Arc<Inner>, shutdown: CancellationToken) {
    loop {
        if inner.is_paused() {
            if sleep_or_shutdown(Duration::from_millis(200), &shutdown).await {
                return;
            }
            continue;
        }
        if sleep_or_shutdown(inner.config.get_oldest_nodes_interval, &shutdown).await {
            return;
        }
        let cutoff = SystemTime::now()
            .checked_sub(inner.config.old_peer_threshold)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let nodes = inner.ktable.get_oldest_nodes(cutoff, 64);
        for node in nodes {
            let Ok(permit) = inner.node_sem.clone().try_acquire_owned() else {
                inner
                    .counters
                    .node_sem_skipped
                    .fetch_add(1, Ordering::Relaxed);
                inner
                    .counters
                    .node_sem_skipped_old_ping
                    .fetch_add(1, Ordering::Relaxed);
                break;
            };
            let inner = Arc::clone(&inner);
            tokio::spawn(async move {
                let _permit = permit;
                ping_node(inner, node.id, node.addr).await;
            });
        }
    }
}

fn filter_discovered_nodes(inner: &Inner, nodes: &[DiscoveredNode]) -> Vec<DiscoveredNode> {
    let mut addrs = Vec::new();
    let mut node_by_addr = std::collections::HashMap::new();
    for node in nodes {
        if node.addr.port() == 0 {
            continue;
        }
        let ip = canonical_ip(node.addr.ip());
        if !inner.config.allow_ipv6 && matches!(ip, IpAddr::V6(_)) {
            continue;
        }
        if !is_public_ip(ip) {
            continue;
        }
        if node_by_addr.contains_key(&ip) {
            continue;
        }
        if inner.seen_nodes.test_and_add(ip) {
            continue;
        }
        node_by_addr.insert(ip, node.clone());
        addrs.push(ip);
    }
    if addrs.is_empty() {
        return Vec::new();
    }
    let unknown: HashSet<IpAddr> = inner
        .ktable
        .filter_known_addrs(&addrs)
        .into_iter()
        .collect();
    addrs
        .into_iter()
        .filter(|addr| unknown.contains(addr))
        .filter_map(|addr| node_by_addr.get(&addr).cloned())
        .collect()
}

fn spawn_discovered_nodes_loop(
    inner: Arc<Inner>,
    mut rx: mpsc::Receiver<DiscoveredNode>,
    shutdown: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => return,
                recv = rx.recv() => {
                    let Some(node) = recv else { return };
                    if !inner.ktable.would_accept(node.id) {
                        inner.counters.ktable_rejected.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    for node in filter_discovered_nodes(inner.as_ref(), &[node]) {
                        let Ok(permit) = inner.node_sem.clone().try_acquire_owned() else {
                            inner.counters.node_sem_skipped.fetch_add(1, Ordering::Relaxed);
                            inner
                                .counters
                                .node_sem_skipped_discovered
                                .fetch_add(1, Ordering::Relaxed);
                            break;
                        };
                        let inner = Arc::clone(&inner);
                        tokio::spawn(async move {
                            let _permit = permit;
                            ping_node(inner, node.id, node.addr).await;
                        });
                    }
                }
            }
        }
    })
}

async fn get_peers_request(inner: Arc<Inner>, req: HashRequest) {
    let Some(node_addr) = req.node else {
        if let Some(peer) = req.direct_peer {
            inner
                .send_metadata_request(MetadataRequest {
                    recovery: false,
                    info_hash: req.info_hash,
                    source_generation: req.source_generation,
                    node: None,
                    peers: vec![peer],
                    alt_nodes: Vec::new(),
                    retries: req.retries,
                })
                .await;
        }
        return;
    };
    let gp_family = if canonical_ip(node_addr.ip()).is_ipv6() { 1 } else { 0 };
    let gp_timeout = inner.adaptive_get_peers_timeout.timeout_for_family(gp_family == 1);
    if req.early_lookup {
        // One query to the recorded source. Never follow nodes, refresh metadata_seen,
        // or let a trial reply enroll the hash in a different experiment.
        let Some(probe) = &inner.counters.recovery else { return };
        if !probe.start_lookup(req.info_hash, inner.recovery_idle()) {
            return;
        }
        let response = observed_rpc(
            &inner.observations.stages[GET_PEERS_RPC], node_addr,
            inner.client.get_peers_with_timeout(node_addr, req.info_hash, gp_timeout),
        ).await;
        let peers = response.ok().map(|r| r.values.into_iter()
            .filter(|p| valid_peer_addr(*p, inner.config.allow_ipv6))
            .map(canonical_peer_addr)
            .filter(|p| !inner.failed_peers.contains(*p))
            .collect::<Vec<_>>());
        if let Some(peer) = probe.finish_lookup(req.info_hash, peers.as_deref()) {
            inner.queue_recovery(probe, req.info_hash, peer);
        }
        return;
    }
    if let Some(probe) = &inner.counters.recovery {
        probe.query(req.info_hash);
    }
    let gp_started = Instant::now();
    let gp_res = observed_rpc(
        &inner.observations.stages[GET_PEERS_RPC], node_addr,
        inner.client.get_peers_with_timeout(node_addr, req.info_hash, gp_timeout),
    ).await;
    if gp_res.is_ok() {
        inner.observations.get_peers_rtt.record(gp_family, gp_started.elapsed());
    }
    match gp_res {
        Ok(res) => {
            inner.counters.get_peers_ok.fetch_add(1, Ordering::Relaxed);
            if node_addr.is_ipv6() {
                inner
                    .counters
                    .v6_get_peers_ok
                    .fetch_add(1, Ordering::Relaxed);
            }
            if !inner.config.frontier_mode || inner.ktable.node_count() < FRONTIER_KTABLE_TARGET {
                inner
                    .ktable
                    .put_node(res.id, node_addr, &[NodeOption::Responded]);
            }
            let res_nodes = res.nodes;
            inner
                .send_discovered_nodes(
                    NodeSource::GetPeers,
                    res_nodes.clone().into_iter().map(|n| (n.id, n.addr)),
                )
                .await;
            let raw_values = res.values;
            let mut valid_count = 0usize;
            let mut dead_filtered = 0usize;
            let mut seen_peers = HashSet::with_capacity(raw_values.len());
            let mut values: Vec<SocketAddr> = Vec::with_capacity(raw_values.len());
            for raw_p in raw_values.iter().copied() {
                if !valid_peer_addr(raw_p, inner.config.allow_ipv6) {
                    continue;
                }
                valid_count += 1;
                let peer = canonical_peer_addr(raw_p);
                if !seen_peers.insert(peer) {
                    continue;
                }
                if inner.failed_peers.contains(peer) {
                    dead_filtered += 1;
                    continue;
                }
                values.push(peer);
            }
            if valid_count < raw_values.len() {
                inner
                    .counters
                    .values_filtered
                    .fetch_add((raw_values.len() - valid_count) as u64, Ordering::Relaxed);
            }
            if dead_filtered > 0 {
                inner
                    .counters
                    .get_peers_dead_peers_filtered
                    .fetch_add(dead_filtered as u64, Ordering::Relaxed);
            }
            if values.is_empty() {
                inner
                    .counters
                    .get_peers_empty
                    .fetch_add(1, Ordering::Relaxed);
                if req.depth < 1 {
                    let mut follow = 0usize;
                    for n in &res_nodes {
                        if follow >= 2 {
                            break;
                        }
                        let addr = n.addr;
                        if addr == node_addr || !valid_peer_addr(addr, inner.config.allow_ipv6) {
                            continue;
                        }
                        follow += 1;
                        inner.send_followup_hash(HashRequest {
                            early_lookup: false,
                            info_hash: req.info_hash,
                            source_generation: req.source_generation,
                            node: Some(addr),
                            direct_peer: None,
                            depth: req.depth + 1,
                            retries: req.retries,
                        });
                    }
                }
                return;
            }
            inner
                .counters
                .get_peers_with_values
                .fetch_add(1, Ordering::Relaxed);
            if req.depth == 0 {
                inner
                    .counters
                    .get_peers_with_values_depth0
                    .fetch_add(1, Ordering::Relaxed);
            } else {
                inner
                    .counters
                    .get_peers_with_values_depth1
                    .fetch_add(1, Ordering::Relaxed);
            }
            inner
                .counters
                .get_peers_values
                .fetch_add(values.len() as u64, Ordering::Relaxed);
            let v6_values = values.iter().filter(|p| p.is_ipv6()).count() as u64;
            if v6_values > 0 {
                inner
                    .counters
                    .v6_get_peers_values
                    .fetch_add(v6_values, Ordering::Relaxed);
            }
            let hash_peers: Vec<HashPeer> = values.iter().map(|p| HashPeer::new(*p)).collect();
            inner.ktable.put_hash(req.info_hash, &hash_peers);
            let should_send = if req.retries > 0 {
                true
            } else {
                let (seen, rotated) = inner
                    .metadata_seen
                    .test_and_add_with_rotation(req.info_hash);
                if rotated {
                    inner
                        .counters
                        .metadata_seen_rotations
                        .fetch_add(1, Ordering::Relaxed);
                }
                !seen
            };
            if !should_send {
                if let Some(merge) = &inner.counters.merge {
                    merge.offer(req.info_hash, &values);
                }
                if let Some(policy) = &inner.counters.adaptive {
                    policy.offer(req.info_hash, &values);
                }
                inner.on_blocked(req.info_hash, RecoveryEvent::BlockedValues, &values);
                inner
                    .counters
                    .metadata_duplicate_skipped
                    .fetch_add(1, Ordering::Relaxed);
                return;
            }
            if req.retries == 0 {
                if let Some(merge) = &inner.counters.merge {
                    merge.track(req.info_hash);
                }
                if let Some(policy) = &inner.counters.adaptive {
                    policy.track(req.info_hash);
                }
            }
            let alt_nodes: Vec<SocketAddr> = res_nodes
                .iter()
                .map(|n| n.addr)
                .filter(|a| *a != node_addr && valid_peer_addr(*a, inner.config.allow_ipv6))
                .take(4)
                .collect();
            inner
                .send_metadata_request(MetadataRequest {
                    recovery: false,
                    info_hash: req.info_hash,
                    source_generation: req.source_generation,
                    node: Some(node_addr),
                    peers: values,
                    alt_nodes,
                    retries: req.retries,
                })
                .await;
        }
        Err(err) => {
            inner
                .counters
                .get_peers_fail
                .fetch_add(1, Ordering::Relaxed);
            debug!(addr = %node_addr, error = %err, "get_peers failed");
            inner.ktable.drop_addr(node_addr.ip());
        }
    }
}

fn spawn_get_peers_workers(
    inner: Arc<Inner>,
    rx: mpsc::Receiver<HashRequest>,
    shutdown: CancellationToken,
) -> Vec<JoinHandle<()>> {
    let workers = (140 * inner.config.scaling_factor.max(1)).clamp(64, 1400);
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let inner = Arc::clone(&inner);
        let rx = Arc::clone(&rx);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let req = tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => return,
                    req = async {
                        let mut guard = rx.lock().await;
                        guard.recv().await
                    } => req,
                };
                let Some(req) = req else { return };
                inner.observations.stages[GET_PEERS_WORK]
                    .work(get_peers_request(Arc::clone(&inner), req)).await;
            }
        }));
    }
    handles
}

async fn fetch_metadata_request(
    inner: Arc<Inner>,
    req: MetadataRequest,
) -> (Option<(DiscoveredTorrent, SocketAddr)>, usize) {
    let mut seen = HashSet::new();
    let mut peers = Vec::new();
    for raw in req.peers {
        if !valid_peer_addr(raw, inner.config.allow_ipv6) {
            inner
                .counters
                .metadata_peers_filtered
                .fetch_add(1, Ordering::Relaxed);
            continue;
        }
        let peer = canonical_peer_addr(raw);
        if !seen.insert(peer) {
            continue;
        }
        if inner.failed_peers.contains(peer) {
            continue;
        }
        peers.push(peer);
    }
    if peers.is_empty() {
        inner
            .counters
            .metadata_no_peers
            .fetch_add(1, Ordering::Relaxed);
        return (None, 0);
    }

    let budget = inner.config.meta_info_timeout;
    let started = tokio::time::Instant::now();
    let info_hash = req.info_hash;
    let recovery = req.recovery;
    let total_candidates = peers.len();

    let plan = if inner.config.metadata_adaptive_race {
        let meta_cap = inner.metadata_tx.max_capacity().max(1);
        let hash_cap = inner.get_peers_tx.max_capacity().max(1);
        metadata_race_plan(
            inner.metadata_queue_len() as f64 / meta_cap as f64,
            inner.hash_queue_len() as f64 / hash_cap as f64,
        )
    } else {
        MetadataRacePlan {
            initial_parallel: 4,
            max_parallel: 4,
            hedge_delay: Duration::ZERO,
            max_peer_attempts: total_candidates,
            allow_retry: true,
        }
    };
    let capped_early = total_candidates > plan.max_peer_attempts;
    let planned_attempts = total_candidates.min(plan.max_peer_attempts);

    let mut set = tokio::task::JoinSet::new();
    let assignment = inner.counters.adaptive.as_ref().and_then(|policy| {
        let source = req.node.filter(|_| req.retries == 0 && !recovery)?;
        policy.assign(info_hash, source, planned_attempts)
    });
    let mut pool = (assignment == Some(true)).then(|| {
        Pool::new(info_hash, std::mem::take(&mut peers), planned_attempts, std::mem::take(&mut seen))
    });
    let mut merged = false;
    let race = async {
        let mut iter = peers.into_iter().take(plan.max_peer_attempts);
        let mut attempt_seq = 0usize;
        let mut spawn_next = |set: &mut tokio::task::JoinSet<(usize, SocketAddr, Result<_, _>)>,
                          iter: &mut std::iter::Take<std::vec::IntoIter<SocketAddr>>,
                          attempt_seq: &mut usize| -> bool {
            let next = match (&mut pool, &inner.counters.adaptive) {
                (Some(pool), Some(policy)) => pool.pick(policy, |p| !inner.failed_peers.contains(p)),
                _ => iter.next(),
            };
            if let Some(peer) = next {
                *attempt_seq += 1;
                let idx = *attempt_seq;
                let inner = Arc::clone(&inner);
                set.spawn(async move {
                    let guard = inner.observations.stages[PEER_ATTEMPT].begin(Some(peer));
                    let result = inner.requester.request_observed(info_hash, peer, recovery, || {
                        if let (Some(policy), Some(arm)) = (&inner.counters.adaptive, assignment) {
                            policy.connect(arm);
                        }
                        if let Some(probe) = &inner.counters.recovery {
                            probe.attempted(info_hash, peer);
                        }
                    }).await;
                    guard.finish(match &result {
                        Ok(_) => Outcome::Success,
                        Err(RequesterError::Timeout) => Outcome::Timeout,
                        Err(_) => Outcome::OtherFailure,
                    });
                    (idx, peer, result)
                });
                true
            } else {
                false
            }
        };
        for _ in 0..plan.initial_parallel {
            if !spawn_next(&mut set, &mut iter, &mut attempt_seq) {
                break;
            }
        }
        loop {
            if set.is_empty() {
                // Still under the original per-hash deadline. Never displace a primary
                // peer, enqueue another job, or exceed the adaptive attempt cap.
                if req.retries != 0 || req.node.is_none() || recovery {
                    return None;
                }
                let merge = inner.counters.merge.as_ref()?;
                let peer = merge.choose(info_hash, &seen, attempt_seq < plan.max_peer_attempts,
                    |p| !inner.failed_peers.contains(p))?;
                let Ok(_permit) = merge.slots.try_acquire() else {
                    merge.denied();
                    return None;
                };
                let at = Instant::now();
                let guard = inner.observations.stages[PEER_ATTEMPT].begin(Some(peer));
                let mut connected = false;
                let response = tokio::time::timeout(
                    budget.saturating_sub(started.elapsed()).min(Duration::from_secs(2)),
                    inner.requester.request_observed(info_hash, peer, true, || {
                        connected = true;
                        merge.connect();
                    }),
                ).await;
                merge.elapsed(at.elapsed());
                if !connected {
                    merge.denied();
                }
                let Ok(Ok(resp)) = response else {
                    guard.finish(Outcome::OtherFailure);
                    return None;
                };
                guard.finish(Outcome::Success);
                merged = true;
                return Some((peer, resp));
            }
            let can_hedge = !plan.hedge_delay.is_zero()
                && set.len() < plan.max_parallel
                && attempt_seq < planned_attempts;
            let joined = if can_hedge {
                tokio::select! {
                    res = set.join_next() => res,
                    _ = tokio::time::sleep(plan.hedge_delay) => {
                        spawn_next(&mut set, &mut iter, &mut attempt_seq);
                        continue;
                    }
                }
            } else {
                set.join_next().await
            };
            let Some(joined) = joined else {
                return None;
            };
            let Ok((attempt_idx, peer, result)) = joined else {
                continue;
            };
            match result {
                Ok(resp) => {
                    let bucket = attempt_idx.saturating_sub(1).min(7);
                    inner.observations.metadata_success_by_attempt[bucket]
                        .fetch_add(1, Ordering::Relaxed);
                    return Some((peer, resp));
                }
                Err(err) => {
                    match &err {
                        RequesterError::Timeout => {
                            inner.counters.peer_timeout.fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::Busy => {
                            inner.counters.peer_busy.fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::Io(_) => {
                            inner.counters.peer_io.fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::NoExtensionProtocol => {
                            inner
                                .counters
                                .peer_no_extension
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::InvalidHandshake | RequesterError::InfoHashMismatch => {
                            inner
                                .counters
                                .peer_handshake
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::PeerRejected => {
                            inner.counters.peer_rejected.fetch_add(1, Ordering::Relaxed);
                        }
                        RequesterError::Metadata(_)
                        | RequesterError::ExtensionHandshake(_)
                        | RequesterError::Metainfo(_) => {
                            inner
                                .counters
                                .peer_metadata_error
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {
                            inner
                                .counters
                                .peer_other_error
                                .fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    debug!(%peer, error = %err, "metadata fetch failed for peer");
                    if !matches!(err, RequesterError::Busy) {
                        if let (Some(policy), Some(_)) = (&inner.counters.adaptive, assignment) {
                            policy.label(peer, false);
                        }
                        inner.failed_peers.add(peer);
                    }
                    if set.len() < plan.max_parallel {
                        spawn_next(&mut set, &mut iter, &mut attempt_seq);
                    }
                }
            }
        }
    };

    let result = tokio::select! {
        biased;
        _ = inner.shutdown.cancelled() => None,
        result = tokio::time::timeout(budget, race) => Some(result),
    };
    set.shutdown().await;
    let Some(result) = result else {
        return (None, planned_attempts);
    };
    let (winning_peer, resp) = match result {
        Ok(Some(pair)) => pair,
        Ok(None) => {
            inner
                .counters
                .metadata_all_peers_failed
                .fetch_add(1, Ordering::Relaxed);
            if capped_early {
                inner
                    .counters
                    .metadata_early_stopped
                    .fetch_add(1, Ordering::Relaxed);
            }
            return (None, planned_attempts);
        }
        Err(_) => {
            inner
                .counters
                .metadata_budget_timeout
                .fetch_add(1, Ordering::Relaxed);
            return (None, planned_attempts);
        }
    };

    if let Err(err) = banning::check(&resp.info) {
        if let Some(probe) = &inner.counters.recovery {
            probe.ban(req.info_hash);
        }
        inner
            .counters
            .metadata_banned
            .fetch_add(1, Ordering::Relaxed);
        debug!(info_hash = %req.info_hash, error = %err, "banned metadata");
        return (None, planned_attempts);
    }

    if let (Some(policy), Some(_)) = (&inner.counters.adaptive, assignment) {
        policy.label(winning_peer, true);
        if let Some(pool) = &pool {
            pool.winner(policy, winning_peer);
        }
    }
    if merged {
        if let Some(merge) = &inner.counters.merge {
            merge.verified();
        }
    }
    if winning_peer.is_ipv6() {
        inner
            .counters
            .v6_metadata_success
            .fetch_add(1, Ordering::Relaxed);
    }

    let mut scrape = None;
    let elapsed = started.elapsed();
    if inner.config.enable_scrape && elapsed < budget {
        if let Some(node_addr) = req.node {
            if node_addr.port() > 0 {
                let remaining = (budget - elapsed).min(inner.config.scrape_timeout);
                if let Ok(scrape_res) = observed_rpc(
                    &inner.observations.stages[SCRAPE_RPC], node_addr,
                    rpc_with_outer_timeout(
                        remaining, inner.client.get_peers_scrape(node_addr, req.info_hash),
                    ),
                ).await
                {
                    scrape = Some(ScrapeStats {
                        seeders: scrape_res.bf_seeders.safe_approximated_size(),
                        leechers: scrape_res.bf_peers.safe_approximated_size(),
                    });
                }
            }
        }
    }

    (
        Some((
            DiscoveredTorrent {
                info_hash: req.info_hash,
                meta_info: resp.info,
                metadata_size: resp.metadata_size,
                node: req.node,
                scrape,
            },
            winning_peer,
        )),
        planned_attempts,
    )
}

fn spawn_metadata_workers(
    inner: Arc<Inner>,
    rx: mpsc::Receiver<MetadataRequest>,
    shutdown: CancellationToken,
) -> Vec<JoinHandle<()>> {
    let workers = (85 * inner.config.scaling_factor.max(1)).clamp(64, 850);
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let inner = Arc::clone(&inner);
        let rx = Arc::clone(&rx);
        let shutdown = shutdown.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let req = tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => return,
                    req = async {
                        let mut guard = rx.lock().await;
                        guard.recv().await
                    } => req,
                };
                let Some(req) = req else { return };
                if let Some(probe) = &inner.counters.recovery {
                    let admitted = if req.recovery {
                        let peer = req.peers[0];
                        probe.start_trial(req.info_hash, peer,
                            inner.recovery_idle() && !inner.failed_peers.contains(peer))
                    } else {
                        tokio::select! {
                            _ = shutdown.cancelled() => return,
                            admitted = probe.begin(req.info_hash) => admitted,
                        }
                    };
                    if !admitted {
                        continue;
                    }
                }
                let work = inner.observations.stages[METADATA_WORK].begin(None);
                let resolution = inner.observations.stages[METADATA_RESOLUTION].begin(req.node);
                let (result, peers_attempted) =
                    fetch_metadata_request(Arc::clone(&inner), req.clone()).await;
                if req.retries == 0 && req.node.is_some() {
                    if let Some(policy) = &inner.counters.adaptive {
                        policy.complete(req.info_hash, result.is_some());
                    }
                }
                if let Some(merge) = &inner.counters.merge {
                    merge.complete(req.info_hash, req.retries == 0 && req.node.is_some(), result.is_some());
                }
                if result.is_none() && shutdown.is_cancelled() {
                    return;
                }
                resolution.finish(if result.is_some() { Outcome::Success } else { Outcome::OtherFailure });
                inner.counters.metadata_processed.fetch_add(1, Ordering::Relaxed);
                if let Some(probe) = &inner.counters.recovery {
                    let event = if result.is_some() {
                        RecoveryEvent::Success
                    } else {
                        RecoveryEvent::Failed
                    };
                    probe.record(req.info_hash, event, req.node);
                }
                if let Some((torrent, winning_peer)) = result {
                    if let Some(origin_bucket) = inner.observations.sources.success(
                        req.info_hash, req.source_generation, req.node.is_none() && !req.recovery, req.retries > 0,
                        [
                            inner.counters.ignore_hashes_rotations.load(Ordering::Relaxed),
                            inner.counters.metadata_seen_rotations.load(Ordering::Relaxed),
                        ],
                        winning_peer,
                    ) {
                        inner.bandit.record_verified_bonus(origin_bucket);
                        if let Some(policy) = inner.family_model() {
                            policy.credited(origin_bucket);
                        }
                    }
                    inner.counters.metadata_success.fetch_add(1, Ordering::Relaxed);
                    if req.retries > 0 {
                        inner
                            .counters
                            .metadata_retry_success
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    if req.node.is_none() && !req.recovery {
                        inner
                            .counters
                            .inbound_direct_peer_success
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    let _ = inner.output_tx.send(torrent).await;
                } else {
                    inner
                        .counters
                        .metadata_failed
                        .fetch_add(1, Ordering::Relaxed);
                    // Bayesian retry gate: once >=4 distinct peers already failed, posterior
                    // availability is negligible (~1-2%), so only retry hashes with <=3 attempts.
                    if !req.recovery && req.retries < 1 && peers_attempted <= 3 {
                        let allow_retry = if inner.config.metadata_adaptive_race {
                            let meta_util = inner.metadata_queue_len() as f64
                                / inner.metadata_tx.max_capacity().max(1) as f64;
                            let hash_util = inner.hash_queue_len() as f64
                                / inner.get_peers_tx.max_capacity().max(1) as f64;
                            metadata_race_plan(meta_util, hash_util).allow_retry
                        } else {
                            true
                        };
                        if allow_retry {
                            if let Some(alt) = req
                                .alt_nodes
                                .iter()
                                .find(|a| Some(**a) != req.node)
                                .copied()
                            {
                                inner
                                    .counters
                                    .metadata_retries_sent
                                    .fetch_add(1, Ordering::Relaxed);
                                inner.send_followup_hash(HashRequest {
                                    early_lookup: false,
                                    info_hash: req.info_hash,
                                    source_generation: req.source_generation,
                                    node: Some(alt),
                                    direct_peer: None,
                                    depth: 1,
                                    retries: req.retries + 1,
                                });
                            }
                        }
                    }
                }
                work.finish(Outcome::Completed);
            }
        }));
    }
    handles
}

fn spawn_announce_loop(
    inner: Arc<Inner>,
    mut rx: mpsc::Receiver<AnnounceEvent>,
    shutdown: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => return,
                recv = rx.recv() => {
                    let Some(ev) = recv else { return };
                    if !valid_peer_addr(ev.peer, inner.config.allow_ipv6) {
                        continue;
                    }
                    let (_, ig_rot) = inner.ignore_hashes.test_and_add_with_rotation(ev.info_hash);
                    if ig_rot {
                        inner
                            .counters
                            .ignore_hashes_rotations
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    let (seen, rot) = inner.metadata_seen.test_and_add_with_rotation(ev.info_hash);
                    if rot {
                        inner
                            .counters
                            .metadata_seen_rotations
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    if seen {
                        let peer = canonical_peer_addr(ev.peer);
                        if !inner.config.recovery_trial || !inner.failed_peers.contains(peer) {
                            inner.on_blocked(ev.info_hash, RecoveryEvent::BlockedAnnounce, &[peer]);
                        }
                        inner
                            .counters
                            .metadata_duplicate_skipped
                            .fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    let req = MetadataRequest {
                        recovery: false,
                        info_hash: ev.info_hash,
                        source_generation: None,
                        node: None,
                        peers: vec![ev.peer],
                        alt_nodes: Vec::new(),
                        retries: 0,
                    };
                    let work = inner.observations.stages[ANNOUNCE_WORK].begin(None);
                    let enqueued = match inner.metadata_tx.try_send(req) {
                        Ok(()) => {
                            inner.record_metadata_queue_peak();
                            true
                        }
                        Err(mpsc::error::TrySendError::Full(req)) => {
                            match tokio::time::timeout(
                                ANNOUNCE_SEND_TIMEOUT,
                                inner.metadata_tx.send(req),
                            )
                            .await
                            {
                                Ok(Ok(())) => {
                                    inner.record_metadata_queue_peak();
                                    true
                                }
                                Ok(Err(_)) | Err(_) => false,
                            }
                        }
                        Err(mpsc::error::TrySendError::Closed(_)) => false,
                    };
                    work.finish(Outcome::Completed);
                    if enqueued {
                        inner
                            .counters
                            .inbound_direct_peer_enqueued
                            .fetch_add(1, Ordering::Relaxed);
                        if ev.peer.is_ipv6() {
                            inner
                                .counters
                                .inbound_direct_peer_v6_enqueued
                                .fetch_add(1, Ordering::Relaxed);
                        }
                    } else {
                        inner
                            .counters
                            .hash_queue_dropped
                            .fetch_add(1, Ordering::Relaxed);
                        inner
                            .counters
                            .hash_queue_new_dropped
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    })
}

fn spawn_inbound_get_peers_loop(
    inner: Arc<Inner>,
    mut rx: mpsc::Receiver<GetPeersQueryEvent>,
    shutdown: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => return,
                recv = rx.recv() => {
                    let Some(ev) = recv else { return };
                    if inner.is_paused() {
                        continue;
                    }
                    // Pure idle-capacity harvesting: only admit passive inbound get_peers
                    // when both downstream queues are below half of their low-water mark.
                    let wm = inner.backpressure.config();
                    if inner.hash_queue_len() >= (wm.hash_low / 2).max(1)
                        || inner.metadata_queue_len() >= (wm.metadata_low / 2).max(1)
                    {
                        continue;
                    }
                    let (ignored, ig_rot) = inner.ignore_hashes.test_and_add_with_rotation(ev.info_hash);
                    if ig_rot {
                        inner
                            .counters
                            .ignore_hashes_rotations
                            .fetch_add(1, Ordering::Relaxed);
                    }
                    if ignored {
                        continue;
                    }
                    inner
                        .counters
                        .inbound_get_peers_new
                        .fetch_add(1, Ordering::Relaxed);
                    let target_node = inner
                        .ktable
                        .get_closest_nodes(ev.info_hash)
                        .into_iter()
                        .find(|n| n.addr != ev.from && valid_peer_addr(n.addr, inner.config.allow_ipv6))
                        .map(|n| n.addr);
                    let Some(node_addr) = target_node else {
                        continue;
                    };
                    if inner
                        .get_peers_tx
                        .try_send(HashRequest {
                            early_lookup: false,
                            info_hash: ev.info_hash,
                            source_generation: None,
                            node: Some(node_addr),
                            direct_peer: None,
                            depth: 0,
                            retries: 0,
                        })
                        .is_ok()
                    {
                        inner.record_hash_queue_peak();
                        inner
                            .counters
                            .inbound_get_peers_enqueued
                            .fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::dht::server::ServerConfig;
    use crate::protocol::metainfo::requester::{
        new_peer_extension_bits, EXTENSION_ID_DHT, EXTENSION_ID_LTEP,
    };
    use sha1::{Digest, Sha1};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn test_crawler() -> (Crawler, mpsc::Receiver<DiscoveredTorrent>) {
        let mut config = CrawlerConfig::default();
        config.scaling_factor = 1;
        config.bootstrap_nodes = Vec::new();
        config.dht_server = ServerConfig {
            addr: "127.0.0.1:0".parse().unwrap(),
            query_workers: 2,
            query_queue_size: 16,
            query_timeout: Duration::from_secs(2),
            ..Default::default()
        };
        Crawler::bind(config).await.unwrap()
    }

    #[tokio::test]
    async fn filter_discovered_nodes_skips_invalid_seen_and_known() {
        let (crawler, _rx) = test_crawler().await;
        let inner = crawler.inner.as_ref();
        let addr1: SocketAddr = "8.8.8.1:6881".parse().unwrap();
        let addr2: SocketAddr = "8.8.8.2:6881".parse().unwrap();
        let known_id = Id::random();
        inner.ktable.put_node(known_id, addr2, &[]);

        let nodes = vec![
            DiscoveredNode {
                id: Id::random(),
                addr: "8.8.8.9:0".parse().unwrap(),
            },
            DiscoveredNode {
                id: Id::random(),
                addr: addr1,
            },
            DiscoveredNode {
                id: Id::random(),
                addr: addr1,
            },
            DiscoveredNode {
                id: Id::random(),
                addr: addr2,
            },
        ];
        let first = filter_discovered_nodes(inner, &nodes);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].addr, addr1);
        assert!(filter_discovered_nodes(inner, &nodes).is_empty());
    }

    #[tokio::test]
    async fn soft_pause_and_resume_complete_within_short_window() {
        let (crawler, _rx) = test_crawler().await;
        assert!(matches!(crawler.state(), CrawlerState::Running));
        assert!(matches!(crawler.pause(), CrawlerState::Pausing));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(matches!(crawler.state(), CrawlerState::Paused));
        assert!(matches!(crawler.resume(), CrawlerState::Resuming));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(matches!(crawler.state(), CrawlerState::Running));
    }

    #[tokio::test]
    async fn parent_shutdown_joins_active_peer_and_releases_udp() {
        let (crawler, _output) = test_crawler().await;
        let udp_addr = crawler.server().local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let handles = crawler.start(shutdown.clone());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        crawler
            .inner
            .metadata_tx
            .send(MetadataRequest {
                recovery: false,
                info_hash: Id::random(),
                source_generation: None,
                node: None,
                peers: vec![listener.local_addr().unwrap()],
                alt_nodes: Vec::new(),
                retries: 0,
            })
            .await
            .unwrap();
        let (mut peer, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut handshake = [0; 68];
        tokio::time::timeout(Duration::from_secs(2), peer.read_exact(&mut handshake))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(crawler.pause(), CrawlerState::Pausing);
        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(2), async {
            for handle in handles {
                handle.await.unwrap();
            }
            assert_eq!(peer.read(&mut [0]).await.unwrap(), 0);
        })
        .await
        .unwrap();

        let _rebound = tokio::net::UdpSocket::bind(udp_addr).await.unwrap();
        crawler.mark_stopped();
        assert_eq!(crawler.resume(), CrawlerState::Stopped);
        assert_eq!(crawler.stop(), CrawlerState::Stopped);
        assert!(crawler.lifecycle_times().stopped_at.is_some());
    }

    async fn fake_metadata_peer(info_hash: Id, metadata: Vec<u8>) -> (SocketAddr, JoinHandle<()>) {
        let peer_id = Id([0x42; 20]);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut hs = [0u8; 68];
            stream.read_exact(&mut hs).await.unwrap();
            let mut response = Vec::new();
            response.extend_from_slice(b"\x13BitTorrent protocol");
            response.extend_from_slice(&new_peer_extension_bits(&[
                EXTENSION_ID_DHT,
                EXTENSION_ID_LTEP,
            ]));
            response.extend_from_slice(&info_hash.0);
            response.extend_from_slice(&peer_id.0);
            stream.write_all(&response).await.unwrap();

            let mut len = [0u8; 4];
            stream.read_exact(&mut len).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
            stream.read_exact(&mut body).await.unwrap();

            let mut dict = std::collections::BTreeMap::new();
            let mut m = std::collections::BTreeMap::new();
            m.insert(
                std::borrow::Cow::Borrowed(b"ut_metadata".as_slice()),
                bendy::value::Value::Integer(1),
            );
            dict.insert(
                std::borrow::Cow::Borrowed(b"m".as_slice()),
                bendy::value::Value::Dict(m),
            );
            dict.insert(
                std::borrow::Cow::Borrowed(b"metadata_size".as_slice()),
                bendy::value::Value::Integer(metadata.len() as i64),
            );
            let mut enc = bendy::encoding::Encoder::new();
            enc.emit(&bendy::value::Value::Dict(dict)).unwrap();
            let payload = enc.get_output().unwrap();
            let mut frame = Vec::new();
            frame.extend_from_slice(&((2 + payload.len()) as u32).to_be_bytes());
            frame.push(EXTENSION_ID_LTEP);
            frame.push(0);
            frame.extend_from_slice(&payload);
            stream.write_all(&frame).await.unwrap();

            let n_pieces = metadata.len().div_ceil(16 * 1024);
            for _ in 0..n_pieces {
                let mut len = [0u8; 4];
                stream.read_exact(&mut len).await.unwrap();
                let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
                stream.read_exact(&mut body).await.unwrap();
            }
            for (piece, chunk) in metadata.chunks(16 * 1024).enumerate() {
                let mut dict = std::collections::BTreeMap::new();
                dict.insert(
                    std::borrow::Cow::Borrowed(b"msg_type".as_slice()),
                    bendy::value::Value::Integer(1),
                );
                dict.insert(
                    std::borrow::Cow::Borrowed(b"piece".as_slice()),
                    bendy::value::Value::Integer(piece as i64),
                );
                let mut enc = bendy::encoding::Encoder::new();
                enc.emit(&bendy::value::Value::Dict(dict)).unwrap();
                let header = enc.get_output().unwrap();
                let body_len = 2 + header.len() + chunk.len();
                let mut frame = Vec::new();
                frame.extend_from_slice(&(body_len as u32).to_be_bytes());
                frame.push(EXTENSION_ID_LTEP);
                frame.push(1);
                frame.extend_from_slice(&header);
                frame.extend_from_slice(chunk);
                stream.write_all(&frame).await.unwrap();
            }
        });

        (addr, peer)
    }

    #[tokio::test]
    async fn early_trial_queries_only_the_sample_source_and_queues_one_peer() {
        let mut config = CrawlerConfig::default();
        config.bootstrap_nodes.clear();
        config.scaling_factor = 1;
        config.early_recovery_trial = true;
        config.dht_server.addr = "127.0.0.1:0".parse().unwrap();
        let (crawler, _output) = Crawler::bind(config).await.unwrap();
        let inner = &crawler.inner;
        let probe = inner.counters.recovery.as_ref().unwrap();
        let old = "192.0.2.1:1".parse().unwrap();
        let fresh = "1.2.3.4:6881".parse().unwrap();
        let node = inner.server.local_addr().unwrap();
        let server = inner.start_server().unwrap();
        let mut lookups = crawler.get_peers_rx.lock().unwrap().take().unwrap();
        let mut metadata = crawler.metadata_rx.lock().unwrap().take().unwrap();
        let ids: Vec<_> = (0..100_000_u32)
            .map(|n| Id(Sha1::digest(n.to_le_bytes()).into()))
            .filter(|id| probe.seed_sampled_failure(*id, old))
            .take(2)
            .collect();
        assert_eq!(ids.len(), 2);
        crawler.set_recovery_budget(true);
        for id in ids {
            inner.ktable.put_hash(id, &[HashPeer::new(fresh)]);
            inner.on_ignored_sample(id, node);
            inner.on_ignored_sample(id, node);
            inner.on_blocked(id, RecoveryEvent::BlockedValues, &[fresh]);
        }
        assert!(metadata.is_empty());
        let req = lookups.try_recv().unwrap();
        assert!(req.early_lookup);
        assert_eq!(req.node, Some(node));
        let id = req.info_hash;
        get_peers_request(inner.clone(), req).await;
        let job = metadata.try_recv().unwrap();
        assert_eq!(job.info_hash, id);
        assert!(job.recovery && job.node.is_none() && job.alt_nodes.is_empty());
        assert_eq!(job.peers, vec![fresh]);
        assert!(lookups.is_empty() && metadata.is_empty());
        let stats = probe.snapshot().trial.unwrap();
        assert_eq!(stats.recovery_trial_lookups, 1);
        assert_eq!(stats.recovery_trial_lookup_untried, 1);
        inner.server.stop();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn recovery_trial_delivers_one_verified_result_without_direct_or_retry_credit() {
        let mut config = CrawlerConfig::default();
        config.bootstrap_nodes.clear();
        config.scaling_factor = 1;
        config.recovery_trial = true;
        config.dht_server.addr = "127.0.0.1:0".parse().unwrap();
        let (crawler, mut output) = Crawler::bind(config).await.unwrap();
        let inner = &crawler.inner;
        let probe = inner.counters.recovery.as_ref().unwrap();
        let old = "192.0.2.1:1".parse().unwrap();
        // Exercise the actual 1/1024 sampler and both possible pair orders.
        let pair: Vec<_> = (1..=100_000).filter_map(|n| {
            let info = format!("d6:lengthi12345e4:name12:{n:08}.bin12:piece lengthi16384e6:pieces20:01234567890123456789ee").into_bytes();
            let id = Id(Sha1::digest(&info).into());
            probe.seed_sampled_failure(id, old).then_some((id, info))
        }).take(2).collect();
        assert_eq!(pair.len(), 2);
        let mut peers = Vec::new();
        let mut expected = None;
        crawler.set_recovery_budget(true);
        for (id, info) in pair {
            let (addr, handle) = fake_metadata_peer(id, info).await;
            let before = inner.metadata_queue_len();
            inner.on_blocked(id, RecoveryEvent::BlockedValues, &[old, addr]);
            inner.on_blocked(id, RecoveryEvent::BlockedAnnounce, &[addr]);
            if inner.metadata_queue_len() > before {
                expected = Some(id);
            }
            peers.push(handle);
        }
        assert_eq!(inner.metadata_queue_len(), 1);
        let shutdown = CancellationToken::new();
        let rx = crawler.metadata_rx.lock().unwrap().take().unwrap();
        let workers = spawn_metadata_workers(inner.clone(), rx, shutdown.clone());
        let result = tokio::time::timeout(Duration::from_secs(3), output.recv())
            .await.expect("trial timeout").unwrap();
        assert_eq!(Some(result.info_hash), expected);
        assert!(!probe.begin(result.info_hash).await);
        let stats = inner.counters.snapshot();
        assert_eq!(stats.metadata_success, 1);
        assert_eq!(stats.inbound_direct_peer_success, 0);
        assert_eq!(stats.metadata_retry_success, 0);
        assert_eq!(stats.metadata_retries_sent, 0);
        let json = serde_json::to_value(stats).unwrap();
        assert_eq!(json["recovery_trial_control"], 1);
        assert_eq!(json["recovery_trial_treatment"], 1);
        assert_eq!(json["recovery_trial_tcp_starts"], 1);
        assert_eq!(json["recovery_trial_verified"], 1);
        assert_eq!(json["recovery_trial_treatment_followed"], 0);
        shutdown.cancel();
        for w in workers { w.await.unwrap(); }
        for p in peers { p.abort(); }
    }

    #[tokio::test]
    async fn fetch_metadata_request_fetches_from_fake_peer() {
        let (crawler, _rx) = test_crawler().await;
        let info_bytes = b"d6:lengthi12345e4:name8:test.bin12:piece lengthi16384e6:pieces20:01234567890123456789ee".to_vec();
        let mut hasher = Sha1::new();
        hasher.update(&info_bytes);
        let info_hash = Id(hasher.finalize().into());
        let (addr, peer) = fake_metadata_peer(info_hash, info_bytes).await;
        let ((res, winning_peer), attempted) = {
            let (out, attempted) = fetch_metadata_request(
                Arc::clone(&crawler.inner),
                MetadataRequest {
                    recovery: false,
                    info_hash,
                    source_generation: None,
                    node: None,
                    peers: vec![addr],
                    alt_nodes: Vec::new(),
                    retries: 0,
                },
            )
            .await;
            (out.unwrap(), attempted)
        };
        assert_eq!(attempted, 1);
        assert_eq!(winning_peer, addr);
        assert_eq!(res.info_hash, info_hash);
        assert_eq!(res.meta_info.name, "test.bin");
        assert_eq!(res.meta_info.total_length(), 12345);
        assert_eq!(res.node, None);
        peer.await.unwrap();
    }

    #[tokio::test]
    async fn inbound_ipv6_announce_peer_fetches_metadata_and_records_v6_counters() {
        let mut config = CrawlerConfig::default();
        config.scaling_factor = 1;
        config.allow_ipv6 = true;
        config.bootstrap_nodes = Vec::new();
        config.dht_server = ServerConfig {
            addr: "127.0.0.1:0".parse().unwrap(),
            enable_ipv6: true,
            query_workers: 2,
            query_queue_size: 16,
            query_timeout: Duration::from_secs(2),
        };
        let (crawler, mut output_rx) = Crawler::bind(config).await.unwrap();
        let Some(v6_dht_addr) = crawler.server().local_addr_v6() else {
            // Skip if host kernel has IPv6 disabled.
            return;
        };
        let shutdown = CancellationToken::new();
        let handles = crawler.start(shutdown.clone());

        let info_bytes = b"d6:lengthi12345e4:name8:test.bin12:piece lengthi16384e6:pieces20:01234567890123456789ee".to_vec();
        let mut hasher = Sha1::new();
        hasher.update(&info_bytes);
        let info_hash = Id(hasher.finalize().into());
        let peer_id = Id([0x55; 20]);

        let listener = TcpListener::bind("[::1]:0").await.unwrap();
        let peer_port = listener.local_addr().unwrap().port();
        let metadata = info_bytes.clone();
        let peer_task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut hs = [0u8; 68];
            stream.read_exact(&mut hs).await.unwrap();
            let mut response = Vec::new();
            response.extend_from_slice(b"\x13BitTorrent protocol");
            response.extend_from_slice(&new_peer_extension_bits(&[
                EXTENSION_ID_DHT,
                EXTENSION_ID_LTEP,
            ]));
            response.extend_from_slice(&info_hash.0);
            response.extend_from_slice(&peer_id.0);
            stream.write_all(&response).await.unwrap();

            let mut len = [0u8; 4];
            stream.read_exact(&mut len).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
            stream.read_exact(&mut body).await.unwrap();

            let mut dict = std::collections::BTreeMap::new();
            let mut m = std::collections::BTreeMap::new();
            m.insert(
                std::borrow::Cow::Borrowed(b"ut_metadata".as_slice()),
                bendy::value::Value::Integer(1),
            );
            dict.insert(
                std::borrow::Cow::Borrowed(b"m".as_slice()),
                bendy::value::Value::Dict(m),
            );
            dict.insert(
                std::borrow::Cow::Borrowed(b"metadata_size".as_slice()),
                bendy::value::Value::Integer(metadata.len() as i64),
            );
            let mut enc = bendy::encoding::Encoder::new();
            enc.emit(&bendy::value::Value::Dict(dict)).unwrap();
            let payload = enc.get_output().unwrap();
            let mut frame = Vec::new();
            frame.extend_from_slice(&((2 + payload.len()) as u32).to_be_bytes());
            frame.push(EXTENSION_ID_LTEP);
            frame.push(0);
            frame.extend_from_slice(&payload);
            stream.write_all(&frame).await.unwrap();

            let n_pieces = metadata.len().div_ceil(16 * 1024);
            for _ in 0..n_pieces {
                let mut len = [0u8; 4];
                stream.read_exact(&mut len).await.unwrap();
                let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
                stream.read_exact(&mut body).await.unwrap();
            }
            for (piece, chunk) in metadata.chunks(16 * 1024).enumerate() {
                let mut dict = std::collections::BTreeMap::new();
                dict.insert(
                    std::borrow::Cow::Borrowed(b"msg_type".as_slice()),
                    bendy::value::Value::Integer(1),
                );
                dict.insert(
                    std::borrow::Cow::Borrowed(b"piece".as_slice()),
                    bendy::value::Value::Integer(piece as i64),
                );
                let mut enc = bendy::encoding::Encoder::new();
                enc.emit(&bendy::value::Value::Dict(dict)).unwrap();
                let header = enc.get_output().unwrap();
                let body_len = 2 + header.len() + chunk.len();
                let mut frame = Vec::new();
                frame.extend_from_slice(&(body_len as u32).to_be_bytes());
                frame.push(EXTENSION_ID_LTEP);
                frame.push(1);
                frame.extend_from_slice(&header);
                frame.extend_from_slice(chunk);
                stream.write_all(&frame).await.unwrap();
            }
        });

        // Step 1: send get_peers over IPv6 UDP to obtain a valid announce token.
        let udp = tokio::net::UdpSocket::bind("[::1]:0").await.unwrap();
        let sender_id = Id::random();
        let gp = crate::protocol::dht::msg::Msg {
            q: Some(crate::protocol::dht::Q_GET_PEERS.to_string()),
            a: Some(crate::protocol::dht::msg::MsgArgs {
                id: sender_id,
                info_hash: Some(info_hash),
                ..Default::default()
            }),
            t: b"gp".to_vec(),
            y: crate::protocol::dht::Y_QUERY.to_string(),
            ..Default::default()
        };
        udp.send_to(&gp.encode().unwrap(), v6_dht_addr)
            .await
            .unwrap();
        let mut buf = [0u8; 4096];
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), udp.recv_from(&mut buf))
            .await
            .unwrap()
            .unwrap();
        let gp_res = crate::protocol::dht::msg::Msg::decode(&buf[..n]).unwrap();
        let token = gp_res.r.unwrap().token.unwrap();

        // Step 2: send announce_peer over IPv6 UDP pointing to our [::1] TCP peer.
        let ann = crate::protocol::dht::msg::Msg {
            q: Some(crate::protocol::dht::Q_ANNOUNCE_PEER.to_string()),
            a: Some(crate::protocol::dht::msg::MsgArgs {
                id: sender_id,
                info_hash: Some(info_hash),
                token,
                port: Some(peer_port as i64),
                implied_port: false,
                ..Default::default()
            }),
            t: b"an".to_vec(),
            y: crate::protocol::dht::Y_QUERY.to_string(),
            ..Default::default()
        };
        udp.send_to(&ann.encode().unwrap(), v6_dht_addr)
            .await
            .unwrap();
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), udp.recv_from(&mut buf))
            .await
            .unwrap()
            .unwrap();
        let ann_res = crate::protocol::dht::msg::Msg::decode(&buf[..n]).unwrap();
        assert_eq!(ann_res.y, crate::protocol::dht::Y_RESPONSE);

        // Step 3: verify the crawler automatically fetches metadata over IPv6 TCP and emits DiscoveredTorrent.
        let torrent = tokio::time::timeout(Duration::from_secs(3), output_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(torrent.info_hash, info_hash);
        assert_eq!(torrent.meta_info.name, "test.bin");
        assert_eq!(torrent.node, None);

        peer_task.await.unwrap();
        let stats = crawler.counters().snapshot();
        assert_eq!(stats.inbound_direct_peer_enqueued, 1);
        assert_eq!(stats.inbound_direct_peer_v6_enqueued, 1);
        assert_eq!(stats.inbound_direct_peer_success, 1);
        assert_eq!(stats.v6_metadata_success, 1);
        assert_eq!(
            crawler
                .server()
                .responder()
                .stats()
                .inbound_announce_peer_valid,
            1
        );

        shutdown.cancel();
        for h in handles {
            h.abort();
        }
    }

    #[test]
    fn watermark_backpressure_hysteresis_pauses_and_resumes() {
        let bp = WatermarkBackpressure::new(1000, 500);
        let cfg = bp.config();
        assert_eq!(cfg.hash_high, 600);
        assert_eq!(cfg.hash_low, 350);
        assert_eq!(cfg.metadata_high, 350);
        assert_eq!(cfg.metadata_low, 200);

        // Below high watermark -> not paused
        assert_eq!(bp.evaluate(599, 349), (false, BackpressureTransition::None));
        // Hit hash high watermark -> pause
        assert_eq!(bp.evaluate(600, 100), (true, BackpressureTransition::Paused));
        // Still above low watermark -> stay paused
        assert_eq!(bp.evaluate(400, 100), (true, BackpressureTransition::None));
        // Hash drops to low, but metadata still above metadata low -> stay paused
        assert_eq!(bp.evaluate(350, 201), (true, BackpressureTransition::None));
        // Both at or below low watermark -> resume
        assert_eq!(bp.evaluate(350, 200), (false, BackpressureTransition::Resumed));
        // Hit metadata high watermark -> pause
        assert_eq!(bp.evaluate(0, 350), (true, BackpressureTransition::Paused));
        // Drop both to 0 -> resume
        assert_eq!(bp.evaluate(0, 0), (false, BackpressureTransition::Resumed));
    }

    #[tokio::test]
    async fn scrape_outer_deadline_is_timeout_but_dropped_rpc_is_cancelled() {
        use std::future::{pending, Future};
        use std::task::{Context, Poll, Waker};
        let stage = Stage::default();
        let addr = "192.0.2.1:1".parse().unwrap();
        let result = observed_rpc(&stage, addr, rpc_with_outer_timeout(
            Duration::ZERO, pending::<Result<(), ClientError>>(),
        )).await;
        assert!(matches!(result, Err(ClientError::Timeout)));
        let mut future = Box::pin(observed_rpc(&stage, addr, rpc_with_outer_timeout(
            Duration::from_secs(60), pending::<Result<(), ClientError>>(),
        )));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(future.as_mut().poll(&mut context), Poll::Pending));
        drop(future);
        let counts = stage.snapshot().ipv4;
        assert_eq!(counts.timeout, 1);
        assert_eq!(counts.cancelled, 1);
        assert_eq!(counts.inflight, 0);
    }

    #[test]
    fn channel_occupancy_uses_actual_cap_and_includes_reservations() {
        let (tx, mut rx) = mpsc::channel(7);
        tx.try_send(1).unwrap();
        let permit = tx.try_reserve().unwrap();
        assert_eq!(channel_queue_json(&tx)["current"], 2);
        assert_eq!(channel_queue_json(&tx)["cap"], 7);
        drop(permit);
        assert_eq!(channel_queue_json(&tx)["current"], 1);
        assert_eq!(rx.try_recv().unwrap(), 1);
        assert_eq!(channel_queue_json(&tx)["current"], 0);
    }

    #[test]
    fn live_window_uses_stage_starts_and_real_queue_state() {
        let observations = LiveObservations::default();
        let snapshot = || CrawlerObservation {
            counters: CrawlerStats::default(),
            queues: serde_json::json!({
                "frontier": {"current": 3, "cap": 9},
                "revisit_queue": {"current": 2, "cap": 8},
                "hash_queue": {"current": 1, "cap": 16},
                "metadata_queue": {"current": 0, "cap": 12}
            }),
            stages: std::array::from_fn(|i| observations.stages[i].snapshot()),
            claim_wait: observations.claim_wait.snapshot(),
            sample_rtt: observations.sample_rtt.snapshot(),
            frontier_wait_by_class: observations.frontier_wait_by_class.snapshot(),
            sources: observations.sources.snapshot(false),
            nodes: observations.nodes.snapshot(),
            node_samples: observations.node_samples.snapshot(false),
            sample_new_by_family: [0; 2],
            sample_ignored_by_family: [0; 2],
            metadata_success_by_attempt: [0; 8],
            adaptive_sample_timeout_ms: (2000, 2000),
            adaptive_get_peers_timeout_ms: (2000, 2000),
            kanban_sample_target: 200,
            bandit_fresh_yield_per_sec: 6.0,
            paused: false,
            backpressure: true,
        };
        let mut previous = snapshot();
        previous.queues["frontier"]["current"] = serde_json::json!(2);
        previous.queues["revisit_queue"]["current"] = serde_json::json!(4);
        let active = observations.stages[GET_PEERS_RPC].begin(Some("192.0.2.1:1".parse().unwrap()));
        observations.frontier_wait_by_class.record(0, Duration::from_millis(17));
        let mut current = snapshot();
        current.counters.frontier_enqueued = 1;
        current.counters.frontier_popped_revisit = 2;
        let window = current.window(0.0, 30.0, &previous, 0, 0);
        assert_eq!(window.state["frontier"]["current"], 3);
        assert_eq!(window.state["frontier"]["current_at_start"], 2);
        assert_eq!(window.transitions["fresh_frontier"]["admitted"], 1);
        assert_eq!(window.transitions["fresh_frontier"]["popped"], 0);
        assert_eq!(window.constraints["queue_utilization_current"], serde_json::json!(3.0 / 9.0));
        assert_eq!(window.constraints["legacy_queue_utilization_capacity"], DEFAULT_FRONTIER_QUEUE_CAP);
        assert_eq!(window.state["latency"]["frontier_fresh_ready_to_sample_start"]["samples"], 1);
        assert_eq!(window.state["latency"]["frontier_revisit_ready_to_sample_start"]["samples"], 0);
        assert_eq!(window.state["revisit_queue"]["current"], 2);
        assert_eq!(window.state["revisit_queue"]["current_at_start"], 4);
        assert_eq!(window.transitions["revisit_heap"]["scheduled"], 0);
        assert_eq!(window.transitions["revisit_heap"]["popped"], 2);
        assert!(window.state["revisit_queue"]["peak"].is_null());
        assert!(window.state["revisit_queue"]["ready_current"].is_null());
        assert_eq!(window.state["inflight"]["get_peers_rpc"], 1);
        assert_eq!(window.actions["get_peers_dispatched"], 1);
        assert_eq!(window.state["latency"]["frontier_ready_to_sample_start"]["samples"], 1);
        assert_eq!(window.state["latency"]["frontier_ready_to_sample_start"]["p95_ms"], 24);
        assert!(window.transitions["address_family"]["v4_metadata_success"].is_null());
        assert!(window.constraints["peer_timeout_rate"].is_null());
        active.finish(Outcome::Timeout);
        let later = snapshot().window(30.0, 60.0, &previous, 0, 0);
        assert_eq!(later.state["inflight"]["get_peers_rpc"], 0);
        assert_eq!(later.transitions["get_peers"]["timeout"], 1);
    }

    #[test]
    fn frontier_window_keeps_legacy_counts_and_splits_queue_movements() {
        let previous = CrawlerStats {
            frontier_enqueued: 10,
            frontier_popped_fresh: 7,
            frontier_dropped_full: 2,
            frontier_dropped_full_fresh: 2,
            frontier_deduped: 3,
            frontier_revisit_scheduled: 9,
            frontier_popped_revisit: 5,
            frontier_dropped_full_revisit: 1,
            ..Default::default()
        };
        let current = CrawlerStats {
            frontier_enqueued: 14,
            frontier_popped_fresh: 9,
            frontier_dropped_full: 5,
            frontier_dropped_full_fresh: 5,
            frontier_deduped: 4,
            frontier_revisit_scheduled: 11,
            frontier_popped_revisit: 8,
            frontier_dropped_full_revisit: 6,
            ..previous.clone()
        };
        let window = observability_window(
            0.0, 30.0, &current, Some(&previous), Some(5), None, None,
            10, 10, 10, 0, 0, false,
        );
        let transitions = &window.transitions;
        assert_eq!(transitions["frontier"], serde_json::json!({
            "enqueue": 4, "pop": 5, "drop": 3, "dedupe": 1
        }));
        assert_eq!(transitions["fresh_frontier"], serde_json::json!({
            "admitted": 4, "popped": 2, "dropped_full": 3, "deduped": 1,
            "admission_attempts": null, "rejected_invalid_or_filtered": null
        }));
        assert_eq!(transitions["revisit_heap"], serde_json::json!({
            "scheduled": 2, "admitted": 2, "popped": 3,
            "dropped_full_or_disabled": 5, "schedule_attempts": 7,
            "dropped_full": null, "dropped_disabled": null
        }));
        assert_eq!(window.delta["frontier_dropped_full"], 3);
        assert_eq!(window.actions["frontier_revisit_enqueued"], 2);
        assert_eq!(window.state["frontier"]["current"], 5);
        assert!(window.state["frontier"]["current_at_start"].is_null());
        assert!(window.state["revisit_queue"]["current"].is_null());
    }

    #[test]
    fn split_frontier_window_distinguishes_missing_reset_and_zero_counts() {
        let previous = CrawlerStats {
            frontier_enqueued: 7,
            frontier_revisit_scheduled: 3,
            ..Default::default()
        };
        let current = CrawlerStats {
            frontier_enqueued: 1,
            frontier_revisit_scheduled: 2,
            ..previous.clone()
        };
        let window = |previous| observability_window(
            0.0, 30.0, &current, previous, None, None, None,
            10, 10, 10, 0, 0, false,
        );
        let missing = window(None);
        assert!(missing.transitions["fresh_frontier"]["popped"].is_null());
        assert!(missing.transitions["revisit_heap"]["schedule_attempts"].is_null());
        let reset = window(Some(&previous));
        assert!(reset.counter_reset);
        assert_eq!(reset.transitions["frontier"]["enqueue"], 0);
        assert_eq!(reset.delta["frontier_revisit_scheduled"], 0);
        assert!(reset.transitions["fresh_frontier"]["admitted"].is_null());
        assert!(reset.transitions["revisit_heap"]["scheduled"].is_null());
        assert!(reset.transitions["revisit_heap"]["schedule_attempts"].is_null());
        assert_eq!(reset.transitions["fresh_frontier"]["popped"], 0);
        assert_eq!(reset.transitions["revisit_heap"]["dropped_full_or_disabled"], 0);
    }

    #[test]
    fn recovery_is_opt_in_and_uses_the_existing_window_delta_map() {
        let disabled = CrawlerCounters::default().snapshot();
        let json = serde_json::to_value(&disabled).unwrap();
        assert!(!json.as_object().unwrap().keys().any(|k| k.starts_with("recovery")));
        let mut enabled = CrawlerStats {
            recovery: Some(RecoveryStats::default()),
            ..Default::default()
        };
        let before = enabled.clone();
        enabled.recovery.as_mut().unwrap().recovery_blocked = 2;
        let (total, delta, reset) = window_number_map(&enabled, Some(&before));
        assert!(!reset);
        assert_eq!(total["recovery_blocked"], 2);
        assert_eq!(delta["recovery_blocked"], 2);
    }

    #[test]
    fn observability_window_deltas_are_additive_and_reset_safe() {
        let mut a = CrawlerStats::default();
        a.sample_ok = 4;
        a.sample_dispatched_total = 5;
        let mut b = a.clone();
        b.sample_ok = 7;
        b.sample_dispatched_total = 8;
        let w = observability_window(0.0, 60.0, &b, Some(&a), Some(2), Some(0), Some(0), 10, 10, 10, 1, 1, false);
        assert_eq!(w.delta["sample_ok"], 3);
        assert!(!w.counter_reset);
        let mut reset = b.clone(); reset.sample_ok = 1;
        let wr = observability_window(60.0, 120.0, &reset, Some(&b), Some(0), Some(0), Some(0), 10, 10, 10, 1, 1, false);
        assert!(wr.counter_reset);
        assert_eq!(wr.delta["sample_ok"], 0);
    }

    #[test]
    fn observability_window_ratios_are_null_on_zero_denominator() {
        let w = observability_window(0.0, 1.0, &CrawlerStats::default(), None, Some(0), Some(0), Some(0), 1, 1, 1, 0, 0, false);
        assert!(w.reward["new_hashes_per_sample"].is_null());
        assert!(w.constraints["sample_timeout_rate"].is_null());
    }

    #[test]
    fn observability_ratios_are_zero_safe() {
        assert_eq!(bounded_ratio(1, 0), None);
        assert_eq!(bounded_ratio(2, 4), Some(0.5));
        assert_eq!(bounded_ratio(0, 0), None);
    }

    #[test]
    fn observability_ratio_definitions_match_counters() {
        let full = 3;
        let enqueued = 7;
        assert_eq!(bounded_ratio(full, full + enqueued), Some(0.3));
        let timeout = 2;
        let dispatched = 10;
        assert_eq!(bounded_ratio(timeout, dispatched), Some(0.2));
        let new = 4;
        let ignored = 6;
        assert_eq!(bounded_ratio(new, new + ignored), Some(0.4));
    }

    #[test]
    fn observability_ratios_have_bounds_and_reject_counter_inconsistency() {
        assert_eq!(bounded_ratio(0, 10), Some(0.0));
        assert_eq!(bounded_ratio(10, 10), Some(1.0));
        assert_eq!(bounded_ratio(11, 10), None);
        assert_eq!(bounded_ratio(1, 0), None);
    }
}
