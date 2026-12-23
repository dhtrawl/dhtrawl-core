use crate::dhtcrawler::frontier::{SampleFrontier, SpliderTargetGen};
use crate::protocol::dht::client::{
    DhtTransport, FindNodeResult, GetPeersResult, GetPeersScrapeResult, NodeInfo, PingResult,
    SampleInfoHashesResult,
};
use crate::protocol::dht::scrape::ScrapeBloomFilter;
use crate::protocol::dht::server::ClientError;
use crate::protocol::id::Id;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const PREFIX_BITS: usize = 16;
const PREFIX_BUCKETS: usize = 1 << PREFIX_BITS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualClock {
    now_millis: u64,
}

impl VirtualClock {
    pub fn new() -> Self {
        Self { now_millis: 0 }
    }

    pub fn now_millis(&self) -> u64 {
        self.now_millis
    }

    pub fn advance_millis(&mut self, millis: u64) {
        self.now_millis = self.now_millis.saturating_add(millis);
    }
}

impl Default for VirtualClock {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug)]
struct SimNode {
    id: Id,
    online: bool,
}

#[derive(Debug)]
pub struct LazyOracle {
    buckets: Vec<Vec<SimNode>>,
    nodes: usize,
}

impl LazyOracle {
    pub fn seeded(nodes: usize, seed: u64) -> Self {
        let mut buckets = (0..PREFIX_BUCKETS).map(|_| Vec::new()).collect::<Vec<_>>();
        let mut rng = StdRng::seed_from_u64(seed);
        for _ in 0..nodes {
            let mut bytes = [0u8; 20];
            rng.fill(&mut bytes);
            let id = Id(bytes);
            buckets[prefix(&id)].push(SimNode { id, online: true });
        }
        Self { buckets, nodes }
    }

    pub fn node_count(&self) -> usize {
        self.nodes
    }

    fn apply_churn(&mut self, rng: &mut StdRng, fraction: f64) -> usize {
        let changes = ((self.nodes as f64 * fraction.clamp(0.0, 1.0)).round() as usize).max(1);
        let mut changed = 0;
        for _ in 0..changes {
            let bucket_index = rng.gen_range(0..PREFIX_BUCKETS);
            let bucket = &mut self.buckets[bucket_index];
            if bucket.is_empty() {
                continue;
            }
            let node_index = rng.gen_range(0..bucket.len());
            bucket[node_index].online = !bucket[node_index].online;
            changed += 1;
        }
        changed
    }

    pub fn find_node(&self, target: Id, limit: usize) -> Vec<Id> {
        let limit = limit.max(1);
        let target_prefix = prefix(&target);
        let mut candidates = Vec::with_capacity(limit * 2);
        for prefix_distance in 0..PREFIX_BUCKETS {
            let index = target_prefix ^ prefix_distance;
            collect_online(&self.buckets[index], &mut candidates);
            if candidates.len() >= limit * 4 {
                break;
            }
        }
        candidates.sort_unstable_by_key(|node| xor_distance(&node.id, &target));
        candidates
            .into_iter()
            .take(limit)
            .map(|node| node.id)
            .collect()
    }
}

#[derive(Clone)]
pub struct SimulatedDhtTransport {
    oracle: Arc<Mutex<LazyOracle>>,
    node_id: Id,
}

#[derive(Clone, Debug, Serialize)]
pub struct SamplingReport {
    pub rounds: usize,
    pub sample_requests: usize,
    pub sample_hashes: usize,
    pub nodes_enqueued: usize,
    pub nodes_deduped: usize,
    pub nodes_dropped: usize,
}

pub struct TransportSamplingHarness<T> {
    transport: T,
    frontier: SampleFrontier,
    target_gen: SpliderTargetGen,
}

impl<T: DhtTransport> TransportSamplingHarness<T> {
    pub fn new(transport: T, frontier_capacity: usize) -> Self {
        Self {
            transport,
            frontier: SampleFrontier::new_configured(frontier_capacity.max(1), true),
            target_gen: SpliderTargetGen::default(),
        }
    }

    pub async fn run_rounds(&self, rounds: usize, batch_size: usize) -> SamplingReport {
        let seed_addr: SocketAddr = "198.51.100.1:6881".parse().unwrap();
        let seed_target = self.target_gen.next_target();
        let mut nodes_enqueued = 0;
        let mut nodes_deduped = 0;
        let mut nodes_dropped = 0;
        if let Ok(result) = self.transport.find_node(seed_addr, seed_target).await {
            let outcome = self.frontier.push_discovered(
                result.nodes.into_iter().map(|node| (node.id, node.addr)),
                false,
                is_simulated_public_ip,
            );
            nodes_enqueued += outcome.enqueued;
            nodes_deduped += outcome.deduped;
            nodes_dropped += outcome.dropped_full;
        }

        let mut sample_requests = 0;
        let mut sample_hashes = 0;
        for _ in 0..rounds {
            let batch = self.frontier.pop_batch(batch_size.max(1));
            if batch.nodes.is_empty() {
                break;
            }
            for node in batch.nodes {
                let target = self.target_gen.next_target();
                let Ok(result) = self.transport.sample_infohashes(node.addr, target).await else {
                    continue;
                };
                sample_requests += 1;
                sample_hashes += result.samples.len();
                let outcome = self.frontier.push_discovered(
                    result.nodes.into_iter().map(|child| (child.id, child.addr)),
                    false,
                    is_simulated_public_ip,
                );
                nodes_enqueued += outcome.enqueued;
                nodes_deduped += outcome.deduped;
                nodes_dropped += outcome.dropped_full;
            }
        }
        SamplingReport {
            rounds,
            sample_requests,
            sample_hashes,
            nodes_enqueued,
            nodes_deduped,
            nodes_dropped,
        }
    }
}

fn is_simulated_public_ip(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(address) if address.octets()[0] == 198 && address.octets()[1] == 51)
}

impl SimulatedDhtTransport {
    pub fn new(nodes: usize, seed: u64, node_id: Id) -> Self {
        Self {
            oracle: Arc::new(Mutex::new(LazyOracle::seeded(nodes, seed))),
            node_id,
        }
    }

    fn node_addr(id: Id) -> SocketAddr {
        SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(198, 51, id.0[0], id.0[1].max(1))),
            6881,
        )
    }

    fn find_nodes(&self, target: Id) -> Vec<NodeInfo> {
        let oracle = self
            .oracle
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        oracle
            .find_node(target, 8)
            .into_iter()
            .map(|id| NodeInfo {
                addr: Self::node_addr(id),
                id,
            })
            .collect()
    }
}

impl DhtTransport for SimulatedDhtTransport {
    fn node_id(&self) -> Id {
        self.node_id
    }

    fn ping<'a>(
        &'a self,
        _addr: SocketAddr,
    ) -> Pin<Box<dyn Future<Output = Result<PingResult, ClientError>> + Send + 'a>> {
        Box::pin(async move { Ok(PingResult { id: self.node_id }) })
    }

    fn find_node<'a>(
        &'a self,
        _addr: SocketAddr,
        target: Id,
    ) -> Pin<Box<dyn Future<Output = Result<FindNodeResult, ClientError>> + Send + 'a>> {
        Box::pin(async move {
            Ok(FindNodeResult {
                id: self.node_id,
                nodes: self.find_nodes(target),
            })
        })
    }

    fn get_peers<'a>(
        &'a self,
        _addr: SocketAddr,
        info_hash: Id,
    ) -> Pin<Box<dyn Future<Output = Result<GetPeersResult, ClientError>> + Send + 'a>> {
        Box::pin(async move {
            Ok(GetPeersResult {
                id: self.node_id,
                values: Vec::new(),
                nodes: self.find_nodes(info_hash),
            })
        })
    }

    fn get_peers_scrape<'a>(
        &'a self,
        _addr: SocketAddr,
        info_hash: Id,
    ) -> Pin<Box<dyn Future<Output = Result<GetPeersScrapeResult, ClientError>> + Send + 'a>> {
        Box::pin(async move {
            Ok(GetPeersScrapeResult {
                id: self.node_id,
                values: Vec::new(),
                nodes: self.find_nodes(info_hash),
                bf_peers: ScrapeBloomFilter::default(),
                bf_seeders: ScrapeBloomFilter::default(),
            })
        })
    }

    fn sample_infohashes<'a>(
        &'a self,
        _addr: SocketAddr,
        target: Id,
    ) -> Pin<Box<dyn Future<Output = Result<SampleInfoHashesResult, ClientError>> + Send + 'a>>
    {
        Box::pin(async move {
            let mut samples = Vec::with_capacity(8);
            for index in 0..8u8 {
                let mut sample = target.0;
                sample[19] ^= index.wrapping_add(1);
                samples.push(Id(sample));
            }
            Ok(SampleInfoHashesResult {
                id: self.node_id,
                samples,
                nodes: self.find_nodes(target),
                num: 8,
                interval: 60,
            })
        })
    }
}

fn collect_online(nodes: &[SimNode], out: &mut Vec<SimNode>) {
    out.extend(nodes.iter().copied().filter(|node| node.online));
}

fn prefix(id: &Id) -> usize {
    usize::from(u16::from_be_bytes([id.0[0], id.0[1]]))
}

fn xor_distance(left: &Id, right: &Id) -> [u8; 20] {
    let mut distance = [0u8; 20];
    for (index, byte) in distance.iter_mut().enumerate() {
        *byte = left.0[index] ^ right.0[index];
    }
    distance
}

#[derive(Clone, Debug)]
pub struct SimulationConfig {
    pub nodes: usize,
    pub duration_secs: u64,
    pub requests_per_sec: u64,
    pub k: usize,
    pub seed: u64,
    pub latency_min_ms: u64,
    pub latency_max_ms: u64,
    pub loss_percent: f64,
    pub churn_interval_secs: u64,
    pub churn_fraction: f64,
}

impl Default for SimulationConfig {
    fn default() -> Self {
        Self {
            nodes: 1_000_000,
            duration_secs: 3_600,
            requests_per_sec: 1_000,
            k: 8,
            seed: 1,
            latency_min_ms: 20,
            latency_max_ms: 800,
            loss_percent: 0.10,
            churn_interval_secs: 300,
            churn_fraction: 0.01,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ResponseEvent {
    due_millis: u64,
    sequence: u64,
    responses: u8,
}

#[derive(Clone, Debug, Serialize)]
pub struct SimulationReport {
    pub nodes: usize,
    pub duration_secs: u64,
    pub requests_per_sec: u64,
    pub requests: u64,
    pub responses: u64,
    pub virtual_elapsed_secs: f64,
    pub wall_elapsed_secs: f64,
    pub speedup: f64,
    pub seed: u64,
    pub requests_lost: u64,
    pub responses_delivered: u64,
    pub churn_events: u64,
    pub nodes_toggled: u64,
    pub latency_min_ms: u64,
    pub latency_max_ms: u64,
    pub loss_percent: f64,
}

pub fn run_simulation(config: &SimulationConfig) -> SimulationReport {
    let mut oracle = LazyOracle::seeded(config.nodes, config.seed);
    let mut clock = VirtualClock::new();
    let mut rng = StdRng::seed_from_u64(config.seed ^ 0x9e37_79b9_7f4a_7c15);
    let requests = config.duration_secs.saturating_mul(config.requests_per_sec);
    let started = Instant::now();
    let mut responses = 0u64;
    let mut requests_lost = 0u64;
    let mut responses_delivered = 0u64;
    let mut churn_events = 0u64;
    let mut nodes_toggled = 0u64;
    let mut event_queue: BinaryHeap<Reverse<ResponseEvent>> = BinaryHeap::new();
    let latency_min_ms = config.latency_min_ms.min(config.latency_max_ms);
    let latency_max_ms = config.latency_max_ms.max(latency_min_ms);
    let request_interval_ms = 1_000 / config.requests_per_sec.max(1);
    for sequence in 0..requests {
        let request_time = sequence.saturating_mul(request_interval_ms);
        while clock.now_millis() < request_time {
            clock.advance_millis((request_time - clock.now_millis()).min(1));
            while let Some(Reverse(event)) = event_queue.peek().copied() {
                if event.due_millis > clock.now_millis() {
                    break;
                }
                let Reverse(delivered) = event_queue.pop().expect("event exists");
                responses_delivered += delivered.responses as u64;
            }
        }
        if config.churn_interval_secs > 0
            && clock.now_millis() > 0
            && clock.now_millis() % (config.churn_interval_secs * 1_000) == 0
        {
            nodes_toggled += oracle.apply_churn(&mut rng, config.churn_fraction) as u64;
            churn_events += 1;
        }
        let mut target_bytes = [0u8; 20];
        rng.fill(&mut target_bytes);
        let response_count = oracle.find_node(Id(target_bytes), config.k).len() as u8;
        responses += response_count as u64;
        if rng.gen_bool((config.loss_percent / 100.0).clamp(0.0, 1.0)) {
            requests_lost += 1;
        } else {
            let latency = rng.gen_range(latency_min_ms..=latency_max_ms);
            event_queue.push(Reverse(ResponseEvent {
                due_millis: clock.now_millis().saturating_add(latency),
                sequence,
                responses: response_count,
            }));
        }
    }
    let target_end_millis = config.duration_secs.saturating_mul(1_000);
    if clock.now_millis() < target_end_millis {
        clock.advance_millis(target_end_millis - clock.now_millis());
    }
    while let Some(Reverse(event)) = event_queue.pop() {
        responses_delivered += event.responses as u64;
    }
    let wall_elapsed_secs = started.elapsed().as_secs_f64();
    let virtual_elapsed_secs = clock.now_millis() as f64 / 1_000.0;
    SimulationReport {
        nodes: oracle.node_count(),
        duration_secs: config.duration_secs,
        requests_per_sec: config.requests_per_sec,
        requests,
        responses,
        virtual_elapsed_secs,
        wall_elapsed_secs,
        speedup: if wall_elapsed_secs > 0.0 {
            virtual_elapsed_secs / wall_elapsed_secs
        } else {
            0.0
        },
        seed: config.seed,
        requests_lost,
        responses_delivered,
        churn_events,
        nodes_toggled,
        latency_min_ms,
        latency_max_ms,
        loss_percent: config.loss_percent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_clock_is_deterministic() {
        let mut clock = VirtualClock::default();
        clock.advance_millis(10);
        clock.advance_millis(32);
        assert_eq!(clock.now_millis(), 42);
    }

    #[test]
    fn oracle_is_deterministic_for_same_seed() {
        let first = LazyOracle::seeded(10_000, 42);
        let second = LazyOracle::seeded(10_000, 42);
        let target = Id([7; 20]);
        assert_eq!(first.find_node(target, 8), second.find_node(target, 8));
    }

    #[test]
    fn simulation_reports_expected_request_count() {
        let report = run_simulation(&SimulationConfig {
            nodes: 1_000,
            duration_secs: 2,
            requests_per_sec: 10,
            k: 8,
            seed: 9,
            latency_min_ms: 0,
            latency_max_ms: 0,
            loss_percent: 0.0,
            churn_interval_secs: 0,
            churn_fraction: 0.0,
        });
        assert_eq!(report.requests, 20);
        assert_eq!(report.responses, 160);
        assert_eq!(report.virtual_elapsed_secs, 2.0);
    }

    #[tokio::test]
    async fn simulated_transport_matches_dht_response_shapes() {
        let transport = SimulatedDhtTransport::new(10_000, 42, Id([3; 20]));
        let addr = "198.51.100.1:6881".parse().unwrap();
        let target = Id([7; 20]);
        let find = transport.find_node(addr, target).await.unwrap();
        assert_eq!(find.id, Id([3; 20]));
        assert_eq!(find.nodes.len(), 8);
        assert!(find.nodes.iter().all(|node| node.addr.port() == 6881));

        let sample = transport.sample_infohashes(addr, target).await.unwrap();
        assert_eq!(sample.id, Id([3; 20]));
        assert_eq!(sample.samples.len(), 8);
        assert_eq!(sample.nodes.len(), 8);
        assert_eq!(sample.interval, 60);
    }

    #[tokio::test]
    async fn sampling_harness_runs_frontier_with_simulated_transport() {
        let transport = SimulatedDhtTransport::new(10_000, 42, Id([3; 20]));
        let harness = TransportSamplingHarness::new(transport, 128);
        let report = harness.run_rounds(4, 8).await;
        assert_eq!(report.rounds, 4);
        assert!(report.sample_requests > 0);
        assert_eq!(report.sample_hashes, report.sample_requests * 8);
        assert!(report.nodes_enqueued > 0);
    }
}
