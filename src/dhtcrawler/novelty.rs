//! Randomized adjacent 30-second blocks sharing a single frontier and dedup cache.
use super::control::BanditScheduler;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Default, Clone, serde::Serialize)]
pub struct SampleTotals {
    completed: u64,
    new_hashes: u64,
    rpc_micros: u64,
}

#[derive(Default, Clone, serde::Serialize)]
pub struct Block {
    candidate: bool,
    fresh: SampleTotals,
    revisit: SampleTotals,
    unique_at_delivery: u64,
    marginal_dispatched: u64,
    marginal_new: u64,
    marginal_rpc_micros: u64,
    marginal_verified: u64,
    marginal_tracking_evictions: u64,
}

pub(super) struct NoveltyTrial {
    pub scheduler: BanditScheduler,
    origins: Mutex<Vec<Option<(u64, usize)>>>,
    start: Instant,
    blocks: Mutex<Vec<Block>>,
}

impl NoveltyTrial {
    pub fn new() -> Self {
        Self { origins: Mutex::new(Vec::new()), scheduler: BanditScheduler::new(true), start: Instant::now(), blocks: Mutex::new(Vec::new()) }
    }

    fn current(&self, blocks: &mut Vec<Block>) -> usize {
        let index = (self.start.elapsed().as_secs() / 30) as usize;
        while blocks.len() <= index {
            let candidate = if blocks.len() % 2 == 0 { rand::random() } else { !blocks.last().unwrap().candidate };
            blocks.push(Block { candidate, ..Block::default() });
        }
        index
    }

    pub fn assignment(&self) -> (usize, bool) {
        let mut blocks = self.blocks.lock().unwrap();
        let index = self.current(&mut blocks);
        (index, blocks[index].candidate)
    }

    pub fn completed(&self, index: usize, bucket: u8, revisit: bool, new: u64, seconds: f64, marginal: bool, learn: bool) {
        if learn && !revisit {
            self.scheduler.record_sample(bucket, new, seconds, true);
        }
        let mut blocks = self.blocks.lock().unwrap();
        let block = &mut blocks[index];
        if marginal {
            block.marginal_new += new;
            block.marginal_rpc_micros += (seconds * 1e6) as u64;
        }
        let totals = if revisit { &mut block.revisit } else { &mut block.fresh };
        totals.completed += 1;
        totals.new_hashes += new;
        totals.rpc_micros += (seconds * 1e6) as u64;
    }

    pub fn dispatched(&self, index: usize) {
        self.blocks.lock().unwrap()[index].marginal_dispatched += 1;
    }

    pub fn remember(&self, generation: u64, index: usize) {
        let mut slots = self.origins.lock().unwrap();
        if slots.is_empty() { slots.resize(32768, None); }
        let i = generation as usize % slots.len();
        if let Some((_, old)) = slots[i].replace((generation, index)) {
            self.blocks.lock().unwrap()[old].marginal_tracking_evictions += 1;
        }
    }

    pub fn verified(&self, generation: u64) {
        let mut slots = self.origins.lock().unwrap();
        if slots.is_empty() { return; }
        let i = generation as usize % slots.len();
        if let Some((g, block)) = slots[i] {
            if g == generation {
                slots[i] = None;
                self.blocks.lock().unwrap()[block].marginal_verified += 1;
            }
        }
    }

    pub fn delivered(&self) {
        let mut blocks = self.blocks.lock().unwrap();
        let index = self.current(&mut blocks);
        blocks[index].unique_at_delivery += 1;
    }

    pub fn snapshot(&self) -> Vec<Block> {
        self.blocks.lock().unwrap().clone()
    }
}
