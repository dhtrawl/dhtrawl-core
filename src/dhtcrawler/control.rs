//! Engineering approximate-optimal controllers (P0):
//! 1. Truncated Renewal-Reward (Marginal Value Theorem) online per-family sample timeout solver.
//! 2. Demand-pull Kanban concurrency controller for `sample_infohashes` permits.

use crate::dhtcrawler::observation::{HistogramSnapshot, StageSnapshot, BOUNDS_MS, BUCKETS};
use crate::protocol::id::Id;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MIN_ADAPTIVE_TIMEOUT_MS: u64 = 768;
const MAX_ADAPTIVE_TIMEOUT_MS: u64 = 2_500;
/// Equivalent per-packet CPU/UDP overhead in ms (Lagrangian shadow price proxy).
/// Prevents tau* from shrinking below the healthy RTT body and flooding UDP.
const DEFAULT_OVERHEAD_MS: f64 = 90.0;
const MIN_COMPLETED_FOR_UPDATE: u64 = 120;
const TIMEOUT_EMA_ALPHA: f64 = 0.40;
const ADAPTIVE_UPDATE_INTERVAL: Duration = Duration::from_secs(15);

const KANBAN_UPDATE_INTERVAL: Duration = Duration::from_secs(5);
const KANBAN_CPU_SOFT_CEIL: f64 = 78.0;
const KANBAN_CPU_HARD_CEIL: f64 = 85.0;
/// Ignore isolated host-wide kernel UDP RcvbufErrors (<0.5% or <25 pkts/5s);
/// process-local `raw_udp_drops` still triggers immediate backoff at >=1 drop.
const KANBAN_KERNEL_UDP_DROP_MIN: u64 = 25;
const KANBAN_KERNEL_UDP_DROP_RATE: f64 = 0.005;

/// Solves the discrete Truncated Renewal-Reward optimum over `BOUNDS_MS`:
///   tau* = argmax_{tau in [min_ms, max_ms]} F(tau) / (W(tau) + overhead_ms)
/// where F(tau) is the empirical probability of receiving a valid response by tau
/// out of all completed (non-cancelled) RPCs, and W(tau) = E[min(T, tau)].
pub fn solve_optimal_timeout_ms(
    bucket_counts: &[u64; BUCKETS],
    total_completed: u64,
    min_ms: u64,
    max_ms: u64,
    overhead_ms: f64,
) -> Option<u64> {
    if total_completed < MIN_COMPLETED_FOR_UPDATE || min_ms > max_ms {
        return None;
    }
    let total = total_completed as f64;
    let mut cum_ok = 0u64;
    let mut cum_ok_time_ms = 0.0f64;
    let mut prev_bound = 0.0f64;
    let mut best_tau: Option<u64> = None;
    let mut best_phi = -1.0f64;

    for (i, &bound) in BOUNDS_MS.iter().enumerate() {
        let count = bucket_counts[i];
        let mid = 0.5 * (prev_bound + bound as f64);
        cum_ok += count;
        cum_ok_time_ms += count as f64 * mid;
        prev_bound = bound as f64;

        if bound < min_ms {
            continue;
        }
        if bound > max_ms {
            break;
        }
        let ok_clamped = cum_ok.min(total_completed);
        let f_tau = ok_clamped as f64 / total;
        if f_tau <= 0.0 {
            continue;
        }
        let rem_mass = (1.0 - f_tau).max(0.0);
        let mean_wait_ms = (cum_ok_time_ms / total) + rem_mass * (bound as f64);
        let phi = f_tau / (mean_wait_ms + overhead_ms.max(0.0));
        if phi > best_phi {
            best_phi = phi;
            best_tau = Some(bound);
        }
    }
    best_tau
}

struct AdaptiveState {
    last_update: Instant,
    prev_rtt: [HistogramSnapshot; 2],
    prev_stage: StageSnapshot,
}

/// Lock-free read, periodic write per-family (IPv4/IPv6) adaptive sample timeout.
pub struct AdaptiveSampleTimeout {
    enabled: bool,
    min_ms: u64,
    max_ms: u64,
    overhead_ms: f64,
    timeout_ms: [AtomicU64; 2],
    state: Mutex<AdaptiveState>,
}

impl AdaptiveSampleTimeout {
    pub fn new(enabled: bool, initial_v4: Duration, initial_v6: Duration) -> Self {
        Self::new_bounded(
            enabled,
            initial_v4,
            initial_v6,
            MIN_ADAPTIVE_TIMEOUT_MS,
            MAX_ADAPTIVE_TIMEOUT_MS,
        )
    }

    pub fn new_bounded(
        enabled: bool,
        initial_v4: Duration,
        initial_v6: Duration,
        min_ms: u64,
        max_ms: u64,
    ) -> Self {
        let v4_ms = (initial_v4.as_millis() as u64).max(100);
        let v6_ms = (initial_v6.as_millis() as u64).max(100);
        let min_ms = min_ms.max(100);
        let max_ms = max_ms.max(v4_ms.max(v6_ms)).max(min_ms);
        Self {
            enabled,
            min_ms,
            max_ms,
            overhead_ms: DEFAULT_OVERHEAD_MS,
            timeout_ms: [AtomicU64::new(v4_ms), AtomicU64::new(v6_ms)],
            state: Mutex::new(AdaptiveState {
                last_update: Instant::now(),
                prev_rtt: [HistogramSnapshot::default(); 2],
                prev_stage: StageSnapshot::default(),
            }),
        }
    }

    #[inline]
    pub fn timeout_for_family(&self, is_v6: bool) -> Duration {
        let idx = is_v6 as usize;
        Duration::from_millis(self.timeout_ms[idx].load(Ordering::Relaxed))
    }

    pub fn current_ms(&self) -> (u64, u64) {
        (
            self.timeout_ms[0].load(Ordering::Relaxed),
            self.timeout_ms[1].load(Ordering::Relaxed),
        )
    }

    /// Periodically recomputes optimal v4/v6 sample timeouts from RTT histograms.
    pub fn maybe_update(
        &self,
        now: Instant,
        rtt_snap: [HistogramSnapshot; 2],
        stage_snap: StageSnapshot,
    ) {
        if !self.enabled {
            return;
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if now.duration_since(st.last_update) < ADAPTIVE_UPDATE_INTERVAL {
            return;
        }
        let stage_delta = stage_snap.delta(st.prev_stage);
        let completed_by_family = [stage_delta.ipv4.completed, stage_delta.ipv6.completed];

        for family in 0..2 {
            let Some(bucket_deltas) = rtt_snap[family].bucket_deltas(&st.prev_rtt[family]) else {
                continue;
            };
            if let Some(opt_ms) = solve_optimal_timeout_ms(
                &bucket_deltas,
                completed_by_family[family],
                self.min_ms,
                self.max_ms,
                self.overhead_ms,
            ) {
                let cur = self.timeout_ms[family].load(Ordering::Relaxed) as f64;
                let next = ((1.0 - TIMEOUT_EMA_ALPHA) * cur + TIMEOUT_EMA_ALPHA * (opt_ms as f64))
                    .round() as u64;
                let clamped = next.clamp(self.min_ms, self.max_ms);
                self.timeout_ms[family].store(clamped, Ordering::Relaxed);
            }
        }
        st.prev_rtt = rtt_snap;
        st.prev_stage = stage_snap;
        st.last_update = now;
    }
}

struct KanbanState {
    last_update: Instant,
    prev_cpu_ticks: Option<u64>,
    prev_udp_rcvbuf_errors: Option<u64>,
    prev_raw_udp_drops: u64,
    prev_udp_packets: u64,
}

/// Demand-pull Kanban concurrency controller for upstream `sample_infohashes`.
pub struct KanbanSampleController {
    enabled: bool,
    min_target: usize,
    max_target: usize,
    step_up: usize,
    target: AtomicUsize,
    state: Mutex<KanbanState>,
}

#[derive(Clone, Copy, Debug)]
pub struct KanbanInput {
    pub now: Instant,
    pub active_samples: usize,
    pub frontier_len: usize,
    pub frontier_cap: usize,
    pub hash_len: usize,
    pub hash_cap: usize,
    pub meta_len: usize,
    pub meta_cap: usize,
    pub raw_udp_drops: u64,
    pub udp_packets_received: u64,
}

impl KanbanSampleController {
    pub fn new(enabled: bool, scaling_factor: usize) -> Self {
        let scaling = scaling_factor.max(1);
        let initial = (20 * scaling).clamp(32, 200);
        let min_target = (10 * scaling).clamp(32, initial);
        let max_target = if enabled {
            (80 * scaling).clamp(initial, 800)
        } else {
            initial
        };
        let step_up = (4 * scaling).clamp(16, 50);
        Self {
            enabled,
            min_target,
            max_target,
            step_up,
            target: AtomicUsize::new(initial),
            state: Mutex::new(KanbanState {
                last_update: Instant::now(),
                prev_cpu_ticks: read_proc_cpu_ticks(),
                prev_udp_rcvbuf_errors: read_udp_rcvbuf_errors(),
                prev_raw_udp_drops: 0,
                prev_udp_packets: 0,
            }),
        }
    }

    #[inline]
    pub fn max_permits(&self) -> usize {
        self.max_target
    }

    #[inline]
    pub fn target(&self) -> usize {
        self.target.load(Ordering::Relaxed)
    }

    pub fn maybe_update(&self, input: KanbanInput) -> usize {
        if !self.enabled {
            return self.target();
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let dt = input.now.duration_since(st.last_update);
        if dt < KANBAN_UPDATE_INTERVAL {
            return self.target();
        }
        let dt_secs = dt.as_secs_f64().max(1e-6);

        let cur_cpu = read_proc_cpu_ticks();
        let cpu_pct = cur_cpu
            .zip(st.prev_cpu_ticks)
            .and_then(|(now_t, old_t)| now_t.checked_sub(old_t))
            .map(|ticks| ticks as f64 / dt_secs);
        st.prev_cpu_ticks = cur_cpu;

        let cur_udp_err = read_udp_rcvbuf_errors();
        let udp_rcvbuf_delta = cur_udp_err
            .zip(st.prev_udp_rcvbuf_errors)
            .and_then(|(now_e, old_e)| now_e.checked_sub(old_e))
            .unwrap_or(0);
        st.prev_udp_rcvbuf_errors = cur_udp_err;

        let raw_drop_delta = input.raw_udp_drops.saturating_sub(st.prev_raw_udp_drops);
        st.prev_raw_udp_drops = input.raw_udp_drops;
        let udp_pkt_delta = input
            .udp_packets_received
            .saturating_sub(st.prev_udp_packets);
        st.prev_udp_packets = input.udp_packets_received;
        st.last_update = input.now;

        let next = self.compute_next_target(
            self.target.load(Ordering::Relaxed),
            input.active_samples,
            input.frontier_len,
            input.frontier_cap,
            input.hash_len,
            input.hash_cap,
            input.meta_len,
            input.meta_cap,
            cpu_pct,
            udp_rcvbuf_delta,
            raw_drop_delta,
            udp_pkt_delta,
        );
        self.target.store(next, Ordering::Relaxed);
        next
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_next_target(
        &self,
        current: usize,
        active_samples: usize,
        frontier_len: usize,
        frontier_cap: usize,
        hash_len: usize,
        hash_cap: usize,
        meta_len: usize,
        meta_cap: usize,
        cpu_pct: Option<f64>,
        udp_rcvbuf_delta: u64,
        raw_drop_delta: u64,
        udp_pkt_delta: u64,
    ) -> usize {
        let frontier_util = if frontier_cap > 0 {
            frontier_len as f64 / frontier_cap as f64
        } else {
            1.0
        };
        let hash_util = if hash_cap > 0 {
            hash_len as f64 / hash_cap as f64
        } else {
            0.0
        };
        let meta_util = if meta_cap > 0 {
            meta_len as f64 / meta_cap as f64
        } else {
            0.0
        };
        let high_cpu = cpu_pct.map(|c| c > KANBAN_CPU_HARD_CEIL).unwrap_or(false);
        let soft_cpu = cpu_pct.map(|c| c > KANBAN_CPU_SOFT_CEIL).unwrap_or(false);
        let kernel_udp_overloaded = udp_rcvbuf_delta >= KANBAN_KERNEL_UDP_DROP_MIN
            && (udp_rcvbuf_delta as f64 / udp_pkt_delta.max(1) as f64)
                > KANBAN_KERNEL_UDP_DROP_RATE;

        if raw_drop_delta > 0
            || kernel_udp_overloaded
            || high_cpu
            || hash_util > 0.55
            || meta_util > 0.65
        {
            let reduced = ((current as f64) * 0.85).floor() as usize;
            return reduced.clamp(self.min_target, self.max_target);
        }
        // Only scale up when downstream is starved, guardrails are green, current target is actively utilized,
        // and the fresh frontier has healthy supply (>=25%) to prevent boom-bust over-draining.
        let saturated = active_samples * 2 >= current;
        if !soft_cpu && hash_util < 0.15 && meta_util < 0.25 && saturated && frontier_util >= 0.25 {
            return current.saturating_add(self.step_up).min(self.max_target);
        }
        current
    }
}

/// Queue-aware Lagrangian policy for Stage M (Staggered Hedging + Bayesian Optimal Stopping).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetadataRacePlan {
    pub initial_parallel: usize,
    pub max_parallel: usize,
    pub hedge_delay: Duration,
    pub max_peer_attempts: usize,
    pub allow_retry: bool,
}

pub fn metadata_race_plan(meta_queue_util: f64, hash_queue_util: f64) -> MetadataRacePlan {
    if meta_queue_util >= 0.55 {
        // High shadow price lambda_M: avoid 4x SYN waste, fail fast on dead hashes,
        // suppress low-yield retries so fresh hashes are prioritized.
        MetadataRacePlan {
            initial_parallel: 1,
            max_parallel: 2,
            hedge_delay: Duration::from_millis(200),
            max_peer_attempts: 3,
            allow_retry: false,
        }
    } else if meta_queue_util >= 0.20 {
        // Normal load: staggered hedging K0=2 -> Kmax=4 after 200ms, stop after 6 peers.
        MetadataRacePlan {
            initial_parallel: 2,
            max_parallel: 4,
            hedge_delay: Duration::from_millis(200),
            max_peer_attempts: 6,
            allow_retry: false,
        }
    } else {
        // Starved downstream: low lambda_M -> dig deeper into candidate peers;
        // only send low-yield alt-node retries when both Stage G and Stage M are truly idle.
        MetadataRacePlan {
            initial_parallel: 2,
            max_parallel: 4,
            hedge_delay: Duration::from_millis(200),
            max_peer_attempts: 10,
            allow_retry: meta_queue_util <= 0.10 && hash_queue_util <= 0.10,
        }
    }
}

pub const CONTEXT_BUCKETS: usize = 32; // 2 source classes * 2 address families * 8 3-bit ID prefixes
const BANDIT_GAMMA: f64 = 0.995;
const BANDIT_GLOBAL_GAMMA: f64 = 0.999;
const BANDIT_UCB_BETA: f64 = 1.0;
const BANDIT_VERIFIED_BONUS: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum NodeSource {
    Sample = 0,
    GetPeers = 1,
    FindNode = 2,
}

#[inline]
pub fn context_bucket(source: NodeSource, is_v6: bool, id: Id) -> u8 {
    // Group Sample separately from GetPeers/FindNode so sparse FindNode buckets
    // do not dilute cold-start exploration (2 * 2 * 8 = 32 buckets, 128 slots each = 4096).
    let s = if matches!(source, NodeSource::Sample) { 0 } else { 1 };
    let f = is_v6 as usize;
    let p = (id.0[0] >> 5) as usize;
    (s * 16 + f * 8 + p) as u8
}

#[derive(Clone, Copy, Debug, Default)]
struct BanditArm {
    eff_pulls: f64,
    ewma_reward: f64,
    ewma_cost_secs: f64,
}

struct BanditInner {
    family_weights: [f64; 2],
    arms: [BanditArm; CONTEXT_BUCKETS],
    total_eff_pulls: f64,
    fresh_ewma_reward: f64,
    fresh_ewma_cost_secs: f64,
    pop_seq: u64,
}

/// 96-bucket discounted Bang-per-Buck Knapsack-Bandit (UCB) with delayed verified-unique credit.
pub struct BanditScheduler {
    enabled: bool,
    inner: Mutex<BanditInner>,
}

impl BanditScheduler {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            inner: Mutex::new(BanditInner {
                family_weights: [1.; 2],
                arms: [BanditArm::default(); CONTEXT_BUCKETS],
                total_eff_pulls: 0.0,
                fresh_ewma_reward: 6.0,
                fresh_ewma_cost_secs: 1.0,
                pop_seq: 0,
            }),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn record_sample(&self, bucket: u8, new_hashes: u64, slot_secs: f64, is_fresh: bool) {
        let idx = (bucket as usize).min(CONTEXT_BUCKETS - 1);
        let cost = slot_secs.clamp(0.01, 10.0);
        let reward = new_hashes as f64;
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (old_pulls, new_pulls) = {
            let arm = &mut st.arms[idx];
            let old = arm.eff_pulls;
            arm.eff_pulls = arm.eff_pulls * BANDIT_GAMMA + 1.0;
            arm.ewma_reward = arm.ewma_reward * BANDIT_GAMMA + reward;
            arm.ewma_cost_secs = arm.ewma_cost_secs * BANDIT_GAMMA + cost;
            (old, arm.eff_pulls)
        };
        st.total_eff_pulls = (st.total_eff_pulls - old_pulls + new_pulls).max(0.0);
        if is_fresh {
            st.fresh_ewma_reward = st.fresh_ewma_reward * BANDIT_GLOBAL_GAMMA + reward;
            st.fresh_ewma_cost_secs = st.fresh_ewma_cost_secs * BANDIT_GLOBAL_GAMMA + cost;
        }
    }

    /// Delayed credit assignment from verified unique metadata output (P4).
    pub fn record_verified_bonus(&self, bucket: u8) {
        let idx = (bucket as usize).min(CONTEXT_BUCKETS - 1);
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        st.arms[idx].ewma_reward += BANDIT_VERIFIED_BONUS;
    }

    pub fn fresh_yield_per_sec(&self) -> f64 {
        let st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        st.fresh_ewma_reward / st.fresh_ewma_cost_secs.max(0.1)
    }

    pub(super) fn set_family_weights(&self, weights: [f64; 2]) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).family_weights = weights;
    }

    /// Weight exploitation only. Retain the existing five percent exploration floor.
    pub fn select_bucket(&self, non_empty: &[bool; CONTEXT_BUCKETS]) -> Option<usize> {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        st.pop_seq = st.pop_seq.wrapping_add(1);
        if !self.enabled {
            let start = (st.pop_seq as usize) % CONTEXT_BUCKETS;
            for offset in 0..CONTEXT_BUCKETS {
                let idx = (start + offset) % CONTEXT_BUCKETS;
                if non_empty[idx] {
                    return Some(idx);
                }
            }
            return None;
        }
        // 5% mandatory exploration floor: pick least-sampled non-empty bucket.
        if st.pop_seq % 20 == 0 {
            let mut best_idx = None;
            let mut min_pulls = f64::INFINITY;
            for (idx, &has) in non_empty.iter().enumerate() {
                if has && st.arms[idx].eff_pulls < min_pulls {
                    min_pulls = st.arms[idx].eff_pulls;
                    best_idx = Some(idx);
                }
            }
            return best_idx;
        }
        let log_n = (st.total_eff_pulls + 2.0).ln().max(0.0);
        let mut best_idx = None;
        let mut best_score = f64::NEG_INFINITY;
        for (idx, &has) in non_empty.iter().enumerate() {
            if !has {
                continue;
            }
            let arm = &st.arms[idx];
            // Smooth prior (2.0 / 0.5 = 4.0 new hashes/slot-s) prevents cold-start collapse.
            let rate = (arm.ewma_reward + 2.0) / (arm.ewma_cost_secs + 0.5);
            let bonus = BANDIT_UCB_BETA * (log_n / (arm.eff_pulls + 1.0)).sqrt();
            let score = rate * st.family_weights[(idx >> 3) & 1] + bonus;
            if score > best_score {
                best_score = score;
                best_idx = Some(idx);
            }
        }
        best_idx
    }
}

/// Computes expected revisit yield (new hashes per slot-second) for a BEP-51 response.
/// Returns `0.0` if the node has no remaining unexhausted inventory or returned zero new hashes
/// without whale grace enabled.
pub fn revisit_expected_yield(
    discovered_new: usize,
    samples_returned: usize,
    total_num: i64,
    interval_secs: u64,
    observed_rtt_secs: f64,
    timeout_secs: f64,
) -> f64 {
    revisit_expected_yield_with_grace(
        discovered_new,
        samples_returned,
        total_num,
        interval_secs,
        observed_rtt_secs,
        timeout_secs,
        false,
    )
}

/// Computes expected revisit yield with optional 1-strike Bayesian grace for confirmed high-inventory
/// BEP-51 whales (`total_num >= 200`) that draw 0 new hashes purely from low-novelty sampling noise.
pub fn revisit_expected_yield_with_grace(
    discovered_new: usize,
    samples_returned: usize,
    total_num: i64,
    interval_secs: u64,
    observed_rtt_secs: f64,
    timeout_secs: f64,
    allow_zero_grace: bool,
) -> f64 {
    if samples_returned == 0 || total_num <= samples_returned as i64 {
        return 0.0;
    }
    if discovered_new == 0 && !(allow_zero_grace && total_num >= 200) {
        return 0.0;
    }
    let m = samples_returned as f64;
    let k = discovered_new as f64;
    let n = total_num as f64;
    let novelty = if discovered_new == 0 {
        // Conservative Bayesian shrinkage on a 0-new grace draw: only fast, high-inventory whales survive.
        0.5 / (m + 2.0)
    } else {
        (k + 1.0) / (m + 2.0)
    };
    let remaining_cap = (n - m).min(m);
    let p_stay = (-(interval_secs as f64) / 3600.0).exp();
    let expected_new = remaining_cap * novelty * p_stay;
    let expected_cost = p_stay * observed_rtt_secs.clamp(0.05, timeout_secs.max(0.1))
        + (1.0 - p_stay) * timeout_secs.max(0.2);
    expected_new / expected_cost.max(0.05)
}

/// Opportunity-cost admission gate for BEP-51 revisit scheduling (P3).
/// Returns true iff expected revisit yield per slot-second >= 0.85 * fresh baseline.
pub fn should_schedule_revisit(
    discovered_new: usize,
    samples_returned: usize,
    total_num: i64,
    interval_secs: u64,
    observed_rtt_secs: f64,
    timeout_secs: f64,
    fresh_yield_per_sec: f64,
) -> bool {
    let revisit_yield = revisit_expected_yield(
        discovered_new,
        samples_returned,
        total_num,
        interval_secs,
        observed_rtt_secs,
        timeout_secs,
    );
    revisit_yield > 0.0 && revisit_yield >= 0.85 * fresh_yield_per_sec.max(1.0)
}

#[cfg(target_os = "linux")]
fn read_proc_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let end = stat.rfind(')')?;
    let rest = stat.get(end + 2..)?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime + stime)
}

#[cfg(not(target_os = "linux"))]
fn read_proc_cpu_ticks() -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn read_udp_rcvbuf_errors() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/net/snmp").ok()?;
    let mut header: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Udp:") {
            let cols: Vec<&str> = rest.split_whitespace().collect();
            if line.starts_with("Udp: InDatagrams") || header.is_empty() {
                if cols.first() == Some(&"InDatagrams") {
                    header = cols;
                }
            } else if !header.is_empty() && cols.len() == header.len() {
                for (k, v) in header.iter().zip(cols.iter()) {
                    if *k == "RcvbufErrors" {
                        return v.parse::<u64>().ok();
                    }
                }
            }
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn read_udp_rcvbuf_errors() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renewal_reward_solver_picks_short_timeout_for_fast_body_plus_dead_tail() {
        // Simulate real DHT distribution: 35% alive nodes reply around 128-384ms,
        // 65% dead nodes time out. Optimal tau* should sit right after the body (768ms),
        // NOT at 2048ms.
        let mut counts = [0u64; BUCKETS];
        let idx_192 = BOUNDS_MS.iter().position(|&b| b == 192).unwrap();
        let idx_256 = BOUNDS_MS.iter().position(|&b| b == 256).unwrap();
        let idx_384 = BOUNDS_MS.iter().position(|&b| b == 384).unwrap();
        let idx_512 = BOUNDS_MS.iter().position(|&b| b == 512).unwrap();
        let idx_1536 = BOUNDS_MS.iter().position(|&b| b == 1536).unwrap();
        counts[idx_192] = 150;
        counts[idx_256] = 120;
        counts[idx_384] = 65;
        counts[idx_512] = 13;
        counts[idx_1536] = 2;
        let opt = solve_optimal_timeout_ms(&counts, 1000, 768, 2500, 90.0).unwrap();
        assert_eq!(opt, 768);
    }

    #[test]
    fn renewal_reward_solver_extends_timeout_when_mass_is_slow() {
        // Simulate a slow high-latency region where most replies arrive between 768ms and 1536ms.
        let mut counts = [0u64; BUCKETS];
        let idx_1024 = BOUNDS_MS.iter().position(|&b| b == 1024).unwrap();
        let idx_1536 = BOUNDS_MS.iter().position(|&b| b == 1536).unwrap();
        counts[idx_1024] = 200;
        counts[idx_1536] = 250;
        let opt = solve_optimal_timeout_ms(&counts, 600, 768, 2500, 90.0).unwrap();
        assert_eq!(opt, 1536);
    }

    #[test]
    fn kanban_scales_up_on_starvation_and_backs_off_on_pressure() {
        let ctrl = KanbanSampleController::new(true, 10);
        assert_eq!(ctrl.target(), 200);
        assert_eq!(ctrl.max_permits(), 800);

        // Starved downstream, green guardrails, healthy frontier (>=25%), >=50% active -> scale up by 40.
        let up = ctrl.compute_next_target(200, 110, 2000, 4096, 100, 4000, 100, 2000, Some(40.0), 0, 0, 15_000);
        assert_eq!(up, 240);

        // Isolated host kernel UDP drop (<25 and <0.5%) must NOT suppress scale-up when CPU/queues are idle.
        let up_minor_udp =
            ctrl.compute_next_target(240, 140, 2000, 4096, 100, 4000, 100, 2000, Some(30.0), 4, 0, 15_000);
        assert_eq!(up_minor_udp, 280);

        // Scales smoothly above legacy 600 cap up to 800 when frontier and CPU/queues remain green.
        let up_high =
            ctrl.compute_next_target(780, 600, 2000, 4096, 0, 4000, 0, 2000, Some(45.0), 0, 0, 25_000);
        assert_eq!(up_high, 800);

        // Thinning frontier (<25%) suppresses scale-up to prevent boom-bust over-draining.
        let hold_thin_fq =
            ctrl.compute_next_target(400, 350, 500, 4096, 0, 4000, 0, 2000, Some(35.0), 0, 0, 15_000);
        assert_eq!(hold_thin_fq, 400);

        // Under-utilized active samples (<50%) -> hold.
        let hold_idle =
            ctrl.compute_next_target(240, 80, 2000, 4096, 100, 4000, 100, 2000, Some(30.0), 0, 0, 15_000);
        assert_eq!(hold_idle, 240);

        // Deadband -> hold.
        let hold =
            ctrl.compute_next_target(220, 200, 2000, 4096, 1000, 4000, 800, 2000, Some(50.0), 0, 0, 15_000);
        assert_eq!(hold, 220);

        // Process-local raw UDP queue drop -> immediate multiplicative backoff.
        let down_raw =
            ctrl.compute_next_target(220, 200, 2000, 4096, 100, 4000, 100, 2000, Some(40.0), 0, 1, 15_000);
        assert_eq!(down_raw, 187);

        // Sustained kernel UDP drop (>=25 and >0.5%) -> multiplicative backoff.
        let down_kernel =
            ctrl.compute_next_target(220, 200, 2000, 4096, 100, 4000, 100, 2000, Some(40.0), 100, 0, 10_000);
        assert_eq!(down_kernel, 187);

        // High metadata queue -> multiplicative backoff.
        let down_mq =
            ctrl.compute_next_target(200, 190, 2000, 4096, 100, 4000, 1400, 2000, Some(40.0), 0, 0, 15_000);
        assert_eq!(down_mq, 170);
    }

    #[test]
    fn metadata_race_plan_tightens_under_backlog_and_expands_when_starved() {
        let starved = metadata_race_plan(0.05, 0.10);
        assert_eq!(starved.initial_parallel, 2);
        assert_eq!(starved.max_parallel, 4);
        assert_eq!(starved.max_peer_attempts, 10);
        assert!(starved.allow_retry);

        let gp_busy = metadata_race_plan(0.05, 0.25);
        assert!(!gp_busy.allow_retry);

        let normal = metadata_race_plan(0.40, 0.20);
        assert_eq!(normal.initial_parallel, 2);
        assert_eq!(normal.max_peer_attempts, 6);
        assert!(!normal.allow_retry);

        let backlogged = metadata_race_plan(0.70, 0.50);
        assert_eq!(backlogged.initial_parallel, 1);
        assert_eq!(backlogged.max_parallel, 2);
        assert_eq!(backlogged.max_peer_attempts, 3);
        assert!(!backlogged.allow_retry);
    }

    #[test]
    fn adaptive_weights_change_exploitation_and_do_not_disable_exploration() {
        let b = BanditScheduler::new(true);
        let mut mask = [false; CONTEXT_BUCKETS];
        mask[0] = true;
        mask[8] = true;
        b.set_family_weights([0.75, 1.25]);
        for _ in 0..19 {
            assert_eq!(b.select_bucket(&mask), Some(8));
        }
        assert_eq!(b.select_bucket(&mask), Some(0));
        b.set_family_weights([1.25, 0.75]);
        assert_eq!(b.select_bucket(&mask), Some(0));
        mask[0] = false;
        assert_eq!(b.select_bucket(&mask), Some(8));
    }

    #[test]
    fn bandit_prefers_higher_bang_per_buck_and_preserves_exploration() {
        let bandit = BanditScheduler::new(true);
        for _ in 0..40 {
            bandit.record_sample(0, 10, 0.3, true); // high yield/slot-s (~33/s)
            bandit.record_sample(1, 1, 1.5, true);  // low yield/slot-s (~0.67/s)
        }
        let mut mask = [false; CONTEXT_BUCKETS];
        mask[0] = true;
        mask[1] = true;
        mask[2] = true; // never pulled -> should be picked during exploration
        let mut picks = [0usize; 3];
        for _ in 0..20 {
            let b = bandit.select_bucket(&mask).unwrap();
            picks[b] += 1;
            if b == 2 {
                bandit.record_sample(2, 0, 1.5, true);
            }
        }
        assert!(picks[0] > picks[1], "high-yield arm 0 must dominate arm 1: {picks:?}");
        assert!(picks[2] >= 1, "unexplored arm 2 must be explored: {picks:?}");
    }

    #[test]
    fn revisit_gate_rejects_exhausted_or_low_yield_nodes_and_admits_whales() {
        // Exhausted node (num <= samples) rejected
        assert!(!should_schedule_revisit(8, 8, 8, 300, 0.2, 0.8, 5.0));
        // Whale node (num=500, 12/16 new, 300s interval, 0.2s RTT) admitted
        assert!(should_schedule_revisit(12, 16, 500, 300, 0.2, 0.8, 5.0));
        // Low-novelty, 1h interval node rejected
        assert!(!should_schedule_revisit(1, 16, 32, 3600, 0.4, 0.8, 5.0));
        // Whale 1-strike grace: fast high-inventory whale (num=1000, rtt=0.15s) gets positive conservative yield
        // while small node (num=50) still gets 0.0 on a 0-new draw.
        let whale_grace = revisit_expected_yield_with_grace(0, 8, 1000, 300, 0.15, 0.8, true);
        assert!(whale_grace > 1.0, "expected positive whale grace yield, got {whale_grace}");
        assert_eq!(
            revisit_expected_yield_with_grace(0, 8, 50, 300, 0.15, 0.8, true),
            0.0
        );
    }
}
