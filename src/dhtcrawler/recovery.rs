//! Process-local hash sampling with an optional randomized, bounded recovery trial.
//! Only aggregate counters are exported.
mod trial;
use crate::protocol::id::Id;
use std::collections::{hash_map::RandomState, HashMap};
use std::hash::BuildHasher;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use trial::{Trial, TrialStats};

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
    #[serde(flatten)]
    pub trial: Option<TrialStats>,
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
    trial: Option<Trial>,
    budget_until: Option<Instant>,
}

#[derive(Default)]
struct History {
    active: usize,
    banned: bool,
    recovered: bool,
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

    fn candidate(
        &mut self,
        id: Id,
        event: Event,
        peers: &[SocketAddr],
        now: Instant,
    ) -> Option<SocketAddr> {
        self.classify(id, event, peers, now);
        self.observe(id, event, now, LIMIT);
        let history = self.eligible(id, now)?;
        let peer = *peers.iter().find(|p| !history.attempted.contains(p))?;
        self.trial.as_mut()?.enroll(id, event, now).then_some(peer)
    }

    fn eligible(&self, id: Id, now: Instant) -> Option<&History> {
        let history = self.histories.get(&id)?;
        let failure = self.states.get(&id)?.as_ref()?;
        (history.active == 0
            && !history.banned
            && !history.truncated
            && !history.attempted.is_empty()
            && now.saturating_duration_since(failure.first) >= COOL_DOWN)
            .then_some(history)
    }

    fn ignored_sample(&mut self, id: Id, node: SocketAddr, now: Instant) -> bool {
        self.eligible(id, now).is_some()
            && self
                .trial
                .as_mut()
                .is_some_and(|t| t.enroll_sample(id, node, now))
    }

    fn start_lookup(&mut self, id: Id, idle: bool, now: Instant) -> bool {
        let valid = self.eligible(id, now).is_some();
        let budget = idle && self.budget_until.is_some_and(|end| now < end);
        self.trial
            .as_mut()
            .is_some_and(|t| t.start_lookup(id, valid, budget, now))
    }

    fn finish_lookup(&mut self, id: Id, peers: Option<&[SocketAddr]>) -> Option<SocketAddr> {
        let values = peers.unwrap_or_default();
        let peer = self
            .histories
            .get(&id)
            .and_then(|h| values.iter().find(|p| !h.attempted.contains(p)).copied());
        if self.trial.as_mut()?.finish_lookup(
            id,
            peers.is_some(),
            !values.is_empty(),
            peer.is_some(),
        ) {
            peer
        } else {
            None
        }
    }

    fn start_trial(&mut self, id: Id, peer: SocketAddr, idle: bool, now: Instant) -> bool {
        let valid = matches!(self.states.get(&id), Some(Some(_)))
            && self.histories.get(&id).is_some_and(|h| {
                !h.banned && !h.truncated && h.active == 0 && !h.attempted.contains(&peer)
            });
        let budget = idle && self.budget_until.is_some_and(|end| now < end);
        if self
            .trial
            .as_mut()
            .is_some_and(|t| t.start(id, valid, budget, now))
        {
            self.begin(id);
            true
        } else {
            false
        }
    }

    fn snapshot(&self, now: Instant) -> RecoveryStats {
        let mut stats = self.stats.clone();
        stats.trial = self
            .trial
            .as_ref()
            .map(|t| t.snapshot(now, &self.histories));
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

    fn record_result(&mut self, id: Id, event: Event, node: Option<SocketAddr>, now: Instant) {
        let first_failure = matches!(event, Event::Failed) && !self.states.contains_key(&id);
        self.observe(id, event, now, LIMIT);
        if let Some(t) = &mut self.trial {
            if first_failure && matches!(self.states.get(&id), Some(Some(_))) {
                if let Some(source) = node.filter(|_| {
                    self.histories
                        .get(&id)
                        .is_some_and(|h| !h.banned && !h.truncated && !h.attempted.is_empty())
                }) {
                    t.enroll_failure(id, source, now);
                }
            }
            if matches!(event, Event::Success) && t.running(id).is_some() {
                if let Some(h) = self.histories.get_mut(&id) {
                    h.recovered = true;
                }
            }
            t.finish(id, matches!(event, Event::Success));
        }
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
    pub(super) fn new(trial: bool) -> Self {
        let mut cohort = Cohort::default();
        cohort.trial = trial.then(|| Trial::new(Instant::now()));
        Self {
            sampler: RandomState::new(),
            cohort: Mutex::new(cohort),
        }
    }

    pub(super) fn early() -> Self {
        let mut probe = Self::default();
        probe.cohort.get_mut().unwrap().trial = Some(Trial::early(Instant::now()));
        probe
    }

    pub(super) fn scheduled() -> Self {
        let mut probe = Self::default();
        probe.cohort.get_mut().unwrap().trial = Some(Trial::scheduled(Instant::now()));
        probe
    }

    pub(super) fn due(&self) -> Vec<(Id, SocketAddr)> {
        let mut cohort = self.cohort.lock().unwrap();
        let Cohort {
            trial, histories, ..
        } = &mut *cohort;
        trial
            .as_mut()
            .map(|t| t.due(Instant::now(), histories))
            .unwrap_or_default()
    }

    pub(super) fn ignored_sample(&self, id: Id, node: SocketAddr) -> bool {
        let mut send = false;
        self.sampled(id, |c| send = c.ignored_sample(id, node, Instant::now()));
        send
    }

    pub(super) fn start_lookup(&self, id: Id, idle: bool) -> bool {
        self.cohort
            .lock()
            .unwrap()
            .start_lookup(id, idle, Instant::now())
    }

    pub(super) fn finish_lookup(&self, id: Id, peers: Option<&[SocketAddr]>) -> Option<SocketAddr> {
        self.cohort.lock().unwrap().finish_lookup(id, peers)
    }

    #[cfg(test)]
    pub(super) fn seed_sampled_failure(&self, id: Id, peer: SocketAddr) -> bool {
        let mut sampled = false;
        self.sampled(id, |c| {
            c.begin(id);
            c.attempted(id, peer);
            c.observe(id, Event::Failed, Instant::now() - COOL_DOWN, LIMIT);
            sampled = true;
        });
        sampled
    }

    pub(super) fn update_budget(&self, healthy: bool) {
        self.cohort.lock().unwrap().budget_until =
            healthy.then(|| Instant::now() + Duration::from_secs(10));
    }

    pub(super) fn deny(&self, id: Id) {
        if let Some(t) = &mut self.cohort.lock().unwrap().trial {
            t.deny(id);
        }
    }

    pub(super) fn start_trial(&self, id: Id, peer: SocketAddr, idle: bool) -> bool {
        self.cohort
            .lock()
            .unwrap()
            .start_trial(id, peer, idle, Instant::now())
    }

    pub(super) fn ban(&self, id: Id) {
        self.sampled(id, |c| {
            if let Some(h) = c.histories.get_mut(&id) {
                h.banned = true;
            }
        });
    }

    fn sampled(&self, id: Id, f: impl FnOnce(&mut Cohort)) {
        if self.sampler.hash_one(id) % DENOMINATOR == 0 {
            f(&mut self.cohort.lock().unwrap());
        }
    }

    pub(super) fn query(&self, id: Id) {
        self.sampled(id, |c| c.query(id));
    }

    // A late ordinary job waits for the one in-progress trial, then runs only
    // if the trial failed. Do not hold a synchronous lock across an await.
    pub(super) async fn begin(&self, id: Id) -> bool {
        if self.sampler.hash_one(id) % DENOMINATOR != 0 {
            return true;
        }
        loop {
            let done = {
                let mut c = self.cohort.lock().unwrap();
                if c.histories.get(&id).is_some_and(|h| h.recovered) {
                    return false;
                }
                if let Some(done) = c.trial.as_ref().and_then(|t| t.running(id)) {
                    done
                } else {
                    c.begin(id);
                    return true;
                }
            };
            done.cancelled().await;
        }
    }

    pub(super) fn attempted(&self, id: Id, peer: SocketAddr) {
        self.sampled(id, |c| {
            c.attempted(id, peer);
            if let Some(t) = &mut c.trial {
                t.attempted(id);
            }
        });
    }

    pub(super) fn blocked(&self, id: Id, event: Event, peers: &[SocketAddr]) -> Option<SocketAddr> {
        let mut peer = None;
        self.sampled(id, |c| peer = c.candidate(id, event, peers, Instant::now()));
        peer
    }

    pub(super) fn record(&self, id: Id, event: Event, node: Option<SocketAddr>) {
        self.sampled(id, |c| c.record_result(id, event, node, Instant::now()));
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

    #[test]
    fn trial_only_admits_fresh_eligible_endpoints_and_rechecks_at_start() {
        let now = Instant::now();
        let first = now - COOL_DOWN;
        let old = "192.0.2.1:10".parse().unwrap();
        let new = "192.0.2.1:11".parse().unwrap();
        let mut c = Cohort {
            trial: Some(Trial::new(first)),
            budget_until: Some(now + Duration::from_secs(1)),
            ..Default::default()
        };
        let mut selected = Vec::new();
        for i in 0..6 {
            let id = Id([i; 20]);
            c.begin(id);
            c.attempted(id, old);
            c.observe(id, Failed, first, LIMIT);
            assert!(c
                .candidate(id, BlockedValues, &[new], now - Duration::from_secs(1))
                .is_none());
            assert!(c.candidate(id, BlockedValues, &[old], now).is_none());
            if let Some(p) = c.candidate(id, BlockedValues, &[old, new], now) {
                assert_eq!(p, new);
                selected.push(id);
            }
            assert!(c.candidate(id, BlockedAnnounce, &[new], now).is_none());
        }
        assert_eq!(selected.len(), 3);
        c.begin(selected[0]);
        assert!(!c.start_trial(selected[0], new, true, now));
        assert!(c.start_trial(selected[1], new, true, now));
        assert!(!c.start_trial(selected[2], new, true, now + Duration::from_secs(1)));
        let s = c.snapshot(now).trial.unwrap();
        assert_eq!(s.recovery_trial_stale, 1);
        assert_eq!(s.recovery_trial_budget_denied, 1);
        assert_eq!(s.recovery_trial_started, 1);
    }

    #[test]
    fn incomplete_or_forbidden_histories_cannot_enter_trial() {
        let now = Instant::now();
        let mut c = Cohort {
            trial: Some(Trial::new(now)),
            ..Default::default()
        };
        for i in 0..5 {
            let id = Id([i; 20]);
            c.begin(id);
            if i != 0 {
                c.attempted(id, "192.0.2.2:10".parse().unwrap());
            }
            c.observe(id, if i == 1 { Success } else { Failed }, now, LIMIT);
            let h = c.histories.get_mut(&id).unwrap();
            h.truncated = i == 2;
            h.banned = i == 3;
            if i == 4 {
                c.begin(id);
            }
            c.candidate(
                id,
                BlockedAnnounce,
                &["192.0.2.3:10".parse().unwrap()],
                now + COOL_DOWN,
            );
        }
        let s = c.snapshot(now + COOL_DOWN).trial.unwrap();
        assert_eq!(s.recovery_trial_control + s.recovery_trial_treatment, 0);
    }

    fn scheduled_pair(first: Instant) -> (Cohort, SocketAddr, SocketAddr) {
        let node = "192.0.2.7:6881".parse().unwrap();
        let peer = "192.0.2.8:6881".parse().unwrap();
        let mut c = Cohort {
            trial: Some(Trial::scheduled(first)),
            budget_until: Some(first + FOLLOW_UP),
            ..Default::default()
        };
        for n in 0..2 {
            let id = Id([n; 20]);
            c.begin(id);
            c.attempted(id, peer);
            c.record_result(id, Failed, Some(node), first);
        }
        (c, node, peer)
    }

    #[test]
    fn scheduled_recovery_reaches_unseen_hashes_and_never_repeats_a_peer() {
        let first = Instant::now();
        let (mut c, node, old) = scheduled_pair(first);
        let next = "192.0.2.9:6881".parse().unwrap();
        let last = "192.0.2.10:6881".parse().unwrap();
        let ten = first + Duration::from_secs(600);
        let twenty = first + Duration::from_secs(1200);
        let t = c.trial.as_mut().unwrap();
        assert!(t
            .due(ten - Duration::from_millis(1), &c.histories)
            .is_empty());
        let jobs = t.due(ten, &c.histories);
        assert_eq!(jobs.len(), 1);
        let (id, source) = jobs[0];
        assert_eq!(source, node);
        assert!(t.due(ten, &c.histories).is_empty());
        assert!(c.start_lookup(id, true, ten));
        assert_eq!(c.finish_lookup(id, Some(&[old, next])), Some(next));
        assert!(c.start_trial(id, next, true, ten));
        c.attempted(id, next);
        c.trial.as_mut().unwrap().attempted(id);
        c.record_result(id, Failed, None, ten);
        assert_eq!(c.trial.as_mut().unwrap().due(twenty, &c.histories), jobs);
        assert!(c.start_lookup(id, true, twenty));
        assert_eq!(c.finish_lookup(id, Some(&[old, next, last])), Some(last));
        assert!(c.start_trial(id, last, true, twenty));
        c.attempted(id, last);
        c.trial.as_mut().unwrap().attempted(id);
        c.record_result(id, Success, None, twenty);
        assert!(!c.ignored_sample(id, node, twenty));
        assert_eq!(
            c.snapshot(twenty)
                .trial
                .unwrap()
                .recovery_trial_treatment_followed,
            0
        );
        let s = c.snapshot(first + FOLLOW_UP).trial.unwrap();
        assert_eq!(
            (
                s.recovery_trial_treatment_success,
                s.recovery_trial_control_success
            ),
            (1, 0)
        );
        let rounds = serde_json::to_value(s).unwrap();
        let r = &rounds["recovery_trial_schedule"];
        assert_eq!(r["after_10m"]["tcp_starts"], 1);
        assert_eq!(r["after_20m"]["verified_without_signal"], 1);
        assert_eq!(r["control"]["lookups"], 0);
    }

    #[test]
    fn scheduled_arms_share_one_reactive_chance_and_keep_the_original_deadlines() {
        let first = Instant::now();
        let (mut c, node, _) = scheduled_pair(first);
        let newer = "192.0.2.99:6881".parse().unwrap();
        let ten = first + Duration::from_secs(600);
        let twenty = first + Duration::from_secs(1200);
        for i in 0..2 {
            let id = Id([i; 20]);
            assert!(!c.ignored_sample(id, node, first));
            assert!(c.ignored_sample(id, node, first + COOL_DOWN));
            assert!(c.start_lookup(id, true, first + COOL_DOWN));
            assert!(c.finish_lookup(id, None).is_none());
            assert!(!c.ignored_sample(id, newer, first + COOL_DOWN));
        }
        let jobs = c.trial.as_mut().unwrap().due(ten, &c.histories);
        assert_eq!(jobs.len(), 1);
        let (id, source) = jobs[0];
        assert_eq!(source, newer);
        assert!(!c.start_lookup(id, false, ten));
        c.begin(id);
        c.record_result(id, Success, None, ten);
        assert!(c
            .trial
            .as_mut()
            .unwrap()
            .due(twenty, &c.histories)
            .is_empty());
        let s = c.snapshot(first + FOLLOW_UP).trial.unwrap();
        assert_eq!(s.recovery_trial_budget_denied, 1);
        assert_eq!(s.recovery_trial_treatment_success, 1);
        assert_eq!(s.recovery_trial_verified, 0);
        assert_eq!(s.recovery_trial_lookups, 2);
    }

    #[test]
    fn scheduled_skips_missing_sources_expired_jobs_and_overlap() {
        let first = Instant::now();
        let (mut c, node, peer) = scheduled_pair(first);
        let ten = first + Duration::from_secs(600);
        let twenty = first + Duration::from_secs(1200);
        let id = Id([9; 20]);
        c.begin(id);
        c.attempted(id, peer);
        c.record_result(id, Failed, None, first);
        assert!(!c.ignored_sample(id, node, ten));
        let t = c.trial.as_mut().unwrap();
        assert!(t
            .due(ten + Duration::from_secs(31), &c.histories)
            .is_empty());
        for i in 0..2 {
            assert!(c.ignored_sample(Id([i; 20]), node, twenty));
        }
        let t = c.trial.as_mut().unwrap();
        assert!(t.due(twenty, &c.histories).is_empty());
        assert_eq!(
            t.snapshot(first + FOLLOW_UP, &c.histories)
                .recovery_trial_control_followed,
            1
        );
        assert!(!c.start_lookup(Id::ZERO, true, first + FOLLOW_UP));
    }

    #[test]
    fn early_trial_randomizes_once_and_only_allows_one_fresh_peer_after_a_lookup() {
        let first = Instant::now();
        let now = first + COOL_DOWN;
        let old = "192.0.2.1:1".parse().unwrap();
        let new = "192.0.2.2:2".parse().unwrap();
        let mut c = Cohort {
            trial: Some(Trial::early(first)),
            budget_until: Some(now + Duration::from_secs(5)),
            ..Default::default()
        };
        let mut selected = Vec::new();
        for i in 0..10 {
            let id = Id([i; 20]);
            assert!(!c.ignored_sample(id, old, now));
            c.begin(id);
            c.attempted(id, old);
            c.observe(id, Failed, first, LIMIT);
            assert!(!c.ignored_sample(id, old, now - Duration::from_secs(1)));
            assert!(c.candidate(id, BlockedValues, &[new], now).is_none());
            if c.ignored_sample(id, old, now) {
                selected.push(id);
            } else {
                assert!(!c.start_lookup(id, true, now));
            }
            assert!(!c.ignored_sample(id, old, now));
            assert!(!c.start_trial(id, new, true, now));
        }
        assert_eq!(selected.len(), 5);
        let id = selected[0];
        assert!(c.start_lookup(id, true, now));
        assert!(!c.start_lookup(id, true, now));
        assert_eq!(c.finish_lookup(id, Some(&[old, new])), Some(new));
        assert_eq!(c.finish_lookup(id, Some(&[new])), None);
        assert!(!c.start_lookup(id, true, now));
        assert!(c.start_trial(id, new, true, now));
        assert!(c.trial.as_ref().unwrap().running(id).is_some());
        assert!(!c.start_trial(id, new, true, now));

        assert!(c.start_lookup(selected[1], true, now));
        assert_eq!(c.finish_lookup(selected[1], Some(&[old])), None);
        assert!(!c.start_trial(selected[1], new, true, now));
        assert!(!c.start_lookup(selected[2], true, now)); // exhausted burst
        c.observe(selected[3], Success, now, LIMIT);
        assert!(!c.start_lookup(selected[3], true, now));
        assert!(!c.start_lookup(selected[4], true, now + Duration::from_secs(6))); // health expired
        let s = c.snapshot(now + FOLLOW_UP).trial.unwrap();
        assert_eq!(s.recovery_trial_lookups, 2);
        assert_eq!(s.recovery_trial_lookup_ok, 2);
        assert_eq!(s.recovery_trial_lookup_values, 2);
        assert_eq!(s.recovery_trial_lookup_untried, 1);
        assert_eq!(s.recovery_trial_budget_denied, 2);
        assert_eq!(s.recovery_trial_stale, 1);
        assert_eq!(s.recovery_trial_treatment_followed, 5);
        assert_eq!(s.recovery_trial_control_followed, 5);
    }
}
