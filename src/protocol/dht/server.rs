use super::error::KrpcError;
use super::msg::{Msg, MsgArgs, NodeAddr, RecvMsg};
use super::responder::Responder;
use super::{Y_ERROR, Y_QUERY, Y_RESPONSE};
use dashmap::DashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, info, warn};

pub const DEFAULT_QUERY_WORKERS: usize = 64;
pub const DEFAULT_QUERY_QUEUE_SIZE: usize = 1024;
pub const DEFAULT_QUERY_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub addr: SocketAddr,
    pub enable_ipv6: bool,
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
            enable_ipv6: false,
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

#[cfg(target_os = "linux")]
fn bind_udp_v6_only(addr: SocketAddrV6) -> std::io::Result<UdpSocket> {
    use std::os::unix::io::FromRawFd;
    const AF_INET6: i32 = 10;
    const SOCK_DGRAM: i32 = 2;
    const IPPROTO_IPV6: i32 = 41;
    const IPV6_V6ONLY: i32 = 26;

    #[repr(C)]
    struct SockAddrIn6 {
        sin6_family: u16,
        sin6_port: u16,
        sin6_flowinfo: u32,
        sin6_addr: [u8; 16],
        sin6_scope_id: u32,
    }

    extern "C" {
        fn socket(domain: i32, ty: i32, protocol: i32) -> i32;
        fn setsockopt(
            sockfd: i32,
            level: i32,
            optname: i32,
            optval: *const u8,
            optlen: u32,
        ) -> i32;
        fn bind(sockfd: i32, addr: *const SockAddrIn6, addrlen: u32) -> i32;
    }

    let fd = unsafe { socket(AF_INET6, SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Wrap immediately so any early error closes fd cleanly.
    let std_socket = unsafe { std::net::UdpSocket::from_raw_fd(fd) };

    let v6only: i32 = 1;
    let rc = unsafe {
        setsockopt(
            fd,
            IPPROTO_IPV6,
            IPV6_V6ONLY,
            (&v6only as *const i32) as *const u8,
            std::mem::size_of::<i32>() as u32,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }

    let raw = SockAddrIn6 {
        sin6_family: AF_INET6 as u16,
        sin6_port: addr.port().to_be(),
        sin6_flowinfo: addr.flowinfo(),
        sin6_addr: addr.ip().octets(),
        sin6_scope_id: addr.scope_id(),
    };
    let rc = unsafe {
        bind(
            fd,
            &raw as *const SockAddrIn6,
            std::mem::size_of::<SockAddrIn6>() as u32,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }

    std_socket.set_nonblocking(true)?;
    UdpSocket::from_std(std_socket)
}

#[cfg(not(target_os = "linux"))]
fn bind_udp_v6_only(addr: SocketAddrV6) -> std::io::Result<UdpSocket> {
    let std_socket = std::net::UdpSocket::bind(SocketAddr::V6(addr))?;
    std_socket.set_nonblocking(true)?;
    UdpSocket::from_std(std_socket)
}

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
    socket_v4: Option<Arc<UdpSocket>>,
    socket_v6: Option<Arc<UdpSocket>>,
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
        let (socket_v4, socket_v6) = match config.addr {
            SocketAddr::V4(v4) => {
                let s4 = UdpSocket::bind(SocketAddr::V4(v4)).await?;
                boost_udp_socket(&s4);
                let bound_port = s4.local_addr()?.port();
                let s6 = if config.enable_ipv6 {
                    let v6_ip = if v4.ip().is_loopback() {
                        Ipv6Addr::LOCALHOST
                    } else {
                        Ipv6Addr::UNSPECIFIED
                    };
                    let v6_target = SocketAddrV6::new(v6_ip, bound_port, 0, 0);
                    match bind_udp_v6_only(v6_target).or_else(|err| {
                        if v4.port() == 0 {
                            bind_udp_v6_only(SocketAddrV6::new(v6_ip, 0, 0, 0))
                        } else {
                            Err(err)
                        }
                    }) {
                        Ok(s) => {
                            boost_udp_socket(&s);
                            Some(Arc::new(s))
                        }
                        Err(err) => {
                            warn!(addr = %v6_target, error = %err, "failed to bind IPv6 DHT UDP socket; continuing with IPv4 only");
                            None
                        }
                    }
                } else {
                    None
                };
                (Some(Arc::new(s4)), s6)
            }
            SocketAddr::V6(v6) => {
                let s6 = bind_udp_v6_only(v6)?;
                boost_udp_socket(&s6);
                let bound_port = s6.local_addr()?.port();
                let s4 = if v6.ip().is_unspecified() {
                    let v4_target = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bound_port);
                    match UdpSocket::bind(SocketAddr::V4(v4_target)).await {
                        Ok(s) => {
                            boost_udp_socket(&s);
                            Some(Arc::new(s))
                        }
                        Err(err) => {
                            warn!(addr = %v4_target, error = %err, "failed to bind companion IPv4 DHT UDP socket; continuing with IPv6 only");
                            None
                        }
                    }
                } else {
                    None
                };
                (s4, Some(Arc::new(s6)))
            }
        };

        Ok(Self {
            inner: Arc::new(Inner {
                socket_v4,
                socket_v6,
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
        if let Some(s4) = &self.inner.socket_v4 {
            return s4.local_addr();
        }
        if let Some(s6) = &self.inner.socket_v6 {
            return s6.local_addr();
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "no bound DHT socket",
        ))
    }

    pub fn local_addr_v6(&self) -> Option<SocketAddr> {
        self.inner
            .socket_v6
            .as_ref()
            .and_then(|s| s.local_addr().ok())
    }

    pub fn socket(&self) -> Arc<UdpSocket> {
        if let Some(s4) = &self.inner.socket_v4 {
            return Arc::clone(s4);
        }
        Arc::clone(
            self.inner
                .socket_v6
                .as_ref()
                .expect("DhtServer has at least one bound socket"),
        )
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
        let socket = match self.inner.socket_for(addr) {
            Ok(s) => s,
            Err(err) => {
                self.inner.remove_pending(&addr, key_t);
                return Err(err);
            }
        };
        if let Err(err) = socket.send_to(&encoded, addr).await {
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
    fn socket_for(&self, addr: SocketAddr) -> Result<&Arc<UdpSocket>, ClientError> {
        match addr {
            SocketAddr::V4(_) => self.socket_v4.as_ref(),
            SocketAddr::V6(_) => self.socket_v6.as_ref(),
        }
        .ok_or_else(|| {
            ClientError::Io(std::io::Error::new(
                std::io::ErrorKind::AddrNotAvailable,
                format!("no UDP socket bound for address family of {addr}"),
            ))
        })
    }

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

fn dispatch_udp_packet(
    inner: &Inner,
    tx: &mpsc::Sender<RecvMsg>,
    packet: &[u8],
    from: SocketAddr,
) {
    if packet.is_empty() {
        return;
    }
    let msg = match Msg::decode(packet) {
        Ok(msg) => msg,
        Err(err) => {
            debug!(error = %err, "could not unmarshal dht packet");
            return;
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

    match (inner.socket_v4.clone(), inner.socket_v6.clone()) {
        (Some(s4), Some(s6)) => {
            let mut buf4 = vec![0u8; 65507];
            let mut buf6 = vec![0u8; 65507];
            loop {
                tokio::select! {
                    res = s4.recv_from(&mut buf4) => match res {
                        Ok((n, from)) => dispatch_udp_packet(inner.as_ref(), &tx, &buf4[..n], from),
                        Err(err) => {
                            debug!(error = %err, "dht IPv4 socket read error");
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    },
                    res = s6.recv_from(&mut buf6) => match res {
                        Ok((n, from)) => dispatch_udp_packet(inner.as_ref(), &tx, &buf6[..n], from),
                        Err(err) => {
                            debug!(error = %err, "dht IPv6 socket read error");
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    },
                }
            }
        }
        (Some(s), None) | (None, Some(s)) => {
            let mut buffer = vec![0u8; 65507];
            loop {
                match s.recv_from(&mut buffer).await {
                    Ok((n, from)) => dispatch_udp_packet(inner.as_ref(), &tx, &buffer[..n], from),
                    Err(err) => {
                        debug!(error = %err, "dht socket read error");
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                }
            }
        }
        (None, None) => Ok(()),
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
    let target = canonical_socket_addr(recv.from.to_socket_addr());
    let Ok(socket) = inner.socket_for(target) else {
        debug!(%target, "no socket for dht response");
        return;
    };
    if let Err(err) = socket.send_to(encode_buf, target).await {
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
                    enable_ipv6: false,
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
                enable_ipv6: false,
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

    #[tokio::test]
    async fn dual_stack_v4_and_v6_queries_succeed_concurrently() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                enable_ipv6: true,
                query_workers: 2,
                query_queue_size: 16,
                query_timeout: Duration::from_secs(2),
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let addr_v4 = server.local_addr().unwrap();
        assert!(addr_v4.is_ipv4());
        let Some(addr_v6) = server.local_addr_v6() else {
            // Skip if host kernel has IPv6 disabled.
            return;
        };
        assert!(addr_v6.is_ipv6());
        let handle = server.start().unwrap();

        let (res_v4, res_v6) = tokio::join!(
            server.query(
                addr_v4,
                Q_PING,
                MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                },
            ),
            server.query(
                addr_v6,
                Q_PING,
                MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                },
            ),
        );
        assert_eq!(res_v4.unwrap().msg.r.unwrap().id, node_id);
        assert_eq!(res_v6.unwrap().msg.r.unwrap().id, node_id);
        handle.abort();
    }
}
