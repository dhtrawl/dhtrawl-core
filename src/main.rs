use clap::{Args, Parser, Subcommand};
use dhtrawl::blocking::BlockingManager;
use dhtrawl::database::persist::persist_discovered_torrents;
use dhtrawl::database::{Database, DatabaseConfig};
use dhtrawl::dhtcrawler::{Crawler, CrawlerConfig, DiscoveredTorrent};
use dhtrawl::httpserver::{serve as serve_http, CrawlerRuntime, HttpConfig};
use dhtrawl::protocol::dht::ktable::KTable;
use dhtrawl::protocol::dht::responder::Responder;
use dhtrawl::protocol::dht::server::{DhtServer, ServerConfig};
use dhtrawl::protocol::id::Id;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

type AppResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
const PROCESS_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Parser)]
#[command(
    name = "dhtrawl",
    version,
    about = "High-performance Rust DHT crawler and raw data core"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    Version,
    /// Run the DHT UDP responder
    Dht {
        #[arg(long, default_value = "0.0.0.0:3334")]
        listen: SocketAddr,
        #[arg(long, default_value_t = 64)]
        workers: usize,
        #[arg(long, default_value_t = 1024)]
        queue_size: usize,
    },
    /// Run the DHT crawler and persist discovered torrents to PostgreSQL
    Crawl(CrawlArgs),
    /// Worker commands (drop-in compatible entrypoint)
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
    /// Container healthcheck against the local HTTP server
    Healthcheck {
        #[arg(long, default_value = "127.0.0.1:3333")]
        addr: SocketAddr,
    },
}

#[derive(Args, Clone)]
struct CrawlArgs {
    #[arg(
        long,
        env = "DATABASE_URL",
        default_value = "postgres://bitmagnet:bitmagnet@localhost:5432/bitmagnet?sslmode=disable"
    )]
    database_url: String,
    #[arg(long, default_value = "0.0.0.0:3334")]
    listen: SocketAddr,
    #[arg(long, value_delimiter = ',')]
    bootstrap: Vec<String>,
    #[arg(long, default_value_t = 10)]
    scaling_factor: usize,
    #[arg(long)]
    allow_ipv6: bool,
    #[arg(long, default_value_t = false)]
    save_pieces: bool,
    #[arg(long, default_value_t = 100)]
    save_files_threshold: usize,
}

#[derive(Subcommand)]
enum WorkerCommand {
    Run(WorkerRunArgs),
    List,
}

#[derive(Args, Clone)]
struct WorkerRunArgs {
    #[arg(long, value_delimiter = ',', default_value = "http_server,dht_crawler")]
    keys: Vec<String>,
    #[arg(long)]
    all: bool,
    #[arg(
        long,
        env = "DATABASE_URL",
        default_value = "postgres://bitmagnet:bitmagnet@localhost:5432/bitmagnet?sslmode=disable"
    )]
    database_url: String,
    #[arg(long, default_value = ":3333")]
    http_listen: String,
    #[arg(long, default_value = "")]
    base_path: String,
    #[arg(long, env = "API_TOKEN")]
    api_token: Option<String>,
    #[arg(long, default_value = "0.0.0.0:3334")]
    dht_listen: SocketAddr,
    #[arg(long, value_delimiter = ',')]
    bootstrap: Vec<String>,
    #[arg(long, default_value_t = 10)]
    scaling_factor: usize,
    #[arg(long)]
    allow_ipv6: bool,
    #[arg(long, default_value_t = false)]
    save_pieces: bool,
    #[arg(long, default_value_t = 100)]
    save_files_threshold: usize,
    /// Bind the crawler but wait for HTTP resume before doing network work.
    #[arg(long, env = "DHTRAWL_START_PAUSED", default_value_t = false)]
    start_paused: bool,
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("create Tokio runtime");
    runtime.block_on(run());
    // A cancelled lookup_host can leave a blocking system DNS lookup behind.
    runtime.shutdown_timeout(Duration::from_secs(2));
}

async fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "dhtrawl=info".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Some(Command::Version) => {
            println!("dhtrawl {}", env!("CARGO_PKG_VERSION"));
        }
        Some(Command::Dht {
            listen,
            workers,
            queue_size,
        }) => {
            let node_id = Id::random_with_client_suffix();
            let ktable = Arc::new(KTable::new(node_id));
            let responder = Arc::new(Responder::new(node_id, ktable));
            let config = ServerConfig {
                addr: listen,
                query_workers: workers,
                query_queue_size: queue_size,
                ..Default::default()
            };
            match DhtServer::bind(&config, responder).await {
                Ok(server) => {
                    if let Err(err) = server.run_until_signal().await {
                        eprintln!("dht server failed: {err}");
                        std::process::exit(1);
                    }
                }
                Err(err) => {
                    eprintln!("dht server bind failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        Some(Command::Crawl(args)) => {
            if let Err(err) = run_crawl(args).await {
                eprintln!("crawl failed: {err}");
                std::process::exit(1);
            }
        }
        Some(Command::Healthcheck { addr }) => match run_healthcheck(addr) {
            Ok(()) => {}
            Err(err) => {
                eprintln!("healthcheck failed: {err}");
                std::process::exit(1);
            }
        },
        Some(Command::Worker { command }) => match command {
            WorkerCommand::List => {
                println!("http_server");
                println!("dht_crawler");
            }
            WorkerCommand::Run(args) => {
                if let Err(err) = run_worker(args).await {
                    eprintln!("worker failed: {err}");
                    std::process::exit(1);
                }
            }
        },
        None => {
            eprintln!("dhtrawl: use --help for available commands");
        }
    }
}

fn crawler_config(
    listen: SocketAddr,
    bootstrap: Vec<String>,
    scaling_factor: usize,
    allow_ipv6: bool,
    save_pieces: bool,
    save_files_threshold: usize,
    start_paused: bool,
) -> CrawlerConfig {
    let mut config = CrawlerConfig::default();
    config.scaling_factor = scaling_factor.max(1);
    config.allow_ipv6 = allow_ipv6;
    config.save_pieces = save_pieces;
    config.save_files_threshold = save_files_threshold;
    config.start_paused = start_paused;
    config.dht_server = ServerConfig {
        addr: listen,
        ..Default::default()
    };
    if !bootstrap.is_empty() {
        config.bootstrap_nodes = bootstrap;
    }
    config
}

async fn run_crawl(args: CrawlArgs) -> AppResult<()> {
    let db = Database::connect(&DatabaseConfig {
        url: args.database_url,
        ..Default::default()
    })
    .await?;
    let applied = db.migrate().await?;
    tracing::info!(applied, "database migrations complete");
    let blocking = BlockingManager::new(db.pool().clone());
    let config = crawler_config(
        args.listen,
        args.bootstrap,
        args.scaling_factor,
        args.allow_ipv6,
        args.save_pieces,
        args.save_files_threshold,
        false,
    );
    let (crawler, rx) = Crawler::bind(config.clone()).await?;
    let shutdown = CancellationToken::new();
    let handles = crawler.start(shutdown.clone());
    tracing::info!(node_id = %crawler.node_id(), "crawler started");
    let task = finish_crawler(&crawler, handles, db.pool(), blocking, rx, &config);
    tokio::pin!(task);
    tokio::select! {
        result = &mut task => result,
        signal = shutdown_signal() => {
            shutdown.cancel();
            tokio::time::timeout(PROCESS_SHUTDOWN_TIMEOUT, task).await??;
            signal?;
            Ok(())
        }
    }
}

async fn run_worker(args: WorkerRunArgs) -> AppResult<()> {
    let enable_http = args.all || args.keys.iter().any(|k| k == "http_server");
    let enable_crawler = args.all || args.keys.iter().any(|k| k == "dht_crawler");
    if args.start_paused && enable_crawler && !enable_http {
        return Err("--start-paused requires http_server to resume the crawler".into());
    }
    let db = Database::connect(&DatabaseConfig {
        url: args.database_url,
        ..Default::default()
    })
    .await?;
    let applied = db.migrate().await?;
    tracing::info!(applied, "database migrations complete");
    let blocking = BlockingManager::new(db.pool().clone());
    let shutdown = CancellationToken::new();
    let mut crawler_task = None;
    let mut runtime: Option<CrawlerRuntime> = None;

    if enable_crawler {
        let config = crawler_config(
            args.dht_listen,
            args.bootstrap.clone(),
            args.scaling_factor,
            args.allow_ipv6,
            args.save_pieces,
            args.save_files_threshold,
            args.start_paused,
        );
        let (crawler, rx) = Crawler::bind(config.clone()).await?;
        runtime = Some(CrawlerRuntime {
            crawler: crawler.clone(),
            counters: crawler.counters(),
            ktable: crawler.ktable(),
            config: config.clone(),
        });
        let handles = crawler.start(shutdown.clone());
        let pool = db.pool().clone();
        let blocking = blocking.clone_for_task();
        tracing::info!(
            node_id = %crawler.node_id(),
            start_paused = config.start_paused,
            state = crawler.state().as_str(),
            "crawler initialized"
        );
        crawler_task = Some(tokio::spawn(async move {
            finish_crawler(&crawler, handles, &pool, blocking, rx, &config).await
        }));
    }

    let http = async {
        if !enable_http {
            return std::future::pending().await;
        }
        let config = HttpConfig {
            local_address: args.http_listen,
            base_path: args.base_path,
            api_token: args.api_token,
            runtime: runtime.clone(),
        };
        serve_http(config, db.pool().clone(), shutdown.clone()).await
    };
    tokio::pin!(http);

    let (http_finished, exit_result): (bool, AppResult<()>) = tokio::select! {
        signal = shutdown_signal() => {
            tracing::info!("shutdown requested");
            (false, signal.map_err(Into::into))
        }
        result = &mut http => (true, result.map_err(Into::into)),
    };
    shutdown.cancel();
    let cleanup = async {
        let wait_for_http = async {
            if !http_finished && enable_http {
                (&mut http).await?;
            }
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        };
        let wait_for_crawler = async {
            if let Some(task) = crawler_task {
                task.await??;
            }
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        };
        let (http_result, crawler_result) = tokio::join!(wait_for_http, wait_for_crawler);
        http_result?;
        crawler_result?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    tokio::time::timeout(PROCESS_SHUTDOWN_TIMEOUT, cleanup).await??;
    exit_result
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            _ = terminate.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

async fn finish_crawler(
    crawler: &Crawler,
    handles: Vec<JoinHandle<()>>,
    pool: &sqlx::PgPool,
    blocking: BlockingManager,
    rx: tokio::sync::mpsc::Receiver<DiscoveredTorrent>,
    config: &CrawlerConfig,
) -> AppResult<()> {
    let drain = CancellationToken::new();
    let workers = async {
        let mut result = Ok(());
        for handle in handles {
            if let Err(err) = handle.await {
                result = Err(err);
            }
        }
        drain.cancel();
        result
    };
    let persist = async {
        let result = persist_loop(
            pool.clone(),
            blocking.clone_for_task(),
            rx,
            config.save_pieces,
            config.save_files_threshold,
            drain.clone(),
        )
        .await;
        crawler.stop();
        let flushed = blocking.flush().await;
        let total = result?;
        flushed?;
        Ok::<usize, Box<dyn std::error::Error + Send + Sync>>(total)
    };
    let (workers, persisted) = tokio::join!(workers, persist);
    match workers.map_err(Into::into).and(persisted) {
        Ok(total) => {
            crawler.mark_stopped();
            tracing::info!(total_persisted = total, "crawler stopped");
            Ok(())
        }
        Err(err) => {
            crawler.mark_failed();
            tracing::error!(error = %err, "crawler shutdown failed");
            Err(err)
        }
    }
}

async fn persist_loop(
    pool: sqlx::PgPool,
    blocking: BlockingManager,
    mut rx: tokio::sync::mpsc::Receiver<DiscoveredTorrent>,
    save_pieces: bool,
    save_files_threshold: usize,
    drain: CancellationToken,
) -> AppResult<usize> {
    let mut batch = Vec::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    let mut total_persisted = 0usize;
    let mut draining = false;
    loop {
        tokio::select! {
            biased;
            _ = drain.cancelled(), if !draining => {
                rx.close();
                draining = true;
            },
            _ = ticker.tick() => {
                if !batch.is_empty() {
                    total_persisted += flush_batch(&pool, &blocking, &mut batch, save_pieces, save_files_threshold).await?;
                }
            }
            item = rx.recv() => {
                let Some(torrent) = item else { break };
                batch.push(torrent);
                if batch.len() >= 100 {
                    total_persisted += flush_batch(&pool, &blocking, &mut batch, save_pieces, save_files_threshold).await?;
                }
            }
        }
    }
    if !batch.is_empty() {
        total_persisted += flush_batch(
            &pool,
            &blocking,
            &mut batch,
            save_pieces,
            save_files_threshold,
        )
        .await?;
    }
    Ok(total_persisted)
}

async fn flush_batch(
    pool: &sqlx::PgPool,
    blocking: &BlockingManager,
    batch: &mut Vec<DiscoveredTorrent>,
    save_pieces: bool,
    save_files_threshold: usize,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    let hashes: Vec<Id> = batch.iter().map(|t| t.info_hash).collect();
    let filtered = blocking.filter(&hashes).await?;
    let allowed: std::collections::HashSet<Id> = filtered.into_iter().collect();
    let items: Vec<DiscoveredTorrent> = batch
        .drain(..)
        .filter(|t| allowed.contains(&t.info_hash))
        .collect();
    if items.is_empty() {
        return Ok(0);
    }
    Ok(persist_discovered_torrents(pool, &items, save_pieces, save_files_threshold).await?)
}

fn run_healthcheck(addr: SocketAddr) -> std::io::Result<()> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(b"GET /status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    if response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200") {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "unexpected status response: {}",
            response.lines().next().unwrap_or_default()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn start_paused_is_a_worker_option_and_requires_a_resume_path() {
        assert!(Cli::try_parse_from(["dhtrawl", "crawl", "--start-paused"]).is_err());
        let cli = Cli::try_parse_from([
            "dhtrawl", "worker", "run", "--keys", "dht_crawler", "--start-paused",
        ]).unwrap();
        let Some(Command::Worker { command: WorkerCommand::Run(args) }) = cli.command else {
            panic!("expected worker run");
        };
        assert!(args.start_paused);
        let err = run_worker(args).await.unwrap_err();
        assert!(err.to_string().contains("http_server"));
    }

    #[tokio::test]
    async fn persistence_attempts_to_flush_output_queued_before_shutdown() -> AppResult<()> {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy_with(sqlx::postgres::PgConnectOptions::new().socket("/nonexistent"));
        let blocking = BlockingManager::new(pool.clone());
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        tx.send(DiscoveredTorrent {
            info_hash: Id::random(),
            meta_info: dhtrawl::protocol::metainfo::Info::default(),
            metadata_size: 0,
            node: None,
            scrape: None,
        })
        .await
        .map_err(|_| std::io::Error::other("output receiver dropped"))?;
        let drain = CancellationToken::new();
        drain.cancel();

        // The unavailable database fails only if the queued result reaches persistence.
        let result = persist_loop(pool, blocking, rx, false, 100, drain).await;
        assert!(result.is_err());
        assert!(tx.is_closed());
        Ok(())
    }

    #[tokio::test]
    async fn http_stop_keeps_status_available_after_udp_is_released() -> AppResult<()> {
        check_http_lifecycle(false).await
    }

    #[tokio::test]
    async fn http_can_resume_an_initially_paused_worker_and_pause_it_again() -> AppResult<()> {
        check_http_lifecycle(true).await
    }

    async fn check_http_lifecycle(start_paused: bool) -> AppResult<()> {
        let config = CrawlerConfig {
            start_paused,
            bootstrap_nodes: Vec::new(),
            scaling_factor: 1,
            allow_ipv6: true,
            dht_server: ServerConfig {
                addr: "127.0.0.1:0".parse()?,
                ..Default::default()
            },
            ..Default::default()
        };
        let (crawler, rx) = Crawler::bind(config.clone()).await?;
        let udp_addr = crawler.server().local_addr()?;
        let udp_v6_addr = crawler.server().local_addr_v6();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy_with(sqlx::postgres::PgConnectOptions::new().socket("/nonexistent"));
        let blocking = BlockingManager::new(pool.clone());
        let shutdown = CancellationToken::new();
        let handles = crawler.start(shutdown.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let http_addr = listener.local_addr()?;
        drop(listener);
        let http_config = HttpConfig {
            local_address: http_addr.to_string(),
            api_token: Some("crawler-stop-test".to_string()),
            runtime: Some(CrawlerRuntime {
                crawler: crawler.clone(),
                counters: crawler.counters(),
                ktable: crawler.ktable(),
                config: config.clone(),
            }),
            ..Default::default()
        };

        let http = serve_http(http_config, pool.clone(), shutdown.clone());
        let finish = finish_crawler(&crawler, handles, &pool, blocking, rx, &config);
        let requests = async {
            let _shutdown = shutdown.clone().drop_guard();
            let client = reqwest::Client::builder().no_proxy().build()?;
            let base = format!("http://{http_addr}/api/v1/crawler");
            let status = || {
                client.get(format!("{base}/status"))
                    .bearer_auth("crawler-stop-test")
                    .send()
            };
            loop {
                if let Ok(response) = status().await {
                    let body = response.error_for_status()?.json::<serde_json::Value>().await?;
                    assert_eq!(body["state"], if start_paused { "paused" } else { "running" });
                    assert_eq!(body["started_at"].is_null(), start_paused);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let options = client.get(format!("{base}/config"))
                .bearer_auth("crawler-stop-test")
                .send().await?.error_for_status()?.json::<serde_json::Value>().await?;
            assert_eq!(options["startPaused"], start_paused);
            if start_paused {
                for (action, target) in [("resume", "running"), ("pause", "paused")] {
                    client.post(format!("{base}/{action}"))
                        .bearer_auth("crawler-stop-test")
                        .send().await?.error_for_status()?;
                    loop {
                        let body = status().await?.error_for_status()?.json::<serde_json::Value>().await?;
                        if body["state"] == target {
                            assert!(body["started_at"].is_u64());
                            assert_eq!(body["paused_at"].is_u64(), target == "paused");
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                }
            }
            let stop = || async {
                client.post(format!("{base}/stop"))
                    .bearer_auth("crawler-stop-test")
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<serde_json::Value>()
                    .await
            };
            assert_eq!(stop().await?["state"], "stopping");
            loop {
                let body = status().await?.error_for_status()?.json::<serde_json::Value>().await?;
                if body["state"] == "stopped" {
                    assert!(body["stopped_at"].is_u64());
                    break;
                }
                assert_eq!(body["state"], "stopping");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _rebound = tokio::net::UdpSocket::bind(udp_addr).await?;
            if let Some(addr) = udp_v6_addr {
                let _rebound_v6 = tokio::net::UdpSocket::bind(addr).await?;
            }
            assert_eq!(stop().await?["state"], "stopped");
            Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
        };
        let (http, finish, requests) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(http, finish, requests)
        }).await?;
        http?;
        finish?;
        requests
    }
}
