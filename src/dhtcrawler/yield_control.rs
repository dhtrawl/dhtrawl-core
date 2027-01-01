//! Bounded feedback on first verified credits per newly discovered hash.
//! Numerator and denominator are event streams, not matched cohort probabilities.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const PERIOD: Duration = Duration::from_secs(15);
const MIN_NEW: f64 = 128.0;
const MAX_STEP: f64 = 0.08;

#[derive(Default)]
pub(super) struct Feedback {
    credited: [AtomicU64; 2],
    decisions: [AtomicU64; 3],
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct YieldStats {
    pub yield_credit_v4: u64,
    pub yield_credit_v6: u64,
    pub yield_favor_v4: u64,
    pub yield_favor_v6: u64,
    pub yield_neutral: u64,
}

impl Feedback {
    pub(super) fn credit(&self, bucket: u8) {
        self.credited[usize::from(bucket >> 3 & 1)].fetch_add(1, Relaxed);
    }
    pub(super) fn snapshot(&self) -> YieldStats {
        YieldStats {
            yield_credit_v4: self.credited[0].load(Relaxed),
            yield_credit_v6: self.credited[1].load(Relaxed),
            yield_favor_v4: self.decisions[0].load(Relaxed),
            yield_favor_v6: self.decisions[1].load(Relaxed),
            yield_neutral: self.decisions[2].load(Relaxed),
        }
    }
}

pub(super) struct Controller {
    last: Instant,
    baseline: [[u64; 2]; 2],
    recent: [[f64; 2]; 2],
    tilt: f64,
}

impl Controller {
    pub(super) fn new(now: Instant, feedback: &Feedback, new: &[AtomicU64; 2]) -> Self {
        Self {
            last: now,
            baseline: Self::read(feedback, new),
            recent: [[0.; 2]; 2],
            tilt: 0.,
        }
    }

    fn read(feedback: &Feedback, new: &[AtomicU64; 2]) -> [[u64; 2]; 2] {
        std::array::from_fn(|i| [new[i].load(Relaxed), feedback.credited[i].load(Relaxed)])
    }

    pub(super) fn tick(
        &mut self,
        now: Instant,
        feedback: &Feedback,
        new: &[AtomicU64; 2],
        pressure: bool,
    ) -> Option<[f64; 2]> {
        let elapsed = now.duration_since(self.last);
        if elapsed < PERIOD && !(pressure && self.tilt != 0.) {
            return None;
        }
        self.last = now;
        let totals = Self::read(feedback, new);
        let old = std::mem::replace(&mut self.baseline, totals);
        let decay = 0.5_f64.powf(elapsed.as_secs_f64() / 60.);
        let mut fresh = true;
        for (i, row) in self.recent.iter_mut().enumerate() {
            fresh &= totals[i][0] > old[i][0];
            for (j, value) in row.iter_mut().enumerate() {
                *value = *value * decay + totals[i][j].saturating_sub(old[i][j]) as f64;
            }
        }
        let [[n4, c4], [n6, c6]] = self.recent;
        if pressure || elapsed > PERIOD * 2 {
            self.recent = [[0.; 2]; 2];
            self.tilt = 0.;
        } else if !fresh || n4.min(n6) < MIN_NEW || c4 + c6 < 32. {
            self.tilt = 0.;
        } else {
            // Shrink both rates toward the same observed conversion rate.
            let prior = (c4 + c6) / (n4 + n6);
            let rate = |c: f64, n: f64| ((c + MIN_NEW * prior) / (n + MIN_NEW)).min(1.);
            let (v4, v6) = (rate(c4, n4), rate(c6, n6));
            let target = ((v6 - v4) / (v6 + v4)).clamp(-0.25, 0.25);
            let target = if target.abs() < 0.03 { 0. } else { target };
            self.tilt += (target - self.tilt).clamp(-MAX_STEP, MAX_STEP);
        }
        let decision = if self.tilt < 0. {
            0
        } else if self.tilt > 0. {
            1
        } else {
            2
        };
        feedback.decisions[decision].fetch_add(1, Relaxed);
        Some([1. - self.tilt, 1. + self.tilt])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_origin_not_transport_and_forgets_an_old_leader() {
        let now = Instant::now();
        let f = Feedback::default();
        let new = [AtomicU64::new(0), AtomicU64::new(0)];
        let mut model = Controller::new(now, &f, &new);
        assert!(model.tick(now, &f, &new, false).is_none());
        for step in 1..=20 {
            for n in &new {
                n.fetch_add(400, Relaxed);
            }
            for _ in 0..100 {
                f.credit(if step <= 5 { 24 } else { 16 });
            }
            let [a, b] = model.tick(now + PERIOD * step, &f, &new, false).unwrap();
            assert_eq!(a + b, 2.);
            assert!((0.75..=1.25).contains(&a));
            if step == 1 {
                assert_eq!(b, 1.08);
            }
            if step == 5 {
                assert_eq!(b, 1.25);
            }
            if step == 20 {
                assert_eq!(a, 1.25);
            }
        }
        assert_eq!(f.snapshot().yield_credit_v6, 500);
        assert_eq!(model.tick(now + PERIOD * 20, &f, &new, true), Some([1.; 2]));
    }

    #[test]
    fn cold_start_missing_family_and_pause_use_neutral_weights() {
        let now = Instant::now();
        let f = Feedback::default();
        let counts = [AtomicU64::new(0), AtomicU64::new(0)];
        let mut model = Controller::new(now, &f, &counts);
        for n in &counts {
            n.store(64, Relaxed);
        }
        for _ in 0..40 {
            f.credit(8);
        }
        assert_eq!(model.tick(now + PERIOD, &f, &counts, false), Some([1.; 2]));
        for n in &counts {
            n.store(400, Relaxed);
        }
        assert!(model.tick(now + PERIOD * 2, &f, &counts, false).unwrap()[1] > 1.);
        counts[0].store(800, Relaxed);
        assert_eq!(
            model.tick(now + PERIOD * 3, &f, &counts, false),
            Some([1.; 2])
        );
        for n in &counts {
            n.store(1000, Relaxed);
        }
        assert_eq!(
            model.tick(now + PERIOD * 6, &f, &counts, false),
            Some([1.; 2])
        );
        assert_eq!(f.snapshot().yield_neutral, 3);
    }
}
