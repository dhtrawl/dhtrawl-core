use crate::dhtcrawler::bootstrap::canonical_ip;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SEEN_NODES_CACHE_SIZE: usize = 100_000;
pub const SEEN_NODES_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
pub const FAILED_PEERS_CACHE_SIZE: usize = 50_000;
pub const FAILED_PEERS_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

struct ExpiringCache<K> {
    entries: HashMap<K, Instant>,
    capacity: usize,
    ttl: Duration,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
    last_prune: Instant,
}

impl<K: Eq + std::hash::Hash + Clone> ExpiringCache<K> {
    fn new(capacity: usize, ttl: Duration, now: Box<dyn Fn() -> Instant + Send + Sync>) -> Self {
        let last_prune = now();
        Self {
            entries: HashMap::new(),
            capacity: capacity.max(1),
            ttl,
            now,
            last_prune,
        }
    }

    fn prune_if_needed(&mut self) {
        let now = (self.now)();
        let since_prune = now.duration_since(self.last_prune);
        if self.entries.len() < self.capacity {
            if since_prune < self.ttl.min(Duration::from_secs(60)) {
                return;
            }
        } else if since_prune < Duration::from_secs(1) {
            return;
        }
        self.entries
            .retain(|_, inserted| now.duration_since(*inserted) < self.ttl);
        if self.entries.len() >= self.capacity {
            let mut order: Vec<(K, Instant)> =
                self.entries.iter().map(|(k, t)| (k.clone(), *t)).collect();
            order.sort_by_key(|(_, t)| *t);
            let target = (self.capacity * 9 / 10).max(1);
            let remove_count = self.entries.len().saturating_sub(target);
            for (key, _) in order.into_iter().take(remove_count) {
                self.entries.remove(&key);
            }
        }
        self.last_prune = now;
    }

    fn contains(&mut self, key: &K) -> bool {
        self.prune_if_needed();
        let now = (self.now)();
        match self.entries.get(key) {
            Some(inserted) if now.duration_since(*inserted) < self.ttl => true,
            Some(_) => {
                self.entries.remove(key);
                false
            }
            None => false,
        }
    }

    fn insert(&mut self, key: K) {
        self.prune_if_needed();
        self.entries.insert(key, (self.now)());
    }
}

pub struct SeenNodesFilter {
    cache: Mutex<ExpiringCache<IpAddr>>,
}

impl SeenNodesFilter {
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            cache: Mutex::new(ExpiringCache::new(capacity, ttl, Box::new(Instant::now))),
        }
    }

    pub fn new_default() -> Self {
        Self::new(SEEN_NODES_CACHE_SIZE, SEEN_NODES_CACHE_TTL)
    }

    pub fn test_and_add(&self, addr: IpAddr) -> bool {
        let addr = canonical_ip(addr);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.contains(&addr) {
            return true;
        }
        cache.insert(addr);
        false
    }
}

pub struct FailedPeersCache {
    cache: Mutex<ExpiringCache<SocketAddr>>,
}

impl FailedPeersCache {
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            cache: Mutex::new(ExpiringCache::new(capacity, ttl, Box::new(Instant::now))),
        }
    }

    pub fn new_default() -> Self {
        Self::new(FAILED_PEERS_CACHE_SIZE, FAILED_PEERS_CACHE_TTL)
    }

    pub fn contains(&self, addr: SocketAddr) -> bool {
        if addr.port() == 0 {
            return false;
        }
        let addr = canonical_peer_addr(addr);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.contains(&addr)
    }

    pub fn add(&self, addr: SocketAddr) {
        if addr.port() == 0 {
            return;
        }
        let addr = canonical_peer_addr(addr);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.insert(addr);
    }
}

pub fn canonical_peer_addr(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(canonical_ip(addr.ip()), addr.port())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_peers_cache_dedups_mapped_ipv4_and_expires() {
        let now = std::sync::Arc::new(Mutex::new(Instant::now()));
        let now_clone = std::sync::Arc::clone(&now);
        let cache = FailedPeersCache {
            cache: Mutex::new(ExpiringCache::new(
                2,
                Duration::from_secs(5),
                Box::new(move || *now_clone.lock().unwrap()),
            )),
        };
        let v4: SocketAddr = "192.0.2.1:6881".parse().unwrap();
        let mapped: SocketAddr = "[::ffff:192.0.2.1]:6881".parse().unwrap();
        cache.add(v4);
        assert!(cache.contains(mapped));
        *now.lock().unwrap() += Duration::from_secs(6);
        assert!(!cache.contains(v4));
    }

    #[test]
    fn seen_nodes_dedups() {
        let filter = SeenNodesFilter::new(2, Duration::from_secs(60));
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        assert!(!filter.test_and_add(ip));
        assert!(filter.test_and_add(ip));
    }
}
