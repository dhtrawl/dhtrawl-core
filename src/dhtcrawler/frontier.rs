use crate::dhtcrawler::bootstrap::canonical_ip;
use crate::dhtcrawler::control::{context_bucket, BanditScheduler, NodeSource, CONTEXT_BUCKETS};
use crate::protocol::id::Id;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_FRONTIER_QUEUE_CAP: usize = 4_096;
pub const DEFAULT_FRONTIER_LIFO: bool = true;
pub const DEFAULT_REVISIT_HEAP_CAP: usize = 8_192;
pub const DEFAULT_VISITED_IP_CAP: usize = 4_000_000;
pub const DEFAULT_VISITED_IP_FP_RATE: f64 = 0.001;
pub const DEFAULT_VISITED_IP_ROTATION: Duration = Duration::from_secs(6 * 60 * 60);
/// Minimum age of the oldest queued fresh node before Ring-LIFO evicts it on overflow.
/// Keeps queue staleness bounded (~5s) while preserving O(1) fast-path drop under 35:1 overload.
pub const DEFAULT_RING_EVICT_MIN_AGE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontierNode {
    pub id: Id,
    pub addr: SocketAddr,
    pub is_revisit: bool,
    /// Fresh admission time or scheduled revisit eligibility time.
    pub ready_at: Instant,
    /// Low-dimensional context bucket `(source, family, 4-bit ID prefix)` for Bandit scheduling.
    pub context_bucket: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RevisitEntry {
    next_sample_at: Instant,
    id: Id,
    addr: SocketAddr,
    context_bucket: u8,
}

impl Ord for RevisitEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.next_sample_at
            .cmp(&other.next_sample_at)
            .then_with(|| self.id.0.cmp(&other.id.0))
    }
}

impl PartialOrd for RevisitEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct IpBloom {
    bits: Vec<u64>,
    num_bits: usize,
    k: u32,
}

impl IpBloom {
    fn new_with_estimates(n: usize, fp_rate: f64) -> Self {
        let n = n.max(1);
        let p = if fp_rate <= 0.0 || fp_rate >= 1.0 {
            DEFAULT_VISITED_IP_FP_RATE
        } else {
            fp_rate
        };
        let ln2 = std::f64::consts::LN_2;
        let m = ((-(n as f64) * p.ln()) / (ln2 * ln2)).ceil() as usize;
        let m = m.max(64);
        let k = ((m as f64 / n as f64) * ln2).round().max(1.0) as u32;
        Self {
            bits: vec![0u64; m.div_ceil(64)],
            num_bits: m,
            k,
        }
    }

    fn clear(&mut self) {
        self.bits.fill(0);
    }

    fn hashes(key: &[u8]) -> (u64, u64) {
        let mut h1: u64 = 0xcbf29ce484222325;
        for &b in key {
            h1 ^= b as u64;
            h1 = h1.wrapping_mul(0x100000001b3);
        }
        let mut h2: u64 = 0x84222325cbf29ce4;
        for &b in key.iter().rev() {
            h2 ^= b as u64;
            h2 = h2.wrapping_mul(0x100000001b3);
        }
        (h1, h2 | 1)
    }

    fn add(&mut self, key: &[u8]) {
        let (h1, h2) = Self::hashes(key);
        for i in 0..self.k as u64 {
            let index = (h1.wrapping_add(i.wrapping_mul(h2)) % self.num_bits as u64) as usize;
            self.bits[index / 64] |= 1u64 << (index % 64);
        }
    }

    fn contains(&self, key: &[u8]) -> bool {
        let (h1, h2) = Self::hashes(key);
        for i in 0..self.k as u64 {
            let index = (h1.wrapping_add(i.wrapping_mul(h2)) % self.num_bits as u64) as usize;
            if self.bits[index / 64] & (1u64 << (index % 64)) == 0 {
                return false;
            }
        }
        true
    }
}

struct RotatingIpFilter {
    current: IpBloom,
    previous: Option<IpBloom>,
    current_count: usize,
    max_entries: usize,
    fp_rate: f64,
    rotation_interval: Duration,
    rotated_at: Instant,
}

impl RotatingIpFilter {
    fn new(max_entries: usize, fp_rate: f64, rotation_interval: Duration, now: Instant) -> Self {
        Self {
            current: IpBloom::new_with_estimates(max_entries, fp_rate),
            previous: None,
            current_count: 0,
            max_entries: max_entries.max(1),
            fp_rate,
            rotation_interval,
            rotated_at: now,
        }
    }

    fn maybe_rotate(&mut self, now: Instant) -> bool {
        let time_due = !self.rotation_interval.is_zero()
            && now.duration_since(self.rotated_at) >= self.rotation_interval;
        if self.current_count < self.max_entries && !time_due {
            return false;
        }
        let next_current = match self.previous.take() {
            Some(mut reused) => {
                reused.clear();
                reused
            }
            None => IpBloom::new_with_estimates(self.max_entries, self.fp_rate),
        };
        let previous = std::mem::replace(&mut self.current, next_current);
        self.previous = Some(previous);
        self.current_count = 0;
        self.rotated_at = now;
        true
    }

    fn ip_bytes(ip: IpAddr) -> ([u8; 16], usize) {
        match canonical_ip(ip) {
            IpAddr::V4(v4) => {
                let mut buf = [0u8; 16];
                buf[..4].copy_from_slice(&v4.octets());
                (buf, 4)
            }
            IpAddr::V6(v6) => (v6.octets(), 16),
        }
    }

    fn contains(&mut self, ip: IpAddr, now: Instant) -> (bool, bool) {
        let rotated = self.maybe_rotate(now);
        let (buf, len) = Self::ip_bytes(ip);
        let key = &buf[..len];
        let in_current = self.current.contains(key);
        let in_previous = self
            .previous
            .as_ref()
            .map(|b| b.contains(key))
            .unwrap_or(false);
        (in_current || in_previous, rotated)
    }

    fn test_and_add(&mut self, ip: IpAddr, now: Instant) -> (bool, bool) {
        let rotated = self.maybe_rotate(now);
        let (buf, len) = Self::ip_bytes(ip);
        let key = &buf[..len];
        let in_current = self.current.contains(key);
        let in_previous = self
            .previous
            .as_ref()
            .map(|b| b.contains(key))
            .unwrap_or(false);
        if !in_current {
            self.current.add(key);
            self.current_count += 1;
        }
        (in_current || in_previous, rotated)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PushOutcome {
    pub enqueued: usize,
    pub deduped: usize,
    pub dropped_full: usize,
    /// Discovery only admits fresh nodes; revisit failures are counted at schedule_revisit.
    pub dropped_full_fresh: usize,
    pub dropped_full_revisit: usize,
    pub expired: usize,
    pub ip_rotations: usize,
}

#[derive(Clone, Debug, Default)]
pub struct PopBatch {
    pub nodes: Vec<FrontierNode>,
    pub fresh: usize,
    pub revisit: usize,
    pub ip_rotations: usize,
}

struct FrontierInner {
    queue: VecDeque<(Id, SocketAddr, Instant, u8)>,
    /// Stratified per-context-bucket Ring-LIFO queues used when `lifo && max_queue >= CONTEXT_BUCKETS`.
    stratified: bool,
    buckets: Vec<VecDeque<(Id, SocketAddr, Instant)>>,
    per_bucket_cap: usize,
    total_queued: usize,
    queued_ips: HashSet<IpAddr>,
    max_queue: usize,
    lifo: bool,
    revisit: BinaryHeap<Reverse<RevisitEntry>>,
    max_revisit: usize,
    visited_ips: RotatingIpFilter,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

pub struct SampleFrontier {
    inner: Mutex<FrontierInner>,
}

impl SampleFrontier {
    pub fn new_default() -> Self {
        Self::new_with_order(
            DEFAULT_FRONTIER_QUEUE_CAP,
            DEFAULT_FRONTIER_LIFO,
            DEFAULT_REVISIT_HEAP_CAP,
            DEFAULT_VISITED_IP_CAP,
            DEFAULT_VISITED_IP_FP_RATE,
            DEFAULT_VISITED_IP_ROTATION,
            Box::new(Instant::now),
        )
    }

    pub fn new_configured(max_queue: usize, lifo: bool) -> Self {
        Self::new_with_order(
            max_queue,
            lifo,
            DEFAULT_REVISIT_HEAP_CAP,
            DEFAULT_VISITED_IP_CAP,
            DEFAULT_VISITED_IP_FP_RATE,
            DEFAULT_VISITED_IP_ROTATION,
            Box::new(Instant::now),
        )
    }

    pub fn new(
        max_queue: usize,
        max_revisit: usize,
        visited_ip_cap: usize,
        visited_ip_fp_rate: f64,
        visited_ip_rotation: Duration,
        now: Box<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self {
        Self::new_with_order(
            max_queue,
            false,
            max_revisit,
            visited_ip_cap,
            visited_ip_fp_rate,
            visited_ip_rotation,
            now,
        )
    }

    pub fn new_with_order(
        max_queue: usize,
        lifo: bool,
        max_revisit: usize,
        visited_ip_cap: usize,
        visited_ip_fp_rate: f64,
        visited_ip_rotation: Duration,
        now: Box<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self {
        let init_now = now();
        let max_queue = max_queue.max(1);
        let stratified = lifo && max_queue >= CONTEXT_BUCKETS;
        let per_bucket_cap = if stratified {
            (max_queue / CONTEXT_BUCKETS).max(1)
        } else {
            0
        };
        let buckets = if stratified {
            (0..CONTEXT_BUCKETS)
                .map(|_| VecDeque::with_capacity(per_bucket_cap.min(64)))
                .collect()
        } else {
            Vec::new()
        };
        Self {
            inner: Mutex::new(FrontierInner {
                queue: VecDeque::with_capacity(if stratified { 0 } else { max_queue.min(4096) }),
                stratified,
                buckets,
                per_bucket_cap,
                total_queued: 0,
                queued_ips: HashSet::with_capacity(max_queue.min(4096)),
                max_queue,
                lifo,
                revisit: BinaryHeap::new(),
                max_revisit,
                visited_ips: RotatingIpFilter::new(
                    visited_ip_cap,
                    visited_ip_fp_rate,
                    visited_ip_rotation,
                    init_now,
                ),
                now,
            }),
        }
    }

    pub fn push_discovered(
        &self,
        nodes: impl IntoIterator<Item = (Id, SocketAddr)>,
        allow_ipv6: bool,
        is_public: impl Fn(IpAddr) -> bool,
    ) -> PushOutcome {
        self.push_discovered_with_source(nodes, NodeSource::Sample, allow_ipv6, is_public)
    }

    pub fn push_discovered_with_source(
        &self,
        nodes: impl IntoIterator<Item = (Id, SocketAddr)>,
        source: NodeSource,
        allow_ipv6: bool,
        is_public: impl Fn(IpAddr) -> bool,
    ) -> PushOutcome {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = (inner.now)();
        let mut out = PushOutcome::default();
        for (id, addr) in nodes {
            if addr.port() == 0 || id.is_zero() {
                continue;
            }
            let ip = canonical_ip(addr.ip());
            let is_v6 = matches!(ip, IpAddr::V6(_));
            if !allow_ipv6 && is_v6 {
                continue;
            }
            if !is_public(ip) {
                continue;
            }
            let bucket = context_bucket(source, is_v6, id);
            if inner.stratified {
                let b_idx = bucket as usize;
                let full = inner.buckets[b_idx].len() >= inner.per_bucket_cap;
                if full {
                    let oldest_stale = inner.buckets[b_idx]
                        .front()
                        .map(|(_, _, ready_at)| {
                            now.saturating_duration_since(*ready_at) >= DEFAULT_RING_EVICT_MIN_AGE
                        })
                        .unwrap_or(false);
                    if !oldest_stale {
                        out.dropped_full += 1;
                        out.dropped_full_fresh += 1;
                        continue;
                    }
                }
                if inner.queued_ips.contains(&ip) {
                    out.deduped += 1;
                    continue;
                }
                let (seen, rotated) = inner.visited_ips.contains(ip, now);
                if rotated {
                    out.ip_rotations += 1;
                }
                if seen {
                    out.deduped += 1;
                    continue;
                }
                if full {
                    if let Some((_, old_addr, _)) = inner.buckets[b_idx].pop_front() {
                        inner.queued_ips.remove(&canonical_ip(old_addr.ip()));
                        inner.total_queued = inner.total_queued.saturating_sub(1);
                        out.expired += 1;
                    }
                }
                inner.buckets[b_idx].push_back((id, addr, now));
                inner.queued_ips.insert(ip);
                inner.total_queued += 1;
                out.enqueued += 1;
                continue;
            }
            if inner.lifo {
                // Age-gated Drop-Oldest Ring-LIFO (flat mode for small max_queue < 96).
                let full = inner.queue.len() >= inner.max_queue;
                if full {
                    let oldest_stale = inner
                        .queue
                        .front()
                        .map(|(_, _, ready_at, _)| {
                            now.saturating_duration_since(*ready_at) >= DEFAULT_RING_EVICT_MIN_AGE
                        })
                        .unwrap_or(false);
                    if !oldest_stale {
                        out.dropped_full += 1;
                        out.dropped_full_fresh += 1;
                        continue;
                    }
                }
                if inner.queued_ips.contains(&ip) {
                    out.deduped += 1;
                    continue;
                }
                let (seen, rotated) = inner.visited_ips.contains(ip, now);
                if rotated {
                    out.ip_rotations += 1;
                }
                if seen {
                    out.deduped += 1;
                    continue;
                }
                if full {
                    if let Some((_, old_addr, _, _)) = inner.queue.pop_front() {
                        inner.queued_ips.remove(&canonical_ip(old_addr.ip()));
                        inner.total_queued = inner.total_queued.saturating_sub(1);
                        out.expired += 1;
                    }
                }
                inner.queue.push_back((id, addr, now, bucket));
                inner.queued_ips.insert(ip);
                inner.total_queued += 1;
                out.enqueued += 1;
                continue;
            }
            if inner.queue.len() >= inner.max_queue {
                out.dropped_full += 1;
                out.dropped_full_fresh += 1;
                continue;
            }
            let (seen, rotated) = inner.visited_ips.test_and_add(ip, now);
            if rotated {
                out.ip_rotations += 1;
            }
            if seen {
                out.deduped += 1;
                continue;
            }
            inner.queue.push_back((id, addr, now, bucket));
            inner.total_queued += 1;
            out.enqueued += 1;
        }
        out
    }

    pub fn pop_batch(&self, limit: usize) -> PopBatch {
        self.pop_batch_scored(limit, None)
    }

    pub fn pop_batch_scored(&self, limit: usize, bandit: Option<&BanditScheduler>) -> PopBatch {
        if limit == 0 {
            return PopBatch::default();
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = (inner.now)();
        let mut nodes = Vec::with_capacity(limit.min(inner.total_queued + inner.revisit.len()));
        let mut revisit = 0usize;
        let mut fresh = 0usize;
        let mut ip_rotations = 0usize;

        while nodes.len() < limit {
            let due = inner
                .revisit
                .peek()
                .map(|r| r.0.next_sample_at <= now)
                .unwrap_or(false);
            if !due {
                break;
            }
            if let Some(Reverse(entry)) = inner.revisit.pop() {
                nodes.push(FrontierNode {
                    id: entry.id,
                    addr: entry.addr,
                    is_revisit: true,
                    ready_at: entry.next_sample_at,
                    context_bucket: entry.context_bucket,
                });
                revisit += 1;
            }
        }

        if inner.stratified {
            let mut non_empty = [false; CONTEXT_BUCKETS];
            for (i, q) in inner.buckets.iter().enumerate() {
                non_empty[i] = !q.is_empty();
            }
            let mut rr_cursor = 0usize;
            while nodes.len() < limit && inner.total_queued > 0 {
                let picked = if let Some(b) = bandit {
                    b.select_bucket(&non_empty)
                } else {
                    let mut found = None;
                    for offset in 0..CONTEXT_BUCKETS {
                        let idx = (rr_cursor + offset) % CONTEXT_BUCKETS;
                        if non_empty[idx] {
                            rr_cursor = (idx + 1) % CONTEXT_BUCKETS;
                            found = Some(idx);
                            break;
                        }
                    }
                    found
                };
                let Some(b_idx) = picked else {
                    break;
                };
                let Some((id, addr, ready_at)) = inner.buckets[b_idx].pop_back() else {
                    non_empty[b_idx] = false;
                    continue;
                };
                if inner.buckets[b_idx].is_empty() {
                    non_empty[b_idx] = false;
                }
                inner.total_queued = inner.total_queued.saturating_sub(1);
                let ip = canonical_ip(addr.ip());
                inner.queued_ips.remove(&ip);
                let (seen, rotated) = inner.visited_ips.test_and_add(ip, now);
                if rotated {
                    ip_rotations += 1;
                }
                if seen {
                    continue;
                }
                nodes.push(FrontierNode {
                    id,
                    addr,
                    is_revisit: false,
                    ready_at,
                    context_bucket: b_idx as u8,
                });
                fresh += 1;
            }
        } else {
            while nodes.len() < limit {
                let next = if inner.lifo {
                    inner.queue.pop_back()
                } else {
                    inner.queue.pop_front()
                };
                let Some((id, addr, ready_at, bucket)) = next else {
                    break;
                };
                inner.total_queued = inner.total_queued.saturating_sub(1);
                if inner.lifo {
                    let ip = canonical_ip(addr.ip());
                    inner.queued_ips.remove(&ip);
                    let (seen, rotated) = inner.visited_ips.test_and_add(ip, now);
                    if rotated {
                        ip_rotations += 1;
                    }
                    if seen {
                        continue;
                    }
                }
                nodes.push(FrontierNode {
                    id,
                    addr,
                    is_revisit: false,
                    ready_at,
                    context_bucket: bucket,
                });
                fresh += 1;
            }
        }

        PopBatch {
            nodes,
            fresh,
            revisit,
            ip_rotations,
        }
    }

    pub fn schedule_revisit(&self, id: Id, addr: SocketAddr, delay: Duration) -> bool {
        let bucket = context_bucket(NodeSource::Sample, canonical_ip(addr.ip()).is_ipv6(), id);
        self.schedule_revisit_with_bucket(id, addr, delay, bucket)
    }

    pub fn schedule_revisit_with_bucket(
        &self,
        id: Id,
        addr: SocketAddr,
        delay: Duration,
        context_bucket: u8,
    ) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.max_revisit == 0 || inner.revisit.len() >= inner.max_revisit {
            return false;
        }
        let next_sample_at = (inner.now)() + delay;
        inner.revisit.push(Reverse(RevisitEntry {
            next_sample_at,
            id,
            addr,
            context_bucket,
        }));
        true
    }

    /// Fresh and revisit occupancy sampled under the same lock.
    pub fn occupancy(&self) -> (usize, usize, usize, usize) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (inner.total_queued, inner.max_queue, inner.revisit.len(), inner.max_revisit)
    }

    pub fn queue_len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total_queued
    }

    pub fn revisit_len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .revisit
            .len()
    }
}

/// Splider-style 16-bit bit-reversal prefix target generator.
/// Sweeps all 65,536 16-bit keyspace prefixes in maximally dispersed order.
pub struct SpliderTargetGen {
    counter: AtomicU64,
}

impl Default for SpliderTargetGen {
    fn default() -> Self {
        Self::new()
    }
}

impl SpliderTargetGen {
    pub fn new() -> Self {
        let seed = u64::from_be_bytes({
            let r = Id::random();
            let mut b = [0u8; 8];
            b.copy_from_slice(&r.0[..8]);
            b
        });
        Self {
            counter: AtomicU64::new(seed),
        }
    }

    #[cfg(test)]
    fn new_with_seed(seed: u64) -> Self {
        Self {
            counter: AtomicU64::new(seed),
        }
    }

    pub fn next_target(&self) -> Id {
        let seq = self.counter.fetch_add(1, Ordering::Relaxed);
        let prefix = (seq as u16).reverse_bits();
        let mut id = Id::random();
        let bytes = prefix.to_be_bytes();
        id.0[0] = bytes[0];
        id.0[1] = bytes[1];
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn addr(a: u8, b: u8, c: u8, d: u8) -> SocketAddr {
        SocketAddr::from(([a, b, c, d], 6881))
    }

    #[test]
    fn frontier_dedups_ips_and_preserves_unvisited_when_full() {
        let frontier = SampleFrontier::new(
            2,
            4,
            100,
            0.001,
            Duration::from_secs(3600),
            Box::new(Instant::now),
        );
        let out = frontier.push_discovered(
            [
                (Id([1; 20]), addr(8, 8, 1, 1)),
                (Id([2; 20]), addr(8, 8, 1, 1)), // duplicate IP
                (Id([3; 20]), addr(8, 8, 1, 2)),
                (Id([4; 20]), addr(8, 8, 1, 3)), // dropped because queue cap is 2
            ],
            false,
            |_| true,
        );
        assert_eq!(out.enqueued, 2);
        assert_eq!(out.deduped, 1);
        assert_eq!(out.dropped_full, 1);

        let batch = frontier.pop_batch(10);
        assert_eq!(batch.fresh, 2);
        assert_eq!(batch.revisit, 0);

        // 8.8.1.3 was dropped when full so it must NOT have been marked visited
        let out2 = frontier.push_discovered(
            [
                (Id([1; 20]), addr(8, 8, 1, 1)), // still deduped
                (Id([4; 20]), addr(8, 8, 1, 3)), // accepted now
            ],
            false,
            |_| true,
        );
        assert_eq!(out2.deduped, 1);
        assert_eq!(out2.enqueued, 1);
    }

    #[test]
    fn revisit_full_is_distinct_from_fresh_queue_capacity() {
        let frontier = SampleFrontier::new(3, 1, 100, 0.001, Duration::from_secs(3600), Box::new(Instant::now));
        assert!(frontier.schedule_revisit(Id([1; 20]), addr(8, 8, 1, 1), Duration::from_secs(300)));
        assert!(!frontier.schedule_revisit(Id([2; 20]), addr(8, 8, 1, 2), Duration::from_secs(300)));
        assert_eq!(frontier.occupancy(), (0, 3, 1, 1));
    }

    #[test]
    fn frontier_pops_due_revisits_before_fresh_nodes() {
        let now = Arc::new(Mutex::new(Instant::now()));
        let now_clone = Arc::clone(&now);
        let frontier = SampleFrontier::new(
            16,
            4,
            100,
            0.001,
            Duration::from_secs(3600),
            Box::new(move || *now_clone.lock().unwrap()),
        );
        frontier.push_discovered([(Id([1; 20]), addr(8, 8, 2, 1))], false, |_| true);
        assert!(frontier.schedule_revisit(
            Id([9; 20]),
            addr(8, 8, 2, 9),
            Duration::from_secs(300)
        ));

        // Not due yet: only fresh node pops
        let b1 = frontier.pop_batch(1);
        assert_eq!(b1.fresh, 1);
        assert_eq!(b1.revisit, 0);
        assert_eq!(b1.nodes[0].id, Id([1; 20]));

        // Advance clock past revisit delay
        let scheduled_from = *now.lock().unwrap();
        *now.lock().unwrap() += Duration::from_secs(301);
        frontier.push_discovered([(Id([2; 20]), addr(8, 8, 2, 2))], false, |_| true);
        let b2 = frontier.pop_batch(2);
        assert_eq!(b2.revisit, 1);
        assert_eq!(b2.fresh, 1);
        assert_eq!(b2.nodes[0].id, Id([9; 20]));
        assert!(b2.nodes[0].is_revisit);
        assert_eq!(b2.nodes[0].ready_at, scheduled_from + Duration::from_secs(300));
        assert_eq!(b2.nodes[1].ready_at, *now.lock().unwrap());
        assert_eq!(b2.nodes[1].id, Id([2; 20]));
        assert!(!b2.nodes[1].is_revisit);
    }

    #[test]
    fn splider_target_gen_disperses_16bit_prefixes() {
        let gen = SpliderTargetGen::new_with_seed(0);
        let t0 = gen.next_target();
        let t1 = gen.next_target();
        let t2 = gen.next_target();
        let t3 = gen.next_target();
        assert_eq!(u16::from_be_bytes([t0.0[0], t0.0[1]]), 0x0000);
        assert_eq!(u16::from_be_bytes([t1.0[0], t1.0[1]]), 0x8000);
        assert_eq!(u16::from_be_bytes([t2.0[0], t2.0[1]]), 0x4000);
        assert_eq!(u16::from_be_bytes([t3.0[0], t3.0[1]]), 0xC000);
    }

    #[test]
    fn frontier_lifo_pops_newest_discovered_first() {
        let frontier = SampleFrontier::new_with_order(
            8,
            true,
            4,
            100,
            0.001,
            Duration::from_secs(3600),
            Box::new(Instant::now),
        );
        frontier.push_discovered(
            [
                (Id([1; 20]), addr(8, 8, 3, 1)),
                (Id([2; 20]), addr(8, 8, 3, 2)),
                (Id([3; 20]), addr(8, 8, 3, 3)),
            ],
            false,
            |_| true,
        );
        let batch = frontier.pop_batch(2);
        assert_eq!(batch.fresh, 2);
        assert_eq!(batch.nodes[0].id, Id([3; 20]));
        assert_eq!(batch.nodes[1].id, Id([2; 20]));
    }

    #[test]
    fn frontier_ring_lifo_evicts_oldest_without_burning_visited_bloom() {
        let now = Arc::new(Mutex::new(Instant::now()));
        let now_clone = Arc::clone(&now);
        let frontier = SampleFrontier::new_with_order(
            2,
            true,
            4,
            100,
            0.001,
            Duration::from_secs(3600),
            Box::new(move || *now_clone.lock().unwrap()),
        );
        let out = frontier.push_discovered(
            [
                (Id([1; 20]), addr(8, 8, 4, 1)),
                (Id([2; 20]), addr(8, 8, 4, 2)),
                (Id([3; 20]), addr(8, 8, 4, 3)), // fast-path dropped while oldest is < 5s
            ],
            false,
            |_| true,
        );
        assert_eq!(out.enqueued, 2);
        assert_eq!(out.dropped_full, 1);
        assert_eq!(out.expired, 0);

        // Advance clock past DEFAULT_RING_EVICT_MIN_AGE so oldest entry becomes eligible for eviction.
        *now.lock().unwrap() += DEFAULT_RING_EVICT_MIN_AGE + Duration::from_secs(1);
        let out_evict = frontier.push_discovered(
            [
                (Id([22; 20]), addr(8, 8, 4, 2)), // duplicate while in queue
                (Id([3; 20]), addr(8, 8, 4, 3)),  // evicts stale oldest (8.8.4.1)
            ],
            false,
            |_| true,
        );
        assert_eq!(out_evict.enqueued, 1);
        assert_eq!(out_evict.deduped, 1);
        assert_eq!(out_evict.expired, 1);
        assert_eq!(out_evict.dropped_full, 0);
        assert_eq!(frontier.queue_len(), 2);

        let batch = frontier.pop_batch(4);
        assert_eq!(batch.fresh, 2);
        assert_eq!(batch.nodes[0].id, Id([3; 20]));
        assert_eq!(batch.nodes[1].id, Id([2; 20]));

        // Evicted 8.8.4.1 was never dispatched, so it can still be admitted later;
        // popped 8.8.4.2 and 8.8.4.3 are now marked visited and deduped.
        let out2 = frontier.push_discovered(
            [
                (Id([1; 20]), addr(8, 8, 4, 1)),
                (Id([2; 20]), addr(8, 8, 4, 2)),
                (Id([3; 20]), addr(8, 8, 4, 3)),
            ],
            false,
            |_| true,
        );
        assert_eq!(out2.enqueued, 1);
        assert_eq!(out2.deduped, 2);
    }

    #[test]
    fn stratified_frontier_isolates_keyspace_and_uses_bandit_scoring() {
        let frontier = SampleFrontier::new_configured(4096, true);
        let bandit = BanditScheduler::new(true);
        // Train bucket for (Sample, v4, prefix 0x0) as high-yield and prefix 0xF as low-yield.
        let id_hi = Id([0x01; 20]);
        let id_lo = Id([0xF1; 20]);
        let b_hi = context_bucket(NodeSource::Sample, false, id_hi);
        let b_lo = context_bucket(NodeSource::Sample, false, id_lo);
        for _ in 0..30 {
            bandit.record_sample(b_hi, 12, 0.25, true);
            bandit.record_sample(b_lo, 0, 1.5, true);
        }
        let out = frontier.push_discovered_with_source(
            [
                (id_lo, addr(8, 8, 5, 1)),
                (id_hi, addr(8, 8, 5, 2)),
            ],
            NodeSource::Sample,
            false,
            |_| true,
        );
        assert_eq!(out.enqueued, 2);
        assert_eq!(frontier.queue_len(), 2);

        let batch = frontier.pop_batch_scored(1, Some(&bandit));
        assert_eq!(batch.fresh, 1);
        assert_eq!(batch.nodes[0].id, id_hi);
        assert_eq!(batch.nodes[0].context_bucket, b_hi);
    }
}
