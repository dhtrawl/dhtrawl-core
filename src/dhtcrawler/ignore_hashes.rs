use crate::protocol::id::Id;
use std::time::{Duration, Instant};

const DEFAULT_CAPACITY: usize = 16_000_000;
const DEFAULT_FP_RATE: f64 = 0.005;
const DEFAULT_ROTATION_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

struct BloomFilter {
    bits: Vec<u64>,
    num_bits: usize,
    k: u32,
}

impl BloomFilter {
    fn new_with_estimates(n: usize, fp_rate: f64) -> Self {
        let n = n.max(1);
        let p = if fp_rate <= 0.0 || fp_rate >= 1.0 {
            DEFAULT_FP_RATE
        } else {
            fp_rate
        };
        let ln2 = std::f64::consts::LN_2;
        let m = ((-(n as f64) * p.ln()) / (ln2 * ln2)).ceil() as usize;
        let m = m.max(64);
        let k = ((m as f64 / n as f64) * ln2).round().max(1.0) as u32;
        Self {
            bits: vec![0u64; m.div_ceil(64)],
            num_bits: m,
            k,
        }
    }

    fn hashes(key: &[u8]) -> (u64, u64) {
        let mut h1: u64 = 0xcbf29ce484222325;
        for &b in key {
            h1 ^= b as u64;
            h1 = h1.wrapping_mul(0x100000001b3);
        }
        let mut h2: u64 = 0x84222325cbf29ce4;
        for &b in key.iter().rev() {
            h2 ^= b as u64;
            h2 = h2.wrapping_mul(0x100000001b3);
        }
        (h1, h2 | 1)
    }

    fn clear(&mut self) {
        self.bits.fill(0);
    }

    fn add(&mut self, key: &[u8]) {
        let (h1, h2) = Self::hashes(key);
        for i in 0..self.k as u64 {
            let index = (h1.wrapping_add(i.wrapping_mul(h2)) % self.num_bits as u64) as usize;
            self.bits[index / 64] |= 1u64 << (index % 64);
        }
    }

    fn contains(&self, key: &[u8]) -> bool {
        let (h1, h2) = Self::hashes(key);
        for i in 0..self.k as u64 {
            let index = (h1.wrapping_add(i.wrapping_mul(h2)) % self.num_bits as u64) as usize;
            if self.bits[index / 64] & (1u64 << (index % 64)) == 0 {
                return false;
            }
        }
        true
    }
}

pub struct IgnoreHashes {
    inner: std::sync::Mutex<IgnoreHashesInner>,
}

struct IgnoreHashesInner {
    current: BloomFilter,
    previous: Option<BloomFilter>,
    current_count: usize,
    max_entries: usize,
    fp_rate: f64,
    rotation_interval: Duration,
    rotated_at: Instant,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl IgnoreHashes {
    pub fn new_default() -> Self {
        Self::new(
            DEFAULT_CAPACITY,
            DEFAULT_FP_RATE,
            DEFAULT_ROTATION_INTERVAL,
            Box::new(Instant::now),
        )
    }

    pub fn new(
        max_entries: usize,
        fp_rate: f64,
        rotation_interval: Duration,
        now: Box<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self {
        let max_entries = if max_entries == 0 {
            DEFAULT_CAPACITY
        } else {
            max_entries
        };
        let fp_rate = if fp_rate <= 0.0 || fp_rate >= 1.0 {
            DEFAULT_FP_RATE
        } else {
            fp_rate
        };
        let rotated_at = now();
        Self {
            inner: std::sync::Mutex::new(IgnoreHashesInner {
                current: BloomFilter::new_with_estimates(max_entries, fp_rate),
                previous: None,
                current_count: 0,
                max_entries,
                fp_rate,
                rotation_interval,
                rotated_at,
                now,
            }),
        }
    }

    pub fn test_and_add(&self, id: Id) -> bool {
        self.test_and_add_with_rotation(id).0
    }

    pub fn test_and_add_with_rotation(&self, id: Id) -> (bool, bool) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let rotated = inner.maybe_rotate();
        let key = id.bytes();
        let in_current = inner.current.contains(key);
        let in_previous = inner
            .previous
            .as_ref()
            .map(|b| b.contains(key))
            .unwrap_or(false);
        if !in_current {
            inner.current.add(key);
            inner.current_count += 1;
        }
        (in_current || in_previous, rotated)
    }
}

impl IgnoreHashesInner {
    fn maybe_rotate(&mut self) -> bool {
        let time_due = !self.rotation_interval.is_zero()
            && (self.now)().duration_since(self.rotated_at) >= self.rotation_interval;
        if self.current_count < self.max_entries && !time_due {
            return false;
        }
        let next_current = match self.previous.take() {
            Some(mut reused) => {
                reused.clear();
                reused
            }
            None => BloomFilter::new_with_estimates(self.max_entries, self.fp_rate),
        };
        let previous = std::mem::replace(&mut self.current, next_current);
        self.previous = Some(previous);
        self.current_count = 0;
        self.rotated_at = (self.now)();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn id(byte: u8) -> Id {
        Id([byte; 20])
    }

    #[test]
    fn rotates_by_capacity_and_expires_after_two_generations() {
        let ih = IgnoreHashes::new(3, 0.001, Duration::ZERO, Box::new(Instant::now));
        let (h1, h2, h3, h4, h5, h6) = (id(1), id(2), id(3), id(4), id(5), id(6));
        assert!(!ih.test_and_add(h1));
        assert!(ih.test_and_add(h1));
        assert!(!ih.test_and_add(h2));
        assert!(!ih.test_and_add(h3));

        assert!(!ih.test_and_add(h4));
        assert!(ih.test_and_add(h2));
        assert!(!ih.test_and_add(h5));

        assert!(!ih.test_and_add(h6));
        assert!(!ih.test_and_add(h1));
        assert!(ih.test_and_add(h2));
    }

    #[test]
    fn rotates_by_time_interval() {
        let now = Arc::new(Mutex::new(Instant::now()));
        let now_clone = Arc::clone(&now);
        let ih = IgnoreHashes::new(
            1000,
            0.001,
            Duration::from_secs(3600),
            Box::new(move || *now_clone.lock().unwrap()),
        );
        let h1 = id(0xAA);
        let h2 = id(0xBB);
        assert!(!ih.test_and_add(h1));
        assert!(ih.test_and_add(h1));

        *now.lock().unwrap() += Duration::from_secs(3601);
        let (ignored, rotated) = ih.test_and_add_with_rotation(h2);
        assert!(!ignored);
        assert!(rotated);

        *now.lock().unwrap() += Duration::from_secs(3601);
        let (ignored, rotated) = ih.test_and_add_with_rotation(h1);
        assert!(!ignored);
        assert!(rotated);
    }

    #[test]
    fn rotation_reuses_previous_buffer_without_third_allocation() {
        let ih = IgnoreHashes::new(2, 0.001, Duration::ZERO, Box::new(Instant::now));
        let ptr_gen0 = ih.inner.lock().unwrap().current.bits.as_ptr();

        assert!(!ih.test_and_add(id(1)));
        assert!(!ih.test_and_add(id(2)));
        // Triggers 1st rotation: allocates gen1, moves gen0 to previous
        let (ignored, rotated) = ih.test_and_add_with_rotation(id(3));
        assert!(!ignored);
        assert!(rotated);
        let ptr_gen1 = ih.inner.lock().unwrap().current.bits.as_ptr();
        assert_ne!(ptr_gen0, ptr_gen1);
        assert_eq!(
            ih.inner
                .lock()
                .unwrap()
                .previous
                .as_ref()
                .unwrap()
                .bits
                .as_ptr(),
            ptr_gen0
        );

        assert!(!ih.test_and_add(id(4)));
        // Triggers 2nd rotation: reuses ptr_gen0 in-place as current, moves ptr_gen1 to previous
        let (ignored, rotated) = ih.test_and_add_with_rotation(id(5));
        assert!(!ignored);
        assert!(rotated);
        assert_eq!(ih.inner.lock().unwrap().current.bits.as_ptr(), ptr_gen0);
        assert_eq!(
            ih.inner
                .lock()
                .unwrap()
                .previous
                .as_ref()
                .unwrap()
                .bits
                .as_ptr(),
            ptr_gen1
        );
        // Old gen0 entry id(1) must have been cleared
        assert!(!ih.test_and_add(id(1)));
    }
}
