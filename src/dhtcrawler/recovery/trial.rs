//! An individual is a sampled hash. Randomize once, before checking resource budgets.
use super::{Event, History, Id, FOLLOW_UP};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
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
pub struct RoundStats {
    lookups_without_signal: u64,
    verified_without_signal: u64,
    lookups: u64,
    tcp_starts: u64,
    verified: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ScheduleStats {
    control: RoundStats,
    reactive: RoundStats,
    after_10m: RoundStats,
    after_20m: RoundStats,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct TrialStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_trial_schedule: Option<ScheduleStats>,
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
    node: Option<SocketAddr>,
    round: u8,
    reactive_sent: bool,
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

    fn take(&mut self, now: Instant, active: usize, reserve: bool) -> bool {
        self.tokens = (self.tokens
            + now
                .saturating_duration_since(self.last_refill)
                .as_secs_f64()
                * REFILL_PER_SECOND)
            .min(BUCKET_CAP);
        self.last_refill = now;
        if self.tokens < 1.0 + f64::from(reserve) || active + usize::from(reserve) >= MAX_ACTIVE {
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
    // Two deadlines per sampled treatment hash, bounded by the cohort limit.
    deadlines: BTreeMap<(Instant, Id), u8>,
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
            deadlines: BTreeMap::new(),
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

    pub(super) fn scheduled(start: Instant) -> Self {
        let mut trial = Self::early(start);
        trial.stats.recovery_trial_schedule = Some(ScheduleStats::default());
        trial
    }

    fn round_stats(&mut self, id: Id) -> Option<&mut RoundStats> {
        let schedule = self.stats.recovery_trial_schedule.as_mut()?;
        let a = self.assignments.get(&id)?;
        Some(match (a.treatment, a.round) {
            (false, _) => &mut schedule.control,
            (true, 0) => &mut schedule.reactive,
            (true, 1) => &mut schedule.after_10m,
            (true, _) => &mut schedule.after_20m,
        })
    }

    pub(super) fn enroll(&mut self, id: Id, event: Event, now: Instant) -> bool {
        !self.early
            && self.assign(
                id,
                usize::from(matches!(event, Event::BlockedAnnounce)),
                now,
            )
    }

    // Randomize before any later sighting, including hashes never sampled again.
    pub(super) fn enroll_failure(&mut self, id: Id, node: SocketAddr, now: Instant) {
        if self.stats.recovery_trial_schedule.is_some() && self.assign(id, 0, now) {
            self.assignments.get_mut(&id).unwrap().node = Some(node);
            for round in 1..=2 {
                let due = now + Duration::from_secs(600 * u64::from(round));
                self.deadlines.insert((due, id), round);
            }
        }
    }

    pub(super) fn enroll_sample(&mut self, id: Id, node: SocketAddr, now: Instant) -> bool {
        if !self.early {
            return false;
        }
        if self.stats.recovery_trial_schedule.is_none() {
            return self.assign(id, 0, now);
        }
        // Both arms retain one Phase 6.2 opportunity within the same follow-up.
        let Some(a) = self.assignments.get_mut(&id) else {
            return false;
        };
        if now >= a.at + FOLLOW_UP {
            return false;
        }
        if a.treatment {
            a.node = Some(node);
        }
        if a.reactive_sent
            || a.pending.is_some()
            || self.querying.contains(&id)
            || self.running.contains_key(&id)
        {
            return false;
        }
        a.reactive_sent = true;
        a.round = 0;
        a.pending = Some(Step::Lookup);
        true
    }

    pub(super) fn due(
        &mut self,
        now: Instant,
        histories: &HashMap<Id, History>,
    ) -> Vec<(Id, SocketAddr)> {
        let mut jobs = Vec::new();
        // Bound work per tick. Never replay missed slots in a burst after a pause.
        for _ in 0..16 {
            let Some((&(due, id), &round)) = self.deadlines.first_key_value() else {
                break;
            };
            if due > now {
                break;
            }
            self.deadlines.pop_first();
            let a = self.assignments.get_mut(&id).unwrap();
            if now.duration_since(due) >= Duration::from_secs(30)
                || now >= a.at + FOLLOW_UP
                || a.pending.is_some()
                || self.querying.contains(&id)
                || self.running.contains_key(&id)
                || !histories.get(&id).is_some_and(|h| {
                    h.succeeded_at.is_none() && !h.banned && !h.truncated && h.active == 0
                })
            {
                continue;
            }
            if let Some(node) = a.node {
                a.round = round;
                a.pending = Some(Step::Lookup);
                jobs.push((id, node));
            }
        }
        jobs
    }

    fn assign(&mut self, id: Id, source: usize, now: Instant) -> bool {
        if self.assignments.contains_key(&id) {
            return false;
        }
        // Mutually exclusive experiments, with permuted pairs in four-hour strata.
        let scheduled = self.stats.recovery_trial_schedule.is_some();
        let sources: &[&str] = if scheduled {
            &["scheduled_failure"]
        } else if self.early {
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
                node: None,
                round: 0,
                reactive_sent: false,
                pending: (treatment && !scheduled).then_some(if self.early {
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
        let without_signal = !self.assignments[&id].reactive_sent;
        if let Some(s) = self.round_stats(id) {
            s.lookups += 1;
            s.lookups_without_signal += u64::from(without_signal);
        }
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
        // A timed probe leaves one token and one worker for reactive recovery.
        let reserve = a.round > 0;
        let allowed = idle
            && if step == Step::Lookup {
                self.udp.take(now, self.querying.len(), reserve)
            } else {
                self.tcp.take(now, self.running.len(), reserve)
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
            if let Some(s) = self.round_stats(id) {
                s.tcp_starts += 1;
            }
        }
    }

    pub(super) fn finish(&mut self, id: Id, success: bool) {
        if let Some(done) = self.running.remove(&id) {
            self.stats.recovery_trial_verified += u64::from(success);
            let without_signal = !self.assignments[&id].reactive_sent;
            if let Some(s) = self.round_stats(id) {
                s.verified += u64::from(success);
                s.verified_without_signal += u64::from(success && without_signal);
            }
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
