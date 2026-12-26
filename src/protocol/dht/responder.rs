use super::error::{ErrorCode, KrpcError};
use super::ktable::{HashPeer, KTable, NodeSnapshot};
use super::msg::{NodeAddr, NodeInfo, RecvMsg, Return};
use super::{
    Q_ANNOUNCE_PEER, Q_FIND_NODE, Q_GET_PEERS, Q_PING, Q_SAMPLE_INFOHASHES, WANT_NODES, WANT_NODES6,
};
use crate::protocol::id::Id;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

const MAX_GET_PEERS_REPLY_VALUES: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnounceEvent {
    pub info_hash: Id,
    pub peer: SocketAddr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GetPeersQueryEvent {
    pub info_hash: Id,
    pub from: SocketAddr,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RespondError {
    #[error("missing arguments")]
    MissingArguments,
    #[error("invalid token")]
    InvalidToken,
    #[error("method unknown")]
    MethodUnknown,
    #[error("too many requests")]
    TooManyRequests,
    #[error("krpc error: {0}")]
    Krpc(KrpcError),
}

impl RespondError {
    pub fn to_krpc_error(&self) -> KrpcError {
        match self {
            RespondError::MissingArguments => {
                KrpcError::new(ErrorCode::PROTOCOL_ERROR, "missing arguments")
            }
            RespondError::InvalidToken => {
                KrpcError::new(ErrorCode::PROTOCOL_ERROR, "invalid token")
            }
            RespondError::MethodUnknown => {
                KrpcError::new(ErrorCode::METHOD_UNKNOWN, "method Unknown")
            }
            RespondError::TooManyRequests => {
                KrpcError::new(ErrorCode::GENERIC_ERROR, "too many requests")
            }
            RespondError::Krpc(e) => e.clone(),
        }
    }
}

#[derive(Default)]
struct ResponderCounters {
    inbound_ping: AtomicU64,
    inbound_find_node: AtomicU64,
    inbound_get_peers: AtomicU64,
    inbound_announce_peer: AtomicU64,
    inbound_announce_peer_valid: AtomicU64,
    inbound_sample_infohashes: AtomicU64,
    inbound_other: AtomicU64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ResponderStats {
    pub inbound_ping: u64,
    pub inbound_find_node: u64,
    pub inbound_get_peers: u64,
    pub inbound_announce_peer: u64,
    pub inbound_announce_peer_valid: u64,
    pub inbound_sample_infohashes: u64,
    pub inbound_other: u64,
}

#[derive(Clone)]
pub struct Responder {
    node_id: Id,
    virtual_id_prefix_bits: u8,
    passive_promote: Arc<AtomicBool>,
    ktable: Arc<KTable>,
    token_secret: Vec<u8>,
    sample_info_hashes_interval: i64,
    counters: Arc<ResponderCounters>,
    announce_tx: Option<mpsc::Sender<AnnounceEvent>>,
    get_peers_tx: Option<mpsc::Sender<GetPeersQueryEvent>>,
}

impl Responder {
    pub fn new(node_id: Id, ktable: Arc<KTable>) -> Self {
        Self {
            node_id,
            virtual_id_prefix_bits: 0,
            passive_promote: Arc::new(AtomicBool::new(true)),
            ktable,
            token_secret: Id::random().0.to_vec(),
            sample_info_hashes_interval: 10,
            counters: Arc::new(ResponderCounters::default()),
            announce_tx: None,
            get_peers_tx: None,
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
    fn zone_id_for(&self, target: Id) -> Id {
        if self.virtual_id_prefix_bits == 0
            || target.is_zero()
            || !self.passive_promote.load(Ordering::Relaxed)
        {
            self.node_id
        } else {
            self.node_id
                .with_prefix_from(target, self.virtual_id_prefix_bits)
        }
    }

    pub fn with_announce_sender(mut self, tx: mpsc::Sender<AnnounceEvent>) -> Self {
        self.announce_tx = Some(tx);
        self
    }

    pub fn with_get_peers_sender(mut self, tx: mpsc::Sender<GetPeersQueryEvent>) -> Self {
        self.get_peers_tx = Some(tx);
        self
    }

    pub fn stats(&self) -> ResponderStats {
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        ResponderStats {
            inbound_ping: get(&self.counters.inbound_ping),
            inbound_find_node: get(&self.counters.inbound_find_node),
            inbound_get_peers: get(&self.counters.inbound_get_peers),
            inbound_announce_peer: get(&self.counters.inbound_announce_peer),
            inbound_announce_peer_valid: get(&self.counters.inbound_announce_peer_valid),
            inbound_sample_infohashes: get(&self.counters.inbound_sample_infohashes),
            inbound_other: get(&self.counters.inbound_other),
        }
    }

    pub fn with_token_secret(mut self, secret: Vec<u8>) -> Self {
        self.token_secret = secret;
        self
    }

    pub fn with_sample_info_hashes_interval(mut self, interval: i64) -> Self {
        self.sample_info_hashes_interval = interval;
        self
    }

    pub fn respond(&self, msg: &RecvMsg) -> Result<Return, RespondError> {
        let args = msg.msg.a.as_ref().ok_or(RespondError::MissingArguments)?;
        let mut ret = Return {
            id: self.node_id,
            ..Default::default()
        };
        let q = msg.msg.q.clone().unwrap_or_default();
        match q.as_str() {
            Q_PING => {
                self.counters.inbound_ping.fetch_add(1, Ordering::Relaxed);
                ret.id = self.zone_id_for(args.id);
            }
            Q_FIND_NODE => {
                self.counters
                    .inbound_find_node
                    .fetch_add(1, Ordering::Relaxed);
                let target = args
                    .target
                    .filter(|t| !t.is_zero())
                    .ok_or(RespondError::MissingArguments)?;
                ret.id = self.zone_id_for(target);
                let closest = self.ktable.get_closest_nodes(target);
                let (nodes, nodes6) = node_infos_from_nodes(&args.want, closest);
                ret.nodes = nodes;
                ret.nodes6 = nodes6;
            }
            Q_GET_PEERS => {
                self.counters
                    .inbound_get_peers
                    .fetch_add(1, Ordering::Relaxed);
                let info_hash = args
                    .info_hash
                    .filter(|h| !h.is_zero())
                    .ok_or(RespondError::MissingArguments)?;
                ret.id = self.zone_id_for(info_hash);
                if let Some(tx) = &self.get_peers_tx {
                    let _ = tx.try_send(GetPeersQueryEvent {
                        info_hash,
                        from: SocketAddr::new(msg.from.ip, msg.from.port),
                    });
                }
                let result = self.ktable.get_hash_or_closest_nodes(info_hash);
                if result.found {
                    if let Some(hash) = result.hash {
                        let peers = hash.peers;
                        ret.values = peers
                            .into_iter()
                            .take(MAX_GET_PEERS_REPLY_VALUES)
                            .map(|p| NodeAddr::new(p.addr.ip(), p.addr.port()))
                            .collect();
                    }
                }
                let (nodes, nodes6) = node_infos_from_nodes(&args.want, result.closest_nodes);
                ret.nodes = nodes;
                ret.nodes6 = nodes6;
                let token = self.announce_token(info_hash, args.id, msg.from.ip);
                ret.token = Some(token.into_bytes());
            }
            Q_ANNOUNCE_PEER => {
                self.counters
                    .inbound_announce_peer
                    .fetch_add(1, Ordering::Relaxed);
                let info_hash = args
                    .info_hash
                    .filter(|h| !h.is_zero())
                    .ok_or(RespondError::MissingArguments)?;
                ret.id = self.zone_id_for(info_hash);
                let expected = self.announce_token(info_hash, args.id, msg.from.ip);
                if args.token != expected.into_bytes() {
                    return Err(RespondError::InvalidToken);
                }
                self.counters
                    .inbound_announce_peer_valid
                    .fetch_add(1, Ordering::Relaxed);
                let port = if args.implied_port {
                    msg.from.port
                } else {
                    args.port
                        .filter(|p| (1..=65535).contains(p))
                        .map(|p| p as u16)
                        .unwrap_or(msg.from.port)
                };
                let peer = SocketAddr::new(msg.from.ip, port);
                self.ktable.put_hash(info_hash, &[HashPeer::new(peer)]);
                if let Some(tx) = &self.announce_tx {
                    let _ = tx.try_send(AnnounceEvent { info_hash, peer });
                }
            }
            Q_SAMPLE_INFOHASHES => {
                self.counters
                    .inbound_sample_infohashes
                    .fetch_add(1, Ordering::Relaxed);
                ret.id = self.zone_id_for(args.id);
                let result = self.ktable.sample_hashes_and_nodes();
                ret.samples = Some(result.hashes.iter().map(|h| h.id).collect());
                let (nodes, nodes6) = node_infos_from_nodes(&args.want, result.nodes);
                ret.nodes = nodes;
                ret.nodes6 = nodes6;
                ret.num = Some(result.total_hashes as i64);
                ret.interval = Some(self.sample_info_hashes_interval);
            }
            _ => {
                self.counters.inbound_other.fetch_add(1, Ordering::Relaxed);
                return Err(RespondError::MethodUnknown);
            }
        }
        Ok(ret)
    }

    pub fn announce_token(&self, info_hash: Id, node_id: Id, node_addr: IpAddr) -> String {
        let mut hasher = Sha256::new();
        hasher.update(&self.token_secret);
        hasher.update(&self.node_id.0);
        hasher.update(&info_hash.0);
        hasher.update(&node_id.0);
        match node_addr {
            IpAddr::V4(v4) => hasher.update(v4.octets()),
            IpAddr::V6(v6) => hasher.update(v6.octets()),
        }
        let digest = hasher.finalize();
        hex::encode(&digest[..8])
    }

    pub fn ktable(&self) -> &Arc<KTable> {
        &self.ktable
    }

    pub fn node_id(&self) -> Id {
        self.node_id
    }
}

fn node_infos_from_nodes(
    want: &[String],
    nodes: Vec<NodeSnapshot>,
) -> (Vec<NodeInfo>, Vec<NodeInfo>) {
    if nodes.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let want_v4 = want.is_empty() || want.iter().any(|w| w == WANT_NODES);
    let want_v6 = want.is_empty() || want.iter().any(|w| w == WANT_NODES6);
    let mut nodes4 = Vec::new();
    let mut nodes6 = Vec::new();
    for node in nodes {
        match node.addr.ip() {
            IpAddr::V4(ip) if want_v4 => {
                nodes4.push(NodeInfo {
                    id: node.id,
                    addr: NodeAddr::new(IpAddr::V4(ip), node.addr.port()),
                });
            }
            IpAddr::V6(ip) if want_v6 => {
                nodes6.push(NodeInfo {
                    id: node.id,
                    addr: NodeAddr::new(IpAddr::V6(ip), node.addr.port()),
                });
            }
            _ => {}
        }
    }
    (nodes4, nodes6)
}

#[allow(dead_code)]
fn _ensure_hash_set_used(_: HashSet<Id>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::dht::ktable::NodeOption;
    use crate::protocol::dht::msg::{Msg, MsgArgs};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::SystemTime;

    fn node_id() -> Id {
        Id([0x11; 20])
    }

    fn sender() -> NodeAddr {
        NodeAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)), 6881)
    }

    fn setup() -> (Responder, Arc<KTable>) {
        let kt = Arc::new(KTable::new(node_id()));
        let responder = Responder::new(node_id(), Arc::clone(&kt));
        (responder, kt)
    }

    fn recv(q: &str, args: MsgArgs) -> RecvMsg {
        RecvMsg {
            from: sender(),
            msg: Msg {
                q: Some(q.to_string()),
                a: Some(args),
                ..Default::default()
            },
        }
    }

    #[test]
    fn ping_and_missing_args() {
        let (r, _) = setup();
        let ret = r
            .respond(&recv(
                Q_PING,
                MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(ret.id, node_id());
        let missing = r.respond(&RecvMsg {
            from: sender(),
            msg: Msg {
                q: Some(Q_PING.to_string()),
                ..Default::default()
            },
        });
        assert_eq!(missing.unwrap_err(), RespondError::MissingArguments);
    }

    #[test]
    fn find_node_filters_want() {
        let (r, kt) = setup();
        let n4 = Id([0x21; 20]);
        let n6 = Id([0x22; 20]);
        kt.put_node(n4, "1.2.3.4:6881".parse().unwrap(), &[]);
        kt.put_node(n6, "[2001:db8::1]:6881".parse().unwrap(), &[]);
        let target = Id::random();
        let ret = r
            .respond(&recv(
                Q_FIND_NODE,
                MsgArgs {
                    id: Id::random(),
                    target: Some(target),
                    want: vec![WANT_NODES6.to_string()],
                    ..Default::default()
                },
            ))
            .unwrap();
        assert!(ret.nodes.is_empty());
        assert_eq!(ret.nodes6.len(), 1);
        assert_eq!(ret.nodes6[0].id, n6);
    }

    #[test]
    fn get_peers_returns_values_and_token() {
        let (r, kt) = setup();
        let ih = Id::random();
        let peer_addr: SocketAddr =
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(1, 2, 3, 4), 6881));
        kt.put_hash(ih, &[HashPeer::new(peer_addr)]);
        let args = MsgArgs {
            id: Id::random(),
            info_hash: Some(ih),
            ..Default::default()
        };
        let token = r.announce_token(ih, args.id, sender().ip);
        let ret = r.respond(&recv(Q_GET_PEERS, args)).unwrap();
        assert_eq!(
            ret.values,
            vec![NodeAddr::new(peer_addr.ip(), peer_addr.port())]
        );
        assert_eq!(ret.token, Some(token.into_bytes()));
    }

    #[test]
    fn announce_peer_implied_port_and_token_check() {
        let (r, kt) = setup();
        let ih = Id::random();
        let sender_id = Id::random();
        let token = r.announce_token(ih, sender_id, sender().ip);
        let ret = r.respond(&recv(
            Q_ANNOUNCE_PEER,
            MsgArgs {
                id: sender_id,
                info_hash: Some(ih),
                token: token.into_bytes(),
                implied_port: true,
                port: Some(1),
                ..Default::default()
            },
        ));
        assert!(ret.is_ok());
        let got = kt.get_hash_or_closest_nodes(ih);
        assert!(got.found);
        assert_eq!(got.hash.unwrap().peers[0].addr.port(), 6881);

        let err = r
            .respond(&recv(
                Q_ANNOUNCE_PEER,
                MsgArgs {
                    id: sender_id,
                    info_hash: Some(ih),
                    token: b"bad".to_vec(),
                    ..Default::default()
                },
            ))
            .unwrap_err();
        assert_eq!(err, RespondError::InvalidToken);
        let stats = r.stats();
        assert_eq!(stats.inbound_announce_peer, 2);
        assert_eq!(stats.inbound_announce_peer_valid, 1);
    }

    #[test]
    fn sample_infohashes_returns_samples_num_interval() {
        let (r, kt) = setup();
        let ih = Id::random();
        kt.put_hash(ih, &[HashPeer::new("1.2.3.4:6881".parse().unwrap())]);
        let ret = r
            .respond(&recv(
                Q_SAMPLE_INFOHASHES,
                MsgArgs {
                    id: Id::random(),
                    target: Some(Id::random()),
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(ret.samples, Some(vec![ih]));
        assert_eq!(ret.num, Some(1));
        assert_eq!(ret.interval, Some(10));

        let err = r
            .respond(&recv(
                "unknown_method",
                MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                },
            ))
            .unwrap_err();
        assert_eq!(err, RespondError::MethodUnknown);
    }

    #[test]
    fn bep51_candidate_options_compile_and_work() {
        let kt = KTable::new(node_id());
        let now = SystemTime::now();
        let id = Id::random();
        kt.put_node(
            id,
            "1.2.3.4:6881".parse().unwrap(),
            &[
                NodeOption::Responded,
                NodeOption::Bep51Support(true),
                NodeOption::SampleInfoHashesRes {
                    discovered_num: 1,
                    total_num: 2,
                    next_sample_time: now,
                },
            ],
        );
        assert_eq!(kt.get_closest_nodes(id).len(), 1);
    }

    #[test]
    fn virtual_id_prefix_matches_zone_and_preserves_announce_token() {
        let kt = Arc::new(KTable::new(node_id()));
        let r = Responder::new(node_id(), kt).with_virtual_id_prefix_bits(16);
        let remote_id = Id([0xAB; 20]);
        let ih = Id([0xCD; 20]);

        let ping_ret = r
            .respond(&recv(
                Q_PING,
                MsgArgs {
                    id: remote_id,
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(ping_ret.id, node_id().with_prefix_from(remote_id, 16));

        let gp_ret = r
            .respond(&recv(
                Q_GET_PEERS,
                MsgArgs {
                    id: remote_id,
                    info_hash: Some(ih),
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(gp_ret.id, node_id().with_prefix_from(ih, 16));
        let token = gp_ret.token.expect("token present");

        let ann_ret = r
            .respond(&recv(
                Q_ANNOUNCE_PEER,
                MsgArgs {
                    id: remote_id,
                    info_hash: Some(ih),
                    token,
                    implied_port: true,
                    ..Default::default()
                },
            ))
            .unwrap();
        assert_eq!(ann_ret.id, node_id().with_prefix_from(ih, 16));
        assert_eq!(r.stats().inbound_announce_peer_valid, 1);
    }
}
