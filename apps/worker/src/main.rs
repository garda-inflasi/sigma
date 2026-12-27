//! Background worker & CLI (`serve`, `list`, `run <job>`, `verifikasi-arsip`).

use std::sync::Arc;

use clap::{Parser, Subcommand};
use postgres_primary::{PgConfig, PgWorkerOps, connect_pool};
use redis_adapter::RedisAdapter;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use worker::{
    JOB_REGISTRY, WorkerState, execute_job_once, find_job, ops_router_with_state, spawn_scheduler,
};

#[derive(Debug, Parser)]
#[command(name = "worker", version, about = "Garda Inflasi Rust background worker")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run scheduler loop & internal ops server (`:9092`).
    Serve {
        #[arg(long, default_value = "0.0.0.0:9092")]
        ops_addr: String,
    },
    /// Print registered jobs and effective default intervals.
    List,
    /// Run one advisory-locked iteration of a named job.
    Run { job: String },
    /// Offline verification hook for archived `garda-audit-v1` manifests.
    VerifikasiArsip { manifest_path: String },
    /// Probe local worker ops endpoint (`/healthz`) for Docker/Kubernetes HEALTHCHECK.
    Healthcheck {
        #[arg(long, default_value = "127.0.0.1:9092")]
        addr: String,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().json().init();
    let cli = Cli::parse();

    match cli.command.unwrap_or(Commands::Serve {
        ops_addr: "0.0.0.0:9092".into(),
    }) {
        Commands::List => {
            println!("{}", serde_json::to_string_pretty(JOB_REGISTRY)?);
        }
        Commands::Run { job } => {
            let spec = find_job(&job).ok_or_else(|| format!("job tidak dikenal: {job}"))?;
            let db_url = std::env::var("DATABASE_URL")
                .map_err(|_| "DATABASE_URL wajib diisi untuk worker run")?;
            let pool = connect_pool(&PgConfig::new(db_url)).await?;
            let ops = PgWorkerOps::new(pool);
            let redis = match std::env::var("REDIS_URL") {
                Ok(u) if !u.trim().is_empty() => RedisAdapter::connect(&u).await.ok(),
                _ => None,
            };
            let result = execute_job_once(&ops, redis.as_ref(), spec.name, true).await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Commands::Healthcheck { addr } => {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(&addr).await?;
            stream
                .write_all(
                    format!("GET /healthz HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .await?;
            let mut resp = Vec::new();
            stream.read_to_end(&mut resp).await?;
            let text = String::from_utf8_lossy(&resp);
            if text.starts_with("HTTP/1.1 200") || text.starts_with("HTTP/1.0 200") {
                return Ok(());
            }
            return Err(format!("worker healthcheck gagal: {}", text.lines().next().unwrap_or("")).into());
        }
        Commands::VerifikasiArsip { manifest_path } => {
            let raw = std::fs::read_to_string(&manifest_path)?;
            let parsed: serde_json::Value = serde_json::from_str(&raw)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "manifest": manifest_path,
                    "format": parsed.get("format").unwrap_or(&serde_json::json!("garda-audit-v1")),
                    "status": "parsed_ok",
                }))?
            );
        }
        Commands::Serve { ops_addr } => {
            worker::push::jam_tenang_env()?;
            worker::foto::periksa_awal()?;
            let pg_ops = match std::env::var("DATABASE_URL") {
                Ok(url) if !url.trim().is_empty() => {
                    let pool = connect_pool(&PgConfig::new(url)).await?;
                    tracing::info!("worker connected to PostgreSQL primary");
                    Some(Arc::new(PgWorkerOps::new(pool)))
                }
                _ => {
                    tracing::warn!("DATABASE_URL not set; worker running without live scheduler");
                    None
                }
            };
            let redis = match std::env::var("REDIS_URL") {
                Ok(url) if !url.trim().is_empty() => match RedisAdapter::connect_atau_menunggu(&url).await {
                    Ok(r) => {
                        tracing::info!(keadaan = ?r.keadaan(), "worker Redis adapter ready");
                        Some(Arc::new(r))
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "worker Redis unavailable; running degraded");
                        None
                    }
                },
                _ => None,
            };

            let state = WorkerState::new(pg_ops.is_some(), redis.is_some());
            let cancel = CancellationToken::new();
            let handles = if let Some(ref ops) = pg_ops {
                spawn_scheduler(Arc::clone(ops), redis.clone(), state.clone(), cancel.clone())
            } else {
                vec![]
            };

            tracing::info!(
                ops_addr = %ops_addr,
                jobs = JOB_REGISTRY.len(),
                pg_connected = pg_ops.is_some(),
                redis_connected = redis.is_some(),
                "starting garda-inflasi worker"
            );
            let listener = TcpListener::bind(&ops_addr).await?;
            tokio::select! {
                res = axum::serve(listener, ops_router_with_state(state)) => { res?; }
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!("worker shutting down gracefully");
                }
            }
            cancel.cancel();
            for h in handles {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), h).await;
            }
        }
    }
    Ok(())
}
