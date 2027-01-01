//! A second DHT answer can add a fresh endpoint to a live metadata job.
//! No timer jobs, new lookups, or raw identifiers in exported counters.
use crate::protocol::id::Id;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const LIMIT: usize = 4096;
const MAX_PEERS: usize = 32;
const FOLLOW: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct MergeStats {
    pub merge_pending_peak: u64,
    pub merge_overflow: u64,
    pub merge_live_replies: u64,
    pub merge_fresh: u64,
    pub merge_capped: u64,
    pub merge_control: u64,
    pub merge_treatment: u64,
    pub merge_denied: u64,
    pub merge_tcp: u64,
    pub merge_verified: u64,
    pub merge_control_followed: u64,
    pub merge_treatment_followed: u64,
    pub merge_control_success: u64,
    pub merge_treatment_success: u64,
    pub merge_pairs: u64,
    pub merge_treatment_only: u64,
    pub merge_control_only: u64,
    pub merge_elapsed_us: u64,
}

struct Outcome {
    treatment: bool,
    deadline: Instant,
    success: bool,
}

#[derive(Default)]
struct State {
    pending: HashMap<Id, Vec<SocketAddr>>,
    outcomes: HashMap<Id, Outcome>,
    order: VecDeque<Id>,
    // Adjacent eligible failures get opposite assignments in random order.
    next: Option<bool>,
    first: Option<(bool, bool)>,
    stats: MergeStats,
}
impl State {
    fn mature(&mut self, now: Instant) {
        while let Some(id) = self.order.front().copied() {
            if self.outcomes[&id].deadline > now {
                break;
            }
            self.order.pop_front();
            let a = self.outcomes.remove(&id).unwrap();
            let s = &mut self.stats;
            if a.treatment {
                s.merge_treatment_followed += 1;
                s.merge_treatment_success += u64::from(a.success);
            } else {
                s.merge_control_followed += 1;
                s.merge_control_success += u64::from(a.success);
            }
            if let Some((treatment, ok)) = self.first.take() {
                let (t, c) = if treatment {
                    (ok, a.success)
                } else {
                    (a.success, ok)
                };
                s.merge_pairs += 1;
                s.merge_treatment_only += u64::from(t && !c);
                s.merge_control_only += u64::from(!t && c);
            } else {
                self.first = Some((a.treatment, a.success));
            }
        }
    }
    fn enroll(&mut self, id: Id, now: Instant) -> bool {
        self.mature(now);
        if self.outcomes.len() >= LIMIT || self.outcomes.contains_key(&id) {
            self.stats.merge_overflow += 1;
            return false;
        }
        let treatment = self.next.take().unwrap_or_else(|| {
            let pick = rand::random::<bool>();
            self.next = Some(!pick);
            pick
        });
        if treatment {
            self.stats.merge_treatment += 1;
        } else {
            self.stats.merge_control += 1;
        }
        self.outcomes.insert(
            id,
            Outcome {
                treatment,
                deadline: now + FOLLOW,
                success: false,
            },
        );
        self.order.push_back(id);
        treatment
    }
}

pub(super) struct PeerMerge {
    state: Mutex<State>,
    pub(super) slots: Semaphore,
}
impl Default for PeerMerge {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            slots: Semaphore::new(8),
        }
    }
}
impl PeerMerge {
    pub(super) fn track(&self, id: Id) {
        let mut s = self.state.lock().unwrap();
        if s.pending.len() >= LIMIT {
            s.stats.merge_overflow += 1;
            return;
        }
        s.pending.entry(id).or_default();
        s.stats.merge_pending_peak = s.stats.merge_pending_peak.max(s.pending.len() as u64);
    }
    pub(super) fn offer(&self, id: Id, peers: &[SocketAddr]) {
        let mut s = self.state.lock().unwrap();
        if let Some(extra) = s.pending.get_mut(&id) {
            for p in peers {
                if extra.len() == MAX_PEERS {
                    break;
                }
                if !extra.contains(p) {
                    extra.push(*p);
                }
            }
            s.stats.merge_live_replies += 1;
        }
    }
    pub(super) fn choose(
        &self,
        id: Id,
        seen: &HashSet<SocketAddr>,
        room: bool,
        usable: impl Fn(SocketAddr) -> bool,
    ) -> Option<SocketAddr> {
        // Remove before checking the failed-peer cache to avoid nesting its lock.
        let peers = self.state.lock().unwrap().pending.remove(&id)?;
        let fresh = peers
            .into_iter()
            .find(|p| !seen.contains(p) && usable(*p))?;
        let mut s = self.state.lock().unwrap();
        s.stats.merge_fresh += 1;
        if !room {
            s.stats.merge_capped += 1;
            return None;
        }
        s.enroll(id, Instant::now()).then_some(fresh)
    }
    pub(super) fn denied(&self) {
        self.state.lock().unwrap().stats.merge_denied += 1;
    }
    pub(super) fn connect(&self) {
        self.state.lock().unwrap().stats.merge_tcp += 1;
    }
    pub(super) fn elapsed(&self, d: Duration) {
        self.state.lock().unwrap().stats.merge_elapsed_us += d.as_micros() as u64;
    }
    pub(super) fn verified(&self) {
        self.state.lock().unwrap().stats.merge_verified += 1;
    }
    pub(super) fn complete(&self, id: Id, initial: bool, success: bool) {
        let mut s = self.state.lock().unwrap();
        if initial {
            s.pending.remove(&id);
        }
        if success {
            if let Some(a) = s.outcomes.get_mut(&id) {
                if Instant::now() <= a.deadline {
                    a.success = true;
                }
            }
        }
    }
    pub(super) fn snapshot(&self) -> MergeStats {
        let mut s = self.state.lock().unwrap();
        s.mature(Instant::now());
        s.stats.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_live_jobs_with_spare_attempts_and_distinct_endpoints_enroll() {
        let t = PeerMerge::default();
        let a = "192.0.2.1:1".parse().unwrap();
        let b = "192.0.2.2:1".parse().unwrap();
        let c = "192.0.2.3:1".parse().unwrap();
        let seen = HashSet::from([a]);
        for n in 0..4 {
            let id = Id([n; 20]);
            t.offer(id, &[b]);
            t.track(id);
            t.offer(id, &[a, b, c, c]);
            let chosen = t.choose(id, &seen, n > 1, |p| p != b);
            if let Some(p) = chosen {
                assert_eq!(p, c);
            }
            assert!(t.choose(id, &seen, true, |_| true).is_none());
        }
        let s = t.snapshot();
        assert_eq!(
            (
                s.merge_fresh,
                s.merge_capped,
                s.merge_control,
                s.merge_treatment
            ),
            (4, 2, 1, 1)
        );
    }
    #[test]
    fn paired_follow_up_counts_natural_retries_and_excludes_early_cutoffs() {
        let mut s = State::default();
        let now = Instant::now();
        for i in 0..4 {
            let id = Id([i; 20]);
            let arm = s.enroll(id, now);
            s.outcomes.get_mut(&id).unwrap().success = arm || i >= 2;
        }
        s.mature(now + FOLLOW - Duration::from_millis(1));
        assert_eq!(s.stats.merge_pairs, 0);
        s.mature(now + FOLLOW);
        assert_eq!(
            (
                s.stats.merge_pairs,
                s.stats.merge_treatment_only,
                s.stats.merge_control_only
            ),
            (2, 1, 0)
        );
        assert_eq!(s.stats.merge_control_success, 1);
        assert!(s.outcomes.is_empty());
    }
    #[test]
    fn complete_drops_candidates_and_never_reopens_the_job() {
        let t = PeerMerge::default();
        t.track(Id::ZERO);
        t.complete(Id::ZERO, true, true);
        t.offer(Id::ZERO, &["192.0.2.1:1".parse().unwrap()]);
        assert_eq!(t.snapshot().merge_live_replies, 0);
    }
}
