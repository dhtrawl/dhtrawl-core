//! Passive, process-local sample of distinct hashes. No peer identities leave the crawler.
use crate::protocol::id::Id;
use std::collections::{hash_map::RandomState, HashMap};
use std::hash::BuildHasher;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DENOMINATOR: u64 = 1024;
const LIMIT: usize = 32_768;
const MAX_ENDPOINTS: usize = 16;
const FOLLOW_UP: Duration = Duration::from_secs(1800);
const COOL_DOWN: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct RecoveryStats {
    pub recovery_sampled_hashes: u64,
    pub recovery_first_failed: u64,
    pub recovery_later_success: u64,
    pub recovery_blocked: u64,
    pub recovery_blocked_announce: u64,
    pub recovery_blocked_values: u64,
    pub recovery_blocked_then_success: u64,
    pub recovery_overflow_events: u64,
    pub recovery_queries: u64,
    pub recovery_queries_after_success: u64,
    pub recovery_skips_success: u64,
    pub recovery_skips_active: u64,
    pub recovery_skips_unknown: u64,
    pub recovery_skips_cooldown: u64,
    pub recovery_skips_repeat: u64,
    pub recovery_skips_untried: u64,
    pub recovery_skips_truncated: u64,
    pub recovery_untried_values: u64,
    pub recovery_untried_announce: u64,
    pub recovery_untried_followed: u64,
    pub recovery_untried_followed_success: u64,
    pub recovery_history_overflow: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Event {
    Failed,
    Success,
    BlockedAnnounce,
    BlockedValues,
}

#[derive(Default)]
struct Cohort {
    // None is a terminal success, retained so a later failure cannot re-enrol it.
    states: HashMap<Id, Option<Failure>>,
    stats: RecoveryStats,
    histories: HashMap<Id, History>,
}

#[derive(Default)]
struct History {
    active: usize,
    attempted: Vec<SocketAddr>,
    truncated: bool,
    untried_at: Option<Instant>,
    succeeded_at: Option<Instant>,
}

struct Failure {
    first: Instant,
    announce: bool,
    values: bool,
}

impl Cohort {
    fn begin(&mut self, id: Id) {
        if self.histories.len() >= LIMIT && !self.histories.contains_key(&id) {
            self.stats.recovery_history_overflow += 1;
            return;
        }
        self.histories.entry(id).or_default().active += 1;
    }

    fn attempted(&mut self, id: Id, peer: SocketAddr) {
        let Some(h) = self.histories.get_mut(&id) else {
            return;
        };
        if h.truncated || h.attempted.contains(&peer) {
            return;
        }
        if h.attempted.len() == MAX_ENDPOINTS {
            h.truncated = true;
        } else {
            h.attempted.push(peer);
        }
    }

    fn query(&mut self, id: Id) {
        self.stats.recovery_queries += 1;
        if matches!(self.states.get(&id), Some(None)) {
            self.stats.recovery_queries_after_success += 1;
        }
    }

    // One mutually exclusive bucket per sampled dedup hit. Count each hash
    // once more at its first eligible signal with an untried endpoint.
    fn classify(&mut self, id: Id, event: Event, peers: &[SocketAddr], now: Instant) {
        let stats = &mut self.stats;
        let history = self.histories.get_mut(&id);
        if matches!(self.states.get(&id), Some(None)) {
            stats.recovery_skips_success += 1;
        } else if history.as_ref().is_some_and(|h| h.active > 0) {
            stats.recovery_skips_active += 1;
        } else if let (Some(Some(f)), Some(h)) = (self.states.get(&id), history) {
            if now.saturating_duration_since(f.first) < COOL_DOWN {
                stats.recovery_skips_cooldown += 1;
            } else if h.truncated {
                stats.recovery_skips_truncated += 1;
            } else if peers.iter().any(|p| !h.attempted.contains(p)) {
                stats.recovery_skips_untried += 1;
                if h.untried_at.is_none() {
                    h.untried_at = Some(now);
                    if matches!(event, Event::BlockedValues) {
                        stats.recovery_untried_values += 1;
                    } else {
                        stats.recovery_untried_announce += 1;
                    }
                }
            } else {
                stats.recovery_skips_repeat += 1;
            }
        } else {
            stats.recovery_skips_unknown += 1;
        }
    }

    fn snapshot(&self, now: Instant) -> RecoveryStats {
        let mut stats = self.stats.clone();
        for h in self.histories.values() {
            let Some(at) = h.untried_at else { continue };
            if now.saturating_duration_since(at) >= FOLLOW_UP {
                stats.recovery_untried_followed += 1;
                if h.succeeded_at.is_some_and(|end| end <= at + FOLLOW_UP) {
                    stats.recovery_untried_followed_success += 1;
                }
            }
        }
        stats
    }

    fn observe(&mut self, id: Id, event: Event, now: Instant, limit: usize) {
        use Event::*;
        if matches!(event, Failed | Success) {
            if let Some(h) = self.histories.get_mut(&id) {
                h.active = h.active.saturating_sub(1);
                if matches!(event, Success) {
                    h.succeeded_at.get_or_insert(now);
                }
            }
        }
        let Some(state) = self.states.get_mut(&id) else {
            if matches!(event, BlockedAnnounce | BlockedValues) {
                return;
            }
            if self.states.len() >= limit {
                self.stats.recovery_overflow_events += 1;
                return;
            }
            self.stats.recovery_sampled_hashes += 1;
            let initial = if matches!(event, Failed) {
                self.stats.recovery_first_failed += 1;
                Some(Failure {
                    first: now,
                    announce: false,
                    values: false,
                })
            } else {
                None
            };
            self.states.insert(id, initial);
            return;
        };
        let Some(failure) = state else { return };
        let blocked = failure.announce || failure.values;
        match event {
            Failed => {}
            Success => {
                self.stats.recovery_later_success += 1;
                if blocked {
                    self.stats.recovery_blocked_then_success += 1;
                }
                *state = None;
            }
            BlockedAnnounce | BlockedValues => {
                if now.saturating_duration_since(failure.first) < COOL_DOWN {
                    return;
                }
                if !blocked {
                    self.stats.recovery_blocked += 1;
                }
                if matches!(event, BlockedAnnounce) && !failure.announce {
                    failure.announce = true;
                    self.stats.recovery_blocked_announce += 1;
                }
                if matches!(event, BlockedValues) && !failure.values {
                    failure.values = true;
                    self.stats.recovery_blocked_values += 1;
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct RecoveryProbe {
    sampler: RandomState,
    cohort: Mutex<Cohort>,
}

impl RecoveryProbe {
    fn sampled(&self, id: Id, f: impl FnOnce(&mut Cohort)) {
        if self.sampler.hash_one(id) % DENOMINATOR == 0 {
            f(&mut self.cohort.lock().unwrap());
        }
    }

    pub(super) fn query(&self, id: Id) {
        self.sampled(id, |c| c.query(id));
    }

    pub(super) fn begin(&self, id: Id) {
        self.sampled(id, |c| c.begin(id));
    }

    pub(super) fn attempted(&self, id: Id, peer: SocketAddr) {
        self.sampled(id, |c| c.attempted(id, peer));
    }

    pub(super) fn blocked(&self, id: Id, event: Event, peers: &[SocketAddr]) {
        self.sampled(id, |c| {
            let now = Instant::now();
            c.classify(id, event, peers, now);
            c.observe(id, event, now, LIMIT);
        });
    }

    pub(super) fn record(&self, id: Id, event: Event) {
        self.sampled(id, |c| c.observe(id, event, Instant::now(), LIMIT));
    }

    pub(super) fn snapshot(&self) -> RecoveryStats {
        self.cohort.lock().unwrap().snapshot(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::{Event::*, *};

    #[test]
    fn counts_distinct_blocked_hashes_and_only_the_first_success() {
        let mut c = Cohort::default();
        let start = Instant::now();
        let late = start + COOL_DOWN;
        let id = Id::ZERO;
        c.observe(id, BlockedValues, start, 1);
        c.observe(id, Failed, start, 1);
        c.observe(id, BlockedAnnounce, late - Duration::from_secs(1), 1);
        assert_eq!(c.stats.recovery_blocked, 0);
        for event in [
            Failed,
            BlockedAnnounce,
            BlockedAnnounce,
            BlockedValues,
            Success,
            Success,
            Failed,
        ] {
            c.observe(id, event, late, 1);
        }
        assert_eq!(c.stats.recovery_first_failed, 1);
        assert_eq!(c.stats.recovery_blocked, 1);
        assert_eq!(c.stats.recovery_blocked_announce, 1);
        assert_eq!(c.stats.recovery_blocked_values, 1);
        assert_eq!(c.stats.recovery_later_success, 1);
        assert_eq!(c.stats.recovery_blocked_then_success, 1);
    }

    #[test]
    fn success_is_terminal_and_overflow_does_not_evict() {
        let mut c = Cohort::default();
        let now = Instant::now();
        c.observe(Id::ZERO, Success, now, 1);
        c.observe(Id([1; 20]), Failed, now, 1);
        c.observe(Id::ZERO, Failed, now, 1);
        assert_eq!(c.stats.recovery_overflow_events, 1);
        assert_eq!(c.stats.recovery_sampled_hashes, 1);
        assert_eq!(c.stats.recovery_first_failed, 0);
    }

    #[test]
    fn immediate_retry_success_does_not_count_as_a_blocked_candidate() {
        let mut c = Cohort::default();
        let now = Instant::now();
        c.observe(Id::ZERO, Failed, now, 1);
        c.observe(Id::ZERO, Success, now, 1);
        c.observe(Id::ZERO, BlockedValues, now + COOL_DOWN, 1);
        assert_eq!(c.stats.recovery_later_success, 1);
        assert_eq!(c.stats.recovery_blocked, 0);
    }

    #[test]
    fn distinguishes_events_from_hashes_and_censors_short_follow_up() {
        let mut c = Cohort::default();
        let id = Id::ZERO;
        let t = Instant::now();
        let late = t + COOL_DOWN;
        let a = "192.0.2.1:1".parse().unwrap();
        let b = "192.0.2.1:2".parse().unwrap();
        c.query(id);
        c.classify(id, BlockedValues, &[a], t);
        c.begin(id);
        c.attempted(id, a);
        c.classify(id, BlockedValues, &[b], t);
        c.observe(id, Failed, t, 1);
        c.classify(id, BlockedValues, &[b], t);
        c.classify(id, BlockedValues, &[a], late);
        c.classify(id, BlockedValues, &[a, b], late);
        c.classify(id, BlockedAnnounce, &[b], late);
        c.begin(id);
        c.observe(id, Success, late + FOLLOW_UP, 1);
        c.query(id);
        c.classify(id, BlockedValues, &[a], late + FOLLOW_UP);
        assert_eq!(
            c.snapshot(late + FOLLOW_UP - Duration::from_secs(1))
                .recovery_untried_followed,
            0
        );
        let s = c.snapshot(late + FOLLOW_UP);
        assert_eq!(
            (s.recovery_queries, s.recovery_queries_after_success),
            (2, 1)
        );
        assert_eq!(
            (
                s.recovery_skips_unknown,
                s.recovery_skips_active,
                s.recovery_skips_cooldown,
                s.recovery_skips_repeat,
                s.recovery_skips_success
            ),
            (1, 1, 1, 1, 1)
        );
        assert_eq!(
            (
                s.recovery_skips_untried,
                s.recovery_untried_values,
                s.recovery_untried_announce
            ),
            (2, 1, 0)
        );
        assert_eq!(
            (
                s.recovery_untried_followed,
                s.recovery_untried_followed_success
            ),
            (1, 1)
        );
    }

    #[test]
    fn truncated_history_and_late_success_do_not_inflate_yield() {
        let mut c = Cohort::default();
        let id = Id::ZERO;
        let t = Instant::now();
        let late = t + COOL_DOWN;
        let b = "192.0.2.2:1".parse().unwrap();
        c.begin(id);
        for port in 1..=MAX_ENDPOINTS + 1 {
            c.attempted(id, format!("192.0.2.1:{port}").parse().unwrap());
        }
        c.observe(id, Failed, t, 2);
        c.classify(id, BlockedValues, &[b], late);
        let other = Id([1; 20]);
        c.begin(other);
        c.observe(other, Failed, t, 2);
        c.classify(other, BlockedAnnounce, &[b], late);
        let end = late + FOLLOW_UP + Duration::from_secs(1);
        c.observe(other, Success, end, 2);
        let s = c.snapshot(end);
        assert_eq!(
            (
                s.recovery_skips_truncated,
                s.recovery_untried_values,
                s.recovery_untried_announce
            ),
            (1, 0, 1)
        );
        assert_eq!(
            (
                s.recovery_untried_followed,
                s.recovery_untried_followed_success
            ),
            (1, 0)
        );
    }
}
