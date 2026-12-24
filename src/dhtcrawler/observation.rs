//! Bounded live observations. Each stage and histogram has its own snapshot boundary.
use crate::dhtcrawler::bootstrap::canonical_ip;
use serde::Serialize;
use crate::protocol::id::Id;
use std::time::Instant;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

mod node_sample;
pub use node_sample::{NodeSamples, NodeSampleSnapshot};

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct StageCounts {
    pub inflight: u64,
    pub started: u64,
    pub completed: u64,
    pub success: u64,
    pub timeout: u64,
    pub other_failure: u64,
    pub cancelled: u64,
}

impl StageCounts {
    fn counter_reset(self, previous: Self) -> bool {
        self.started < previous.started || self.completed < previous.completed
            || self.success < previous.success || self.timeout < previous.timeout
            || self.other_failure < previous.other_failure || self.cancelled < previous.cancelled
    }

    fn delta(self, previous: Self) -> Self {
        Self {
            inflight: self.inflight,
            started: self.started.saturating_sub(previous.started),
            completed: self.completed.saturating_sub(previous.completed),
            success: self.success.saturating_sub(previous.success),
            timeout: self.timeout.saturating_sub(previous.timeout),
            other_failure: self.other_failure.saturating_sub(previous.other_failure),
            cancelled: self.cancelled.saturating_sub(previous.cancelled),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct StageSnapshot {
    pub ipv4: StageCounts,
    pub ipv6: StageCounts,
    pub unknown: StageCounts,
}

impl StageSnapshot {
    pub fn inflight(&self) -> u64 {
        self.ipv4.inflight + self.ipv6.inflight + self.unknown.inflight
    }

    pub fn delta(self, previous: Self) -> Self {
        Self {
            ipv4: self.ipv4.delta(previous.ipv4),
            ipv6: self.ipv6.delta(previous.ipv6),
            unknown: self.unknown.delta(previous.unknown),
        }
    }

    pub fn counter_reset(self, previous: Self) -> bool {
        self.ipv4.counter_reset(previous.ipv4)
            || self.ipv6.counter_reset(previous.ipv6)
            || self.unknown.counter_reset(previous.unknown)
    }

    pub fn started(&self) -> u64 {
        self.ipv4.started + self.ipv6.started + self.unknown.started
    }
}

#[derive(Clone, Copy)]
enum Family {
    V4,
    V6,
    Unknown,
}

impl Family {
    fn counts(self, snapshot: &mut StageSnapshot) -> &mut StageCounts {
        match self {
            Self::V4 => &mut snapshot.ipv4,
            Self::V6 => &mut snapshot.ipv6,
            Self::Unknown => &mut snapshot.unknown,
        }
    }
}

pub enum Outcome {
    Completed,
    Success,
    Timeout,
    OtherFailure,
    Cancelled,
}

#[derive(Default)]
pub struct Stage(Mutex<StageSnapshot>);

impl Stage {
    pub fn snapshot(&self) -> StageSnapshot {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self, addr: Option<SocketAddr>) -> StageGuard<'_> {
        let family = match addr.map(|addr| canonical_ip(addr.ip())) {
            Some(std::net::IpAddr::V4(_)) => Family::V4,
            Some(std::net::IpAddr::V6(_)) => Family::V6,
            None => Family::Unknown,
        };
        let mut snapshot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let counts = family.counts(&mut snapshot);
        counts.started += 1;
        counts.inflight += 1;
        StageGuard { stage: self, family, outcome: Outcome::Cancelled }
    }

    // The guard lives across the await, including when the enclosing future is dropped.
    pub async fn work<T>(&self, future: impl std::future::Future<Output = T>) -> T {
        let guard = self.begin(None);
        let result = future.await;
        guard.finish(Outcome::Completed);
        result
    }
}

pub struct StageGuard<'a> {
    stage: &'a Stage,
    family: Family,
    outcome: Outcome,
}

impl StageGuard<'_> {
    pub fn finish(mut self, outcome: Outcome) {
        self.outcome = outcome;
    }
}

impl Drop for StageGuard<'_> {
    fn drop(&mut self) {
        let mut snapshot = self.stage.0.lock().unwrap_or_else(|e| e.into_inner());
        let counts = self.family.counts(&mut snapshot);
        counts.inflight -= 1;
        match self.outcome {
            Outcome::Completed => counts.completed += 1,
            Outcome::Success => {
                counts.completed += 1;
                counts.success += 1;
            }
            Outcome::Timeout => {
                counts.completed += 1;
                counts.timeout += 1;
            }
            Outcome::OtherFailure => {
                counts.completed += 1;
                counts.other_failure += 1;
            }
            Outcome::Cancelled => counts.cancelled += 1,
        }
    }
}

// Millisecond bucket upper bounds. The final bucket is open-ended.
pub const BOUNDS_MS: [u64; 34] = [
    1, 2, 4, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768,
    1024, 1536, 2048, 3072, 4096, 6144, 8192, 12288, 16384, 32768, 65536,
    131072, 262144, 524288, 1048576, 2097152, 4194304,
];
pub const BUCKETS: usize = BOUNDS_MS.len() + 1;

#[derive(Clone, Copy, Debug)]
pub struct HistogramSnapshot([u64; BUCKETS], u64);

impl Default for HistogramSnapshot {
    fn default() -> Self {
        Self([0; BUCKETS], 0)
    }
}

#[derive(Default)]
pub struct LatencyHistogram(Mutex<HistogramSnapshot>);

#[derive(Debug, Serialize)]
pub struct LatencySummary {
    pub samples: u64,
    pub p50_ms: Option<u64>,
    pub p95_ms: Option<u64>,
    pub overflow_samples: u64,
    pub counter_reset: bool,
    pub bucket_upper_bounds_ms: Vec<u64>,
    pub bucket_counts: Vec<u64>,
    pub sum_micros: Option<u64>,
}

impl LatencyHistogram {
    pub fn record(&self, elapsed: Duration) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).record(elapsed);
    }

    pub fn snapshot(&self) -> HistogramSnapshot {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl HistogramSnapshot {
    pub fn counter_reset(&self, previous: &Self) -> bool {
        self.1 < previous.1 || self.0.iter().zip(previous.0).any(|(now, old)| *now < old)
    }

    /// Per-bucket delta counts if no counter reset occurred.
    pub fn bucket_deltas(&self, previous: &Self) -> Option<[u64; BUCKETS]> {
        if self.counter_reset(previous) {
            return None;
        }
        Some(std::array::from_fn(|i| self.0[i].saturating_sub(previous.0[i])))
    }

    fn record(&mut self, elapsed: Duration) {
        let index = BOUNDS_MS.partition_point(|&ms| Duration::from_millis(ms) < elapsed);
        self.0[index] += 1;
        self.1 = self.1.saturating_add(elapsed.as_micros().min(u64::MAX as u128) as u64);
    }

    pub fn summary(&self, previous: &Self) -> LatencySummary {
        let mut counts = [0; BUCKETS];
        let mut reset = self.1 < previous.1;
        for (i, count) in counts.iter_mut().enumerate() {
            reset |= self.0[i] < previous.0[i];
            *count = self.0[i].saturating_sub(previous.0[i]);
        }
        let samples: u64 = counts.iter().sum();
        let quantile = |percent: u64| {
            if samples == 0 || reset {
                return None;
            }
            let rank = (samples as u128 * percent as u128).div_ceil(100);
            let mut cumulative = 0u128;
            for (i, count) in counts.iter().enumerate() {
                cumulative += *count as u128;
                if cumulative >= rank {
                    return BOUNDS_MS.get(i).copied();
                }
            }
            None
        };
        LatencySummary {
            samples,
            p50_ms: quantile(50),
            p95_ms: quantile(95),
            overflow_samples: counts[BUCKETS - 1],
            counter_reset: reset,
            bucket_upper_bounds_ms: BOUNDS_MS.to_vec(),
            bucket_counts: counts.to_vec(),
            sum_micros: if samples == 0 || reset { None } else { Some(self.1 - previous.1) },
        }
    }
}

// Fixed hash buckets avoid retaining node IDs, addresses or an unbounded node map.
pub const NODE_BUCKETS: usize = 32;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct NodeBucketSnapshot {
    pub dispatched: u64,
    pub success: u64,
    pub timeout: u64,
    pub other_failure: u64,
    pub new_hashes: u64,
    pub interval_present: u64,
    pub interval_missing: u64,
    pub interval_nonpositive: u64,
    pub last_interval_secs: Option<i64>,
    pub last_present_interval_secs: Option<i64>,
    #[serde(skip)]
    pub rtt: HistogramSnapshot,
    /// Negative, zero, (0,60], (60,300], (300,900], (900,3600], >3600.
    pub interval_buckets: [u64; 7],
}

impl NodeBucketSnapshot {
    fn record_success(&mut self, interval: Option<i64>, elapsed: Duration) {
        self.success += 1;
        self.rtt.record(elapsed);
        self.last_interval_secs = interval;
        match interval {
            Some(interval) => {
                self.interval_present += 1;
                let index = [-1, 0, 60, 300, 900, 3600].partition_point(|&bound| bound < interval);
                self.interval_buckets[index] += 1;
                self.last_present_interval_secs = Some(interval);
                if interval <= 0 {
                    self.interval_nonpositive += 1;
                }
            }
            None => self.interval_missing += 1,
        }
    }

    pub fn counter_reset(self, previous: Self) -> bool {
        self.dispatched < previous.dispatched || self.success < previous.success
            || self.timeout < previous.timeout || self.other_failure < previous.other_failure
            || self.new_hashes < previous.new_hashes || self.interval_present < previous.interval_present
            || self.interval_missing < previous.interval_missing
            || self.interval_nonpositive < previous.interval_nonpositive
            || self.interval_buckets.iter().zip(previous.interval_buckets).any(|(now, old)| *now < old)
            || self.rtt.counter_reset(&previous.rtt)
    }

    pub fn delta(self, previous: Self) -> Self {
        let success = self.success.saturating_sub(previous.success);
        let interval_present = self.interval_present.saturating_sub(previous.interval_present);
        Self {
            dispatched: self.dispatched.saturating_sub(previous.dispatched),
            success,
            timeout: self.timeout.saturating_sub(previous.timeout),
            other_failure: self.other_failure.saturating_sub(previous.other_failure),
            new_hashes: self.new_hashes.saturating_sub(previous.new_hashes),
            interval_present,
            interval_missing: self.interval_missing.saturating_sub(previous.interval_missing),
            interval_nonpositive: self.interval_nonpositive.saturating_sub(previous.interval_nonpositive),
            last_interval_secs: if success > 0 { self.last_interval_secs } else { None },
            last_present_interval_secs: if interval_present > 0 { self.last_present_interval_secs } else { None },
            rtt: HistogramSnapshot::default(),
            interval_buckets: std::array::from_fn(|i| self.interval_buckets[i].saturating_sub(previous.interval_buckets[i])),
        }
    }
}

#[derive(Default)]
pub struct NodeBucket {
    counts: Mutex<NodeBucketSnapshot>,
    new_hashes: std::sync::atomic::AtomicU64,
}

impl NodeBucket {
    pub fn dispatched(&self) {
        self.counts.lock().unwrap_or_else(|e| e.into_inner()).dispatched += 1;
    }

    pub fn response(&self, result: &Result<crate::protocol::dht::client::SampleInfoHashesResult, crate::protocol::dht::server::ClientError>, elapsed: Duration) {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(response) => {
                counts.record_success(response.interval_raw, elapsed);
            }
            Err(crate::protocol::dht::server::ClientError::Timeout) => counts.timeout += 1,
            Err(_) => counts.other_failure += 1,
        }
    }

    pub fn new_hash(&self) {
        self.new_hashes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> NodeBucketSnapshot {
        let mut counts = *self.counts.lock().unwrap_or_else(|e| e.into_inner());
        counts.new_hashes = self.new_hashes.load(std::sync::atomic::Ordering::Relaxed);
        counts
    }
}

#[derive(Default)]
pub struct NodeObservations {
    hash: std::collections::hash_map::RandomState,
    buckets: [NodeBucket; NODE_BUCKETS],
}

impl NodeObservations {
    pub fn bucket(&self, id: crate::protocol::id::Id, addr: SocketAddr) -> &NodeBucket {
        use std::hash::BuildHasher;
        let key = (id, crate::protocol::dht::server::canonical_socket_addr(addr));
        let index = self.hash.hash_one(key) as usize % NODE_BUCKETS;
        &self.buckets[index]
    }

    pub fn snapshot(&self) -> [NodeBucketSnapshot; NODE_BUCKETS] {
        std::array::from_fn(|i| self.buckets[i].snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_guard_accounts_for_completion_and_drop() {
        let stage = Stage::default();
        let guard = stage.begin(Some("192.0.2.1:1".parse().unwrap()));
        assert_eq!(stage.snapshot().ipv4.inflight, 1);
        guard.finish(Outcome::Success);
        let cancelled = stage.begin(Some("[::ffff:192.0.2.1]:1".parse().unwrap()));
        drop(cancelled);
        let counts = stage.snapshot().ipv4;
        assert_eq!(counts.inflight, 0);
        assert_eq!(counts.started, 2);
        assert_eq!(counts.completed, 1);
        assert_eq!(counts.success, 1);
        assert_eq!(counts.cancelled, 1);
    }

    #[test]
    fn dropping_polled_work_future_clears_inflight() {
        use std::future::Future;
        use std::task::{Context, Poll, Waker};
        let stage = Stage::default();
        let mut future = Box::pin(stage.work(std::future::pending::<()>()));
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(future.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(stage.snapshot().unknown.inflight, 1);
        drop(future);
        assert_eq!(stage.snapshot().unknown.inflight, 0);
        assert_eq!(stage.snapshot().unknown.cancelled, 1);
    }

    #[test]
    fn node_bucket_keeps_missing_and_explicit_interval_distinct() {
        use crate::protocol::dht::client::SampleInfoHashesResult;
        use crate::protocol::id::Id;
        let observations = NodeObservations::default();
        let bucket = observations.bucket(Id([1; 20]), "192.0.2.1:1".parse().unwrap());
        let before = bucket.snapshot();
        for interval in [Some(0), Some(300), None] {
            bucket.dispatched();
            bucket.response(&Ok(SampleInfoHashesResult {
                id: Id([1; 20]),
                samples: vec![],
                nodes: vec![],
                num: 0,
                interval: interval.unwrap_or(0),
                interval_raw: interval,
            }), Duration::from_millis(10));
            bucket.new_hash();
        }
        let delta = bucket.snapshot().delta(before);
        assert_eq!(delta.dispatched, 3);
        assert_eq!(delta.success, 3);
        assert_eq!(delta.interval_present, 2);
        assert_eq!(delta.interval_nonpositive, 1);
        assert_eq!(delta.interval_missing, 1);
        assert_eq!(delta.interval_buckets, [0, 1, 0, 1, 0, 0, 0]);
        assert_eq!(bucket.snapshot().rtt.summary(&before.rtt).sum_micros, Some(30_000));
        assert_eq!(delta.last_interval_secs, None);
        assert_eq!(delta.last_present_interval_secs, Some(300));
        assert_eq!(delta.new_hashes, 3);
        assert_eq!(observations.snapshot().len(), NODE_BUCKETS);
    }

    #[test]
    fn stage_families_conserve_starts_across_windows() {
        let stage = Stage::default();
        let v4 = stage.begin(Some("192.0.2.1:1".parse().unwrap()));
        let v6 = stage.begin(Some("[2001:db8::1]:1".parse().unwrap()));
        let unknown = stage.begin(None);
        let before = stage.snapshot();
        v4.finish(Outcome::Success);
        v6.finish(Outcome::Timeout);
        drop(unknown);
        let after = stage.snapshot();
        for counts in [after.ipv4, after.ipv6, after.unknown] {
            assert_eq!(counts.started, counts.completed + counts.cancelled + counts.inflight);
        }
        let delta = after.delta(before);
        assert_eq!(delta.started(), 0);
        assert_eq!(delta.ipv4.success, 1);
        assert_eq!(delta.ipv6.timeout, 1);
        assert_eq!(delta.unknown.cancelled, 1);
    }

    #[test]
    fn family_histograms_have_additive_window_deltas_and_reset_flags() {
        let histograms = FamilyHistograms::default();
        histograms.record(0, Duration::from_millis(200));
        let before = histograms.snapshot();
        histograms.record(0, Duration::from_millis(9));
        histograms.record(1, Duration::from_millis(50));
        let after = histograms.snapshot();
        assert_eq!(after[0].summary(&before[0]).p50_ms, Some(12));
        assert_eq!(after[1].summary(&before[1]).p95_ms, Some(64));
        let combined = HistogramSnapshot::combined_summary(after, before);
        assert_eq!(combined.samples, 2);
        assert_eq!(combined.sum_micros, Some(59_000));
        assert_eq!(combined.bucket_counts.iter().sum::<u64>(), 2);
        let empty = HistogramSnapshot::combined_summary(after, after);
        assert_eq!(empty.samples, 0);
        assert_eq!(empty.sum_micros, None);
        let reset = HistogramSnapshot::combined_summary([HistogramSnapshot::default(), after[1]], after);
        assert!(reset.counter_reset);
        assert_eq!(reset.p95_ms, None);
    }

    #[test]
    fn source_cache_disambiguates_and_rejects_evicted_generations() {
        let sources = SourceObservations::new(1);
        let first = Id([1; 20]);
        let second = Id([2; 20]);
        sources.snapshot(true);
        let generation = sources.sample(first, 0, [0, 0]);
        assert_eq!(sources.sample(first, 1, [0, 0]), generation);
        sources.snapshot(false); // HTTP readers do not advance the boundary.
        sources.snapshot(true);
        let peer_v4 = "[::ffff:192.0.2.1]:1".parse().unwrap();
        let peer_v6 = "[2001:db8::1]:1".parse().unwrap();
        sources.success(first, Some(generation), false, false, [1, 1], peer_v4);
        sources.success(first, Some(generation), false, true, [1, 1], peer_v6);
        let other_generation = sources.sample(second, 1, [1, 0]);
        sources.success(second, Some(other_generation), false, false, [1, 1], peer_v4);
        let replacement = sources.sample(first, 0, [1, 0]);
        assert_ne!(replacement, generation);
        sources.success(first, Some(generation), false, false, [1, 1], peer_v6);
        sources.success(first, Some(replacement), false, false, [1, 1], peer_v6);
        sources.success(first, None, true, false, [1, 1], peer_v4);
        let (counts, age, _) = sources.snapshot(false);
        assert_eq!(counts.first_touch_ipv4, 1);
        assert_eq!(counts.first_touch_ipv6, 1);
        assert_eq!(counts.ambiguous, 2);
        assert_eq!(counts.unknown, 2);
        assert_eq!(counts.unknown, counts.unknown_direct + counts.unknown_cache_miss);
        assert_eq!(counts.first_touch_ipv4 + counts.first_touch_ipv6 + counts.ambiguous + counts.unknown, 6);
        assert_eq!(counts.winning_peer_success, [3, 3]);
        assert_eq!(counts.winning_peer_success.iter().sum::<u64>(), counts.total_successes());
        assert_eq!(counts.evictions, 2);
        assert_eq!(counts.cross_window_successes, 2);
        assert_eq!(counts.successes_after_ignore_rotation, 2);
        assert_eq!(counts.successes_after_metadata_seen_rotation, 4);
        assert_eq!(counts.repeated_successes, 1);
        assert_eq!(counts.retry_successes, 1);
        assert_eq!(age.summary(&HistogramSnapshot::default()).samples, 4);
    }

    #[test]
    fn histogram_window_quantiles_and_empty_window() {
        let histogram = LatencyHistogram::default();
        histogram.record(Duration::from_secs(1));
        let before = histogram.snapshot();
        for _ in 0..19 {
            histogram.record(Duration::from_millis(9));
        }
        histogram.record(Duration::from_millis(50));
        let after = histogram.snapshot();
        let summary = after.summary(&before);
        assert_eq!(summary.samples, 20);
        assert_eq!(summary.p50_ms, Some(12));
        assert_eq!(summary.p95_ms, Some(12));
        assert_eq!(after.summary(&after).p50_ms, None);
    }
}

// Bounded direct-mapped correlation, independent of the crawler's deduplication.
// A full hash and generation must match before attributing a successful request.
pub const SOURCE_SLOTS: usize = 65_536;

#[derive(Clone, Copy, Debug)]
struct SourceEntry {
    hash: Id,
    generation: u64,
    first_family: usize,
    origin_bucket: Option<u8>,
    families: u8,
    first_at: Instant,
    rotations: [u64; 2],
    window_epoch: u64,
    repeated: bool,
    resolved: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct SourceCounts {
    pub first_touch_ipv4: u64,
    pub first_touch_ipv6: u64,
    pub ambiguous: u64,
    pub unknown: u64,
    pub unknown_direct: u64,
    pub unknown_cache_miss: u64,
    pub evictions: u64,
    pub repeated_observations: u64,
    pub repeated_successes: u64,
    pub successes_with_repeated_sample: u64,
    pub cross_window_successes: u64,
    pub successes_after_ignore_rotation: u64,
    pub successes_after_metadata_seen_rotation: u64,
    pub retry_successes: u64,
    #[serde(skip)]
    pub winning_peer_success: [u64; 2],
}

impl SourceCounts {
    pub fn total_successes(self) -> u64 {
        self.first_touch_ipv4 + self.first_touch_ipv6 + self.ambiguous + self.unknown
    }

    pub fn counter_reset(self, old: Self) -> bool {
        self.first_touch_ipv4 < old.first_touch_ipv4 || self.first_touch_ipv6 < old.first_touch_ipv6
            || self.ambiguous < old.ambiguous || self.unknown < old.unknown
            || self.unknown_direct < old.unknown_direct || self.unknown_cache_miss < old.unknown_cache_miss
            || self.evictions < old.evictions || self.repeated_observations < old.repeated_observations
            || self.repeated_successes < old.repeated_successes
            || self.successes_with_repeated_sample < old.successes_with_repeated_sample
            || self.cross_window_successes < old.cross_window_successes
            || self.successes_after_ignore_rotation < old.successes_after_ignore_rotation
            || self.successes_after_metadata_seen_rotation < old.successes_after_metadata_seen_rotation
            || self.retry_successes < old.retry_successes
            || self.winning_peer_success.iter().zip(old.winning_peer_success).any(|(now, old)| *now < old)
    }

    pub fn delta(self, old: Self) -> Self {
        Self {
            first_touch_ipv4: self.first_touch_ipv4.saturating_sub(old.first_touch_ipv4),
            first_touch_ipv6: self.first_touch_ipv6.saturating_sub(old.first_touch_ipv6),
            ambiguous: self.ambiguous.saturating_sub(old.ambiguous),
            unknown: self.unknown.saturating_sub(old.unknown),
            unknown_direct: self.unknown_direct.saturating_sub(old.unknown_direct),
            unknown_cache_miss: self.unknown_cache_miss.saturating_sub(old.unknown_cache_miss),
            evictions: self.evictions.saturating_sub(old.evictions),
            repeated_observations: self.repeated_observations.saturating_sub(old.repeated_observations),
            repeated_successes: self.repeated_successes.saturating_sub(old.repeated_successes),
            successes_with_repeated_sample: self.successes_with_repeated_sample.saturating_sub(old.successes_with_repeated_sample),
            cross_window_successes: self.cross_window_successes.saturating_sub(old.cross_window_successes),
            successes_after_ignore_rotation: self.successes_after_ignore_rotation.saturating_sub(old.successes_after_ignore_rotation),
            successes_after_metadata_seen_rotation: self.successes_after_metadata_seen_rotation.saturating_sub(old.successes_after_metadata_seen_rotation),
            retry_successes: self.retry_successes.saturating_sub(old.retry_successes),
            winning_peer_success: std::array::from_fn(|i| self.winning_peer_success[i].saturating_sub(old.winning_peer_success[i])),
        }
    }
}

struct SourceTable {
    slots: Vec<Option<SourceEntry>>,
    generation: u64,
    counts: SourceCounts,
    window_epoch: u64,
    age: HistogramSnapshot,
}

pub struct SourceObservations {
    hash: std::collections::hash_map::RandomState,
    table: Mutex<SourceTable>,
}

impl Default for SourceObservations {
    fn default() -> Self {
        Self::new(SOURCE_SLOTS)
    }
}

impl SourceObservations {
    fn new(capacity: usize) -> Self {
        Self {
            hash: Default::default(),
            table: Mutex::new(SourceTable {
                slots: vec![None; capacity],
                generation: 0,
                counts: SourceCounts::default(),
                window_epoch: 0,
                age: HistogramSnapshot::default(),
            }),
        }
    }

    fn index(&self, hash: Id, capacity: usize) -> usize {
        use std::hash::BuildHasher;
        self.hash.hash_one(hash) as usize % capacity
    }

    // Observe every sample, including ignore-filter hits. Admission is still
    // decided entirely by the existing filter; only admitted work carries a token.
    pub fn sample(&self, hash: Id, family: usize, rotations: [u64; 2]) -> u64 {
        self.sample_with_bucket(hash, family, None, rotations)
    }

    pub fn sample_with_bucket(
        &self,
        hash: Id,
        family: usize,
        origin_bucket: Option<u8>,
        rotations: [u64; 2],
    ) -> u64 {
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        let index = self.index(hash, table.slots.len());
        if let Some(mut entry) = table.slots[index].filter(|entry| entry.hash == hash) {
            entry.families |= 1 << family;
            entry.repeated = true;
            table.slots[index] = Some(entry);
            table.counts.repeated_observations += 1;
            return entry.generation;
        }
        if table.slots[index].is_some() {
            table.counts.evictions += 1;
        }
        table.generation += 1;
        let generation = table.generation;
        let window_epoch = table.window_epoch;
        table.slots[index] = Some(SourceEntry {
            hash, generation, first_family: family, origin_bucket, families: 1 << family,
            first_at: Instant::now(), rotations, window_epoch, repeated: false, resolved: false,
        });
        generation
    }

    /// Records verified metadata success and returns the originating bandit context bucket
    /// on the first resolution (for delayed credit assignment).
    pub fn success(
        &self,
        hash: Id,
        generation: Option<u64>,
        direct: bool,
        retry: bool,
        rotations: [u64; 2],
        winning_peer: SocketAddr,
    ) -> Option<u8> {
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        let peer_family = canonical_ip(winning_peer.ip()).is_ipv6() as usize;
        table.counts.winning_peer_success[peer_family] += 1;
        if retry {
            table.counts.retry_successes += 1;
        }
        if direct {
            table.counts.unknown += 1;
            table.counts.unknown_direct += 1;
            return None;
        }
        let index = self.index(hash, table.slots.len());
        let Some(mut entry) = table.slots[index].filter(|entry| {
            entry.hash == hash && Some(entry.generation) == generation
        }) else {
            table.counts.unknown += 1;
            table.counts.unknown_cache_miss += 1;
            return None;
        };
        if entry.families == 3 {
            table.counts.ambiguous += 1;
        } else if entry.first_family == 0 {
            table.counts.first_touch_ipv4 += 1;
        } else {
            table.counts.first_touch_ipv6 += 1;
        }
        let first_resolution = !entry.resolved;
        if entry.resolved {
            table.counts.repeated_successes += 1;
        }
        if entry.repeated {
            table.counts.successes_with_repeated_sample += 1;
        }
        if table.window_epoch > 0 && entry.window_epoch < table.window_epoch {
            table.counts.cross_window_successes += 1;
        }
        if rotations[0] != entry.rotations[0] {
            table.counts.successes_after_ignore_rotation += 1;
        }
        if rotations[1] != entry.rotations[1] {
            table.counts.successes_after_metadata_seen_rotation += 1;
        }
        table.age.record(entry.first_at.elapsed());
        entry.resolved = true;
        table.slots[index] = Some(entry);
        first_resolution.then_some(entry.origin_bucket).flatten()
    }

    pub fn snapshot(&self, advance_window: bool) -> (SourceCounts, HistogramSnapshot, bool) {
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        if advance_window {
            table.window_epoch += 1;
        }
        (table.counts, table.age, table.window_epoch > 0)
    }
}

/// Snapshot both classes together so their sum and split share a boundary.
#[derive(Default)]
pub struct FamilyHistograms(Mutex<[HistogramSnapshot; 2]>);

impl FamilyHistograms {
    pub fn record(&self, class: usize, elapsed: Duration) {
        self.0.lock().unwrap_or_else(|e| e.into_inner())[class].record(elapsed);
    }

    pub fn snapshot(&self) -> [HistogramSnapshot; 2] {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl HistogramSnapshot {
    pub fn combined_summary(current: [Self; 2], previous: [Self; 2]) -> LatencySummary {
        let delta = |i: usize| Self(
            std::array::from_fn(|bucket| current[i].0[bucket].saturating_sub(previous[i].0[bucket])),
            current[i].1.saturating_sub(previous[i].1),
        );
        let first = delta(0);
        let second = delta(1);
        let combined = Self(
            std::array::from_fn(|i| first.0[i].saturating_add(second.0[i])),
            first.1.saturating_add(second.1),
        );
        let mut summary = combined.summary(&Self::default());
        if current[0].counter_reset(&previous[0]) || current[1].counter_reset(&previous[1]) {
            summary.counter_reset = true;
            summary.p50_ms = None;
            summary.p95_ms = None;
            summary.sum_micros = None;
        }
        summary
    }
}
