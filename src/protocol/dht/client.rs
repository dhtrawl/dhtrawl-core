use super::msg::{Msg, MsgArgs, RecvMsg};
use super::responder::Responder;
use super::scrape::ScrapeBloomFilter;
use super::server::{ClientError, DhtServer};
use super::{Q_FIND_NODE, Q_GET_PEERS, Q_PING, Q_SAMPLE_INFOHASHES, WANT_NODES, WANT_NODES6};
use crate::protocol::id::Id;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeInfo {
    pub id: Id,
    pub addr: SocketAddr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PingResult {
    pub id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindNodeResult {
    pub id: Id,
    pub nodes: Vec<NodeInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GetPeersResult {
    pub id: Id,
    pub values: Vec<SocketAddr>,
    pub nodes: Vec<NodeInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GetPeersScrapeResult {
    pub id: Id,
    pub values: Vec<SocketAddr>,
    pub nodes: Vec<NodeInfo>,
    pub bf_peers: ScrapeBloomFilter,
    pub bf_seeders: ScrapeBloomFilter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleInfoHashesResult {
    pub id: Id,
    pub samples: Vec<Id>,
    pub nodes: Vec<NodeInfo>,
    pub num: i64,
    pub interval: i64,
    /// Raw BEP-51 interval; preserves missing vs explicitly advertised zero.
    pub interval_raw: Option<i64>,
}

#[derive(Clone)]
pub struct DhtClient {
    server: DhtServer,
    node_id: Id,
    virtual_id_prefix_bits: u8,
    passive_promote: Arc<AtomicBool>,
    want: Vec<String>,
}

impl DhtClient {
    pub fn new(server: DhtServer, node_id: Id, allow_ipv6: bool) -> Self {
        let want = if allow_ipv6 {
            vec![WANT_NODES.to_string(), WANT_NODES6.to_string()]
        } else {
            Vec::new()
        };
        Self {
            server,
            node_id,
            virtual_id_prefix_bits: 0,
            passive_promote: Arc::new(AtomicBool::new(true)),
            want,
        }
    }

    pub fn with_virtual_id_prefix_bits(mut self, prefix_bits: u8) -> Self {
        self.virtual_id_prefix_bits = prefix_bits.min(160);
        self
    }

    pub fn with_passive_promote(mut self, flag: Arc<AtomicBool>) -> Self {
        self.passive_promote = flag;
        self
    }

    #[inline]
    pub fn sender_id_for(&self, remote_id: Option<Id>) -> Id {
        if self.virtual_id_prefix_bits == 0 || !self.passive_promote.load(Ordering::Relaxed) {
            return self.node_id;
        }
        match remote_id {
            Some(rid) if !rid.is_zero() => {
                self.node_id.with_prefix_from(rid, self.virtual_id_prefix_bits)
            }
            _ => self.node_id,
        }
    }

    pub fn node_id(&self) -> Id {
        self.node_id
    }

    pub fn server(&self) -> &DhtServer {
        &self.server
    }

    pub fn responder(&self) -> Arc<Responder> {
        self.server.responder()
    }

    async fn query(
        &self,
        addr: SocketAddr,
        method: &str,
        args: MsgArgs,
    ) -> Result<RecvMsg, ClientError> {
        let res = self.server.query(addr, method, args).await?;
        if let Some(err) = res.msg.e.clone() {
            return Err(ClientError::Krpc(err));
        }
        if res.msg.r.is_none() {
            return Err(ClientError::MissingReturn);
        }
        Ok(res)
    }

    async fn query_with_timeout(
        &self,
        addr: SocketAddr,
        method: &str,
        args: MsgArgs,
        timeout: Duration,
    ) -> Result<RecvMsg, ClientError> {
        let res = self
            .server
            .query_with_timeout(addr, method, args, timeout)
            .await?;
        if let Some(err) = res.msg.e.clone() {
            return Err(ClientError::Krpc(err));
        }
        if res.msg.r.is_none() {
            return Err(ClientError::MissingReturn);
        }
        Ok(res)
    }

    pub async fn ping(&self, addr: SocketAddr) -> Result<PingResult, ClientError> {
        self.ping_for_node(addr, None).await
    }

    pub async fn ping_for_node(
        &self,
        addr: SocketAddr,
        remote_id: Option<Id>,
    ) -> Result<PingResult, ClientError> {
        let res = self
            .query(
                addr,
                Q_PING,
                MsgArgs {
                    id: self.sender_id_for(remote_id),
                    ..Default::default()
                },
            )
            .await?;
        Ok(PingResult {
            id: response_id(&res.msg)?,
        })
    }

    pub async fn find_node(
        &self,
        addr: SocketAddr,
        target: Id,
    ) -> Result<FindNodeResult, ClientError> {
        self.find_node_for_node(addr, target, None).await
    }

    pub async fn find_node_for_node(
        &self,
        addr: SocketAddr,
        target: Id,
        remote_id: Option<Id>,
    ) -> Result<FindNodeResult, ClientError> {
        let res = self
            .query(
                addr,
                Q_FIND_NODE,
                MsgArgs {
                    id: self.sender_id_for(remote_id),
                    target: Some(target),
                    want: self.want.clone(),
                    ..Default::default()
                },
            )
            .await?;
        Ok(FindNodeResult {
            id: response_id(&res.msg)?,
            nodes: extract_nodes(&res.msg),
        })
    }

    pub async fn get_peers(
        &self,
        addr: SocketAddr,
        info_hash: Id,
    ) -> Result<GetPeersResult, ClientError> {
        let res = self
            .query(
                addr,
                Q_GET_PEERS,
                MsgArgs {
                    id: self.node_id,
                    info_hash: Some(info_hash),
                    want: self.want.clone(),
                    ..Default::default()
                },
            )
            .await?;
        Ok(GetPeersResult {
            id: response_id(&res.msg)?,
            values: extract_values(&res.msg),
            nodes: extract_nodes(&res.msg),
        })
    }

    pub async fn get_peers_with_timeout(
        &self,
        addr: SocketAddr,
        info_hash: Id,
        timeout: Duration,
    ) -> Result<GetPeersResult, ClientError> {
        self.get_peers_with_timeout_for_node(addr, info_hash, timeout, None)
            .await
    }

    pub async fn get_peers_with_timeout_for_node(
        &self,
        addr: SocketAddr,
        info_hash: Id,
        timeout: Duration,
        remote_id: Option<Id>,
    ) -> Result<GetPeersResult, ClientError> {
        let res = self
            .query_with_timeout(
                addr,
                Q_GET_PEERS,
                MsgArgs {
                    id: self.sender_id_for(remote_id.or(Some(info_hash))),
                    info_hash: Some(info_hash),
                    want: self.want.clone(),
                    ..Default::default()
                },
                timeout,
            )
            .await?;
        Ok(GetPeersResult {
            id: response_id(&res.msg)?,
            values: extract_values(&res.msg),
            nodes: extract_nodes(&res.msg),
        })
    }

    pub async fn get_peers_scrape(
        &self,
        addr: SocketAddr,
        info_hash: Id,
    ) -> Result<GetPeersScrapeResult, ClientError> {
        let res = self
            .query(
                addr,
                Q_GET_PEERS,
                MsgArgs {
                    id: self.node_id,
                    info_hash: Some(info_hash),
                    scrape: 1,
                    want: self.want.clone(),
                    ..Default::default()
                },
            )
            .await?;
        let ret = res.msg.r.as_ref().ok_or(ClientError::MissingReturn)?;
        let bf_peers = ret.bfpe.ok_or_else(|| {
            ClientError::Bencode("missing bloom filter in scrape response".into())
        })?;
        let bf_seeders = ret.bfsd.ok_or_else(|| {
            ClientError::Bencode("missing bloom filter in scrape response".into())
        })?;
        Ok(GetPeersScrapeResult {
            id: response_id(&res.msg)?,
            values: extract_values(&res.msg),
            nodes: extract_nodes(&res.msg),
            bf_peers,
            bf_seeders,
        })
    }

    pub async fn sample_infohashes(
        &self,
        addr: SocketAddr,
        target: Id,
    ) -> Result<SampleInfoHashesResult, ClientError> {
        let res = self
            .query(
                addr,
                Q_SAMPLE_INFOHASHES,
                MsgArgs {
                    id: self.node_id,
                    target: Some(target),
                    want: self.want.clone(),
                    ..Default::default()
                },
            )
            .await?;
        parse_sample_infohashes_result(&res)
    }

    pub async fn sample_infohashes_with_timeout(
        &self,
        addr: SocketAddr,
        target: Id,
        timeout: Duration,
    ) -> Result<SampleInfoHashesResult, ClientError> {
        self.sample_infohashes_with_timeout_for_node(addr, target, timeout, None)
            .await
    }

    pub async fn sample_infohashes_with_timeout_for_node(
        &self,
        addr: SocketAddr,
        target: Id,
        timeout: Duration,
        remote_id: Option<Id>,
    ) -> Result<SampleInfoHashesResult, ClientError> {
        let res = self
            .query_with_timeout(
                addr,
                Q_SAMPLE_INFOHASHES,
                MsgArgs {
                    id: self.sender_id_for(remote_id),
                    target: Some(target),
                    want: self.want.clone(),
                    ..Default::default()
                },
                timeout,
            )
            .await?;
        parse_sample_infohashes_result(&res)
    }
}

fn parse_sample_infohashes_result(res: &RecvMsg) -> Result<SampleInfoHashesResult, ClientError> {
    let ret = res.msg.r.as_ref().ok_or(ClientError::MissingReturn)?;
    let samples = ret.samples.clone().unwrap_or_default();
    Ok(SampleInfoHashesResult {
        id: ret.id,
        samples,
        nodes: extract_nodes(&res.msg),
        num: ret.num.unwrap_or(0),
        interval: ret.interval.unwrap_or(0),
        interval_raw: ret.interval,
    })
}

fn response_id(msg: &Msg) -> Result<Id, ClientError> {
    let ret = msg.r.as_ref().ok_or(ClientError::MissingReturn)?;
    if ret.id.is_zero() {
        return Err(ClientError::MissingId);
    }
    Ok(ret.id)
}

pub fn extract_nodes(msg: &Msg) -> Vec<NodeInfo> {
    let Some(ret) = msg.r.as_ref() else {
        return Vec::new();
    };
    let total = ret.nodes.len() + ret.nodes6.len();
    if total == 0 {
        return Vec::new();
    }
    let mut nodes = Vec::with_capacity(total);
    for n in ret.nodes.iter().chain(ret.nodes6.iter()) {
        let addr = n.addr.to_socket_addr();
        if addr.port() == 0 {
            continue;
        }
        nodes.push(NodeInfo { id: n.id, addr });
    }
    nodes
}

pub fn extract_values(msg: &Msg) -> Vec<SocketAddr> {
    let Some(ret) = msg.r.as_ref() else {
        return Vec::new();
    };
    ret.values
        .iter()
        .map(|v| v.to_socket_addr())
        .filter(|addr| addr.port() > 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::msg::{NodeAddr, NodeInfo as MsgNodeInfo, Return};
    use super::super::server::ServerConfig;
    use super::*;
    use crate::protocol::dht::ktable::{HashPeer, KTable};
    use std::net::IpAddr;

    #[test]
    fn sample_response_preserves_raw_interval_and_legacy_default() {
        for interval in [None, Some(0), Some(-1), Some(300)] {
            let response = RecvMsg {
                msg: Msg {
                    r: Some(Return {
                        id: Id([1; 20]),
                        interval,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                from: NodeAddr::new("192.0.2.1".parse().unwrap(), 6881),
            };
            let parsed = parse_sample_infohashes_result(&response).unwrap();
            assert_eq!(parsed.interval_raw, interval);
            assert_eq!(parsed.interval, interval.unwrap_or(0));
        }
    }

    #[test]
    fn extract_nodes_and_values_filter_zero_port() {
        let id4 = Id::random();
        let id6 = Id::random();
        let addr4: SocketAddr = "192.0.2.1:6881".parse().unwrap();
        let addr6: SocketAddr = "[2001:db8::1]:6881".parse().unwrap();
        let msg = Msg {
            r: Some(Return {
                nodes: vec![
                    MsgNodeInfo {
                        id: id4,
                        addr: NodeAddr::new(addr4.ip(), 0),
                    },
                    MsgNodeInfo {
                        id: id4,
                        addr: NodeAddr::from_socket_addr(addr4),
                    },
                ],
                nodes6: vec![MsgNodeInfo {
                    id: id6,
                    addr: NodeAddr::from_socket_addr(addr6),
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let nodes = extract_nodes(&msg);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].id, id4);
        assert_eq!(nodes[0].addr, addr4);
        assert!(nodes[0].addr.is_ipv4());
        assert_eq!(nodes[1].id, id6);
        assert_eq!(nodes[1].addr, addr6);
        assert!(nodes[1].addr.is_ipv6());

        let values_msg = Msg {
            r: Some(Return {
                values: vec![
                    NodeAddr::new(IpAddr::V4("192.0.2.10".parse().unwrap()), 0),
                    NodeAddr::new(IpAddr::V4("192.0.2.10".parse().unwrap()), 51413),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            extract_values(&values_msg),
            vec!["192.0.2.10:51413".parse::<SocketAddr>().unwrap()]
        );
    }

    #[tokio::test]
    async fn client_methods_against_local_server() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                query_workers: 2,
                query_queue_size: 16,
                query_timeout: std::time::Duration::from_secs(2),
                ..Default::default()
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();
        let client = DhtClient::new(server.clone(), Id::random(), false);

        let ping = client.ping(addr).await.unwrap();
        assert_eq!(ping.id, node_id);

        let ih = Id::random();
        client
            .responder()
            .ktable()
            .put_hash(ih, &[HashPeer::new("1.2.3.4:6881".parse().unwrap())]);
        let peers = client.get_peers(addr, ih).await.unwrap();
        assert_eq!(peers.id, node_id);
        assert_eq!(
            peers.values,
            vec!["1.2.3.4:6881".parse::<SocketAddr>().unwrap()]
        );

        let sample = client.sample_infohashes(addr, Id::random()).await.unwrap();
        assert_eq!(sample.id, node_id);
        assert_eq!(sample.samples.len(), 1);
        assert_eq!(sample.interval, 10);

        let scrape_err = client.get_peers_scrape(addr, ih).await.unwrap_err();
        assert!(scrape_err.to_string().contains("missing bloom filter"));

        handle.abort();
    }

    #[tokio::test]
    async fn api_get_peers_returns_nodes_for_missing_hash() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        responder
            .ktable()
            .put_node(Id::random(), "192.0.2.1:6881".parse().unwrap(), &[]);
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                query_workers: 1,
                query_queue_size: 8,
                query_timeout: std::time::Duration::from_secs(2),
                ..Default::default()
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();
        let client = DhtClient::new(server, Id::random(), false);
        let res = client.get_peers(addr, Id::random()).await.unwrap();
        assert!(res.values.is_empty());
        assert_eq!(res.nodes.len(), 1);
        handle.abort();
    }

    #[tokio::test]
    async fn sample_infohashes_with_timeout_honors_short_timeout() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                query_workers: 1,
                query_queue_size: 8,
                query_timeout: Duration::from_secs(4),
                ..Default::default()
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let handle = server.start().unwrap();
        let client = DhtClient::new(server, Id::random(), false);

        // Bind a silent UDP socket that never replies
        let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let silent_addr = silent.local_addr().unwrap();

        let started = std::time::Instant::now();
        let err = client
            .sample_infohashes_with_timeout(silent_addr, Id::random(), Duration::from_millis(120))
            .await
            .unwrap_err();
        let elapsed = started.elapsed();

        assert!(matches!(err, ClientError::Timeout));
        assert!(
            elapsed < Duration::from_secs(1),
            "expected short timeout (<1s), got {elapsed:?}"
        );

        let started_gp = std::time::Instant::now();
        let err_gp = client
            .get_peers_with_timeout(silent_addr, Id::random(), Duration::from_millis(120))
            .await
            .unwrap_err();
        let elapsed_gp = started_gp.elapsed();
        assert!(matches!(err_gp, ClientError::Timeout));
        assert!(
            elapsed_gp < Duration::from_secs(1),
            "expected short get_peers timeout (<1s), got {elapsed_gp:?}"
        );
        handle.abort();
    }
}
