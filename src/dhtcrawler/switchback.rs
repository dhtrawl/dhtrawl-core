//! Randomized pairs of scheduler blocks on one continuously running frontier.
use super::adaptive_peers::AdaptivePeers;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const WARMUP: u64 = 60;
const BLOCK: u64 = 30;

#[derive(Default)]
struct Block {
    weighted: bool,
    // Five-second bins allow predeclared alternative settling times.
    unique: [AtomicU64; 6],
    samples: AtomicU64,
    ipv6: AtomicU64,
    changed: AtomicU64,
}

pub struct FamilySwitchback {
    started: Instant,
    blocks: Vec<Block>,
    pub(super) model: AdaptivePeers,
}

impl FamilySwitchback {
    pub(super) fn new(started: Instant, seconds: u64) -> Result<Self, String> {
        if !(120..=86400).contains(&seconds) || (seconds - WARMUP) % (2 * BLOCK) != 0 {
            return Err("expected 60 s warm-up plus whole 60 s pairs, up to 24 h".into());
        }
        let mut blocks = Vec::new();
        for _ in 0..(seconds - WARMUP) / (2 * BLOCK) {
            let first = rand::random::<bool>();
            for weighted in [first, !first] {
                blocks.push(Block {
                    weighted,
                    ..Default::default()
                });
            }
        }
        Ok(Self {
            started,
            blocks,
            model: AdaptivePeers::default(),
        })
    }

    fn position(&self, now: Instant) -> Option<(usize, usize)> {
        let elapsed = now
            .saturating_duration_since(self.started)
            .as_secs()
            .checked_sub(WARMUP)?;
        let index = (elapsed / BLOCK) as usize;
        (index < self.blocks.len()).then_some((index, ((elapsed % BLOCK) / 5) as usize))
    }

    /// Count at the benchmark's unique-output boundary, independent of report jitter.
    pub fn unique(&self, now: Instant) {
        if let Some((i, bin)) = self.position(now) {
            self.blocks[i].unique[bin].fetch_add(1, Relaxed);
        }
    }

    // Attribute the entire batch to the decision that actually selected it.
    pub(super) fn decision(&self, now: Instant) -> (Option<usize>, [f64; 2]) {
        let index = self.position(now).map(|v| v.0);
        let mut weights = [1.; 2];
        if let Some(b) = index.map(|i| &self.blocks[i]).filter(|b| b.weighted) {
            weights = self.model.weights();
            if weights != [1.; 2] {
                b.changed.fetch_add(1, Relaxed);
            }
        }
        (index, weights)
    }

    pub(super) fn dispatch(&self, index: usize, ipv6: bool) {
        let b = &self.blocks[index];
        b.samples.fetch_add(1, Relaxed);
        if ipv6 {
            b.ipv6.fetch_add(1, Relaxed);
        }
    }

    pub fn snapshot(&self) -> Vec<serde_json::Value> {
        self.blocks
            .iter()
            .map(|b| {
                serde_json::json!({
                    "weighted": b.weighted,
                    "bins": b.unique.each_ref().map(|v| v.load(Relaxed)),
                    "samples": b.samples.load(Relaxed),
                    "ipv6": b.ipv6.load(Relaxed),
                    "changed": b.changed.load(Relaxed)
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn balanced_pairs_and_exact_clock_edges() {
        let t = Instant::now();
        for bad in [0, 60, 119, 121, 690, 86460] {
            assert!(FamilySwitchback::new(t, bad).is_err());
        }
        let s = FamilySwitchback::new(t, 660).unwrap();
        assert_eq!(s.blocks.len(), 20);
        for pair in s.blocks.chunks_exact(2) {
            assert_ne!(pair[0].weighted, pair[1].weighted);
        }
        for sec in [59, 60, 74, 75, 89, 90, 659, 660] {
            s.unique(t + Duration::from_secs(sec));
        }
        let data = s.snapshot();
        assert_eq!(data[0]["bins"], serde_json::json!([1, 0, 1, 1, 0, 1]));
        assert_eq!(data[1]["bins"][0], 1);
        assert_eq!(data[19]["bins"][5], 1);
        assert_eq!(s.position(t + Duration::from_secs(660)), None);
    }

    #[test]
    fn neutral_arm_resets_and_both_arms_observe_the_same_model() {
        let t = Instant::now();
        let s = FamilySwitchback::new(t, 120).unwrap();
        s.model.sampled(0, 1000);
        s.model.sampled(1, 1000);
        for _ in 0..100 {
            s.model.credited(8);
        }
        assert_eq!(s.decision(t), (None, [1.; 2]));
        for i in 0..2 {
            let (index, w) = s.decision(t + Duration::from_secs(60 + i * 30));
            let j = index.unwrap();
            assert_eq!(
                w,
                if s.blocks[j].weighted {
                    [0.75, 1.25]
                } else {
                    [1.; 2]
                }
            );
            s.dispatch(j, true);
            s.dispatch(j, false);
            let row = &s.snapshot()[j];
            assert_eq!(row["changed"], u64::from(s.blocks[j].weighted));
            assert_eq!(row["samples"], 2);
            assert_eq!(row["ipv6"], 1);
        }
    }
}
