//! Composition root & CLI entrypoint for Garda Inflasi Rust crawler (`serve`, `run`, `run-all`,
//! `backfill`, `healthcheck`).

use std::process::ExitCode;

use chrono::NaiveDate;
use clap::{Parser, Subcommand};
use crawler_core::domain::TriggerType;
use crawler::adapters::DEFAULT_ACTIVE_SOURCES;
use crawler::config::CrawlerConfig;
use crawler::control::{CrawlerControlState, build_control_router, default_control_executor, serve_control};
use crawler::ops::{ReadinessState, run_healthcheck, serve_ops};
use crawler::orchestrator::{CrawlOrchestrator, notify_ml_pipeline};
use crawler::scheduler::run_scheduler_loop;
use crawler::state::CrawlerState;
use crawler::storage::Zone1ParquetWriter;
use metrics_exporter_prometheus::PrometheusBuilder;
use pg_shared::{PgPoolConfig, build_pool};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(name = "crawler", version, about = "Garda Inflasi crawler service")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Jalankan scheduler harian/jam-jaman + control plane (:8091) + ops server (:9094).
    Serve,
    /// Jalankan satu sumber data secara manual (sekali jalan).
    Run {
        #[arg(long)]
        source: String,
        /// Simpan ulang sebagai FRESH walau data sumber identik dengan yang sudah tersimpan.
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Jalankan seluruh sumber aktif default (sekali jalan).
    RunAll {
        /// Skip auto-trigger `ml-worker:8092/run` (mis. saat shadow run).
        #[arg(long, default_value_t = false)]
        no_notify_ml: bool,
        /// Simpan ulang sebagai FRESH walau data sumber identik dengan yang sudah tersimpan.
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Jalankan backfill historis untuk satu sumber (`PIHPS`, `OPEN_METEO`, `BPS`, `DJPK`).
    Backfill {
        #[arg(long)]
        source: String,
        #[arg(long)]
        start: NaiveDate,
        #[arg(long)]
        end: NaiveDate,
    },
    /// Probe `/readyz` pada ops port lokal untuk Docker `HEALTHCHECK`.
    Healthcheck,
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_target(true)
        .try_init();
}

async fn init_pool(cfg: &CrawlerConfig) -> Option<sqlx::PgPool> {
    let dsn = cfg.database_url.as_ref()?;
    let pool_cfg = PgPoolConfig::new("crawler", dsn.expose(), cfg.db_max_connections);
    match build_pool(&pool_cfg).await {
        Ok(pool) => {
            tracing::info!(deploy_env = cfg.deploy_env, bucket = %cfg.s3_bucket, "PostgreSQL pool crawler aktif");
            Some(pool)
        }
        Err(e) => {
            tracing::warn!(error = %e, "PostgreSQL belum terhubung; mode degradasi tanpa metadata DB");
            None
        }
    }
}

async fn run() -> Result<(), String> {
    let cli = Cli::parse();
    let cfg = CrawlerConfig::from_env().map_err(|e| e.to_string())?;

    if matches!(cli.command, Some(Commands::Healthcheck)) {
        return run_healthcheck(cfg.ops_addr).await;
    }

    init_tracing();
    let cancel = CancellationToken::new();
    let writer = Zone1ParquetWriter::from_config(&cfg).map_err(|e| e.to_string())?;
    let pool = init_pool(&cfg).await;

    match cli.command.unwrap_or(Commands::Serve) {
        Commands::Healthcheck => run_healthcheck(cfg.ops_addr).await,
        Commands::Run { source, force } => {
            let orch = CrawlOrchestrator::new(cfg, writer, pool).with_force(force);
            let summaries = orch
                .run_sources(&[source], TriggerType::Manual, None, None, None, cancel, None)
                .await
                .map_err(|e| e.to_string())?;
            let json = serde_json::to_string_pretty(&summaries).map_err(|e| e.to_string())?;
            println!("{json}");
            Ok(())
        }
        Commands::RunAll { no_notify_ml, force } => {
            let sources: Vec<String> = DEFAULT_ACTIVE_SOURCES.iter().map(|s| (*s).to_string()).collect();
            let orch = CrawlOrchestrator::new(cfg.clone(), writer, pool).with_force(force);
            let summaries = orch
                .run_sources(&sources, TriggerType::Manual, None, None, None, cancel, None)
                .await
                .map_err(|e| e.to_string())?;
            if !no_notify_ml {
                notify_ml_pipeline(&cfg.ml_pipeline_url, &summaries).await;
            }
            let json = serde_json::to_string_pretty(&summaries).map_err(|e| e.to_string())?;
            println!("{json}");
            Ok(())
        }
        Commands::Backfill { source, start, end } => {
            let orch = CrawlOrchestrator::new(cfg, writer, pool);
            let summaries = orch
                .run_sources(
                    &[source],
                    TriggerType::Backfill,
                    None,
                    Some(start),
                    Some(end),
                    cancel,
                    None,
                )
                .await
                .map_err(|e| e.to_string())?;
            let json = serde_json::to_string_pretty(&summaries).map_err(|e| e.to_string())?;
            println!("{json}");
            Ok(())
        }
        Commands::Serve => {
            let metrics = PrometheusBuilder::new()
                .install_recorder()
                .ok();
            let readiness = ReadinessState::new();
            readiness
                .postgres_ok
                .store(pool.is_some(), std::sync::atomic::Ordering::Release);
            readiness
                .storage_ok
                .store(writer.has_backend(), std::sync::atomic::Ordering::Release);
            let control = CrawlerControlState::new();

            let state = CrawlerState {
                config: cfg.clone(),
                pool: pool.clone(),
                writer: writer.clone(),
                control: control.clone(),
                readiness: readiness.clone(),
                cancel: cancel.clone(),
            };

            let executor = default_control_executor(cfg.clone(), writer, pool.clone(), cancel.clone());
            let control_router = build_control_router(control, pool, executor);

            let sig_cancel = cancel.clone();
            tokio::spawn(async move {
                let _ = tokio::signal::ctrl_c().await;
                tracing::info!("sinyal shutdown diterima");
                sig_cancel.cancel();
            });

            let ops_task = tokio::spawn(serve_ops(cfg.ops_addr, readiness, metrics, cancel.clone()));
            let ctrl_task = tokio::spawn(serve_control(cfg.control_addr, control_router, cancel.clone()));
            let sched_task = tokio::spawn(run_scheduler_loop(state, cancel));

            let (ops_res, ctrl_res, _) = tokio::join!(ops_task, ctrl_task, sched_task);
            ops_res.map_err(|e| e.to_string())??;
            ctrl_res.map_err(|e| e.to_string())??;
            Ok(())
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("crawler gagal: {err}");
            ExitCode::FAILURE
        }
    }
}
