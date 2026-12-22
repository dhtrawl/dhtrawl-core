pub mod btree;

use crate::protocol::id::Id;
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime};

const NODES_K: usize = 1280;
const HASHES_K: usize = 80;
const MAX_PEERS_PER_HASH: usize = 100;
const HASH_TTL: Duration = Duration::from_secs(30 * 60);
pub const MIN_SAMPLE_INTERVAL_SECS: u64 = 60;
pub const MAX_SAMPLE_INTERVAL_SECS: u64 = 30 * 60;
const MAX_NO_NEW_BACKOFF_SECS: u64 = MAX_SAMPLE_INTERVAL_SECS;
const SAMPLE_CLAIM_LEASE: Duration = Duration::from_secs(15);
const EVICT_MIN_SAMPLE_AGE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashPeer {
    pub addr: SocketAddr,
}

impl HashPeer {
    pub fn new(addr: SocketAddr) -> Self {
        Self { addr }
    }
}

#[derive(Clone, Debug)]
pub struct NodeSnapshot {
    pub id: Id,
    pub addr: SocketAddr,
    pub last_responded_at: SystemTime,
    pub dropped: bool,
    pub bep51_support: ProtocolSupport,
    pub next_sample_at: SystemTime,
    pub is_fallback: bool,
}

impl NodeSnapshot {
    pub fn is_sample_info_hashes_candidate(&self, now: SystemTime) -> bool {
        self.bep51_support != ProtocolSupport::No
            && self.next_sample_at <= now
            && now
                .duration_since(self.last_responded_at)
                .map(|d| d >= Duration::from_secs(1))
                .unwrap_or(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolSupport {
    Unknown,
    Yes,
    No,
}

#[derive(Clone, Debug)]
pub enum NodeOption {
    Responded,
    Bep51Support(bool),
    SampleInfoHashesRes {
        discovered_num: usize,
        total_num: usize,
        next_sample_time: SystemTime,
    },
}

#[derive(Clone, Debug)]
struct Node {
    id: Id,
    addr: SocketAddr,
    last_responded_at: SystemTime,
    last_sampled_at: SystemTime,
    last_new_hash_at: SystemTime,
    no_new_samples: u32,
    sample_claimed_until: SystemTime,
    drop_reason: Option<String>,
    bep51_support: ProtocolSupport,
    sampled_num: usize,
    last_discovered_num: usize,
    total_num: usize,
    next_sample_at: SystemTime,
}

impl Node {
    fn is_sample_candidate(&self, now: SystemTime) -> bool {
        self.bep51_support != ProtocolSupport::No
            && self.next_sample_at <= now
            && self.sample_claimed_until <= now
            && now
                .duration_since(self.last_responded_at)
                .map(|d| d >= Duration::from_secs(1))
                .unwrap_or(false)
    }

    fn new(id: Id, addr: SocketAddr) -> Self {
        Self {
            id,
            addr,
            last_responded_at: UNKNOWN_TIME,
            last_sampled_at: UNKNOWN_TIME,
            last_new_hash_at: UNKNOWN_TIME,
            no_new_samples: 0,
            sample_claimed_until: UNKNOWN_TIME,
            drop_reason: None,
            bep51_support: ProtocolSupport::Unknown,
            sampled_num: 0,
            last_discovered_num: 0,
            total_num: 0,
            next_sample_at: UNKNOWN_TIME,
        }
    }

    fn apply(&mut self, option: NodeOption) {
        match option {
            NodeOption::Responded => self.last_responded_at = SystemTime::now(),
            NodeOption::Bep51Support(supported) => {
                self.bep51_support = if supported {
                    ProtocolSupport::Yes
                } else {
                    ProtocolSupport::No
                };
            }
            NodeOption::SampleInfoHashesRes {
                discovered_num,
                total_num,
                mut next_sample_time,
            } => {
                self.sampled_num += discovered_num;
                self.last_discovered_num = discovered_num;
                self.total_num += total_num;
                let now = SystemTime::now();
                self.last_sampled_at = now;
                self.sample_claimed_until = UNKNOWN_TIME;
                if discovered_num == 0 {
                    self.no_new_samples = self.no_new_samples.saturating_add(1);
                    let shift = self.no_new_samples.saturating_sub(1).min(4);
                    let backoff_secs = 300u64
                        .saturating_mul(1u64 << shift)
                        .min(MAX_NO_NEW_BACKOFF_SECS);
                    let floor = now + Duration::from_secs(backoff_secs);
                    if next_sample_time < floor {
                        next_sample_time = floor;
                    }
                } else {
                    self.no_new_samples = 0;
                    self.last_new_hash_at = now;
                    let floor = now + Duration::from_secs(MIN_SAMPLE_INTERVAL_SECS);
                    if next_sample_time < floor {
                        next_sample_time = floor;
                    }
                }
                let max_next = now + Duration::from_secs(MAX_SAMPLE_INTERVAL_SECS);
                if next_sample_time > max_next {
                    next_sample_time = max_next;
                }
                self.next_sample_at = next_sample_time;
            }
        }
    }

    fn snapshot(&self) -> NodeSnapshot {
        NodeSnapshot {
            id: self.id,
            addr: self.addr,
            last_responded_at: self.last_responded_at,
            dropped: self.drop_reason.is_some(),
            bep51_support: self.bep51_support,
            next_sample_at: self.next_sample_at,
            is_fallback: false,
        }
    }
}

#[allow(non_upper_case_globals)]
const UNKNOWN_TIME: SystemTime = std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Default)]
struct AddrInfo {
    peer_id: Option<Id>,
    hashes: HashSet<Id>,
}

impl AddrInfo {
    fn is_empty(&self) -> bool {
        self.peer_id.map(|id| id.is_zero()).unwrap_or(true) && self.hashes.is_empty()
    }
}

#[derive(Clone, Debug)]
struct HashEntry {
    id: Id,
    peers: HashMap<IpAddr, (HashPeer, SystemTime)>,
    updated_at: SystemTime,
    dropped: bool,
}

impl HashEntry {
    fn new(id: Id, peers: &[HashPeer]) -> Self {
        let now = SystemTime::now();
        let mut entry = Self {
            id,
            peers: HashMap::new(),
            updated_at: now,
            dropped: false,
        };
        entry.update(peers);
        entry
    }

    fn update(&mut self, peers: &[HashPeer]) {
        let now = SystemTime::now();
        self.updated_at = now;
        for peer in peers {
            let key = canonical_ip(peer.addr.ip());
            if !self.peers.contains_key(&key) && self.peers.len() >= MAX_PEERS_PER_HASH {
                if let Some(oldest_key) = self
                    .peers
                    .iter()
                    .min_by_key(|(_, (_, added))| *added)
                    .map(|(k, _)| *k)
                {
                    self.peers.remove(&oldest_key);
                }
            }
            self.peers.insert(key, (peer.clone(), now));
        }
    }

    fn peers(&self) -> Vec<HashPeer> {
        self.peers.values().map(|(p, _)| p.clone()).collect()
    }
}

#[derive(Clone, Debug)]
pub struct GetHashOrClosestNodesResult {
    pub hash: Option<HashSnapshot>,
    pub closest_nodes: Vec<NodeSnapshot>,
    pub found: bool,
}

#[derive(Clone, Debug)]
pub struct HashSnapshot {
    pub id: Id,
    pub peers: Vec<HashPeer>,
    pub dropped: bool,
}

#[derive(Clone, Debug)]
pub struct SampleHashesAndNodesResult {
    pub hashes: Vec<HashSnapshot>,
    pub nodes: Vec<NodeSnapshot>,
    pub total_hashes: usize,
}

#[derive(Debug, Default)]
pub struct SampleClaim {
    pub nodes: Vec<NodeSnapshot>,
    pub eligible: usize,
    pub fallback: usize,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct KTableDiagStats {
    pub bep51_yes: usize,
    pub bep51_no: usize,
    pub bep51_unknown: usize,
    pub unproductive_nodes: usize,
    pub full_buckets: usize,
    pub unique_slash24: usize,
    pub max_slash24_nodes: usize,
}

pub struct KTable {
    inner: RwLock<Inner>,
}

struct Inner {
    origin: Id,
    nodes: HashMap<Id, Node>,
    hashes: HashMap<Id, HashEntry>,
    nodes_btree: btree::Btree,
    hashes_btree: btree::Btree,
    reverse: HashMap<IpAddr, AddrInfo>,
}

pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
    }
}

impl KTable {
    pub fn new(origin: Id) -> Self {
        Self {
            inner: RwLock::new(Inner {
                origin,
                nodes: HashMap::new(),
                hashes: HashMap::new(),
                nodes_btree: btree::Btree::new(origin.0, NODES_K, true),
                hashes_btree: btree::Btree::new(origin.0, HASHES_K, true),
                reverse: HashMap::new(),
            }),
        }
    }

    pub fn origin(&self) -> Id {
        self.read().origin
    }

    pub fn node_count(&self) -> usize {
        self.read().nodes.len()
    }

    pub fn hash_count(&self) -> usize {
        self.read().hashes.len()
    }

    pub fn diag_stats(&self) -> KTableDiagStats {
        let inner = self.read();
        let mut stats = KTableDiagStats {
            full_buckets: inner.nodes_btree.full_bucket_count(),
            ..Default::default()
        };
        let mut slash24_counts: HashMap<[u8; 3], usize> = HashMap::new();
        for node in inner.nodes.values() {
            match node.bep51_support {
                ProtocolSupport::Yes => stats.bep51_yes += 1,
                ProtocolSupport::No => stats.bep51_no += 1,
                ProtocolSupport::Unknown => stats.bep51_unknown += 1,
            }
            if node.no_new_samples >= 1 {
                stats.unproductive_nodes += 1;
            }
            if let IpAddr::V4(v4) = canonical_ip(node.addr.ip()) {
                let o = v4.octets();
                let count = slash24_counts.entry([o[0], o[1], o[2]]).or_insert(0);
                *count += 1;
                if *count > stats.max_slash24_nodes {
                    stats.max_slash24_nodes = *count;
                }
            }
        }
        stats.unique_slash24 = slash24_counts.len();
        stats
    }

    fn read(&self) -> RwLockReadGuard<'_, Inner> {
        self.inner.read()
    }

    fn write(&self) -> RwLockWriteGuard<'_, Inner> {
        self.inner.write()
    }

    pub fn would_accept(&self, id: Id) -> bool {
        let inner = self.read();
        inner.nodes_btree.can_put(&id.0)
    }

    pub fn put_node(&self, id: Id, addr: SocketAddr, options: &[NodeOption]) -> btree::PutResult {
        let addr = SocketAddr::new(canonical_ip(addr.ip()), addr.port());
        let mut inner = self.write();
        let ip = canonical_ip(addr.ip());
        if let Some(existing_id) = inner.reverse.get(&ip).and_then(|info| info.peer_id) {
            if existing_id != id && !existing_id.is_zero() && inner.nodes.contains_key(&existing_id)
            {
                return btree::PutResult::Rejected;
            }
        }
        let result = inner.nodes_btree.put(id.0);
        match result {
            btree::PutResult::Accepted => {
                let mut node = Node::new(id, addr);
                for opt in options {
                    node.apply(opt.clone());
                }
                inner.register_peer_id(canonical_ip(addr.ip()), id);
                inner.nodes.insert(id, node);
            }
            btree::PutResult::AlreadyExists => {
                let old_ip = inner.nodes.get(&id).map(|n| canonical_ip(n.addr.ip()));
                if let Some(node) = inner.nodes.get_mut(&id) {
                    node.addr = addr;
                    for opt in options {
                        node.apply(opt.clone());
                    }
                }
                let new_ip = canonical_ip(addr.ip());
                if old_ip != Some(new_ip) {
                    if let Some(old_ip) = old_ip {
                        inner.unregister_peer_addr(old_ip);
                    }
                }
                inner.register_peer_id(new_ip, id);
            }
            btree::PutResult::Rejected => {}
        }
        result
    }

    pub fn drop_node(&self, id: Id) -> bool {
        let mut inner = self.write();
        let Some(node) = inner.nodes.remove(&id) else {
            return false;
        };
        inner.unregister_peer_addr(canonical_ip(node.addr.ip()));
        inner.nodes_btree.drop(id.0)
    }

    pub fn drop_addr(&self, addr: IpAddr) -> bool {
        let inner = self.read();
        let key = canonical_ip(addr);
        let Some(info) = inner.reverse.get(&key) else {
            return false;
        };
        let Some(peer_id) = info.peer_id.filter(|id| !id.is_zero()) else {
            return false;
        };
        drop(inner);
        self.drop_node(peer_id)
    }

    pub fn put_hash(&self, id: Id, peers: &[HashPeer]) -> btree::PutResult {
        let mut inner = self.write();
        let result = inner.hashes_btree.put(id.0);
        match result {
            btree::PutResult::Accepted => {
                let entry = HashEntry::new(id, peers);
                let addrs: Vec<IpAddr> = entry.peers.iter().map(|(ip, _)| *ip).collect();
                inner.hashes.insert(id, entry);
                for ip in addrs {
                    inner.register_hash_addr(ip, id);
                }
            }
            btree::PutResult::AlreadyExists => {
                let addrs: Vec<IpAddr> = if let Some(entry) = inner.hashes.get_mut(&id) {
                    entry.update(peers);
                    entry.peers.iter().map(|(ip, _)| *ip).collect()
                } else {
                    Vec::new()
                };
                for ip in addrs {
                    inner.register_hash_addr(ip, id);
                }
            }
            btree::PutResult::Rejected => {}
        }
        if inner.hashes.len() >= HASHES_K {
            inner.prune_expired_hashes(SystemTime::now(), 8);
        }
        result
    }

    pub fn get_closest_nodes(&self, id: Id) -> Vec<NodeSnapshot> {
        let inner = self.read();
        let closest = inner.nodes_btree.closest(&id.0, 8);
        closest
            .into_iter()
            .filter_map(|node_id| {
                Id::from_byte_slice(&node_id)
                    .ok()
                    .and_then(|id| inner.nodes.get(&id))
                    .map(Node::snapshot)
            })
            .collect()
    }

    pub fn get_oldest_nodes(&self, cutoff: SystemTime, n: usize) -> Vec<NodeSnapshot> {
        let inner = self.read();
        let mut peers: Vec<NodeSnapshot> = inner
            .nodes
            .values()
            .filter(|node| node.last_responded_at < cutoff)
            .map(Node::snapshot)
            .collect();
        peers.sort_by_key(|n| n.last_responded_at);
        if n > 0 && peers.len() > n {
            peers.truncate(n);
        }
        peers
    }

    pub fn get_nodes_for_sample_info_hashes(&self, n: usize) -> Vec<NodeSnapshot> {
        if n == 0 {
            return Vec::new();
        }
        let inner = self.read();
        let now = SystemTime::now();
        let mut candidates: Vec<NodeSnapshot> = inner
            .nodes
            .values()
            .filter(|node| node.snapshot().is_sample_info_hashes_candidate(now))
            .map(Node::snapshot)
            .collect();
        if candidates.len() > n {
            candidates.select_nth_unstable_by_key(n - 1, |node| node.next_sample_at);
            candidates.truncate(n);
        }
        candidates.sort_by_key(|node| node.next_sample_at);
        candidates
    }

    pub fn claim_nodes_for_sample_info_hashes(
        &self,
        limit: usize,
        fallback_floor: usize,
    ) -> SampleClaim {
        if limit == 0 {
            return SampleClaim::default();
        }
        let now = SystemTime::now();
        let mut inner = self.write();
        let mut eligible: Vec<Id> = inner
            .nodes
            .iter()
            .filter(|(_, node)| node.is_sample_candidate(now))
            .map(|(id, _)| *id)
            .collect();
        eligible.sort_by_key(|id| {
            inner
                .nodes
                .get(id)
                .map(|node| node.next_sample_at)
                .unwrap_or(UNKNOWN_TIME)
        });
        eligible.truncate(limit);
        let eligible_count = eligible.len();
        let mut selected = eligible;
        let selected_set: HashSet<Id> = selected.iter().copied().collect();
        let mut fallback_count = 0usize;
        if selected.len() < fallback_floor {
            let mut future: Vec<(Id, SystemTime)> = inner
                .nodes
                .iter()
                .filter(|(id, node)| {
                    !selected_set.contains(id)
                        && node.bep51_support != ProtocolSupport::No
                        && node.sample_claimed_until <= now
                        && now
                            .duration_since(node.last_responded_at)
                            .map(|d| d >= Duration::from_secs(1))
                            .unwrap_or(false)
                        && node.next_sample_at > now
                })
                .map(|(id, node)| (*id, node.next_sample_at))
                .collect();
            future.sort_by_key(|(_, next)| *next);
            let need = limit.saturating_sub(selected.len());
            for (id, _) in future.into_iter().take(need) {
                selected.push(id);
                fallback_count += 1;
            }
        }
        let mut snapshots = Vec::with_capacity(selected.len());
        let claim_until = now + SAMPLE_CLAIM_LEASE;
        for (idx, id) in selected.into_iter().enumerate() {
            if let Some(node) = inner.nodes.get_mut(&id) {
                let mut snapshot = node.snapshot();
                snapshot.next_sample_at = now;
                snapshot.is_fallback = idx >= eligible_count;
                node.sample_claimed_until = claim_until;
                snapshots.push(snapshot);
            }
        }
        SampleClaim {
            nodes: snapshots,
            eligible: eligible_count,
            fallback: fallback_count,
        }
    }

    pub fn evict_unproductive_nodes(&self, max_to_drop: usize) -> usize {
        if max_to_drop == 0 {
            return 0;
        }
        let now = SystemTime::now();
        let mut inner = self.write();
        // Priority 0: confirmed non-BEP-51 nodes; Priority 1: unproductive sampled nodes
        let mut candidates: Vec<(Id, u8, u32, SystemTime)> = inner
            .nodes
            .iter()
            .filter_map(|(id, node)| {
                if node.bep51_support == ProtocolSupport::No {
                    Some((*id, 0u8, u32::MAX, node.last_responded_at))
                } else if node.no_new_samples >= 1
                    && now
                        .duration_since(node.last_sampled_at)
                        .map(|age| age >= EVICT_MIN_SAMPLE_AGE)
                        .unwrap_or(false)
                {
                    Some((*id, 1u8, node.no_new_samples, node.last_sampled_at))
                } else {
                    None
                }
            })
            .collect();
        candidates.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.cmp(&b.3))
        });
        let mut dropped = 0usize;
        for (id, _, _, _) in candidates.into_iter().take(max_to_drop) {
            if let Some(node) = inner.nodes.remove(&id) {
                inner.unregister_peer_addr(canonical_ip(node.addr.ip()));
                inner.nodes_btree.drop(id.0);
                dropped += 1;
            }
        }
        dropped
    }

    pub fn filter_known_addrs(&self, addrs: &[IpAddr]) -> Vec<IpAddr> {
        let inner = self.read();
        addrs
            .iter()
            .copied()
            .filter(|addr| !inner.reverse.contains_key(&canonical_ip(*addr)))
            .collect()
    }

    pub fn get_hash_or_closest_nodes(&self, id: Id) -> GetHashOrClosestNodesResult {
        let inner = self.read();
        if let Some(hash) = inner.hashes.get(&id) {
            return GetHashOrClosestNodesResult {
                hash: Some(HashSnapshot {
                    id: hash.id,
                    peers: hash.peers(),
                    dropped: hash.dropped,
                }),
                closest_nodes: Vec::new(),
                found: true,
            };
        }
        let closest = inner.nodes_btree.closest(&id.0, 8);
        let closest_nodes = closest
            .into_iter()
            .filter_map(|node_id| {
                Id::from_byte_slice(&node_id)
                    .ok()
                    .and_then(|id| inner.nodes.get(&id))
                    .map(Node::snapshot)
            })
            .collect();
        GetHashOrClosestNodesResult {
            hash: None,
            closest_nodes,
            found: false,
        }
    }

    pub fn sample_hashes_and_nodes(&self) -> SampleHashesAndNodesResult {
        let inner = self.read();
        let n_hashes = 20usize;
        let hashes: Vec<HashSnapshot> = inner
            .hashes
            .values()
            .take(n_hashes)
            .map(|h| HashSnapshot {
                id: h.id,
                peers: h.peers(),
                dropped: h.dropped,
            })
            .collect();
        let n_nodes = 20 + (n_hashes - hashes.len());
        let nodes: Vec<NodeSnapshot> = inner
            .nodes
            .values()
            .take(n_nodes)
            .map(Node::snapshot)
            .collect();
        SampleHashesAndNodesResult {
            hashes,
            nodes,
            total_hashes: inner.hashes.len(),
        }
    }
}

impl Inner {
    fn register_peer_id(&mut self, ip: IpAddr, id: Id) {
        let info = self.reverse.entry(canonical_ip(ip)).or_default();
        info.peer_id = Some(id);
    }

    fn unregister_peer_addr(&mut self, ip: IpAddr) {
        if let Some(info) = self.reverse.get_mut(&ip) {
            info.peer_id = None;
            if info.is_empty() {
                self.reverse.remove(&ip);
            }
        }
    }

    fn register_hash_addr(&mut self, ip: IpAddr, hash: Id) {
        let info = self.reverse.entry(canonical_ip(ip)).or_default();
        info.hashes.insert(hash);
    }

    fn prune_expired_hashes(&mut self, now: SystemTime, max_to_drop: usize) {
        if self.hashes.is_empty() || max_to_drop == 0 {
            return;
        }
        let cutoff = now.checked_sub(HASH_TTL).unwrap_or(UNKNOWN_TIME);
        let expired: Vec<Id> = self
            .hashes
            .iter()
            .filter(|(_, h)| h.updated_at < cutoff)
            .take(max_to_drop)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            if let Some(hash) = self.hashes.remove(&id) {
                for peer in hash.peers() {
                    let ip = canonical_ip(peer.addr.ip());
                    if let Some(info) = self.reverse.get_mut(&ip) {
                        info.hashes.remove(&id);
                        if info.is_empty() {
                            self.reverse.remove(&ip);
                        }
                    }
                }
                self.hashes_btree.drop(id.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::sync::Arc;

    fn addr(a: u8, b: u8, c: u8, d: u8) -> SocketAddr {
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), 6881))
    }

    #[test]
    fn put_hash_caps_peers_and_cleans_reverse_map() {
        let kt = KTable::new(Id([0x01; 20]));
        let hash_id = Id([0xAA; 20]);
        let mut peers = Vec::new();
        for i in 0..(MAX_PEERS_PER_HASH + 25) {
            let ip = Ipv4Addr::new(203, 0, (i / 250) as u8, (i % 250 + 1) as u8);
            peers.push(HashPeer::new(SocketAddr::V4(SocketAddrV4::new(ip, 6881))));
        }
        kt.put_hash(hash_id, &peers);
        let got = kt.get_hash_or_closest_nodes(hash_id);
        assert!(got.found);
        let hash = got.hash.unwrap();
        assert_eq!(hash.peers.len(), MAX_PEERS_PER_HASH);
        assert_eq!(kt.read().reverse.len(), MAX_PEERS_PER_HASH);

        let shared = addr(203, 0, 0, 10);
        let node_id = Id([0x22; 20]);
        kt.put_node(node_id, shared, &[]);
        assert!(kt
            .filter_known_addrs(&[canonical_ip(shared.ip())])
            .is_empty());
        assert!(kt.drop_node(node_id));

        {
            let mut inner = kt.write();
            let cutoff = SystemTime::now() - Duration::from_secs(3600 * 2);
            if let Some(h) = inner.hashes.get_mut(&hash_id) {
                h.updated_at = cutoff;
            }
            inner.prune_expired_hashes(SystemTime::now(), 10);
        }
        assert_eq!(kt.read().reverse.len(), 0);
    }

    #[test]
    fn concurrent_reads_and_writes_are_safe() {
        let kt = Arc::new(KTable::new(Id([0x01; 20])));
        let hash_id = Id([0xAB; 20]);
        kt.put_hash(hash_id, &[HashPeer::new(addr(198, 51, 100, 1))]);
        let mut handles = Vec::new();
        for worker in 0..4u8 {
            let kt = Arc::clone(&kt);
            handles.push(std::thread::spawn(move || {
                for i in 0..100u8 {
                    kt.put_hash(
                        hash_id,
                        &[HashPeer::new(addr(198, 51, worker, i.wrapping_add(1)))],
                    );
                }
            }));
        }
        for _ in 0..4 {
            let kt = Arc::clone(&kt);
            handles.push(std::thread::spawn(move || {
                for _ in 0..100 {
                    let res = kt.get_hash_or_closest_nodes(hash_id);
                    if res.found {
                        assert!(!res.hash.unwrap().peers.is_empty());
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn bep51_candidate_respects_support_and_backoff() {
        let kt = KTable::new(Id([0x02; 20]));
        let id = Id([0x03; 20]);
        let now = SystemTime::now();
        kt.put_node(
            id,
            addr(192, 0, 2, 1),
            &[
                NodeOption::Responded,
                NodeOption::Bep51Support(true),
                NodeOption::SampleInfoHashesRes {
                    discovered_num: 0,
                    total_num: 10,
                    next_sample_time: now + Duration::from_secs(60),
                },
            ],
        );
        assert!(kt.get_nodes_for_sample_info_hashes(10).is_empty());
        let id2 = Id([0x04; 20]);
        kt.put_node(
            id2,
            addr(192, 0, 2, 2),
            &[NodeOption::Responded, NodeOption::Bep51Support(false)],
        );
        assert!(kt.get_nodes_for_sample_info_hashes(10).is_empty());
    }
    #[test]
    fn sample_claim_falls_back_when_pool_future_and_caps_backoff() {
        let kt = KTable::new(Id([0x05; 20]));
        let now = SystemTime::now();
        for i in 0..12u8 {
            let id = Id([0x10 + i; 20]);
            kt.put_node(
                id,
                addr(8, 8, 8, i + 1),
                &[
                    NodeOption::Responded,
                    NodeOption::Bep51Support(true),
                    NodeOption::SampleInfoHashesRes {
                        discovered_num: 0,
                        total_num: 10,
                        next_sample_time: now + Duration::from_secs(6 * 60 * 60),
                    },
                ],
            );
        }
        {
            let mut inner = kt.write();
            let max_next = SystemTime::now() + Duration::from_secs(MAX_SAMPLE_INTERVAL_SECS + 2);
            for node in inner.nodes.values_mut() {
                node.last_responded_at = now - Duration::from_secs(10);
                assert_eq!(node.no_new_samples, 1);
                assert!(node.next_sample_at <= max_next);
            }
        }
        let first = kt.claim_nodes_for_sample_info_hashes(10, 2);
        assert_eq!(first.eligible, 0);
        assert_eq!(first.fallback, 10);
        assert_eq!(first.nodes.len(), 10);
        assert!(first.nodes.iter().all(|n| n.is_fallback));
        let second = kt.claim_nodes_for_sample_info_hashes(10, 2);
        assert_eq!(second.eligible, 0);
        assert_eq!(second.fallback, 2);
        assert_eq!(second.nodes.len(), 2);
        assert!(second.nodes.iter().all(|n| n.is_fallback));
        assert!(first
            .nodes
            .iter()
            .all(|a| second.nodes.iter().all(|b| a.id != b.id)));
        assert!(kt
            .claim_nodes_for_sample_info_hashes(10, 2)
            .nodes
            .is_empty());
    }

    #[test]
    fn evicts_only_old_unproductive_sampled_nodes() {
        let kt = KTable::new(Id([0x06; 20]));
        let now = SystemTime::now();
        let stale_id = Id([0x21; 20]);
        let productive_id = Id([0x22; 20]);
        kt.put_node(
            stale_id,
            addr(8, 8, 9, 1),
            &[
                NodeOption::Responded,
                NodeOption::Bep51Support(true),
                NodeOption::SampleInfoHashesRes {
                    discovered_num: 0,
                    total_num: 10,
                    next_sample_time: now + Duration::from_secs(300),
                },
            ],
        );
        kt.put_node(
            productive_id,
            addr(8, 8, 9, 2),
            &[
                NodeOption::Responded,
                NodeOption::Bep51Support(true),
                NodeOption::SampleInfoHashesRes {
                    discovered_num: 5,
                    total_num: 10,
                    next_sample_time: now + Duration::from_secs(300),
                },
            ],
        );
        {
            let mut inner = kt.write();
            for id in [stale_id, productive_id] {
                if let Some(node) = inner.nodes.get_mut(&id) {
                    node.last_sampled_at = now - Duration::from_secs(120);
                }
            }
        }
        assert_eq!(kt.evict_unproductive_nodes(10), 1);
        assert_eq!(kt.node_count(), 1);
        let inner = kt.read();
        assert!(inner.nodes.contains_key(&productive_id));
        assert!(!inner.nodes.contains_key(&stale_id));
    }

    #[test]
    fn diag_stats_counts_bep51_and_slash24() {
        let kt = KTable::new(Id([0x07; 20]));
        kt.put_node(
            Id([0x31; 20]),
            addr(8, 8, 10, 1),
            &[NodeOption::Bep51Support(true)],
        );
        kt.put_node(
            Id([0x32; 20]),
            addr(8, 8, 10, 2),
            &[NodeOption::Bep51Support(false)],
        );
        kt.put_node(Id([0x33; 20]), addr(8, 8, 11, 1), &[NodeOption::Responded]);
        let diag = kt.diag_stats();
        assert_eq!(diag.bep51_yes, 1);
        assert_eq!(diag.bep51_no, 1);
        assert_eq!(diag.bep51_unknown, 1);
        assert_eq!(diag.unique_slash24, 2);
        assert_eq!(diag.max_slash24_nodes, 2);
    }

    #[test]
    fn evicts_bep51_no_nodes_ahead_of_unproductive_nodes() {
        let kt = KTable::new(Id([0x09; 20]));
        let now = SystemTime::now();
        let no_bep51_id = Id([0x51; 20]);
        let stale_id = Id([0x52; 20]);
        kt.put_node(
            no_bep51_id,
            addr(8, 8, 13, 1),
            &[NodeOption::Responded, NodeOption::Bep51Support(false)],
        );
        kt.put_node(
            stale_id,
            addr(8, 8, 13, 2),
            &[
                NodeOption::Responded,
                NodeOption::Bep51Support(true),
                NodeOption::SampleInfoHashesRes {
                    discovered_num: 0,
                    total_num: 10,
                    next_sample_time: now + Duration::from_secs(300),
                },
            ],
        );
        {
            let mut inner = kt.write();
            inner.nodes.get_mut(&stale_id).unwrap().last_sampled_at =
                now - Duration::from_secs(120);
        }
        assert_eq!(kt.evict_unproductive_nodes(1), 1);
        let inner = kt.read();
        assert!(!inner.nodes.contains_key(&no_bep51_id));
        assert!(inner.nodes.contains_key(&stale_id));
    }
}
