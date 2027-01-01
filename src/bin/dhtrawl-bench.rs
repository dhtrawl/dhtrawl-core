use clap::{Args, Parser, Subcommand};
use dhtrawl::dhtcrawler::{Crawler, CrawlerConfig};
use dhtrawl::protocol::dht::ktable::{HashPeer, KTable, NodeOption};
use dhtrawl::protocol::dht::msg::{Msg, MsgArgs, NodeAddr, NodeInfo, Return};
use dhtrawl::protocol::dht::{Q_PING, Y_QUERY, Y_RESPONSE};
use dhtrawl::protocol::id::Id;
use dhtrawl::protocol::metainfo::parse_info_dict;
use reqwest::Client;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Parser)]
#[command(
    name = "dhtrawl-bench",
    version,
    about = "Core-only performance and observability CLI for dhtrawl (no Web UI overhead)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Offline protocol/core microbenchmarks
    Protocol(ProtocolArgs),
    /// HTTP observability/API benchmark without fetching frontend assets
    Api(ApiArgs),
    /// Live DHT crawler throughput benchmark (no database, no HTTP/frontend)
    Crawl(CrawlArgs),
}

#[derive(Args, Clone)]
struct CrawlArgs {
    #[arg(long, default_value_t = 120)]
    duration_secs: u64,
    #[arg(long, default_value = "0.0.0.0:3334")]
    listen: SocketAddr,
    #[arg(long, default_value_t = 10)]
    scaling_factor: usize,
    #[arg(long)]
    allow_ipv6: bool,
    #[arg(long, value_delimiter = ',')]
    bootstrap: Vec<String>,
    #[arg(long, default_value_t = 10)]
    report_interval_secs: u64,
    #[arg(long)]
    metadata_timeout_ms: Option<u64>,
    #[arg(long)]
    meta_info_timeout_ms: Option<u64>,
    #[arg(long)]
    dht_query_timeout_ms: Option<u64>,
    #[arg(long, help = "Override get_peers DHT query timeout in ms")]
    get_peers_timeout_ms: Option<u64>,
    #[arg(
        long,
        help = "Override Frontier direct sample_infohashes timeout in ms"
    )]
    frontier_sample_timeout_ms: Option<u64>,
    #[arg(
        long,
        help = "Override Frontier IPv6 sample_infohashes timeout in ms"
    )]
    frontier_sample_timeout_v6_ms: Option<u64>,
    #[arg(long, help = "Disable adaptive per-family sample timeout controller")]
    no_adaptive_sample_timeout: bool,
    #[arg(long, help = "Disable Kanban dynamic sample concurrency controller")]
    no_kanban_sample: bool,
    #[arg(long, help = "Disable adaptive metadata staggered hedging and optimal stopping")]
    no_metadata_adaptive_race: bool,
    #[arg(long, help = "Disable post-metadata get_peers scrape RPC")]
    no_scrape: bool,
    #[arg(long, help = "Disable 96-bucket contextual Knapsack-Bandit frontier scheduling")]
    no_bandit: bool,
    #[arg(long, help = "Disable revisit opportunity-cost admission gate")]
    no_revisit_gate: bool,
    #[arg(long, help = "Passively sample 1/1024 hashes for delayed recovery diagnostics")]
    observe_recovery: bool,
    #[arg(long, help = "Run the sampled, randomized one-peer trial (implies --observe-recovery)")]
    recovery_trial: bool,
    #[arg(long, conflicts_with = "recovery_trial", help = "Randomize ignored samples for one bounded lookup and one new peer")]
    early_recovery_trial: bool,
    #[arg(long, conflicts_with_all = ["recovery_trial", "early_recovery_trial"],
          help = "Compare reactive recovery with extra lookups 10 and 20 minutes after failure")]
    scheduled_recovery_trial: bool,
    #[arg(long, conflicts_with_all = ["recovery_trial", "early_recovery_trial", "scheduled_recovery_trial"],
          help = "Randomize a single untried peer from a duplicate reply within the existing attempt limit")]
    peer_merge_trial: bool,
    #[arg(long, conflicts_with_all = ["recovery_trial", "early_recovery_trial", "scheduled_recovery_trial", "peer_merge_trial"],
          help = "Adapt source-family weights and pair fixed-budget endpoint selection with the original order")]
    adaptive_peer_trial: bool,
    /// Switch only dual-stack sampling weights in randomized 30 s pairs after 60 s.
    #[arg(long, requires_all = ["allow_ipv6", "json"], conflicts_with_all = [
        "adaptive_peer_trial", "peer_merge_trial", "recovery_trial", "early_recovery_trial",
        "scheduled_recovery_trial", "no_bandit", "legacy_ktable_mode"])]
    family_switchback: bool,
    #[arg(long, help = "Override Frontier queue capacity")]
    frontier_queue_cap: Option<usize>,
    #[arg(long, help = "Use LIFO pop order for Frontier fresh queue")]
    frontier_lifo: bool,
    #[arg(long, help = "Use FIFO pop order for Frontier fresh queue")]
    frontier_fifo: bool,
    #[arg(long, help = "Use legacy KTable-only sampling mode instead of SampleFrontier")]
    legacy_ktable_mode: bool,
    #[arg(
        long,
        help = "Write and flush each observation window to a new JSONL file (recommended for long runs); with --json, samples and observability_windows are empty arrays and the final summary is retained"
    )]
    windows_jsonl: Option<PathBuf>,
    #[arg(
        long,
        help = "Output JSON; without --windows-jsonl, both samples and observability_windows retain per-node window data in memory, growing with the number of reports. Use --windows-jsonl for long runs"
    )]
    json: bool,
}

#[derive(Args, Clone)]
struct ProtocolArgs {
    #[arg(long, default_value_t = 2000)]
    iterations: usize,
    #[arg(long)]
    json: bool,
}

#[derive(Args, Clone)]
struct ApiArgs {
    #[arg(long, default_value = "http://127.0.0.1:3333")]
    url: String,
    #[arg(long, default_value_t = 100, help = "Requests per endpoint")]
    requests: usize,
    #[arg(long, default_value_t = 16)]
    concurrency: usize,
    #[arg(long, default_value_t = 5000)]
    timeout_ms: u64,
    #[arg(long)]
    token: Option<String>,
    #[arg(long, help = "Target process PID for RSS observability")]
    pid: Option<u32>,
    #[arg(long, default_value_t = 3)]
    warmup: usize,
    #[arg(long, default_value_t = 50)]
    search_limit: u32,
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Serialize)]
struct CaseStats {
    name: String,
    iterations: usize,
    ops_per_sec: f64,
    avg_ns: f64,
    p50_ns: u64,
    p95_ns: u64,
    p99_ns: u64,
    max_ns: u64,
}

#[derive(Clone, Serialize)]
struct MemStats {
    rss_mib: f64,
    peak_rss_mib: f64,
}

#[derive(Clone, Serialize)]
struct ApiStats {
    name: String,
    method: String,
    path: String,
    total: usize,
    ok: usize,
    errors: usize,
    status_counts: BTreeMap<String, usize>,
    rps: f64,
    avg_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    avg_bytes: f64,
    error_samples: Vec<String>,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Protocol(args) => run_protocol(args).await,
        Command::Api(args) => run_api(args).await,
        Command::Crawl(args) => run_crawl(args).await,
    };
    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

fn read_status_file(path: &str) -> Option<MemStats> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut rss = None;
    let mut hwm = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok());
        }
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            hwm = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok());
        }
    }
    Some(MemStats {
        rss_mib: rss.unwrap_or(0.0) / 1024.0,
        peak_rss_mib: hwm.unwrap_or(0.0) / 1024.0,
    })
}

fn self_mem() -> MemStats {
    read_status_file("/proc/self/status").unwrap_or(MemStats {
        rss_mib: 0.0,
        peak_rss_mib: 0.0,
    })
}

fn run_case<F>(name: &str, iterations: usize, mut f: F) -> CaseStats
where
    F: FnMut() -> usize,
{
    let iterations = iterations.max(1);
    let warmup = (iterations / 10).clamp(20, 500);
    for _ in 0..warmup {
        black_box(f());
    }
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        let out = f();
        let ns = start.elapsed().as_nanos() as u64;
        black_box(out);
        samples.push(ns);
    }
    let sorted_ns: Vec<u64> = {
        let mut s = samples.clone();
        s.sort_unstable();
        s
    };
    let sorted: Vec<f64> = sorted_ns.iter().map(|v| *v as f64).collect();
    let sum_ns: u64 = samples.iter().sum();
    let ops_per_sec = if sum_ns == 0 {
        0.0
    } else {
        iterations as f64 / (sum_ns as f64 / 1e9)
    };
    let avg_ns = sum_ns as f64 / iterations as f64;
    CaseStats {
        name: name.to_string(),
        iterations,
        ops_per_sec,
        avg_ns,
        p50_ns: percentile(&sorted, 0.50) as u64,
        p95_ns: percentile(&sorted, 0.95) as u64,
        p99_ns: percentile(&sorted, 0.99) as u64,
        max_ns: *sorted_ns.last().unwrap_or(&0),
    }
}

fn sample_id(byte: u8) -> Id {
    Id([byte; 20])
}

fn sample_nodes(count: u8) -> Vec<NodeInfo> {
    (0..count)
        .map(|i| NodeInfo {
            id: sample_id(i + 10),
            addr: NodeAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, i + 1)), 6881),
        })
        .collect()
}

fn ping_query_msg() -> Msg {
    Msg {
        q: Some(Q_PING.to_string()),
        a: Some(MsgArgs {
            id: sample_id(1),
            ..Default::default()
        }),
        t: vec![0, 1],
        y: Y_QUERY.to_string(),
        ..Default::default()
    }
}

fn get_peers_response_msg() -> Msg {
    Msg {
        r: Some(Return {
            id: sample_id(5),
            token: Some(vec![7; 16]),
            nodes: sample_nodes(8),
            values: (0..20u8)
                .map(|i| NodeAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, i + 1)), 51413))
                .collect(),
            ..Default::default()
        }),
        t: vec![0, 3],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    }
}

async fn run_protocol(args: ProtocolArgs) -> Result<(), String> {
    let mem_before = self_mem();
    let ping_bytes = ping_query_msg().encode().map_err(|e| e.to_string())?;
    let get_peers_bytes = get_peers_response_msg()
        .encode()
        .map_err(|e| e.to_string())?;
    let get_peers_msg = get_peers_response_msg();
    let find_node_response = Msg {
        r: Some(Return {
            id: sample_id(4),
            nodes: sample_nodes(8),
            ..Default::default()
        }),
        t: vec![0, 2],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    };
    let nodes: Vec<(Id, SocketAddr)> = (0..512u16)
        .map(|i| {
            let mut bytes = [0u8; 20];
            bytes[0] = (i >> 8) as u8;
            bytes[1] = i as u8;
            bytes[19] = 0x55;
            (
                Id(bytes),
                SocketAddr::new(
                    IpAddr::V4(Ipv4Addr::new(10, 0, (i >> 8) as u8, i as u8)),
                    6881,
                ),
            )
        })
        .collect();
    let table = KTable::new(sample_id(1));
    for (id, addr) in &nodes {
        table.put_node(*id, *addr, &[NodeOption::Responded]);
    }
    for i in 0..64u8 {
        table.put_hash(
            sample_id(i),
            &[HashPeer::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(203, 0, 113, i + 1)),
                6881,
            ))],
        );
    }
    let synthetic = b"d5:filesld6:lengthi1048576e4:pathl5:a.mkveed6:lengthi2097152e4:pathl5:b.mkveee4:name4:test12:piece lengthi262144e6:pieces20:01234567890123456789ee";

    let mut encode_out = Vec::with_capacity(512);
    let cases = vec![
        run_case("dht_ping_decode", args.iterations, || {
            black_box(Msg::decode(&ping_bytes).unwrap());
            1
        }),
        run_case("dht_get_peers_response_decode", args.iterations, || {
            black_box(Msg::decode(&get_peers_bytes).unwrap());
            1
        }),
        run_case("dht_get_peers_response_encode", args.iterations, || {
            get_peers_msg.encode_into(&mut encode_out).unwrap();
            encode_out.len()
        }),
        run_case("dht_find_node_response_encode", args.iterations, || {
            find_node_response.encode_into(&mut encode_out).unwrap();
            encode_out.len()
        }),
        run_case("ktable_put_512_nodes", args.iterations / 10 + 20, || {
            let table = KTable::new(sample_id(1));
            for (id, addr) in &nodes {
                table.put_node(*id, *addr, &[NodeOption::Responded]);
            }
            black_box(table);
            1
        }),
        run_case("ktable_closest_8", args.iterations, || {
            black_box(table.get_closest_nodes(sample_id(200)));
            1
        }),
        run_case("ktable_sample_hashes_and_nodes", args.iterations, || {
            black_box(table.sample_hashes_and_nodes());
            1
        }),
        run_case("metainfo_parse_multi_file", args.iterations, || {
            black_box(parse_info_dict(synthetic).unwrap());
            1
        }),
    ];
    let mem_after = self_mem();

    if args.json {
        let value = serde_json::json!({
            "mode": "protocol",
            "version": env!("CARGO_PKG_VERSION"),
            "iterations": args.iterations.max(1),
            "cases": cases,
            "memory": {
                "before": mem_before,
                "after": mem_after,
            }
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Protocol / Core Microbenchmark (iterations={})",
            args.iterations.max(1)
        );
        println!(
            "{:<36} {:>12} {:>11} {:>11} {:>11} {:>11}",
            "case", "ops/s", "avg(us)", "p50(us)", "p95(us)", "p99(us)"
        );
        for c in &cases {
            println!(
                "{:<36} {:>12.1} {:>11.3} {:>11.3} {:>11.3} {:>11.3}",
                c.name,
                c.ops_per_sec,
                c.avg_ns / 1000.0,
                c.p50_ns as f64 / 1000.0,
                c.p95_ns as f64 / 1000.0,
                c.p99_ns as f64 / 1000.0,
            );
        }
        println!(
            "Process memory: RSS {:.2} -> {:.2} MiB, peak {:.2} MiB",
            mem_before.rss_mib, mem_after.rss_mib, mem_after.peak_rss_mib
        );
    }
    Ok(())
}

fn proc_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let end = stat.rfind(')')?;
    let rest = stat.get(end + 2..)?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime + stime)
}

fn net_totals() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/net/dev").ok()?;
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == "lo" {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        rx += fields.first()?.parse::<u64>().ok()?;
        tx += fields.get(8)?.parse::<u64>().ok()?;
    }
    Some((rx, tx))
}

fn net_delta(now: Option<(u64, u64)>, old: Option<(u64, u64)>) -> (Option<u64>, Option<u64>) {
    match now.zip(old) {
        Some((now, old)) => (now.0.checked_sub(old.0), now.1.checked_sub(old.1)),
        None => (None, None),
    }
}

fn self_rss_mib() -> f64 {
    self_mem().rss_mib
}

type HealthSample = (Instant, Option<u64>, serde_json::Value);

fn recovery_healthy(prev: &HealthSample, cur: &HealthSample, rss_mib: f64) -> bool {
    // Same Linux CPU tick convention as the existing bench reports (100 Hz).
    let Some(ticks) = cur.1.zip(prev.1).and_then(|(n, p)| n.checked_sub(p)) else {
        return false;
    };
    let delta = |key: &str| cur.2[key].as_u64()?.checked_sub(prev.2[key].as_u64()?);
    let (Some(errors), Some(received)) = (delta("udp_rcvbuf_errors"), delta("udp_in_datagrams")) else {
        return false;
    };
    let dt = cur.0.duration_since(prev.0).as_secs_f64();
    dt > 0.0 && dt <= 10.0 && ticks as f64 / dt < 75.0
        && rss_mib > 0.0 && rss_mib < 465.0
        && received > 0 && (errors as f64 / received as f64) < 0.005
}

fn socket_snapshot() -> serde_json::Value {
    let open_fds = std::fs::read_dir("/proc/self/fd")
        .map(|d| d.count())
        .unwrap_or(0);
    let mut tcp_inuse = 0u64;
    let mut tcp_tw = 0u64;
    let mut udp_inuse = 0u64;
    if let Ok(text) = std::fs::read_to_string("/proc/net/sockstat") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("TCP:") {
                for part in rest.split_whitespace().collect::<Vec<_>>().chunks(2) {
                    if part.len() == 2 {
                        match part[0] {
                            "inuse" => tcp_inuse = part[1].parse().unwrap_or(0),
                            "tw" => tcp_tw = part[1].parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                }
            } else if let Some(rest) = line.strip_prefix("UDP:") {
                for part in rest.split_whitespace().collect::<Vec<_>>().chunks(2) {
                    if part.len() == 2 && part[0] == "inuse" {
                        udp_inuse = part[1].parse().unwrap_or(0);
                    }
                }
            }
        }
    }
    let conntrack = std::fs::read_to_string("/proc/sys/net/netfilter/nf_conntrack_count")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok());
    let mut udp_in_errors = 0u64;
    let mut udp_rcvbuf_errors = 0u64;
    let mut udp_in_datagrams = 0u64;
    if let Ok(text) = std::fs::read_to_string("/proc/net/snmp") {
        let mut header: Vec<&str> = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Udp:") {
                let cols: Vec<&str> = rest.split_whitespace().collect();
                if line.starts_with("Udp: InDatagrams") || header.is_empty() {
                    if cols.first() == Some(&"InDatagrams") {
                        header = cols;
                    }
                } else if !header.is_empty() && cols.len() == header.len() {
                    for (k, v) in header.iter().zip(cols.iter()) {
                        let n = v.parse::<u64>().unwrap_or(0);
                        match *k {
                            "InDatagrams" => udp_in_datagrams = n,
                            "InErrors" => udp_in_errors = n,
                            "RcvbufErrors" => udp_rcvbuf_errors = n,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    serde_json::json!({
        "open_fds": open_fds,
        "tcp_inuse": tcp_inuse,
        "tcp_tw": tcp_tw,
        "udp_inuse": udp_inuse,
        "nf_conntrack_count": conntrack,
        "udp_in_datagrams": udp_in_datagrams,
        "udp_in_errors": udp_in_errors,
        "udp_rcvbuf_errors": udp_rcvbuf_errors,
    })
}

#[cfg(target_os = "linux")]
fn raise_nofile(limit: u64) {
    #[repr(C)]
    struct Rlimit {
        rlim_cur: u64,
        rlim_max: u64,
    }
    extern "C" {
        fn getrlimit(resource: i32, rlim: *mut Rlimit) -> i32;
        fn setrlimit(resource: i32, rlim: *const Rlimit) -> i32;
    }
    const RLIMIT_NOFILE: i32 = 7;
    unsafe {
        let mut rl = Rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if getrlimit(RLIMIT_NOFILE, &mut rl) == 0 {
            let new_cur = limit.min(rl.rlim_max);
            if new_cur > rl.rlim_cur {
                rl.rlim_cur = new_cur;
                let _ = setrlimit(RLIMIT_NOFILE, &rl);
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn raise_nofile(_limit: u64) {}

// One complete, newline-terminated record per flush. A reader can recover all
// complete lines even when the process exits before the final record.
fn write_window_record(writer: &mut impl Write, value: &serde_json::Value) -> Result<(), String> {
    let mut line = serde_json::to_vec(value).map_err(|e| format!("serialize JSONL: {e}"))?;
    line.push(b'\n');
    writer.write_all(&line).and_then(|_| writer.flush())
        .map_err(|e| format!("write/flush windows JSONL: {e}"))
}

async fn window_interrupt() -> &'static str {
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                result = tokio::signal::ctrl_c() => if result.is_ok() { "sigint" } else { "signal_error" },
                _ = terminate.recv() => "sigterm",
            },
            Err(err) => {
                eprintln!("windows JSONL: cannot register SIGTERM handler: {err}");
                "signal_error"
            }
        }
    }
    #[cfg(not(unix))]
    {
        if tokio::signal::ctrl_c().await.is_ok() { "sigint" } else { "signal_error" }
    }
}

async fn run_crawl(args: CrawlArgs) -> Result<(), String> {
    let trial = args.recovery_trial || args.early_recovery_trial || args.scheduled_recovery_trial;
    raise_nofile(8192);
    let duration_secs = args.duration_secs.max(1);
    let report_interval = args.report_interval_secs.max(1);
    let mut config = CrawlerConfig::default();
    config.scaling_factor = args.scaling_factor.max(1);
    config.frontier_mode = !args.legacy_ktable_mode;
    config.allow_ipv6 = args.allow_ipv6;
    config.dht_server.addr = args.listen;
    if let Some(ms) = args.metadata_timeout_ms {
        config.metadata_requester_timeout = Duration::from_millis(ms.max(1));
    }
    if let Some(ms) = args.meta_info_timeout_ms {
        config.meta_info_timeout = Duration::from_millis(ms.max(1));
    }
    if let Some(ms) = args.dht_query_timeout_ms {
        let d = Duration::from_millis(ms.max(1));
        config.dht_server.query_timeout = d;
        config.get_peers_timeout = d;
    }
    if let Some(ms) = args.get_peers_timeout_ms {
        config.get_peers_timeout = Duration::from_millis(ms.max(1));
    }
    if let Some(ms) = args.frontier_sample_timeout_ms {
        config.frontier_sample_timeout = Duration::from_millis(ms.max(1));
    }
    if let Some(ms) = args.frontier_sample_timeout_v6_ms {
        config.frontier_sample_timeout_v6 = Some(Duration::from_millis(ms.max(1)));
    }
    if args.no_adaptive_sample_timeout {
        config.adaptive_sample_timeout = false;
    }
    if args.no_kanban_sample {
        config.kanban_sample_concurrency = false;
    }
    if args.no_metadata_adaptive_race {
        config.metadata_adaptive_race = false;
    }
    if args.no_scrape {
        config.enable_scrape = false;
    }
    if args.no_bandit {
        config.bandit_scheduling = false;
    }
    config.observe_recovery = args.observe_recovery || trial;
    config.recovery_trial = trial;
    config.early_recovery_trial = args.early_recovery_trial;
    config.scheduled_recovery_trial = args.scheduled_recovery_trial;
    config.peer_merge_trial = args.peer_merge_trial;
    config.adaptive_peer_trial = args.adaptive_peer_trial;
    if args.no_revisit_gate {
        config.revisit_opportunity_gate = false;
    }
    if let Some(cap) = args.frontier_queue_cap {
        config.frontier_queue_cap = cap.max(1);
    }
    if args.frontier_lifo {
        config.frontier_lifo = true;
    }
    if args.frontier_fifo {
        config.frontier_lifo = false;
    }
    if !args.bootstrap.is_empty() {
        config.bootstrap_nodes = args.bootstrap.clone();
    }
    let get_peers_timeout_ms = config.get_peers_timeout.as_millis() as u64;
    let mut windows_writer = if let Some(path) = &args.windows_jsonl {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)
            .map_err(|e| format!("open windows JSONL {}: {e}", path.display()))?;
        write_window_record(&mut file, &serde_json::json!({
            "record_type": "header",
            "schema": "dhtrawl.crawl.windows.v1",
            "source": "live_dht_crawl",
            "version": env!("CARGO_PKG_VERSION"),
            "config": {
                "duration_secs": duration_secs,
                "report_interval_secs": report_interval,
                "scaling_factor": config.scaling_factor,
                "allow_ipv6": config.allow_ipv6,
                "observe_recovery": config.observe_recovery,
                "recovery_trial": config.recovery_trial,
                "early_recovery_trial": config.early_recovery_trial,
                "scheduled_recovery_trial": config.scheduled_recovery_trial,
                "peer_merge_trial": config.peer_merge_trial,
                "adaptive_peer_trial": config.adaptive_peer_trial,
                "family_switchback": args.family_switchback,
                "listen": config.dht_server.addr,
                "frontier_mode": config.frontier_mode,
                "frontier_lifo": config.frontier_lifo,
                "frontier_queue_cap": config.frontier_queue_cap,
                "frontier_sample_timeout_ms": config.frontier_sample_timeout.as_millis(),
                "get_peers_timeout_ms": config.get_peers_timeout.as_millis(),
                "dht_query_timeout_ms": config.dht_server.query_timeout.as_millis(),
                "metadata_requester_timeout_ms": config.metadata_requester_timeout.as_millis(),
                "meta_info_timeout_ms": config.meta_info_timeout.as_millis(),
                "bootstrap_nodes": config.bootstrap_nodes,
                "dht_query_workers": config.dht_server.query_workers,
                "dht_query_queue_size": config.dht_server.query_queue_size
            }
        }))?;
        Some(file)
    } else {
        None
    };

    let (crawler, mut rx) = match Crawler::bind(config).await {
        Ok(bound) => bound,
        Err(err) => {
            if let Some(writer) = windows_writer.as_mut() {
                write_window_record(writer, &serde_json::json!({
                    "record_type": "final",
                    "stop_reason": "bind_error",
                    "error": err.to_string(),
                    "elapsed_s": 0,
                    "observability_window": null
                }))?;
            }
            return Err(format!("failed to bind crawler: {err}"));
        }
    };
    let server = crawler.server();
    let listen_v4 = server.local_addr().ok().map(|addr| addr.to_string());
    let listen_v6 = server
        .local_addr_v6()
        .map(|a| a.to_string());
    let udp_buffer_diag = server.udp_buffer_diag();
    let shutdown = CancellationToken::new();
    let ktable = crawler.ktable();
    let responder = server.responder();
    let started = Instant::now();
    let switchback = args.family_switchback
        .then(|| crawler.family_switchback(started, duration_secs)).transpose()?;
    let mut previous_observability = crawler.bench_observation_snapshot();
    let handles = crawler.start(shutdown.clone());
    let cpu_start_observed = proc_cpu_ticks();
    let cpu_start = cpu_start_observed.unwrap_or(0);
    let net_start_observed = net_totals();
    let (net_rx_start, net_tx_start) = net_start_observed.unwrap_or_default();
    let socket_stats_start = socket_snapshot();
    let udp_rcvbuf_errors_start = socket_stats_start
        .get("udp_rcvbuf_errors")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let mut total_torrents = 0u64;
    let mut total_files = 0u64;
    let mut total_meta_bytes = 0u128;
    let mut real_samples: Vec<serde_json::Value> = Vec::new();
    let mut unique_hashes: HashSet<Id> = HashSet::new();
    let mut total_content_bytes = 0u128;
    let mut last_report_torrents = 0u64;
    let mut last_report_files = 0u64;
    let mut last_report_meta = 0u128;
    let mut last_report_at = started;
    let mut samples: Vec<serde_json::Value> = Vec::new();
    let mut observability_windows: Vec<serde_json::Value> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(duration_secs);
    let mut report_tick = tokio::time::interval(Duration::from_secs(1));
    let stream_enabled = windows_writer.is_some();
    let interrupt = window_interrupt();
    tokio::pin!(interrupt);
    let mut stream_error = None;
    let mut health = (started, cpu_start_observed, socket_stats_start.clone());
    let mut last_cpu_ticks = cpu_start_observed;
    let mut last_net = net_start_observed;
    let deadline_sleep = tokio::time::sleep_until(deadline);
    tokio::pin!(deadline_sleep);
    let stop_reason = loop {
        tokio::select! {
            _ = &mut deadline_sleep => break "duration_elapsed",
            reason = &mut interrupt, if stream_enabled => break reason,
            item = rx.recv() => {
                let Some(torrent) = item else { break "output_closed" };
                total_torrents += 1;
                if unique_hashes.insert(torrent.info_hash) {
                    if let Some(experiment) = switchback {
                        experiment.unique(Instant::now());
                    }
                }
                total_files += torrent.meta_info.files.len() as u64;
                total_meta_bytes += torrent.metadata_size as u128;
                total_content_bytes += torrent.meta_info.total_length().max(0) as u128;
                if real_samples.len() < 20 {
                    real_samples.push(serde_json::json!({
                        "info_hash": torrent.info_hash.to_hex(),
                        "name": torrent.meta_info.best_name(),
                        "metadata_bytes": torrent.metadata_size,
                        "files": torrent.meta_info.files.len(),
                        "content_bytes": torrent.meta_info.total_length(),
                        "seeders": torrent.scrape.as_ref().map(|s| s.seeders),
                        "leechers": torrent.scrape.as_ref().map(|s| s.leechers),
                    }));
                }
            }
            _ = report_tick.tick() => {
                let now = Instant::now();
                if trial && now.duration_since(health.0) >= Duration::from_secs(5) {
                    let next = (now, proc_cpu_ticks(), socket_snapshot());
                    crawler.set_recovery_budget(recovery_healthy(&health, &next, self_rss_mib()));
                    health = next;
                }
                if now.duration_since(last_report_at) >= Duration::from_secs(report_interval) {
                    let dt = now.duration_since(last_report_at).as_secs_f64().max(1e-9);
                    let d_t = total_torrents - last_report_torrents;
                    let d_f = total_files - last_report_files;
                    let d_m = total_meta_bytes - last_report_meta;
                    let current_observability = crawler.bench_observation_snapshot();
                    let observability = current_observability.window(
                        last_report_at.duration_since(started).as_secs_f64(),
                        now.duration_since(started).as_secs_f64(),
                        &previous_observability, ktable.node_count(), ktable.hash_count());
                    let sample = serde_json::json!({
                        "elapsed_s": now.duration_since(started).as_secs_f64(),
                        "interval_torrents": d_t,
                        "interval_torrents_per_sec": d_t as f64 / dt,
                        "interval_files": d_f,
                        "interval_meta_bytes": d_m,
                        "interval_meta_bytes_per_sec": d_m as f64 / dt,
                        "total_torrents": total_torrents,
                        "rss_mib": self_rss_mib(),
                        "ktable_nodes": ktable.node_count(),
                        "ktable_hashes": ktable.hash_count(),
                        "observability_window": observability,
                        "ktable_diag": ktable.diag_stats(),
                        "responder_stats": responder.stats(),
                        "crawl_stats": &current_observability.counters,
                        "udp_server_stats": server.udp_stats(),
                        "socket_stats": socket_snapshot(),
                    });
                    if let Some(writer) = windows_writer.as_mut() {
                        let cpu_now = proc_cpu_ticks();
                        let net_now = net_totals();
                        let mem = self_mem();
                        let mut record = sample;
                        record["record_type"] = serde_json::json!("window");
                        record["listen_v4"] = serde_json::json!(listen_v4);
                        record["listen_v6"] = serde_json::json!(listen_v6);
                        record["unique_torrents"] = serde_json::json!(unique_hashes.len());
                        record["peak_rss_mib"] = serde_json::json!(mem.peak_rss_mib);
                        record["cpu_percent_approx"] = serde_json::json!(
                            cpu_now.zip(last_cpu_ticks).and_then(|(new, old)| new.checked_sub(old)).map(|ticks| ticks as f64 / dt)
                        );
                        let (rx_bytes, tx_bytes) = net_delta(net_now, last_net);
                        record["network_host_rx_bytes"] = serde_json::json!(rx_bytes);
                        record["network_host_tx_bytes"] = serde_json::json!(tx_bytes);
                        if let Err(err) = write_window_record(writer, &record) {
                            stream_error = Some(err);
                            break "jsonl_error";
                        }
                        last_cpu_ticks = cpu_now;
                        last_net = net_now;
                    } else if args.json {
                        observability_windows.push(serde_json::to_value(&observability).unwrap_or(serde_json::Value::Null));
                        samples.push(sample);
                    }
                    if !args.json {
                        println!(
                            "t={:>6.1}s +torrents={:<6} rate={:>8.2}/s meta={:>10.1} KiB/s rss={:.1} MiB",
                            now.duration_since(started).as_secs_f64(),
                            d_t,
                            d_t as f64 / dt,
                            d_m as f64 / 1024.0 / dt,
                            self_rss_mib()
                        );
                    }
                    previous_observability = current_observability;
                    last_report_at = now;
                    last_report_torrents = total_torrents;
                    last_report_files = total_files;
                    last_report_meta = total_meta_bytes;
                }
            }
        }
    };
    let elapsed = started.elapsed().as_secs_f64().max(1e-9);
    let final_observation = crawler.bench_observation_snapshot();
    let final_crawler_state = crawler.state().as_str();
    let cpu_end_observed = proc_cpu_ticks();
    let cpu_delta = cpu_end_observed
        .unwrap_or(cpu_start)
        .saturating_sub(cpu_start);
    let cpu_pct = cpu_delta as f64 / 100.0 / elapsed * 100.0;
    let net_end_observed = net_totals();
    let (net_rx_end, net_tx_end) = net_end_observed.unwrap_or_default();
    let net_rx = net_rx_end.saturating_sub(net_rx_start);
    let net_tx = net_tx_end.saturating_sub(net_tx_start);
    let mem = self_mem();
    let crawl_stats = &final_observation.counters;
    let ktable_nodes = ktable.node_count();
    let ktable_hashes = ktable.hash_count();
    let observability_final_window = final_observation.window(
        last_report_at.duration_since(started).as_secs_f64(),
        elapsed, &previous_observability, ktable_nodes, ktable_hashes,
    );
    let ktable_diag = ktable.diag_stats();
    let responder_stats = responder.stats();
    let udp_server_stats = server.udp_stats();
    let socket_stats_end = socket_snapshot();
    let udp_rcvbuf_errors_end = socket_stats_end
        .get("udp_rcvbuf_errors")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let udp_rcvbuf_errors_delta = udp_rcvbuf_errors_end.saturating_sub(udp_rcvbuf_errors_start);
    let torrents_per_sec = total_torrents as f64 / elapsed;
    let meta_bytes_per_sec = total_meta_bytes as f64 / elapsed;
    let content_bytes_per_sec = total_content_bytes as f64 / elapsed;
    crawler.stop();
    shutdown.cancel();
    for handle in handles {
        handle.abort();
    }

    if let Some(err) = stream_error {
        return Err(err);
    }
    if let Some(writer) = windows_writer.as_mut() {
        let tail_duration = (elapsed - last_report_at.duration_since(started).as_secs_f64()).max(0.0);
        let (tail_rx, tail_tx) = net_delta(net_end_observed, last_net);
        let (total_rx, total_tx) = net_delta(net_end_observed, net_start_observed);
        write_window_record(writer, &serde_json::json!({
            "record_type": "final",
            "stop_reason": stop_reason,
            "elapsed_s": elapsed,
            "tail_duration_secs": tail_duration,
            "snapshot_phase": "before_shutdown_cancel",
            "crawler_state": final_crawler_state,
            "listen_v4": listen_v4,
            "listen_v6": listen_v6,
            "interval_torrents": total_torrents - last_report_torrents,
            "interval_torrents_per_sec": (tail_duration > 0.0).then(|| (total_torrents - last_report_torrents) as f64 / tail_duration),
            "interval_files": total_files - last_report_files,
            "interval_meta_bytes": total_meta_bytes - last_report_meta,
            "total_torrents": total_torrents,
            "unique_torrents": unique_hashes.len(),
            "total_files": total_files,
            "total_metadata_bytes": total_meta_bytes,
            "total_content_bytes": total_content_bytes,
            "torrents_per_sec": torrents_per_sec,
            "crawl_stats": crawl_stats,
            "observability_window": observability_final_window,
            "ktable_nodes": ktable_nodes,
            "ktable_hashes": ktable_hashes,
            "ktable_diag": ktable_diag,
            "responder_stats": responder_stats,
            "udp_server_stats": udp_server_stats,
            "udp_buffer_diag": udp_buffer_diag,
            "socket_stats": socket_stats_end,
            "udp_rcvbuf_errors_delta": udp_rcvbuf_errors_delta,
            "network_host_rx_bytes_total": total_rx,
            "network_host_tx_bytes_total": total_tx,
            "network_host_rx_bytes": tail_rx,
            "network_host_tx_bytes": tail_tx,
            "cpu_percent_approx_total": cpu_end_observed.zip(cpu_start_observed)
                .and_then(|(new, old)| new.checked_sub(old)).map(|ticks| ticks as f64 / elapsed),
            "cpu_percent_approx": cpu_end_observed.zip(last_cpu_ticks)
                .and_then(|(new, old)| new.checked_sub(old))
                .filter(|_| tail_duration > 0.0).map(|ticks| ticks as f64 / tail_duration),
            "rss_mib": mem.rss_mib,
            "peak_rss_mib": mem.peak_rss_mib
        }))?;
        if stop_reason == "signal_error" {
            return Err("windows JSONL signal handler failed".into());
        }
    }

    if args.json {
        let mut value = serde_json::json!({
            "mode": "crawl",
            "version": env!("CARGO_PKG_VERSION"),
            "duration_secs": duration_secs,
            "actual_duration_secs": elapsed,
            "scaling_factor": args.scaling_factor,
            "listen": args.listen.to_string(),
            "listen_v6": listen_v6,
            "allow_ipv6": args.allow_ipv6,
            "get_peers_timeout_ms": get_peers_timeout_ms,
            "torrents": total_torrents,
            "unique_torrents": unique_hashes.len(),
            "duplicate_torrents": total_torrents.saturating_sub(unique_hashes.len() as u64),
            "torrents_per_sec": torrents_per_sec,
            "unique_torrents_per_sec": unique_hashes.len() as f64 / elapsed,
            "files": total_files,
            "contained_files_per_sec": total_files as f64 / elapsed,
            "metadata_bytes": total_meta_bytes,
            "metadata_bytes_per_sec": meta_bytes_per_sec,
            "content_bytes": total_content_bytes,
            "content_bytes_per_sec": content_bytes_per_sec,
            "real_sample_torrents": real_samples,
            "crawl_stats": &crawl_stats,
            "ktable_nodes_end": ktable_nodes,
            "ktable_hashes_end": ktable_hashes,
            "ktable_diag_end": ktable_diag,
            "responder_stats": responder_stats,
            "udp_buffer_diag": udp_buffer_diag,
            "udp_server_stats": udp_server_stats,
            "socket_stats_start": socket_stats_start,
            "socket_stats_end": socket_stats_end,
            "udp_rcvbuf_errors_delta": udp_rcvbuf_errors_delta,
            "network_host_rx_bytes": net_rx,
            "network_host_rx_bytes_per_sec": net_rx as f64 / elapsed,
            "network_host_tx_bytes": net_tx,
            "network_host_tx_bytes_per_sec": net_tx as f64 / elapsed,
            "cpu_percent_approx": cpu_pct,
            "rss_mib": mem.rss_mib,
            "peak_rss_mib": mem.peak_rss_mib,
            "samples": samples,
            "observability_windows": observability_windows,
            "observability_final_window": observability_final_window,
        });
        value["observe_recovery"] = (args.observe_recovery || trial).into();
        value["recovery_trial"] = trial.into();
        value["early_recovery_trial"] = args.early_recovery_trial.into();
        value["scheduled_recovery_trial"] = args.scheduled_recovery_trial.into();
        value["peer_merge_trial"] = args.peer_merge_trial.into();
        value["adaptive_peer_trial"] = args.adaptive_peer_trial.into();
        if let Some(experiment) = switchback {
            value["family_switchback"] = serde_json::json!(experiment.snapshot());
        }
        if let Some(path) = &args.windows_jsonl {
            value["windows_jsonl"] = serde_json::json!(path.display().to_string());
            value["stop_reason"] = serde_json::json!(stop_reason);
            value["window_storage"] = serde_json::json!("jsonl_only");
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Crawl benchmark: duration={:.1}s scaling={} torrents={} ({:.2}/s) meta={:.1} KiB/s ({:.2} MiB/s) host_net_rx={:.2} MiB/s tx={:.2} MiB/s cpu~{:.1}% rss={:.1} MiB peak={:.1} MiB",
            elapsed,
            args.scaling_factor,
            total_torrents,
            torrents_per_sec,
            meta_bytes_per_sec / 1024.0,
            meta_bytes_per_sec / 1048576.0,
            net_rx as f64 / elapsed / 1048576.0,
            net_tx as f64 / elapsed / 1048576.0,
            cpu_pct,
            mem.rss_mib,
            mem.peak_rss_mib
        );
    }
    Ok(())
}

struct Endpoint {
    name: &'static str,
    method: &'static str,
    path: String,
    body: Option<String>,
}

struct ReqOutcome {
    ok: bool,
    status: Option<u16>,
    bytes: usize,
    latency_ms: f64,
    error: Option<String>,
}

async fn send_one(
    client: &Client,
    endpoint: &Endpoint,
    url: &str,
    token: Option<&str>,
) -> ReqOutcome {
    let start = Instant::now();
    let mut req = match endpoint.method {
        "POST" => client.post(url).header("content-type", "application/json"),
        _ => client.get(url),
    };
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
        req = req.header("cookie", format!("session={token}"));
    }
    if let Some(body) = &endpoint.body {
        req = req.body(body.clone());
    }
    match req.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let bytes = resp.bytes().await.map(|b| b.len()).unwrap_or(0);
            let latency_ms = start.elapsed().as_secs_f64() * 1000.0;
            ReqOutcome {
                ok: (200..300).contains(&status),
                status: Some(status),
                bytes,
                latency_ms,
                error: if (200..300).contains(&status) {
                    None
                } else {
                    Some(format!("HTTP {status}"))
                },
            }
        }
        Err(err) => ReqOutcome {
            ok: false,
            status: None,
            bytes: 0,
            latency_ms: start.elapsed().as_secs_f64() * 1000.0,
            error: Some(err.to_string()),
        },
    }
}

async fn run_api(args: ApiArgs) -> Result<(), String> {
    let requests = args.requests.max(1);
    let concurrency = args.concurrency.max(1).min(requests);
    let timeout = Duration::from_millis(args.timeout_ms.max(1));
    let client = Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let client = Arc::new(client);
    let base = args.url.trim_end_matches('/').to_string();
    let token = args.token.clone();
    let endpoints = vec![
        Endpoint {
            name: "GET /status",
            method: "GET",
            path: "/status".to_string(),
            body: None,
        },
        Endpoint {
            name: "GET /healthz",
            method: "GET",
            path: "/healthz".to_string(),
            body: None,
        },
        Endpoint {
            name: "GET /metrics",
            method: "GET",
            path: "/metrics".to_string(),
            body: None,
        },
        Endpoint {
            name: "GET /api/v1/crawler/stats",
            method: "GET",
            path: "/api/v1/crawler/stats".to_string(),
            body: None,
        },
        Endpoint {
            name: "GET /api/v1/torrents",
            method: "GET",
            path: format!("/api/v1/torrents?limit={}", args.search_limit),
            body: None,
        },
    ];

    let pid = args.pid;
    let stop_monitor = Arc::new(AtomicBool::new(false));
    let monitor = pid.map(|pid| {
        let stop = Arc::clone(&stop_monitor);
        tokio::spawn(async move {
            let path = format!("/proc/{pid}/status");
            let start = read_status_file(&path);
            let mut peak = start.as_ref().map(|m| m.rss_mib).unwrap_or(0.0);
            while !stop.load(Ordering::Relaxed) {
                if let Some(m) = read_status_file(&path) {
                    peak = peak.max(m.rss_mib);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let end = read_status_file(&path);
            (
                start.map(|m| m.rss_mib),
                peak,
                end.map(|m| (m.rss_mib, m.peak_rss_mib)),
            )
        })
    });

    let started = Instant::now();
    let mut stats = Vec::new();
    for endpoint in &endpoints {
        let url = format!("{}{}", base, endpoint.path);
        for _ in 0..args.warmup {
            let _ = send_one(&client, endpoint, &url, token.as_deref()).await;
        }
        let counter = Arc::new(AtomicUsize::new(0));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ReqOutcome>();
        let endpoint_start = Instant::now();
        let mut handles = Vec::new();
        for _ in 0..concurrency {
            let client = Arc::clone(&client);
            let counter = Arc::clone(&counter);
            let tx = tx.clone();
            let url = url.clone();
            let token = token.clone();
            let method = endpoint.method;
            let path = endpoint.path.clone();
            let body = endpoint.body.clone();
            let name = endpoint.name;
            handles.push(tokio::spawn(async move {
                let ep = Endpoint {
                    name,
                    method,
                    path,
                    body,
                };
                loop {
                    let idx = counter.fetch_add(1, Ordering::Relaxed);
                    if idx >= requests {
                        break;
                    }
                    let out = send_one(&client, &ep, &url, token.as_deref()).await;
                    if tx.send(out).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(tx);
        let mut outcomes = Vec::with_capacity(requests);
        while let Some(outcome) = rx.recv().await {
            outcomes.push(outcome);
        }
        for handle in handles {
            let _ = handle.await;
        }
        let elapsed = endpoint_start.elapsed().as_secs_f64().max(1e-9);
        let mut latencies: Vec<f64> = outcomes.iter().map(|o| o.latency_ms).collect();
        latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let total = outcomes.len();
        let ok = outcomes.iter().filter(|o| o.ok).count();
        let avg_ms = if total == 0 {
            0.0
        } else {
            latencies.iter().sum::<f64>() / total as f64
        };
        let avg_bytes = if total == 0 {
            0.0
        } else {
            outcomes.iter().map(|o| o.bytes).sum::<usize>() as f64 / total as f64
        };
        let mut status_counts = BTreeMap::new();
        let mut error_samples = Vec::new();
        for outcome in &outcomes {
            let key = outcome
                .status
                .map(|s| s.to_string())
                .unwrap_or_else(|| "network_error".to_string());
            *status_counts.entry(key).or_insert(0) += 1;
            if let Some(err) = &outcome.error {
                if error_samples.len() < 5 && !error_samples.contains(err) {
                    error_samples.push(err.clone());
                }
            }
        }
        stats.push(ApiStats {
            name: endpoint.name.to_string(),
            method: endpoint.method.to_string(),
            path: endpoint.path.clone(),
            total,
            ok,
            errors: total - ok,
            status_counts,
            rps: total as f64 / elapsed,
            avg_ms,
            p50_ms: percentile(&latencies, 0.50),
            p95_ms: percentile(&latencies, 0.95),
            p99_ms: percentile(&latencies, 0.99),
            max_ms: *latencies.last().unwrap_or(&0.0),
            avg_bytes,
            error_samples,
        });
    }
    let total_elapsed = started.elapsed().as_secs_f64();
    stop_monitor.store(true, Ordering::Relaxed);
    let mem = match monitor {
        Some(handle) => handle.await.ok(),
        None => None,
    };

    if args.json {
        let value = serde_json::json!({
            "mode": "api",
            "version": env!("CARGO_PKG_VERSION"),
            "target": base,
            "requests_per_endpoint": requests,
            "concurrency": concurrency,
            "warmup": args.warmup,
            "wall_seconds": total_elapsed,
            "endpoints": stats,
            "memory": mem.as_ref().map(|(start, peak, end)| serde_json::json!({
                "pid": pid,
                "start_rss_mib": start,
                "peak_sampled_rss_mib": peak,
                "end_rss_mib": end.map(|e| e.0),
                "end_vmhwm_mib": end.map(|e| e.1),
            })),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "API Benchmark target={} requests/endpoint={} concurrency={} warmup={} (no frontend assets fetched)",
            base, requests, concurrency, args.warmup
        );
        println!(
            "{:<24} {:>8} {:>10} {:>9} {:>9} {:>9} {:>9} {:>9}",
            "endpoint", "ok/total", "rps", "avg(ms)", "p50", "p95", "p99", "max"
        );
        for s in &stats {
            println!(
                "{:<24} {:>4}/{:<3} {:>10.1} {:>9.3} {:>9.3} {:>9.3} {:>9.3} {:>9.3}",
                s.name, s.ok, s.total, s.rps, s.avg_ms, s.p50_ms, s.p95_ms, s.p99_ms, s.max_ms
            );
            if !s.error_samples.is_empty() {
                println!("  errors: {}", s.error_samples.join("; "));
            }
        }
        println!("Total wall time: {:.3}s", total_elapsed);
        if let Some((start, peak, end)) = mem {
            println!(
                "Target PID {}: RSS start={:?} MiB, peak(sampled)={:.2} MiB, end={:?} MiB, VmHWM={:?} MiB",
                pid.unwrap_or(0),
                start.map(|v| format!("{:.2}", v)).unwrap_or_else(|| "n/a".to_string()),
                peak,
                end.map(|e| format!("{:.2}", e.0)).unwrap_or_else(|| "n/a".to_string()),
                end.map(|e| format!("{:.2}", e.1)).unwrap_or_else(|| "n/a".to_string()),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod windows_jsonl_tests {
    use super::*;
    use std::io::{self, Cursor};

    #[test]
    fn family_switchback_is_exclusive_and_dual_stack() {
        let base = ["bench", "crawl", "--family-switchback", "--json"];
        assert!(Cli::try_parse_from(base).is_err());
        let args = [base.as_slice(), &["--allow-ipv6"]].concat();
        assert!(Cli::try_parse_from(&args).is_ok());
        for flag in ["--no-bandit", "--adaptive-peer-trial", "--peer-merge-trial", "--legacy-ktable-mode"] {
            assert!(Cli::try_parse_from(args.iter().copied().chain([flag])).is_err());
        }
    }

    #[test]
    fn adaptive_trial_is_opt_in_and_exclusive() {
        let flag = "--adaptive-peer-trial";
        let cli = Cli::try_parse_from(["bench", "crawl"]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if !a.adaptive_peer_trial));
        let cli = Cli::try_parse_from(["bench", "crawl", flag]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if a.adaptive_peer_trial));
        for other in ["--peer-merge-trial", "--recovery-trial", "--early-recovery-trial", "--scheduled-recovery-trial"] {
            let e = Cli::try_parse_from(["bench", "crawl", flag, other]).err().unwrap();
            assert_eq!(e.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
    }

    #[test]
    fn merge_trial_preserves_baseline_and_excludes_other_interventions() {
        let flag = "--peer-merge-trial";
        let cli = Cli::try_parse_from(["bench", "crawl"]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if !a.peer_merge_trial));
        for other in ["--recovery-trial", "--early-recovery-trial", "--scheduled-recovery-trial"] {
            let e = Cli::try_parse_from(["bench", "crawl", flag, other]).err().unwrap();
            assert_eq!(e.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
    }

    #[test]
    fn scheduled_trial_is_an_independent_opt_in() {
        let flag = "--scheduled-recovery-trial";
        let cli = Cli::try_parse_from(["bench", "crawl", flag]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if a.scheduled_recovery_trial));
        for other in ["--early-recovery-trial", "--recovery-trial"] {
            let err = Cli::try_parse_from(["bench", "crawl", flag, other]).err().unwrap();
            assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
    }

    #[test]
    fn early_and_late_trials_are_distinct_opt_ins() {
        let cli = Cli::try_parse_from(["bench", "crawl"]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if !a.early_recovery_trial && !a.recovery_trial));
        let cli = Cli::try_parse_from(["bench", "crawl", "--early-recovery-trial"]).unwrap();
        assert!(matches!(cli.command, Command::Crawl(a) if a.early_recovery_trial && !a.recovery_trial));
        let err = Cli::try_parse_from(["bench", "crawl", "--early-recovery-trial", "--recovery-trial"])
            .err().unwrap();
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn trial_budget_fails_closed_on_pressure_or_missing_data() {
        let at = Instant::now();
        let sample = |secs,ticks,errors| (at + Duration::from_secs(secs), ticks, serde_json::json!({
            "udp_in_datagrams": secs * 2000, "udp_rcvbuf_errors": errors
        }));
        let a = sample(0, Some(0), 0);
        let b = sample(5, Some(200), 0);
        assert!(recovery_healthy(&a,&b,420.0));
        assert!(!recovery_healthy(&a,&b,465.0));
        assert!(!recovery_healthy(&a,&sample(5,None,0),420.0));
        assert!(!recovery_healthy(&a,&sample(5,Some(375),0),420.0));
        assert!(!recovery_healthy(&a,&sample(5,Some(200),50),420.0));
    }

    #[test]
    fn complete_lines_survive_missing_final_and_partial_record() {
        let mut writer = Cursor::new(Vec::new());
        let header = serde_json::json!({"record_type": "header", "schema": "dhtrawl.crawl.windows.v1"});
        let window = serde_json::json!({
            "record_type": "window", "elapsed_s": 30,
            "crawl_stats": {"sample_ok": 1},
            "observability_window": {"window_start": 0, "window_end": 30}
        });
        let final_window = serde_json::json!({
            "record_type": "final", "stop_reason": "sigint", "elapsed_s": 35,
            "crawl_stats": {"sample_ok": 2},
            "observability_window": {"window_start": 30, "window_end": 35}
        });
        write_window_record(&mut writer, &header).unwrap();
        write_window_record(&mut writer, &window).unwrap();
        let complete_prefix = writer.get_ref().clone();
        writer.write_all(b"{\"record_type\":\"final\"").unwrap();
        let complete = |bytes: &[u8]| {
            bytes.split_inclusive(|&byte| byte == b'\n')
                .filter(|line| line.ends_with(b"\n"))
                .map(|line| serde_json::from_slice::<serde_json::Value>(line).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(complete(writer.get_ref()), vec![header.clone(), window.clone()]);
        let mut writer = Cursor::new(complete_prefix);
        writer.set_position(writer.get_ref().len() as u64);
        write_window_record(&mut writer, &final_window).unwrap();
        assert_eq!(complete(writer.get_ref()), vec![header, window, final_window]);
    }

    #[test]
    fn final_can_follow_header_without_periodic_windows() {
        let mut writer = Cursor::new(Vec::new());
        write_window_record(&mut writer, &serde_json::json!({"record_type": "header"})).unwrap();
        write_window_record(&mut writer, &serde_json::json!({
            "record_type": "final", "stop_reason": "duration_elapsed", "elapsed_s": 1,
            "observability_window": {"window_start": 0, "window_end": 1}
        })).unwrap();
        let records: Vec<_> = writer.get_ref().split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<serde_json::Value>(line).unwrap()).collect();
        assert_eq!(records.len(), 2);
        assert_eq!(records[1]["observability_window"]["window_start"], 0);
    }

    #[test]
    fn flush_and_write_failures_are_returned() {
        struct BrokenWriter { fail_write: bool }
        impl Write for BrokenWriter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.fail_write {
                    Err(io::Error::other("write failed"))
                } else {
                    Ok(bytes.len())
                }
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::other("flush failed"))
            }
        }
        for fail_write in [true, false] {
            let error = write_window_record(&mut BrokenWriter { fail_write }, &serde_json::json!({})).unwrap_err();
            assert!(error.contains(if fail_write { "write failed" } else { "flush failed" }));
        }
    }
}
