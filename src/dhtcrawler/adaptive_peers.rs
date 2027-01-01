//! Budget-neutral first-job experiment. Only aggregate statistics leave the process.
use crate::protocol::id::Id;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CACHE: usize = 32_768;
const JOBS: usize = 4096;
const EXTRA: usize = 32;
const FOLLOW: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct AdaptiveStats {
    pub adaptive_control: u64,
    pub adaptive_treatment: u64,
    pub adaptive_control_tcp: u64,
    pub adaptive_treatment_tcp: u64,
    pub adaptive_control_budget: u64,
    pub adaptive_treatment_budget: u64,
    pub adaptive_control_paired_success: u64,
    pub adaptive_treatment_paired_success: u64,
    pub adaptive_pairs: u64,
    pub adaptive_treatment_only: u64,
    pub adaptive_control_only: u64,
    pub adaptive_v4_pairs: u64,
    pub adaptive_v6_pairs: u64,
    pub adaptive_fresh_replies: u64,
    pub adaptive_reordered: u64,
    pub adaptive_tail_promoted: u64,
    pub adaptive_reply_promoted: u64,
    pub adaptive_tail_won: u64,
    pub adaptive_reply_won: u64,
    pub adaptive_history_hits: u64,
    pub adaptive_v4_labels: u64,
    pub adaptive_v6_labels: u64,
    pub adaptive_v4_wins: u64,
    pub adaptive_v6_wins: u64,
    pub adaptive_frontier_updates: u64,
    pub adaptive_prefer_v6: u64,
    pub adaptive_prefer_v4: u64,
    pub adaptive_overflow: u64,
    pub adaptive_history_peak: u64,
    pub adaptive_pending_peak: u64,
}

#[derive(Clone, Copy, Default)]
struct Record {
    success: f64,
    total: f64,
}
impl Record {
    fn update(&mut self, ok: bool, decay: f64) {
        self.total = self.total * decay + 1.;
        self.success = self.success * decay + f64::from(ok);
    }
    fn mean(self, prior: f64, strength: f64) -> f64 {
        (self.success + strength * prior) / (self.total + strength)
    }
}

#[derive(Default)]
struct Model {
    peers: HashMap<SocketAddr, Record>,
    fifo: VecDeque<SocketAddr>,
    families: [Record; 2],
}
impl Model {
    fn update(&mut self, peer: SocketAddr, ok: bool) {
        self.families[usize::from(peer.is_ipv6())].update(ok, 0.999);
        if !self.peers.contains_key(&peer) {
            if self.fifo.len() == CACHE {
                self.peers.remove(&self.fifo.pop_front().unwrap());
            }
            self.fifo.push_back(peer);
        }
        self.peers.entry(peer).or_default().update(ok, 0.9);
    }
    fn score(&self, p: SocketAddr) -> f64 {
        let prior = self.families[usize::from(p.is_ipv6())].mean(0.1, 20.);
        self.peers.get(&p).map_or(prior, |r| r.mean(prior, 3.))
    }
}

struct Observation {
    treatment: bool,
    at: Instant,
    success: bool,
}

#[derive(Default)]
struct State {
    model: Model,
    // New hashes and delayed verified first resolutions by original sample family.
    sources: [Record; 2],
    pending: HashMap<Id, Vec<SocketAddr>>,
    outcomes: HashMap<Id, Observation>,
    order: [VecDeque<Id>; 2],
    next: [Option<bool>; 2],
    stats: AdaptiveStats,
}
impl State {
    fn mature(&mut self, now: Instant) {
        for f in 0..2 {
            let q = &mut self.order[f];
            while q.len() >= 2 && now >= self.outcomes[&q[1]].at + FOLLOW {
                let a = self.outcomes.remove(&q.pop_front().unwrap()).unwrap();
                let b = self.outcomes.remove(&q.pop_front().unwrap()).unwrap();
                debug_assert_ne!(a.treatment, b.treatment);
                let (t, c) = if a.treatment {
                    (a.success, b.success)
                } else {
                    (b.success, a.success)
                };
                let s = &mut self.stats;
                s.adaptive_pairs += 1;
                s.adaptive_v4_pairs += u64::from(f == 0);
                s.adaptive_v6_pairs += u64::from(f == 1);
                s.adaptive_treatment_paired_success += u64::from(t);
                s.adaptive_control_paired_success += u64::from(c);
                s.adaptive_treatment_only += u64::from(t && !c);
                s.adaptive_control_only += u64::from(!t && c);
            }
        }
    }
    fn assign(&mut self, id: Id, f: usize, budget: usize, now: Instant) -> Option<bool> {
        self.mature(now);
        if self.outcomes.len() >= CACHE || self.outcomes.contains_key(&id) {
            self.stats.adaptive_overflow += 1;
            return None;
        }
        let treatment = match self.next[f].take() {
            Some(t) => t,
            None => {
                let t = rand::random::<bool>();
                self.next[f] = Some(!t);
                t
            }
        };
        self.outcomes.insert(
            id,
            Observation {
                treatment,
                at: now,
                success: false,
            },
        );
        self.order[f].push_back(id);
        if treatment {
            self.stats.adaptive_treatment += 1;
            self.stats.adaptive_treatment_budget += budget as u64;
        } else {
            self.stats.adaptive_control += 1;
            self.stats.adaptive_control_budget += budget as u64;
        }
        Some(treatment)
    }
}

#[derive(Default)]
pub(super) struct AdaptivePeers(Mutex<State>);

/// Original indices remain stable even when a better candidate moves to the front.
pub(super) struct Pool {
    id: Id,
    peers: Vec<(SocketAddr, usize)>,
    original: usize,
    budget: usize,
    used: usize,
    seen: HashSet<SocketAddr>,
}
impl Pool {
    pub(super) fn new(
        id: Id,
        peers: Vec<SocketAddr>,
        budget: usize,
        seen: HashSet<SocketAddr>,
    ) -> Self {
        let original = peers.len();
        Self {
            id,
            peers: peers.into_iter().enumerate().map(|(i, p)| (p, i)).collect(),
            original,
            budget: budget.min(original),
            used: 0,
            seen,
        }
    }
    pub(super) fn pick(
        &mut self,
        policy: &AdaptivePeers,
        usable: impl Fn(SocketAddr) -> bool,
    ) -> Option<SocketAddr> {
        if self.used >= self.budget {
            return None;
        }
        let extra = policy
            .0
            .lock()
            .unwrap()
            .pending
            .get_mut(&self.id)
            .map(std::mem::take)
            .unwrap_or_default();
        for p in extra {
            if self.peers.len() >= self.original + EXTRA {
                break;
            }
            if self.seen.insert(p) && usable(p) {
                self.peers.push((p, self.original));
            }
        }
        let mut st = policy.0.lock().unwrap();
        let mut best = self.used;
        let mut score = st.model.score(self.peers[best].0);
        for i in self.used + 1..self.peers.len() {
            let p = st.model.score(self.peers[i].0);
            if p > score {
                best = i;
                score = p;
            }
        }
        let (peer, rank) = self.peers[best];
        if st.model.peers.contains_key(&peer) {
            st.stats.adaptive_history_hits += 1;
        }
        if best != self.used {
            st.stats.adaptive_reordered += 1;
        }
        if rank >= self.original {
            st.stats.adaptive_reply_promoted += 1;
        } else if rank >= self.budget {
            st.stats.adaptive_tail_promoted += 1;
        }
        self.peers[self.used..=best].rotate_right(1);
        self.used += 1;
        Some(peer)
    }
    pub(super) fn winner(&self, policy: &AdaptivePeers, p: SocketAddr) {
        if let Some((_, rank)) = self.peers[..self.used].iter().find(|(a, _)| *a == p) {
            let mut s = policy.0.lock().unwrap();
            if *rank >= self.original {
                s.stats.adaptive_reply_won += 1;
            } else if *rank >= self.budget {
                s.stats.adaptive_tail_won += 1;
            }
        }
    }
}

impl AdaptivePeers {
    pub(super) fn track(&self, id: Id) {
        let mut s = self.0.lock().unwrap();
        if s.pending.len() >= JOBS {
            s.stats.adaptive_overflow += 1;
            return;
        }
        s.pending.entry(id).or_default();
        s.stats.adaptive_pending_peak = s.stats.adaptive_pending_peak.max(s.pending.len() as u64);
    }
    pub(super) fn offer(&self, id: Id, peers: &[SocketAddr]) {
        let mut s = self.0.lock().unwrap();
        if let Some(buf) = s.pending.get_mut(&id) {
            for &p in peers {
                if buf.len() == EXTRA {
                    break;
                }
                if !buf.contains(&p) {
                    buf.push(p);
                }
            }
            s.stats.adaptive_fresh_replies += 1;
        }
    }
    pub(super) fn assign(&self, id: Id, source: SocketAddr, budget: usize) -> Option<bool> {
        self.0
            .lock()
            .unwrap()
            .assign(id, usize::from(source.is_ipv6()), budget, Instant::now())
    }
    pub(super) fn connect(&self, treatment: bool) {
        let mut s = self.0.lock().unwrap();
        if treatment {
            s.stats.adaptive_treatment_tcp += 1;
        } else {
            s.stats.adaptive_control_tcp += 1;
        }
    }
    pub(super) fn label(&self, p: SocketAddr, ok: bool) {
        let mut s = self.0.lock().unwrap();
        s.model.update(p, ok);
        s.stats.adaptive_history_peak = s
            .stats
            .adaptive_history_peak
            .max(s.model.peers.len() as u64);
        if p.is_ipv6() {
            s.stats.adaptive_v6_labels += 1;
            s.stats.adaptive_v6_wins += u64::from(ok);
        } else {
            s.stats.adaptive_v4_labels += 1;
            s.stats.adaptive_v4_wins += u64::from(ok);
        }
    }
    pub(super) fn complete(&self, id: Id, success: bool) {
        let mut s = self.0.lock().unwrap();
        s.pending.remove(&id);
        if let Some(a) = s.outcomes.get_mut(&id) {
            a.success = success && Instant::now() <= a.at + FOLLOW;
        }
    }
    pub(super) fn sampled(&self, family: usize, new: u64) {
        let mut s = self.0.lock().unwrap();
        let r = &mut s.sources[family];
        r.success *= 0.999;
        r.total = r.total * 0.999 + new as f64;
    }
    pub(super) fn credited(&self, bucket: u8) {
        self.0.lock().unwrap().sources[(bucket as usize >> 3) & 1].success += 1.;
    }
    pub(super) fn weights(&self) -> [f64; 2] {
        let mut s = self.0.lock().unwrap();
        if s.sources.iter().any(|r| r.total < 128.) {
            return [1.; 2];
        }
        let [v4, v6] = s.sources.map(|r| r.mean(0.1, 128.).clamp(0., 1.));
        let weight = (2. * v6 / (v4 + v6)).clamp(0.75, 1.25);
        s.stats.adaptive_frontier_updates += 1;
        s.stats.adaptive_prefer_v6 += u64::from(weight > 1.);
        s.stats.adaptive_prefer_v4 += u64::from(weight < 1.);
        [2. - weight, weight]
    }
    pub(super) fn snapshot(&self) -> AdaptiveStats {
        let mut s = self.0.lock().unwrap();
        s.mature(Instant::now());
        s.stats.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peer(n: u16) -> SocketAddr {
        SocketAddr::from(([192, 0, 2, 1], n))
    }
    fn pool(peers: Vec<SocketAddr>, budget: usize) -> Pool {
        let seen = peers.iter().copied().collect();
        Pool::new(Id::ZERO, peers, budget, seen)
    }
    #[test]
    fn neutral_ties_preserve_order_and_history_changes_the_next_decision() {
        let t = AdaptivePeers::default();
        let mut p = pool(vec![peer(1), peer(2), peer(3)], 2);
        assert_eq!(p.pick(&t, |_| true), Some(peer(1)));
        t.label(peer(3), true);
        assert_eq!(p.pick(&t, |_| true), Some(peer(3)));
        assert!(p.pick(&t, |_| true).is_none());
        p.winner(&t, peer(3));
        let s = t.snapshot();
        assert_eq!((s.adaptive_tail_promoted, s.adaptive_tail_won), (1, 1));
        assert_eq!(s.adaptive_history_hits, 1);
    }
    #[test]
    fn late_reply_can_replace_but_cannot_extend_or_repeat() {
        let t = AdaptivePeers::default();
        t.track(Id::ZERO);
        let mut p = pool(vec![peer(1), peer(2), peer(3)], 2);
        let first = p.pick(&t, |_| true).unwrap();
        t.label(first, true);
        t.label(peer(4), true);
        t.label(peer(5), true);
        t.offer(Id::ZERO, &[first, peer(4), peer(5), peer(5)]);
        assert_eq!(p.pick(&t, |p| p != peer(4)), Some(peer(5)));
        t.offer(Id::ZERO, &[peer(6)]);
        assert!(p.pick(&t, |_| true).is_none());
        p.winner(&t, peer(5));
        t.complete(Id::ZERO, true);
        assert!(t.0.lock().unwrap().pending.is_empty());
        let s = t.snapshot();
        assert_eq!((s.adaptive_reply_promoted, s.adaptive_reply_won), (1, 1));
    }
    #[test]
    fn warmup_clamps_and_origin_is_distinct_from_winning_peer() {
        let t = AdaptivePeers::default();
        t.sampled(1, 1000);
        assert_eq!(t.weights(), [1., 1.]);
        t.sampled(0, 1000);
        for _ in 0..100 {
            t.credited(24);
        }
        assert_eq!(t.weights(), [0.75, 1.25]);
        for _ in 0..500 {
            t.credited(16);
        }
        assert_eq!(t.weights(), [1.25, 0.75]);
        let v6 = "[2001:db8::1]:80".parse().unwrap();
        for _ in 0..50 {
            t.label(v6, true);
        }
        let mut p = pool(vec![peer(1), "[2001:db8::2]:80".parse().unwrap()], 1);
        assert!(p.pick(&t, |_| true).unwrap().is_ipv6());
    }
    #[test]
    fn capacity_is_bounded_and_old_observations_expire() {
        let mut m = Model::default();
        for i in 1..=(CACHE + 2) {
            m.update(peer(i as u16), true);
        }
        assert_eq!(m.peers.len(), CACHE);
        assert_eq!(m.fifo.len(), CACHE);
        assert!(!m.peers.contains_key(&peer(2)));
        assert!(m.peers.contains_key(&peer(3)));
    }
    #[test]
    fn randomization_pairs_by_family_and_waits_for_both_deadlines() {
        let mut s = State::default();
        let now = Instant::now();
        for i in 0..4 {
            let id = Id([i; 20]);
            let arm = s
                .assign(id, i as usize % 2, 2, now + Duration::from_secs(i as u64))
                .unwrap();
            s.outcomes.get_mut(&id).unwrap().success = arm;
        }
        s.mature(now + FOLLOW);
        assert_eq!(s.stats.adaptive_pairs, 0);
        s.mature(now + FOLLOW + Duration::from_secs(2));
        assert_eq!(s.stats.adaptive_pairs, 1);
        s.mature(now + FOLLOW + Duration::from_secs(3));
        assert_eq!(s.stats.adaptive_treatment_only, 2);
        assert_eq!(s.stats.adaptive_treatment_budget, 4);
        assert_eq!(s.stats.adaptive_control_budget, 4);
        assert!(s.outcomes.is_empty());
    }
}
