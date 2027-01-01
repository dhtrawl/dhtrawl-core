use super::error::KrpcError;
use super::msg::{Msg, MsgArgs, NodeAddr, RecvMsg};
use super::responder::Responder;
use super::{Y_ERROR, Y_QUERY, Y_RESPONSE};
use dashmap::DashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

pub const DEFAULT_QUERY_WORKERS: usize = 64;
pub const DEFAULT_QUERY_QUEUE_SIZE: usize = 1024;
pub const DEFAULT_QUERY_TIMEOUT: Duration = Duration::from_secs(4);
pub const UDP_REQUESTED_BUF_BYTES: usize = 8 * 1024 * 1024;
const UDP_RAW_QUEUE_CAP: usize = 4096;
const UDP_RECV_BATCH_LIMIT: usize = 64;
const UDP_DECODE_BATCH_LIMIT: usize = 64;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct UdpSocketBufferStats {
    pub requested_rcvbuf: usize,
    pub requested_sndbuf: usize,
    pub setsockopt_rcvbuf_ok: bool,
    pub setsockopt_rcvbuf_errno: Option<i32>,
    pub setsockopt_sndbuf_ok: bool,
    pub setsockopt_sndbuf_errno: Option<i32>,
    pub actual_rcvbuf: Option<usize>,
    pub actual_sndbuf: Option<usize>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct UdpBufferDiag {
    pub sysctl_rmem_max: Option<u64>,
    pub sysctl_rmem_default: Option<u64>,
    pub sysctl_wmem_max: Option<u64>,
    pub sysctl_wmem_default: Option<u64>,
    pub v4: Option<UdpSocketBufferStats>,
    pub v6: Option<UdpSocketBufferStats>,
}

#[derive(Default)]
struct UdpServerCounters {
    packets_received: AtomicU64,
    raw_queue_dropped: AtomicU64,
    raw_queue_peak: AtomicU64,
    query_queue_dropped: AtomicU64,
    decode_errors: AtomicU64,
    recv_batches: AtomicU64,
    recv_max_batch: AtomicU64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct UdpServerStats {
    pub packets_received: u64,
    pub raw_queue_dropped: u64,
    pub raw_queue_peak: u64,
    pub query_queue_dropped: u64,
    pub decode_errors: u64,
    pub recv_batches: u64,
    pub recv_max_batch: u64,
}

impl UdpServerCounters {
    fn snapshot(&self) -> UdpServerStats {
        UdpServerStats {
            packets_received: self.packets_received.load(Ordering::Relaxed),
            raw_queue_dropped: self.raw_queue_dropped.load(Ordering::Relaxed),
            raw_queue_peak: self.raw_queue_peak.load(Ordering::Relaxed),
            query_queue_dropped: self.query_queue_dropped.load(Ordering::Relaxed),
            decode_errors: self.decode_errors.load(Ordering::Relaxed),
            recv_batches: self.recv_batches.load(Ordering::Relaxed),
            recv_max_batch: self.recv_max_batch.load(Ordering::Relaxed),
        }
    }
}

struct RawUdpPacket {
    data: Box<[u8]>,
    from: SocketAddr,
}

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

fn read_sysctl_u64(path: &str) -> Option<u64> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
}

#[cfg(target_os = "linux")]
fn boost_udp_socket(socket: &UdpSocket, label: &str) -> UdpSocketBufferStats {
    use std::os::unix::io::AsRawFd;
    const SOL_SOCKET: i32 = 1;
    const SO_SNDBUF: i32 = 7;
    const SO_RCVBUF: i32 = 8;
    extern "C" {
        fn setsockopt(sockfd: i32, level: i32, optname: i32, optval: *const u8, optlen: u32)
            -> i32;
        fn getsockopt(
            sockfd: i32,
            level: i32,
            optname: i32,
            optval: *mut u8,
            optlen: *mut u32,
        ) -> i32;
    }
    let size: i32 = UDP_REQUESTED_BUF_BYTES as i32;
    let val = (&size as *const i32) as *const u8;
    let fd = socket.as_raw_fd();

    let (rcv_ok, rcv_errno) = unsafe {
        let rc = setsockopt(fd, SOL_SOCKET, SO_RCVBUF, val, 4);
        if rc == 0 {
            (true, None)
        } else {
            (false, std::io::Error::last_os_error().raw_os_error())
        }
    };
    let (snd_ok, snd_errno) = unsafe {
        let rc = setsockopt(fd, SOL_SOCKET, SO_SNDBUF, val, 4);
        if rc == 0 {
            (true, None)
        } else {
            (false, std::io::Error::last_os_error().raw_os_error())
        }
    };

    let get_buf = |optname: i32| -> Option<usize> {
        let mut out: i32 = 0;
        let mut len: u32 = std::mem::size_of::<i32>() as u32;
        let rc = unsafe {
            getsockopt(
                fd,
                SOL_SOCKET,
                optname,
                (&mut out as *mut i32) as *mut u8,
                &mut len as *mut u32,
            )
        };
        if rc == 0 && out >= 0 {
            Some(out as usize)
        } else {
            None
        }
    };

    let actual_rcvbuf = get_buf(SO_RCVBUF);
    let actual_sndbuf = get_buf(SO_SNDBUF);
    let stats = UdpSocketBufferStats {
        requested_rcvbuf: UDP_REQUESTED_BUF_BYTES,
        requested_sndbuf: UDP_REQUESTED_BUF_BYTES,
        setsockopt_rcvbuf_ok: rcv_ok,
        setsockopt_rcvbuf_errno: rcv_errno,
        setsockopt_sndbuf_ok: snd_ok,
        setsockopt_sndbuf_errno: snd_errno,
        actual_rcvbuf,
        actual_sndbuf,
    };

    if !rcv_ok || actual_rcvbuf.is_some_and(|v| v < UDP_REQUESTED_BUF_BYTES) {
        warn!(
            socket = label,
            requested_rcvbuf = UDP_REQUESTED_BUF_BYTES,
            actual_rcvbuf = ?actual_rcvbuf,
            rcv_ok,
            rcv_errno = ?rcv_errno,
            "UDP SO_RCVBUF smaller than requested (kernel rmem_max or permission limit)"
        );
    } else {
        info!(
            socket = label,
            requested_rcvbuf = UDP_REQUESTED_BUF_BYTES,
            actual_rcvbuf = ?actual_rcvbuf,
            actual_sndbuf = ?actual_sndbuf,
            "configured UDP socket buffers"
        );
    }
    stats
}

#[cfg(not(target_os = "linux"))]
fn boost_udp_socket(_socket: &UdpSocket, _label: &str) -> UdpSocketBufferStats {
    UdpSocketBufferStats {
        requested_rcvbuf: UDP_REQUESTED_BUF_BYTES,
        requested_sndbuf: UDP_REQUESTED_BUF_BYTES,
        ..Default::default()
    }
}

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
        fn setsockopt(sockfd: i32, level: i32, optname: i32, optval: *const u8, optlen: u32)
            -> i32;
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

#[derive(Default)]
struct Sockets {
    v4: Option<Arc<UdpSocket>>,
    v6: Option<Arc<UdpSocket>>,
}

struct Inner {
    sockets: RwLock<Sockets>,
    udp_buffer_diag: UdpBufferDiag,
    udp_stats: UdpServerCounters,
    responder: Arc<Responder>,
    config: ServerConfig,
    pending: DashMap<(SocketAddr, [u8; 2]), Option<oneshot::Sender<RecvMsg>>>,
    counter: AtomicU16,
    started: AtomicBool,
    paused: AtomicBool,
    shutdown: CancellationToken,
}

#[derive(Clone)]
pub struct DhtServer {
    inner: Arc<Inner>,
}

impl DhtServer {
    pub async fn bind(config: &ServerConfig, responder: Arc<Responder>) -> std::io::Result<Self> {
        let (socket_v4, v4_buf, socket_v6, v6_buf) = match config.addr {
            SocketAddr::V4(v4) => {
                let s4 = UdpSocket::bind(SocketAddr::V4(v4)).await?;
                let v4_buf = boost_udp_socket(&s4, "ipv4");
                let bound_port = s4.local_addr()?.port();
                let (s6, v6_buf) = if config.enable_ipv6 {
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
                            let buf = boost_udp_socket(&s, "ipv6");
                            (Some(Arc::new(s)), Some(buf))
                        }
                        Err(err) => {
                            warn!(addr = %v6_target, error = %err, "failed to bind IPv6 DHT UDP socket; continuing with IPv4 only");
                            (None, None)
                        }
                    }
                } else {
                    (None, None)
                };
                (Some(Arc::new(s4)), Some(v4_buf), s6, v6_buf)
            }
            SocketAddr::V6(v6) => {
                let s6 = bind_udp_v6_only(v6)?;
                let v6_buf = boost_udp_socket(&s6, "ipv6");
                let bound_port = s6.local_addr()?.port();
                let (s4, v4_buf) = if v6.ip().is_unspecified() {
                    let v4_target = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, bound_port);
                    match UdpSocket::bind(SocketAddr::V4(v4_target)).await {
                        Ok(s) => {
                            let buf = boost_udp_socket(&s, "ipv4");
                            (Some(Arc::new(s)), Some(buf))
                        }
                        Err(err) => {
                            warn!(addr = %v4_target, error = %err, "failed to bind companion IPv4 DHT UDP socket; continuing with IPv6 only");
                            (None, None)
                        }
                    }
                } else {
                    (None, None)
                };
                (s4, v4_buf, Some(Arc::new(s6)), Some(v6_buf))
            }
        };

        let udp_buffer_diag = UdpBufferDiag {
            sysctl_rmem_max: read_sysctl_u64("/proc/sys/net/core/rmem_max"),
            sysctl_rmem_default: read_sysctl_u64("/proc/sys/net/core/rmem_default"),
            sysctl_wmem_max: read_sysctl_u64("/proc/sys/net/core/wmem_max"),
            sysctl_wmem_default: read_sysctl_u64("/proc/sys/net/core/wmem_default"),
            v4: v4_buf,
            v6: v6_buf,
        };

        Ok(Self {
            inner: Arc::new(Inner {
                sockets: RwLock::new(Sockets {
                    v4: socket_v4,
                    v6: socket_v6,
                }),
                udp_buffer_diag,
                udp_stats: UdpServerCounters::default(),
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
                paused: AtomicBool::new(false),
                shutdown: CancellationToken::new(),
            }),
        })
    }

    pub fn udp_buffer_diag(&self) -> UdpBufferDiag {
        self.inner.udp_buffer_diag.clone()
    }

    pub fn udp_stats(&self) -> UdpServerStats {
        self.inner.udp_stats.snapshot()
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        let sockets = self.inner.sockets.read().unwrap();
        sockets
            .v4
            .as_ref()
            .or(sockets.v6.as_ref())
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, "no bound DHT socket")
            })?
            .local_addr()
    }

    pub fn local_addr_v6(&self) -> Option<SocketAddr> {
        self.inner
            .sockets
            .read()
            .unwrap()
            .v6
            .as_ref()
            .and_then(|s| s.local_addr().ok())
    }

    /// Obtain a socket while the server is bound. The caller owns this reference.
    pub fn socket(&self) -> Arc<UdpSocket> {
        let sockets = self.inner.sockets.read().unwrap();
        Arc::clone(
            sockets.v4.as_ref().or(sockets.v6.as_ref())
                .expect("DhtServer has at least one bound socket"),
        )
    }

    pub fn responder(&self) -> Arc<Responder> {
        Arc::clone(&self.inner.responder)
    }

    pub fn start(&self) -> Option<tokio::task::JoinHandle<std::io::Result<()>>> {
        if self.inner.shutdown.is_cancelled() || self.inner.started.swap(true, Ordering::SeqCst) {
            return None;
        }
        let inner = Arc::clone(&self.inner);
        Some(tokio::spawn(async move { run_server(inner).await }))
    }

    pub fn stop(&self) {
        self.inner.paused.store(true, Ordering::Release);
        self.inner.pending.clear();
        self.inner.shutdown.cancel();
        *self.inner.sockets.write().unwrap() = Sockets::default();
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.inner.paused.store(paused, Ordering::Release);
        if paused {
            self.inner.pending.clear();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.inner.paused.load(Ordering::Acquire)
    }

    pub async fn run_until_signal(&self) -> std::io::Result<()> {
        let addr = self.local_addr()?;
        info!(%addr, "DHT server listening");
        let Some(mut handle) = self.start() else {
            tokio::signal::ctrl_c().await?;
            self.stop();
            return Ok(());
        };
        let result = tokio::select! {
            result = &mut handle => result,
            signal = tokio::signal::ctrl_c() => {
                info!("DHT server shutting down");
                self.stop();
                signal?;
                handle.await
            }
        };
        result.map_err(std::io::Error::other)?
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
        if self.inner.shutdown.is_cancelled()
            || !self.inner.started.load(Ordering::SeqCst)
            || self.inner.paused.load(Ordering::Acquire)
        {
            return Err(ClientError::NotStarted);
        }
        let addr = canonical_socket_addr(addr);
        let key_t = self.inner.next_transaction_id(&addr).await?;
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
        let (tx, rx) = oneshot::channel();
        self.inner.pending.insert((addr, key_t), Some(tx));
        let _pending = PendingQuery {
            inner: &self.inner,
            key: (addr, key_t),
        };
        self.inner
            .shutdown
            .run_until_cancelled(async {
                // Pause may have cleared pending between the entry check and insert.
                let socket = self.inner.socket_for(addr)?;
                if self.is_paused() {
                    return Err(ClientError::NotStarted);
                }
                socket.send_to(&encoded, addr).await.map_err(ClientError::Io)?;
                match tokio::time::timeout(timeout, rx).await {
                    Ok(Ok(res)) => Ok(res),
                    Ok(Err(_)) => Err(ClientError::NotStarted),
                    Err(_) => Err(ClientError::Timeout),
                }
            })
            .await
            .unwrap_or(Err(ClientError::NotStarted))
    }
}

struct PendingQuery<'a> {
    inner: &'a Inner,
    key: (SocketAddr, [u8; 2]),
}

impl Drop for PendingQuery<'_> {
    fn drop(&mut self) {
        self.inner.pending.remove(&self.key);
    }
}

impl Inner {
    fn socket_for(&self, addr: SocketAddr) -> Result<Arc<UdpSocket>, ClientError> {
        let sockets = self.sockets.read().unwrap();
        match addr {
            SocketAddr::V4(_) => sockets.v4.clone(),
            SocketAddr::V6(_) => sockets.v6.clone(),
        }
        .ok_or_else(|| {
            ClientError::Io(std::io::Error::new(
                std::io::ErrorKind::AddrNotAvailable,
                format!("no UDP socket bound for address family of {addr}"),
            ))
        })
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

fn dispatch_udp_packet(inner: &Inner, tx: &mpsc::Sender<RecvMsg>, packet: &[u8], from: SocketAddr) {
    if packet.is_empty() {
        return;
    }
    let msg = match Msg::decode(packet) {
        Ok(msg) => msg,
        Err(err) => {
            inner
                .udp_stats
                .decode_errors
                .fetch_add(1, Ordering::Relaxed);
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
                inner
                    .udp_stats
                    .query_queue_dropped
                    .fetch_add(1, Ordering::Relaxed);
                debug!("dht query queue full, dropping query");
            }
        }
        Y_RESPONSE | Y_ERROR => {
            if msg.t.len() == 2 {
                let t = [msg.t[0], msg.t[1]];
                let tx = inner
                    .pending
                    .get_mut(&(from, t))
                    .and_then(|mut entry| entry.take());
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

async fn udp_reader_loop(
    socket: Arc<UdpSocket>,
    raw_tx: mpsc::Sender<RawUdpPacket>,
    inner: Arc<Inner>,
    label: &'static str,
) {
    let mut buf = vec![0u8; 65507];
    loop {
        let readable = tokio::select! {
            biased;
            _ = inner.shutdown.cancelled() => return,
            result = socket.readable() => result,
        };
        if let Err(err) = readable {
            debug!(socket = label, error = %err, "dht socket readable error");
            tokio::time::sleep(Duration::from_millis(10)).await;
            continue;
        }
        let mut batch_count = 0u64;
        while batch_count < UDP_RECV_BATCH_LIMIT as u64 {
            match socket.try_recv_from(&mut buf) {
                Ok((n, from)) => {
                    batch_count += 1;
                    if inner.paused.load(Ordering::Acquire) {
                        continue;
                    }
                    inner
                        .udp_stats
                        .packets_received
                        .fetch_add(1, Ordering::Relaxed);
                    if n == 0 {
                        continue;
                    }
                    let pkt = RawUdpPacket {
                        data: buf[..n].into(),
                        from,
                    };
                    if raw_tx.try_send(pkt).is_err() {
                        inner
                            .udp_stats
                            .raw_queue_dropped
                            .fetch_add(1, Ordering::Relaxed);
                    } else {
                        let qlen = raw_tx.max_capacity().saturating_sub(raw_tx.capacity()) as u64;
                        inner
                            .udp_stats
                            .raw_queue_peak
                            .fetch_max(qlen, Ordering::Relaxed);
                    }
                }
                Err(ref err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    break;
                }
                Err(err) => {
                    debug!(socket = label, error = %err, "dht socket read error");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    break;
                }
            }
        }
        if batch_count > 0 {
            inner.udp_stats.recv_batches.fetch_add(1, Ordering::Relaxed);
            inner
                .udp_stats
                .recv_max_batch
                .fetch_max(batch_count, Ordering::Relaxed);
        }
        if batch_count >= UDP_RECV_BATCH_LIMIT as u64 {
            tokio::task::yield_now().await;
        }
    }
}

async fn run_server(inner: Arc<Inner>) -> std::io::Result<()> {
    let (tx, rx) = mpsc::channel::<RecvMsg>(inner.config.query_queue_size);
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    let mut workers = JoinSet::new();
    for _ in 0..inner.config.query_workers {
        let inner = Arc::clone(&inner);
        let rx = Arc::clone(&rx);
        workers.spawn(async move {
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

    let (raw_tx, mut raw_rx) = mpsc::channel::<RawUdpPacket>(UDP_RAW_QUEUE_CAP);
    {
        let inner = Arc::clone(&inner);
        let tx = tx.clone();
        workers.spawn(async move {
            let mut batch = Vec::with_capacity(UDP_DECODE_BATCH_LIMIT);
            loop {
                batch.clear();
                let n = raw_rx.recv_many(&mut batch, UDP_DECODE_BATCH_LIMIT).await;
                if n == 0 {
                    break;
                }
                if inner.paused.load(Ordering::Acquire) {
                    continue;
                }
                for pkt in batch.drain(..) {
                    dispatch_udp_packet(inner.as_ref(), &tx, &pkt.data, pkt.from);
                }
            }
        });
    }

    let (v4, v6) = {
        let sockets = inner.sockets.read().unwrap();
        (sockets.v4.clone(), sockets.v6.clone())
    };
    match (v4, v6) {
        (Some(s4), Some(s6)) => {
            let f4 = udp_reader_loop(s4, raw_tx.clone(), Arc::clone(&inner), "ipv4");
            let f6 = udp_reader_loop(s6, raw_tx, Arc::clone(&inner), "ipv6");
            tokio::join!(f4, f6);
        }
        (Some(s), None) => udp_reader_loop(s, raw_tx, inner, "ipv4").await,
        (None, Some(s)) => udp_reader_loop(s, raw_tx, inner, "ipv6").await,
        (None, None) => {}
    }
    workers.shutdown().await;
    Ok(())
}

async fn handle_query(inner: &Inner, recv: RecvMsg, encode_buf: &mut Vec<u8>) {
    if inner.paused.load(Ordering::Acquire) {
        return;
    }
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
    if inner.paused.load(Ordering::Acquire) {
        return;
    }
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
    async fn pause_clears_pending_and_mutes_udp_until_resumed() {
        let id = Id::random();
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                query_workers: 1,
                query_timeout: Duration::from_secs(15),
                ..Default::default()
            },
            Arc::new(Responder::new(id, Arc::new(KTable::new(id)))),
        ).await.unwrap();
        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();
        let peer = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let peer_addr = peer.local_addr().unwrap();
        let client = server.clone();
        let request = tokio::spawn(async move {
            client.query(peer_addr, Q_PING, MsgArgs { id, ..Default::default() }).await
        });
        let mut buf = [0u8; 2048];
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), peer.recv_from(&mut buf))
            .await.unwrap().unwrap();
        let ping = buf[..n].to_vec();
        server.set_paused(true);
        assert!(matches!(tokio::time::timeout(Duration::from_secs(1), request)
            .await.unwrap().unwrap(), Err(ClientError::NotStarted)));
        assert!(server.inner.pending.is_empty());
        assert!(matches!(server.query(peer_addr, Q_PING, MsgArgs::default()).await,
            Err(ClientError::NotStarted)));
        peer.send_to(&ping, addr).await.unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(100), peer.recv_from(&mut buf))
            .await.is_err());
        server.set_paused(false);
        peer.send_to(&ping, addr).await.unwrap();
        let (size, _) = tokio::time::timeout(Duration::from_secs(2), peer.recv_from(&mut buf))
            .await.unwrap().unwrap();
        assert_eq!(Msg::decode(&buf[..size]).unwrap().y, Y_RESPONSE);
        server.stop();
        handle.await.unwrap().unwrap();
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

    #[tokio::test]
    async fn udp_buffer_diag_and_batch_burst_drain() {
        let node_id = Id::random();
        let kt = Arc::new(KTable::new(node_id));
        let responder = Arc::new(Responder::new(node_id, kt));
        let server = DhtServer::bind(
            &ServerConfig {
                addr: "127.0.0.1:0".parse().unwrap(),
                enable_ipv6: false,
                query_workers: 4,
                query_queue_size: 256,
                query_timeout: Duration::from_secs(2),
            },
            Arc::clone(&responder),
        )
        .await
        .unwrap();
        let diag = server.udp_buffer_diag();
        let v4 = diag.v4.expect("v4 socket buffer stats");
        assert_eq!(v4.requested_rcvbuf, UDP_REQUESTED_BUF_BYTES);
        #[cfg(target_os = "linux")]
        {
            assert!(v4.actual_rcvbuf.unwrap_or(0) > 0);
            // Linux network namespaces may omit the host-only buffer sysctls.
            // Check exact values wherever present and require None when absent.
            for (path, observed) in [
                ("/proc/sys/net/core/rmem_max", diag.sysctl_rmem_max),
                ("/proc/sys/net/core/rmem_default", diag.sysctl_rmem_default),
            ] {
                match std::fs::read_to_string(path) {
                    Ok(value) => assert_eq!(observed, Some(value.trim().parse::<u64>().unwrap())),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => assert_eq!(observed, None),
                    Err(e) => panic!("cannot verify {path}: {e}"),
                }
            }
        }

        let addr = server.local_addr().unwrap();
        let handle = server.start().unwrap();
        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        // Send 100 pings (> UDP_RECV_BATCH_LIMIT=64) to verify multi-batch drain.
        let total = 100u16;
        for i in 0..total {
            let ping = Msg {
                q: Some(Q_PING.to_string()),
                a: Some(MsgArgs {
                    id: Id::random(),
                    ..Default::default()
                }),
                t: i.to_be_bytes().to_vec(),
                y: Y_QUERY.to_string(),
                ..Default::default()
            };
            client.send_to(&ping.encode().unwrap(), addr).await.unwrap();
        }
        let mut received = 0u16;
        let mut buf = [0u8; 4096];
        while received < total {
            let (n, _) = tokio::time::timeout(Duration::from_secs(3), client.recv_from(&mut buf))
                .await
                .unwrap()
                .unwrap();
            let res = Msg::decode(&buf[..n]).unwrap();
            assert_eq!(res.y, Y_RESPONSE);
            received += 1;
        }
        let stats = server.udp_stats();
        assert!(stats.packets_received >= total as u64);
        assert_eq!(stats.raw_queue_dropped, 0);
        handle.abort();
    }
}
