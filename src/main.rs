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
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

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
    #[arg(long)]
    plugins_dir: Option<PathBuf>,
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
}

#[tokio::main]
async fn main() {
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
) -> CrawlerConfig {
    let mut config = CrawlerConfig::default();
    config.scaling_factor = scaling_factor.max(1);
    config.allow_ipv6 = allow_ipv6;
    config.save_pieces = save_pieces;
    config.save_files_threshold = save_files_threshold;
    config.dht_server = ServerConfig {
        addr: listen,
        ..Default::default()
    };
    if !bootstrap.is_empty() {
        config.bootstrap_nodes = bootstrap;
    }
    config
}

async fn run_crawl(args: CrawlArgs) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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
    );
    let (crawler, rx) = Crawler::bind(config.clone()).await?;
    let shutdown = CancellationToken::new();
    let handles = crawler.start(shutdown.clone());
    tracing::info!(node_id = %crawler.node_id(), "crawler started");
    let total = persist_loop(
        db.pool().clone(),
        blocking,
        rx,
        config.save_pieces,
        config.save_files_threshold,
        shutdown.clone(),
    )
    .await?;
    shutdown.cancel();
    for handle in handles {
        let _ = handle.await;
    }
    crawler.mark_stopped();
    tracing::info!(total_persisted = total, "crawler stopped");
    Ok(())
}

async fn run_worker(args: WorkerRunArgs) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let db = Database::connect(&DatabaseConfig {
        url: args.database_url,
        ..Default::default()
    })
    .await?;
    let applied = db.migrate().await?;
    tracing::info!(applied, "database migrations complete");
    let blocking = BlockingManager::new(db.pool().clone());
    let shutdown = CancellationToken::new();
    let keys: Vec<String> = if args.all {
        vec!["http_server".to_string(), "dht_crawler".to_string()]
    } else {
        args.keys.clone()
    };
    let enable_http = keys.iter().any(|k| k == "http_server");
    let enable_crawler = keys.iter().any(|k| k == "dht_crawler");
    let mut handles = Vec::new();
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
        );
        let (crawler, rx) = Crawler::bind(config.clone()).await?;
        runtime = Some(CrawlerRuntime {
            crawler: crawler.clone(),
            counters: crawler.counters(),
            ktable: crawler.ktable(),
            config: config.clone(),
        });
        let crawler_handles = crawler.start(shutdown.clone());
        handles.extend(crawler_handles);
        let pool = db.pool().clone();
        let blocking_clone = blocking.clone_for_task();
        let token = shutdown.clone();
        crawler_task = Some(tokio::spawn(async move {
            persist_loop(
                pool,
                blocking_clone,
                rx,
                config.save_pieces,
                config.save_files_threshold,
                token,
            )
            .await
        }));
        tracing::info!(node_id = %crawler.node_id(), "crawler started");
    }

    if enable_http {
        let http_config = HttpConfig {
            local_address: args.http_listen,
            base_path: args.base_path,
            plugins_dir: args.plugins_dir,
            runtime: runtime.clone(),
        };
        let pool = db.pool().clone();
        let token = shutdown.clone();
        handles.push(tokio::spawn(async move {
            if let Err(err) = serve_http(http_config, pool, token).await {
                tracing::error!(error = %err, "HTTP server stopped with error");
            }
        }));
    }

    tokio::signal::ctrl_c().await?;
    tracing::info!("shutdown requested");
    shutdown.cancel();
    for handle in handles {
        let _ = handle.await;
    }
    if let Some(runtime) = &runtime {
        runtime.crawler.mark_stopped();
    }
    if let Some(task) = crawler_task {
        let _ = task.await;
    }
    let _ = blocking.flush().await;
    Ok(())
}

async fn persist_loop(
    pool: sqlx::PgPool,
    blocking: BlockingManager,
    mut rx: tokio::sync::mpsc::Receiver<DiscoveredTorrent>,
    save_pieces: bool,
    save_files_threshold: usize,
    shutdown: CancellationToken,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    let mut batch = Vec::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    let mut total_persisted = 0usize;
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            item = rx.recv() => {
                let Some(torrent) = item else { break };
                batch.push(torrent);
                if batch.len() >= 100 {
                    total_persisted += flush_batch(&pool, &blocking, &mut batch, save_pieces, save_files_threshold).await?;
                }
            }
            _ = ticker.tick() => {
                if !batch.is_empty() {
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
