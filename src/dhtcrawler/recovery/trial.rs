//! An individual is a sampled hash. Randomize once, before checking resource budgets.
use super::{Event, History, Id, FOLLOW_UP};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

const MAX_ACTIVE: usize = 4;
const BUCKET_CAP: f64 = 2.0;
const REFILL_PER_SECOND: f64 = 1.0;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Arm {
    assigned: u64,
    followed: u64,
    successful: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stratum {
    source: &'static str,
    from_hour: u64,
    control: Arm,
    treatment: Arm,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct TrialStats {
    pub recovery_trial_control: u64,
    pub recovery_trial_treatment: u64,
    pub recovery_trial_budget_denied: u64,
    pub recovery_trial_stale: u64,
    pub recovery_trial_started: u64,
    pub recovery_trial_tcp_starts: u64,
    pub recovery_trial_verified: u64,
    pub recovery_trial_control_followed: u64,
    pub recovery_trial_control_success: u64,
    pub recovery_trial_treatment_followed: u64,
    pub recovery_trial_treatment_success: u64,
    pub recovery_trial_lookups: u64,
    pub recovery_trial_lookup_ok: u64,
    pub recovery_trial_lookup_values: u64,
    pub recovery_trial_lookup_untried: u64,
    pub recovery_trial_strata: Vec<Stratum>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Lookup,
    Connect,
}

struct Assignment {
    stratum: usize,
    treatment: bool,
    at: Instant,
    pending: Option<Step>,
}

struct Limiter {
    last_refill: Instant,
    tokens: f64,
}

impl Limiter {
    fn new(now: Instant) -> Self {
        Self {
            last_refill: now,
            tokens: BUCKET_CAP,
        }
    }

    fn take(&mut self, now: Instant, active: usize) -> bool {
        self.tokens = (self.tokens
            + now
                .saturating_duration_since(self.last_refill)
                .as_secs_f64()
                * REFILL_PER_SECOND)
            .min(BUCKET_CAP);
        self.last_refill = now;
        if self.tokens < 1.0 || active >= MAX_ACTIVE {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

pub(super) struct Trial {
    start: Instant,
    tcp: Limiter,
    udp: Limiter,
    querying: HashSet<Id>,
    early: bool,
    assignments: HashMap<Id, Assignment>,
    running: HashMap<Id, CancellationToken>,
    stats: TrialStats,
}

impl Trial {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            start: now,
            tcp: Limiter::new(now),
            udp: Limiter::new(now),
            querying: HashSet::new(),
            early: false,
            assignments: HashMap::new(),
            running: HashMap::new(),
            stats: TrialStats::default(),
        }
    }

    pub(super) fn early(start: Instant) -> Self {
        Self {
            early: true,
            ..Self::new(start)
        }
    }

    pub(super) fn enroll(&mut self, id: Id, event: Event, now: Instant) -> bool {
        !self.early
            && self.assign(
                id,
                usize::from(matches!(event, Event::BlockedAnnounce)),
                now,
            )
    }

    pub(super) fn enroll_sample(&mut self, id: Id, now: Instant) -> bool {
        self.early && self.assign(id, 0, now)
    }

    fn assign(&mut self, id: Id, source: usize, now: Instant) -> bool {
        if self.assignments.contains_key(&id) {
            return false;
        }
        // Mutually exclusive experiments, with permuted pairs in four-hour strata.
        let sources: &[&str] = if self.early {
            &["ignored_sample"]
        } else {
            &["values", "announce"]
        };
        let index = (now.duration_since(self.start).as_secs() / 14400).min(5) as usize
            * sources.len()
            + source;
        let strata = &mut self.stats.recovery_trial_strata;
        while strata.len() <= index {
            let i = strata.len();
            strata.push(Stratum {
                source: sources[i % sources.len()],
                from_hour: (i / sources.len() * 4) as u64,
                ..Default::default()
            });
        }
        let s = &mut strata[index];
        let treatment = match s.control.assigned.cmp(&s.treatment.assigned) {
            std::cmp::Ordering::Equal => rand::random(),
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Greater => true,
        };
        if treatment {
            s.treatment.assigned += 1;
            self.stats.recovery_trial_treatment += 1;
        } else {
            s.control.assigned += 1;
            self.stats.recovery_trial_control += 1;
        }
        self.assignments.insert(
            id,
            Assignment {
                stratum: index,
                treatment,
                at: now,
                pending: treatment.then_some(if self.early {
                    Step::Lookup
                } else {
                    Step::Connect
                }),
            },
        );
        treatment
    }

    pub(super) fn deny(&mut self, id: Id) {
        if let Some(a) = self.assignments.get_mut(&id) {
            if a.pending.take().is_some() {
                self.stats.recovery_trial_budget_denied += 1;
            }
        }
    }

    pub(super) fn start_lookup(&mut self, id: Id, valid: bool, idle: bool, now: Instant) -> bool {
        if !self.early || !self.admit(id, valid, idle, now, Step::Lookup) {
            return false;
        }
        self.querying.insert(id);
        self.stats.recovery_trial_lookups += 1;
        true
    }

    // Only an outstanding treatment lookup may authorize the TCP step.
    pub(super) fn finish_lookup(&mut self, id: Id, ok: bool, values: bool, untried: bool) -> bool {
        if !self.querying.remove(&id) {
            return false;
        }
        self.stats.recovery_trial_lookup_ok += u64::from(ok);
        self.stats.recovery_trial_lookup_values += u64::from(values);
        self.stats.recovery_trial_lookup_untried += u64::from(untried);
        self.assignments.get_mut(&id).unwrap().pending = untried.then_some(Step::Connect);
        untried
    }

    fn admit(&mut self, id: Id, valid: bool, idle: bool, now: Instant, step: Step) -> bool {
        let Some(a) = self.assignments.get_mut(&id) else {
            return false;
        };
        if a.pending != Some(step) {
            return false;
        }
        a.pending = None;
        if !valid || now.duration_since(a.at) >= FOLLOW_UP {
            self.stats.recovery_trial_stale += 1;
            return false;
        }
        let allowed = idle
            && if step == Step::Lookup {
                self.udp.take(now, self.querying.len())
            } else {
                self.tcp.take(now, self.running.len())
            };
        if !allowed {
            self.stats.recovery_trial_budget_denied += 1;
        }
        allowed
    }

    pub(super) fn start(&mut self, id: Id, valid: bool, idle: bool, now: Instant) -> bool {
        if !self.admit(id, valid, idle, now, Step::Connect) {
            return false;
        }
        self.running.insert(id, CancellationToken::new());
        self.stats.recovery_trial_started += 1;
        true
    }

    pub(super) fn running(&self, id: Id) -> Option<CancellationToken> {
        self.running.get(&id).cloned()
    }

    pub(super) fn attempted(&mut self, id: Id) {
        if self.running.contains_key(&id) {
            self.stats.recovery_trial_tcp_starts += 1;
        }
    }

    pub(super) fn finish(&mut self, id: Id, success: bool) {
        if let Some(done) = self.running.remove(&id) {
            self.stats.recovery_trial_verified += u64::from(success);
            done.cancel();
        }
    }

    pub(super) fn snapshot(&self, now: Instant, histories: &HashMap<Id, History>) -> TrialStats {
        let mut out = self.stats.clone();
        for (id, a) in &self.assignments {
            let deadline = a.at + FOLLOW_UP;
            if now < deadline {
                continue;
            }
            let success = u64::from(
                histories
                    .get(id)
                    .and_then(|h| h.succeeded_at)
                    .is_some_and(|t| t >= a.at && t <= deadline),
            );
            let s = &mut out.recovery_trial_strata[a.stratum];
            let arm = if a.treatment {
                out.recovery_trial_treatment_followed += 1;
                out.recovery_trial_treatment_success += success;
                &mut s.treatment
            } else {
                out.recovery_trial_control_followed += 1;
                out.recovery_trial_control_success += success;
                &mut s.control
            };
            arm.followed += 1;
            arm.successful += success;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn random_pairs_are_balanced_and_denials_stay_in_denominator() {
        let now = Instant::now();
        let mut t = Trial::new(now);
        let mut histories = HashMap::new();
        for i in 0..8 {
            let id = Id([i; 20]);
            let event = if i % 4 < 2 {
                Event::BlockedValues
            } else {
                Event::BlockedAnnounce
            };
            let at = now + Duration::from_secs(if i < 4 { 0 } else { 14400 });
            let treatment = t.enroll(id, event, at);
            assert!(!t.enroll(id, event, at));
            if treatment {
                t.deny(id);
                t.deny(id);
            }
            // Natural successes count for both arms, but late successes do not.
            let success = at + FOLLOW_UP + Duration::from_secs(u64::from(!treatment));
            histories.insert(
                id,
                History {
                    succeeded_at: Some(success),
                    ..Default::default()
                },
            );
        }
        let early = t.snapshot(now + FOLLOW_UP, &histories);
        assert_eq!(early.recovery_trial_treatment_followed, 2);
        let s = t.snapshot(now + Duration::from_secs(16200), &histories);
        assert_eq!(s.recovery_trial_treatment, 4);
        assert_eq!(s.recovery_trial_budget_denied, 4);
        assert_eq!(s.recovery_trial_control_followed, 4);
        assert_eq!(s.recovery_trial_control_success, 0);
        assert_eq!(s.recovery_trial_treatment_success, 4);
        assert!(s
            .recovery_trial_strata
            .iter()
            .all(|g| g.control.assigned == 1 && g.treatment.assigned == 1));
    }

    #[test]
    fn limits_burst_rate_and_concurrency_and_never_reuses_an_assignment() {
        let now = Instant::now();
        let mut t = Trial::new(now);
        let ids: Vec<_> = (0..14)
            .map(|i| Id([i; 20]))
            .filter(|id| t.enroll(*id, Event::BlockedValues, now))
            .collect();
        for i in 0..2 {
            assert!(t.start(ids[i], true, true, now));
            assert!(!t.start(ids[i], true, true, now));
        }
        assert!(!t.start(ids[2], true, true, now));
        for i in 3..5 {
            assert!(t.start(ids[i], true, true, now + Duration::from_secs(i as u64)));
        }
        let later = now + Duration::from_secs(8);
        assert!(!t.start(ids[5], true, true, later));
        let done = t.running(ids[0]).unwrap();
        t.attempted(ids[0]);
        t.finish(ids[0], true);
        assert!(done.is_cancelled());
        assert!(t.start(ids[6], true, true, later));
        assert_eq!(t.stats.recovery_trial_budget_denied, 2);
        assert_eq!(t.stats.recovery_trial_tcp_starts, 1);
        assert_eq!(t.stats.recovery_trial_verified, 1);
    }
}
