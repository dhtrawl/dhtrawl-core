//! Engineering approximate-optimal controllers (P0):
//! 1. Truncated Renewal-Reward (Marginal Value Theorem) online per-family sample timeout solver.
//! 2. Demand-pull Kanban concurrency controller for `sample_infohashes` permits.

use crate::dhtcrawler::observation::{HistogramSnapshot, StageSnapshot, BOUNDS_MS, BUCKETS};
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
        let v4_ms = (initial_v4.as_millis() as u64).max(100);
        let v6_ms = (initial_v6.as_millis() as u64).max(100);
        Self {
            enabled,
            min_ms: MIN_ADAPTIVE_TIMEOUT_MS,
            max_ms: MAX_ADAPTIVE_TIMEOUT_MS.max(v4_ms.max(v6_ms)),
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
    pub hash_len: usize,
    pub hash_cap: usize,
    pub meta_len: usize,
    pub meta_cap: usize,
    pub raw_udp_drops: u64,
}

impl KanbanSampleController {
    pub fn new(enabled: bool, scaling_factor: usize) -> Self {
        let scaling = scaling_factor.max(1);
        let initial = (20 * scaling).clamp(32, 200);
        let min_target = (10 * scaling).clamp(32, initial);
        let max_target = if enabled {
            (60 * scaling).clamp(initial, 600)
        } else {
            initial
        };
        let step_up = (2 * scaling).clamp(8, 32);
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
        st.last_update = input.now;

        let next = self.compute_next_target(
            self.target.load(Ordering::Relaxed),
            input.active_samples,
            input.hash_len,
            input.hash_cap,
            input.meta_len,
            input.meta_cap,
            cpu_pct,
            udp_rcvbuf_delta + raw_drop_delta,
        );
        self.target.store(next, Ordering::Relaxed);
        next
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_next_target(
        &self,
        current: usize,
        active_samples: usize,
        hash_len: usize,
        hash_cap: usize,
        meta_len: usize,
        meta_cap: usize,
        cpu_pct: Option<f64>,
        udp_drop_delta: u64,
    ) -> usize {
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

        if udp_drop_delta > 0 || high_cpu || hash_util > 0.55 || meta_util > 0.65 {
            let reduced = ((current as f64) * 0.85).floor() as usize;
            return reduced.clamp(self.min_target, self.max_target);
        }
        // Only scale up when downstream is starved, guardrails are green, and current target is mostly utilized.
        let saturated = active_samples * 4 >= current * 3;
        if !soft_cpu && hash_util < 0.15 && meta_util < 0.25 && saturated {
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
        // only send low-yield (~3.4%) alt-node retries when get_peers is also idle.
        MetadataRacePlan {
            initial_parallel: 2,
            max_parallel: 4,
            hedge_delay: Duration::from_millis(200),
            max_peer_attempts: 10,
            allow_retry: meta_queue_util < 0.15 && hash_queue_util < 0.15,
        }
    }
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
        assert_eq!(ctrl.max_permits(), 600);

        // Starved downstream, green guardrails, saturated active samples -> scale up.
        let up = ctrl.compute_next_target(200, 180, 100, 4000, 100, 2000, Some(40.0), 0);
        assert_eq!(up, 220);

        // Deadband -> hold.
        let hold = ctrl.compute_next_target(220, 200, 1000, 4000, 800, 2000, Some(50.0), 0);
        assert_eq!(hold, 220);

        // UDP drop -> multiplicative backoff.
        let down = ctrl.compute_next_target(220, 200, 100, 4000, 100, 2000, Some(40.0), 1);
        assert_eq!(down, 187);

        // High metadata queue -> multiplicative backoff.
        let down_mq = ctrl.compute_next_target(200, 190, 100, 4000, 1400, 2000, Some(40.0), 0);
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
}
