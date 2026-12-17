use super::error::KrpcError;
use super::msg::{Msg, MsgArgs, NodeAddr, RecvMsg};
use super::responder::Responder;
use super::{Y_ERROR, Y_QUERY, Y_RESPONSE};
use dashmap::DashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, info};

pub const DEFAULT_QUERY_WORKERS: usize = 64;
pub const DEFAULT_QUERY_QUEUE_SIZE: usize = 1024;
pub const DEFAULT_QUERY_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub addr: SocketAddr,
    pub query_workers: usize,
    pub query_queue_size: usize,
    pub query_timeout: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            addr: "0.0.0.0:3334"
                .parse()
                .expect("valid default dht server addr"),
            query_workers: DEFAULT_QUERY_WORKERS,
            query_queue_size: DEFAULT_QUERY_QUEUE_SIZE,
            query_timeout: DEFAULT_QUERY_TIMEOUT,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("bencode error: {0}")]
    Bencode(String),
    #[error("query timed out")]
    Timeout,
    #[error("krpc error: {0}")]
    Krpc(#[from] KrpcError),
    #[error("response missing return data")]
    MissingReturn,
    #[error("response missing id")]
    MissingId,
    #[error("server not started")]
    NotStarted,
}

#[cfg(target_os = "linux")]
fn boost_udp_socket(socket: &UdpSocket) {
    use std::os::unix::io::AsRawFd;
    const SOL_SOCKET: i32 = 1;
    const SO_SNDBUF: i32 = 7;
    const SO_RCVBUF: i32 = 8;
    extern "C" {
        fn setsockopt(
            sockfd: i32,
            level: i32,
            optname: i32,
            optval: *const u8,
            optlen: u32,
        ) -> i32;
    }
    let size: i32 = 8 * 1024 * 1024;
    let val = (&size as *const i32) as *const u8;
    let fd = socket.as_raw_fd();
    unsafe {
        let _ = setsockopt(fd, SOL_SOCKET, SO_RCVBUF, val, 4);
        let _ = setsockopt(fd, SOL_SOCKET, SO_SNDBUF, val, 4);
    }
}

#[cfg(not(target_os = "linux"))]
fn boost_udp_socket(_socket: &UdpSocket) {}

pub fn canonical_socket_addr(addr: SocketAddr) -> SocketAddr {
    let ip = match addr.ip() {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
    };
    SocketAddr::new(ip, addr.port())
}

struct Inner {
    socket: Arc<UdpSocket>,
    responder: Arc<Responder>,
    config: ServerConfig,
    pending: DashMap<(SocketAddr, [u8; 2]), oneshot::Sender<RecvMsg>>,
    counter: AtomicU16,
    started: AtomicBool,
}

#[derive(Clone)]
pub struct DhtServer {
    inner: Arc<Inner>,
}

impl DhtServer {
    pub async fn bind(config: &ServerConfig, responder: Arc<Responder>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(config.addr).await?;
        boost_udp_socket(&socket);
        Ok(Self {
            inner: Arc::new(Inner {
                socket: Arc::new(socket),
                responder,
                config: ServerConfig {
                    query_workers: config.query_workers.max(1),
                    query_queue_size: config.query_queue_size.max(1),
                    query_timeout: config.query_timeout,
                    ..config.clone()
                },
                pending: DashMap::new(),
                counter: AtomicU16::new(1),
                started: AtomicBool::new(false),
            }),
        })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.inner.socket.local_addr()
    }

    pub fn socket(&self) -> Arc<UdpSocket> {
        Arc::clone(&self.inner.socket)
    }

    pub fn responder(&self) -> Arc<Responder> {
        Arc::clone(&self.inner.responder)
    }

    pub fn start(&self) -> Option<tokio::task::JoinHandle<std::io::Result<()>>> {
        if self.inner.started.swap(true, Ordering::SeqCst) {
            return None;
        }
        let inner = Arc::clone(&self.inner);
        Some(tokio::spawn(async move { run_server(inner).await }))
    }

    pub async fn run_until_signal(&self) -> std::io::Result<()> {
        let addr = self.local_addr()?;
        info!(%addr, "DHT server listening");
        let handle = self.start();
        tokio::select! {
            res = async {
                match handle {
                    Some(h) => match h.await {
                        Ok(r) => r,
                        Err(e) => Err(std::io::Error::other(e.to_string())),
                    },
                    None => std::future::pending().await,
                }
            } => res,
            _ = tokio::signal::ctrl_c() => {
                info!("DHT server shutting down");
                Ok(())
            }
        }
    }

    pub async fn query(
        &self,
        addr: SocketAddr,
        method: &str,
        args: MsgArgs,
    ) -> Result<RecvMsg, ClientError> {
        self.query_with_timeout(addr, method, args, self.inner.config.query_timeout)
            .await
    }

    pub async fn query_with_timeout(
        &self,
        addr: SocketAddr,
        method: &str,
        args: MsgArgs,
        timeout: Duration,
    ) -> Result<RecvMsg, ClientError> {
        if !self.inner.started.load(Ordering::SeqCst) {
            return Err(ClientError::NotStarted);
        }
        let addr = canonical_socket_addr(addr);
        let key_t = self.inner.next_transaction_id(&addr).await?;
        let (tx, rx) = oneshot::channel();
        self.inner.pending.insert((addr, key_t), tx);
        let msg = Msg {
            q: Some(method.to_string()),
            a: Some(args),
            t: key_t.to_vec(),
            y: Y_QUERY.to_string(),
            ..Default::default()
        };
        let encoded = msg
            .encode()
            .map_err(|e| ClientError::Bencode(e.to_string()))?;
        if let Err(err) = self.inner.socket.send_to(&encoded, addr).await {
            self.inner.remove_pending(&addr, key_t);
            return Err(ClientError::Io(err));
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(res)) => Ok(res),
            Ok(Err(_)) => Err(ClientError::NotStarted),
            Err(_) => {
                self.inner.remove_pending(&addr, key_t);
                Err(ClientError::Timeout)
            }
        }
    }
}

impl Inner {
    fn remove_pending(&self, addr: &SocketAddr, t: [u8; 2]) {
        self.pending.remove(&(*addr, t));
    }

    async fn next_transaction_id(&self, addr: &SocketAddr) -> Result<[u8; 2], ClientError> {
        for _ in 0..65536 {
            let id = self.counter.fetch_add(1, Ordering::Relaxed);
            let t = id.to_be_bytes();
            if !self.pending.contains_key(&(*addr, t)) {
                return Ok(t);
            }
        }
        Err(ClientError::Timeout)
    }
}

async fn run_server(inner: Arc<Inner>) -> std::io::Result<()> {
    let (tx, rx) = mpsc::channel::<RecvMsg>(inner.config.query_queue_size);
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    for _ in 0..inner.config.query_workers {
        let inner = Arc::clone(&inner);
        let rx = Arc::clone(&rx);
        tokio::spawn(async move {
            let mut encode_buf = Vec::with_capacity(512);
            loop {
                let recv = {
                    let mut guard = rx.lock().await;
                    guard.recv().await
                };
                let Some(recv) = recv else { break };
                handle_query(inner.as_ref(), recv, &mut encode_buf).await;
            }
        });
    }

    let mut buffer = vec![0u8; 65507];
    loop {
        let (n, from) = match inner.socket.recv_from(&mut buffer).await {
            Ok(v) => v,
            Err(err) => {
                debug!(error = %err, "dht socket read error");
                tokio::time::sleep(Duration::from_millis(10)).await;
                continue;
            }
        };
        if n == 0 {
            continue;
        }
        let msg = match Msg::decode(&buffer[..n]) {
            Ok(msg) => msg,
            Err(err) => {
                debug!(error = %err, "could not unmarshal dht packet");
                continue;
            }
        };
        let from = canonical_socket_addr(from);
        match msg.y.as_str() {
            Y_QUERY => {
                let recv = RecvMsg {
                    msg,
                    from: NodeAddr::from_socket_addr(from),
                };
                if tx.try_send(recv).is_err() {
                    debug!("dht query queue full, dropping query");
                }
            }
            Y_RESPONSE | Y_ERROR => {
                if msg.t.len() == 2 {
                    let t = [msg.t[0], msg.t[1]];
                    let tx = inner.pending.remove(&(from, t)).map(|(_, tx)| tx);
                    if let Some(tx) = tx {
                        let recv = RecvMsg {
                            msg,
                            from: NodeAddr::from_socket_addr(from),
                        };
                        let _ = tx.send(recv);
                    }
                }
            }
            _ => {}
        }
    }
}

async fn handle_query(inner: &Inner, recv: RecvMsg, encode_buf: &mut Vec<u8>) {
    let t = recv.msg.t.clone();
    let result = inner.responder.respond(&recv);
    let res = match result {
        Ok(ret) => Msg {
            t,
            y: Y_RESPONSE.to_string(),
            r: Some(ret),
            ..Default::default()
        },
        Err(err) => Msg {
            t,
            y: Y_ERROR.to_string(),
            e: Some(err.to_krpc_error()),
            ..Default::default()
        },
    };
    if let Err(err) = res.encode_into(encode_buf) {
        debug!(error = %err, "could not encode dht response");
        return;
    }
    if let Err(err) = inner
        .socket
        .send_to(encode_buf, recv.from.to_socket_addr())
        .await
    {
        debug!(error = %err, "could not send dht response");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::dht::ktable::KTable;
    use crate::protocol::dht::msg::NodeAddr;
    use crate::protocol::dht::{Q_PING, Q_SAMPLE_INFOHASHES};
    use crate::protocol::id::Id;

    #[tokio::test]
    async fn responds_to_ping_over_udp() {
        let (server, node_id) = {
            let node_id = Id::random();
            let kt = Arc::new(KTable::new(node_id));
            let responder = Arc::new(Responder::new(node_id, kt));
            let server = DhtServer::bind(
                &ServerConfig {
                    addr: "127.0.0.1:0".parse().unwrap(),
                    query_workers: 2,
                    query_queue_size: 16,
                    query_timeout: Duration::from_secs(2),
                },
                Arc::clone(&responder),
            )
            .await
            .unwrap();
            (server, node_id)
        };
        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();

        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let ping = Msg {
            q: Some(Q_PING.to_string()),
            a: Some(MsgArgs {
                id: Id::random(),
                ..Default::default()
            }),
            t: b"aa".to_vec(),
            y: Y_QUERY.to_string(),
            ..Default::default()
        };
        client.send_to(&ping.encode().unwrap(), addr).await.unwrap();
        let mut buf = [0u8; 4096];
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), client.recv_from(&mut buf))
            .await
            .unwrap()
            .unwrap();
        let res = Msg::decode(&buf[..n]).unwrap();
        assert_eq!(res.y, Y_RESPONSE);
        assert_eq!(res.t, b"aa");
        assert_eq!(res.r.unwrap().id, node_id);
        handle.abort();
    }

    #[tokio::test]
    async fn client_query_receives_response() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                query_workers: 2,
                query_queue_size: 16,
                query_timeout: Duration::from_secs(2),
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();

        // Self-query exercises the outgoing transaction table and response routing.
        let res = server
            .query(
                addr,
                Q_PING,
                MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(res.msg.y, Y_RESPONSE);
        assert_eq!(res.msg.r.unwrap().id, node_id);

        let sample = server
            .query(
                addr,
                Q_SAMPLE_INFOHASHES,
                MsgArgs {
                    id: Id::random(),
                    target: Some(Id::random()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let ret = sample.msg.r.unwrap();
        assert_eq!(ret.samples, Some(Vec::new()));
        assert_eq!(ret.interval, Some(10));
        handle.abort();
    }

    #[test]
    fn default_config_uses_3334() {
        assert_eq!(ServerConfig::default().addr.port(), 3334);
        let _ = NodeAddr::new("127.0.0.1".parse().unwrap(), 3334);
    }
}
