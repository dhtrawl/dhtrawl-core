//! Passive, process-local sample of distinct hashes. No peer identities leave the crawler.
use crate::protocol::id::Id;
use std::collections::{hash_map::RandomState, HashMap};
use std::hash::BuildHasher;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DENOMINATOR: u64 = 1024;
const LIMIT: usize = 32_768;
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
}

struct Failure {
    first: Instant,
    announce: bool,
    values: bool,
}

impl Cohort {
    fn observe(&mut self, id: Id, event: Event, now: Instant, limit: usize) {
        use Event::*;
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
    pub(super) fn record(&self, id: Id, event: Event) {
        if self.sampler.hash_one(id) % DENOMINATOR == 0 {
            let mut cohort = self.cohort.lock().unwrap();
            cohort.observe(id, event, Instant::now(), LIMIT);
        }
    }

    pub(super) fn snapshot(&self) -> RecoveryStats {
        self.cohort.lock().unwrap().stats.clone()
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
}
