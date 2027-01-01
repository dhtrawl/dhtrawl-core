use crate::dhtcrawler::frontier::{DEFAULT_FRONTIER_LIFO, DEFAULT_FRONTIER_QUEUE_CAP};
use crate::protocol::dht::server::{ServerConfig, DEFAULT_QUERY_TIMEOUT};
use std::time::Duration;

pub const DEFAULT_FRONTIER_SAMPLE_TIMEOUT: Duration = Duration::from_secs(2);
pub const DEFAULT_GET_PEERS_TIMEOUT: Duration = DEFAULT_QUERY_TIMEOUT;

#[derive(Clone, Debug)]
pub struct CrawlerConfig {
    pub scaling_factor: usize,
    pub bootstrap_nodes: Vec<String>,
    pub reseed_bootstrap_nodes_interval: Duration,
    pub save_files_threshold: usize,
    pub save_pieces: bool,
    pub rescrape_threshold: Duration,
    pub allow_ipv6: bool,
    pub dht_server: ServerConfig,
    pub meta_info_timeout: Duration,
    pub old_peer_threshold: Duration,
    pub get_oldest_nodes_interval: Duration,
    pub metadata_requester_timeout: Duration,
    pub enable_scrape: bool,
    pub scrape_timeout: Duration,
    pub metadata_adaptive_race: bool,
    pub frontier_mode: bool,
    pub frontier_sample_timeout: Duration,
    pub frontier_sample_timeout_v6: Option<Duration>,
    pub adaptive_sample_timeout: bool,
    pub kanban_sample_concurrency: bool,
    pub bandit_scheduling: bool,
    pub revisit_opportunity_gate: bool,
    /// Passively track delayed recovery for sampled hashes without scheduling retries.
    pub observe_recovery: bool,
    /// Randomized one-peer recovery. Requires an external health heartbeat.
    pub recovery_trial: bool,
    /// Enroll at first-layer sample dedup instead of metadata dedup.
    pub early_recovery_trial: bool,
    /// Compare reactive recovery with two timed probes after a first failure.
    pub scheduled_recovery_trial: bool,
    /// Reuse a fresh peer in a duplicate reply only after the first set fails.
    pub peer_merge_trial: bool,
    /// Adaptive source allocation and paired fixed-budget endpoint selection.
    pub adaptive_peer_trial: bool,
    pub get_peers_timeout: Duration,
    pub frontier_queue_cap: usize,
    pub frontier_lifo: bool,
}

impl Default for CrawlerConfig {
    fn default() -> Self {
        Self {
            scaling_factor: 10,
            bootstrap_nodes: default_bootstrap_nodes(),
            reseed_bootstrap_nodes_interval: Duration::from_secs(10 * 60),
            save_files_threshold: 100,
            save_pieces: false,
            rescrape_threshold: Duration::from_secs(24 * 30 * 60 * 60),
            allow_ipv6: false,
            dht_server: ServerConfig::default(),
            meta_info_timeout: Duration::from_secs(15),
            old_peer_threshold: Duration::from_secs(15 * 60),
            get_oldest_nodes_interval: Duration::from_secs(10),
            metadata_requester_timeout: Duration::from_secs(6),
            enable_scrape: true,
            scrape_timeout: Duration::from_millis(800),
            metadata_adaptive_race: true,
            frontier_mode: true,
            frontier_sample_timeout: DEFAULT_FRONTIER_SAMPLE_TIMEOUT,
            frontier_sample_timeout_v6: None,
            adaptive_sample_timeout: true,
            kanban_sample_concurrency: true,
            bandit_scheduling: true,
            revisit_opportunity_gate: true,
            observe_recovery: false,
            recovery_trial: false,
            early_recovery_trial: false,
            scheduled_recovery_trial: false,
            peer_merge_trial: false,
            adaptive_peer_trial: false,
            get_peers_timeout: DEFAULT_GET_PEERS_TIMEOUT,
            frontier_queue_cap: DEFAULT_FRONTIER_QUEUE_CAP,
            frontier_lifo: DEFAULT_FRONTIER_LIFO,
        }
    }
}

pub fn default_bootstrap_nodes() -> Vec<String> {
    [
        "router.utorrent.com:6881",
        "router.bittorrent.com:6881",
        "dht.transmissionbt.com:6881",
        "dht.aelitis.com:6881",
        "router.silotis.us:6881",
        "dht.libtorrent.org:25401",
        "dht.anacrolix.link:42069",
        "router.bittorrent.cloud:42069",
        "router.bitcomet.com:6881",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    use std::str::FromStr;

    #[test]
    fn default_bootstrap_nodes_are_valid_and_unique() {
        let nodes = CrawlerConfig::default().bootstrap_nodes;
        assert!(!nodes.is_empty());
        let mut seen = std::collections::HashSet::new();
        for node in nodes {
            let host_port = node.rsplit_once(':').unwrap();
            assert!(!host_port.0.is_empty());
            let port: u16 = host_port.1.parse().unwrap();
            assert!(port > 0);
            if let Ok(addr) = SocketAddr::from_str(&node) {
                assert!(addr.port() > 0);
            }
            assert!(
                seen.insert(node.clone()),
                "duplicate bootstrap node: {node}"
            );
        }
    }
}
