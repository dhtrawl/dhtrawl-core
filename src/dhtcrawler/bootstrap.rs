use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::net::lookup_host;

pub const BOOTSTRAP_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
pub const BOOTSTRAP_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
pub const BOOTSTRAP_ERROR_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

type LookupFuture = Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>>;
type LookupFn = dyn Fn(String, String) -> LookupFuture + Send + Sync;

struct CacheEntry {
    addrs: Vec<SocketAddr>,
    error: Option<String>,
    expires_at: Instant,
}

pub struct BootstrapResolver {
    allow_ipv6: bool,
    cache_ttl: Duration,
    error_ttl: Duration,
    lookup: Box<LookupFn>,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
    cache: Mutex<HashMap<String, CacheEntry>>,
}

impl BootstrapResolver {
    pub fn new(allow_ipv6: bool) -> Self {
        Self {
            allow_ipv6,
            cache_ttl: BOOTSTRAP_CACHE_TTL,
            error_ttl: BOOTSTRAP_ERROR_CACHE_TTL,
            lookup: Box::new(|network, host| {
                Box::pin(async move {
                    let addrs = lookup_host((host.as_str(), 0)).await?;
                    let _ = network;
                    Ok(addrs.map(|a| canonical_ip(a.ip())).collect())
                })
            }),
            now: Box::new(Instant::now),
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn allow_ipv6(&self) -> bool {
        self.allow_ipv6
    }

    pub fn set_allow_ipv6(&mut self, allow: bool) {
        self.allow_ipv6 = allow;
    }

    #[cfg(test)]
    pub fn with_test_hooks<F>(
        mut self,
        lookup: F,
        now: Box<dyn Fn() -> Instant + Send + Sync>,
    ) -> Self
    where
        F: Fn(String, String) -> LookupFuture + Send + Sync + 'static,
    {
        self.lookup = Box::new(lookup);
        self.now = now;
        self
    }

    pub async fn resolve(&self, addr: &str) -> Result<Vec<SocketAddr>, String> {
        if let Ok(sock) = addr.parse::<SocketAddr>() {
            let ip = canonical_ip(sock.ip());
            if !self.allow_ipv6 && matches!(ip, IpAddr::V6(_)) {
                return Ok(Vec::new());
            }
            return Ok(vec![SocketAddr::new(ip, sock.port())]);
        }
        let Some((host, port_str)) = addr.rsplit_once(':') else {
            return Err(format!("missing port in address: {addr}"));
        };
        let port: u16 = port_str
            .parse()
            .map_err(|_| format!("invalid bootstrap port {port_str:?}"))?;
        if port == 0 {
            return Err(format!("invalid bootstrap port {port_str:?}"));
        }
        let now = (self.now)();
        {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = cache.get(addr) {
                if now < entry.expires_at {
                    if let Some(err) = &entry.error {
                        return Err(err.clone());
                    }
                    return Ok(entry.addrs.clone());
                }
            }
        }
        let network = if self.allow_ipv6 { "ip" } else { "ip4" };
        let lookup_fut = (self.lookup)(network.to_string(), host.to_string());
        let result = match tokio::time::timeout(BOOTSTRAP_LOOKUP_TIMEOUT, lookup_fut).await {
            Ok(Ok(ips)) => Ok(ips),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("bootstrap DNS lookup timed out".to_string()),
        };
        match result {
            Ok(ips) => {
                let mut addrs = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for raw in ips {
                    let ip = canonical_ip(raw);
                    if !self.allow_ipv6 && matches!(ip, IpAddr::V6(_)) && !is_v4_mappable(raw) {
                        continue;
                    }
                    if !seen.insert(ip) {
                        continue;
                    }
                    addrs.push(SocketAddr::new(ip, port));
                }
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.insert(
                    addr.to_string(),
                    CacheEntry {
                        addrs: addrs.clone(),
                        error: None,
                        expires_at: (self.now)() + self.cache_ttl,
                    },
                );
                Ok(addrs)
            }
            Err(err) => {
                let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                cache.insert(
                    addr.to_string(),
                    CacheEntry {
                        addrs: Vec::new(),
                        error: Some(err.clone()),
                        expires_at: (self.now)() + self.error_ttl,
                    },
                );
                Err(err)
            }
        }
    }
}

fn is_v4_mappable(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some())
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

pub fn parse_ip_literal(ip: &str) -> Option<IpAddr> {
    ip.parse::<Ipv4Addr>()
        .map(IpAddr::V4)
        .or_else(|_| ip.parse::<Ipv6Addr>().map(IpAddr::V6))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn ip_literals_skip_dns() {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        let resolver = BootstrapResolver::new(false).with_test_hooks(
            move |_network, _host| {
                calls_clone.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Err(std::io::Error::other("DNS should not be called")) })
            },
            Box::new(Instant::now),
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let addrs = rt.block_on(resolver.resolve("1.2.3.4:6881")).unwrap();
        assert_eq!(addrs, vec!["1.2.3.4:6881".parse::<SocketAddr>().unwrap()]);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let addrs = rt.block_on(resolver.resolve("[2001:db8::1]:6881")).unwrap();
        assert!(addrs.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let mut resolver = resolver;
        resolver.set_allow_ipv6(true);
        let addrs = rt.block_on(resolver.resolve("[2001:db8::1]:6881")).unwrap();
        assert_eq!(
            addrs,
            vec!["[2001:db8::1]:6881".parse::<SocketAddr>().unwrap()]
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn caches_success_and_failure() {
        let now = Arc::new(Mutex::new(Instant::now()));
        let now_clone = Arc::clone(&now);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        let fail_next = Arc::new(Mutex::new(false));
        let fail_clone = Arc::clone(&fail_next);
        let last_network = Arc::new(Mutex::new(String::new()));
        let net_clone = Arc::clone(&last_network);

        let resolver = BootstrapResolver::new(false).with_test_hooks(
            move |network, _host| {
                calls_clone.fetch_add(1, Ordering::SeqCst);
                *net_clone.lock().unwrap() = network;
                let fail = *fail_clone.lock().unwrap();
                Box::pin(async move {
                    if fail {
                        return Err(std::io::Error::other("temporary dns error"));
                    }
                    Ok(vec![
                        "::ffff:192.0.2.1".parse().unwrap(),
                        "192.0.2.1".parse().unwrap(),
                        "2001:db8::1".parse().unwrap(),
                    ])
                })
            },
            Box::new(move || *now_clone.lock().unwrap()),
        );

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let addrs = rt
            .block_on(resolver.resolve("router.bittorrent.com:6881"))
            .unwrap();
        assert_eq!(*last_network.lock().unwrap(), "ip4");
        assert_eq!(addrs, vec!["192.0.2.1:6881".parse::<SocketAddr>().unwrap()]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        *now.lock().unwrap() += Duration::from_secs(30 * 60);
        let addrs = rt
            .block_on(resolver.resolve("router.bittorrent.com:6881"))
            .unwrap();
        assert_eq!(addrs, vec!["192.0.2.1:6881".parse::<SocketAddr>().unwrap()]);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        *now.lock().unwrap() += Duration::from_secs(31 * 60);
        *fail_next.lock().unwrap() = true;
        assert!(rt
            .block_on(resolver.resolve("router.bittorrent.com:6881"))
            .is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        *now.lock().unwrap() += Duration::from_secs(2 * 60);
        assert!(rt
            .block_on(resolver.resolve("router.bittorrent.com:6881"))
            .is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        *now.lock().unwrap() += Duration::from_secs(4 * 60);
        *fail_next.lock().unwrap() = false;
        let mut resolver = resolver;
        resolver.set_allow_ipv6(true);
        let addrs = rt
            .block_on(resolver.resolve("router.bittorrent.com:6881"))
            .unwrap();
        assert_eq!(*last_network.lock().unwrap(), "ip");
        assert_eq!(
            addrs,
            vec![
                "192.0.2.1:6881".parse::<SocketAddr>().unwrap(),
                "[2001:db8::1]:6881".parse::<SocketAddr>().unwrap()
            ]
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }
}
