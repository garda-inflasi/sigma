//! Thin composition root & CLI for `apps/apiv2` (Public API + Admin/Backoffice).
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router_with_metrics;
use api::config::AppConfig;
use api::ops::{OpsState, ops_router};
use clap::{Parser, Subcommand};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use postgres_primary::{
    PgAdminMasterOps, PgAuthOps, PgConfig, PgDomainRepo, PgG1Repo, PgMedallionOps, PgOps0510,
    PgOps1116, PgOps1721, PgSecondaryOps, check_audit_log_privileges, verify_audit_chain_live,
    verify_catalog_against_db,
};
use redis_adapter::{EWS_REDIS_CHANNEL, ML_JOBS_REDIS_CHANNEL, RedisAdapter, spawn_pubsub_bridge};
use security::jwt::JwtManager;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Parser)]
#[command(name = "apiv2", version, about = "Garda Inflasi Rust API v2")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run HTTP server (`:8080`) and internal ops server (`:9090`).
    Serve {
        #[arg(long)]
        no_migrate: bool,
    },
    /// Probe local ops `/readyz` endpoint for Docker/K8s healthcheck.
    Healthcheck {
        #[arg(long, default_value = "http://127.0.0.1:9090/readyz")]
        url: String,
    },
    /// Export OpenAPI JSON to stdout (`api` or `admin`).
    Openapi {
        #[arg(long, default_value = "admin")]
        target: String,
    },
    /// Validate seed profile (`demo` strictly forbidden in production).
    Seed {
        #[arg(long)]
        profile: String,
    },
    /// Goose-compatible PostgreSQL migration runner protected by advisory lock.
    Migrate {
        #[arg(long)]
        dry_run: bool,
        #[arg(long, default_value = "db/migrations")]
        dir: String,
    },
    /// Unified operational CLI (`ingest`, `kpi`, `master`).
    Gardactl {
        #[command(subcommand)]
        action: GardactlCmd,
    },
    /// Verify `garda-audit-v1` hash chain integrity from live PostgreSQL.
    VerifyAudit,
}

#[derive(Debug, Subcommand)]
enum GardactlCmd {
    /// Inspect ingestion sources, mappings, or redacted configuration.
    Ingest {
        #[arg(default_value = "daftar")]
        sub: String,
    },
    /// Recompute operational KPIs idempotently.
    Kpi {
        #[arg(long, default_value_t = 2)]
        bulan: i32,
    },
    /// Inspect BPS master data counts or validate references.
    Master {
        #[arg(default_value = "ringkasan")]
        sub: String,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = AppConfig::from_env()?;

    match cli.command.unwrap_or(Commands::Serve { no_migrate: false }) {
        Commands::Openapi { target } => {
            let doc = match target.as_str() {
                "api" => http_api::build_api_openapi(),
                "admin" => http_admin::build_admin_openapi(),
                other => {
                    return Err(format!("target openapi tidak dikenal: {other} (gunakan api|admin)").into());
                }
            };
            println!("{}", serde_json::to_string_pretty(&doc)?);
        }
        Commands::Seed { profile } => {
            cfg.validate_seed_profile(&profile)?;
            if let Some(ref url) = cfg.database_url {
                let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
                verify_catalog_against_db(&pool).await?;
                let ops = postgres_primary::PgWorkerOps::new(pool);
                let roles_count = ops
                    .verify_seed_state_locked(postgres_primary::derive_lock_key("apiv2-seed-v1"))
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "profile": profile,
                        "status": "verified_idempotent",
                        "roles_count": roles_count,
                    }))?
                );
            } else {
                tracing::info!(profile = %profile, "seed profile validated (no DATABASE_URL set)");
            }
        }
        Commands::Migrate { dry_run, dir } => {
            let url = cfg
                .database_url
                .as_ref()
                .ok_or("DATABASE_URL wajib diisi untuk apiv2 migrate")?;
            let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
            let report = postgres_primary::run_goose_migrations(
                &pool,
                std::path::Path::new(&dir),
                dry_run,
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Gardactl { action } => {
            let url = cfg
                .database_url
                .as_ref()
                .ok_or("DATABASE_URL wajib diisi untuk apiv2 gardactl")?;
            let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
            let ops = postgres_primary::PgWorkerOps::new(pool);
            match action {
                GardactlCmd::Ingest { sub } => match sub.as_str() {
                    "daftar" | "konfigurasi" => {
                        let list = ops.gardactl_ingest_list().await?;
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    }
                    "pemetaan" => {
                        let list = ops.gardactl_ingest_pemetaan().await?;
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    }
                    other => {
                        return Err(format!("subcommand gardactl ingest tidak dikenal: {other} (gunakan daftar|pemetaan|konfigurasi)").into());
                    }
                },
                GardactlCmd::Kpi { bulan } => {
                    let res = ops
                        .run_kpi_hitung(postgres_primary::derive_lock_key("kpi_hitung"), bulan)
                        .await?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                GardactlCmd::Master { sub } => match sub.as_str() {
                    "ringkasan" | "impor-kecamatan" => {
                        let summary = ops.gardactl_master_summary().await?;
                        println!("{}", serde_json::to_string_pretty(&summary)?);
                    }
                    other => {
                        return Err(format!("subcommand gardactl master tidak dikenal: {other}").into());
                    }
                },
            }
        }
        Commands::Healthcheck { url } => {
            let addr = url
                .strip_prefix("http://")
                .and_then(|s| s.split('/').next())
                .unwrap_or("127.0.0.1:9090");
            tokio::net::TcpStream::connect(addr).await?;
            tracing::info!(addr = %addr, "healthcheck ok");
        }
        Commands::VerifyAudit => {
            let url = cfg
                .database_url
                .as_ref()
                .ok_or("DATABASE_URL wajib diisi untuk verify-audit")?;
            let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
            let report = verify_audit_chain_live(&pool, 100_000).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.valid {
                return Err("integritas rantai hash garda-audit-v1 gagal!".into());
            }
        }
        Commands::Serve { no_migrate } => {
            let (pg, domain, auth_ops, master_ops, ops_05_10, ops_11_16, ops_17_21, secondary, medallion) = match &cfg.database_url {
                Some(url) => {
                    let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
                    let ver = postgres_primary::healthcheck(&pool).await?;
                    tracing::info!(schema_version = ?ver, "connected to PostgreSQL primary");

                    // Startup RBAC catalog verification (`permissions` DB vs Rust 36 codes).
                    verify_catalog_against_db(&pool).await?;
                    tracing::info!("RBAC permission catalog verified against PostgreSQL (36/36)");

                    // Least-privilege check on `audit_log`.
                    let (can_upd, can_del) = check_audit_log_privileges(&pool).await;
                    if can_upd || can_del {
                        tracing::warn!(
                            can_update = can_upd,
                            can_delete = can_del,
                            "DB role still has UPDATE/DELETE privilege on audit_log (recommend least-privilege DB_APP_USER in production)"
                        );
                        if cfg.is_production() && cfg.strict_prod_check {
                            return Err("STRICT_PROD_CHECK: DB role tidak boleh punya hak UPDATE/DELETE pada audit_log".into());
                        }
                    }

                    (
                        Some(Arc::new(PgG1Repo::new(pool.clone()))),
                        Some(Arc::new(PgDomainRepo::new(pool.clone()))),
                        Some(Arc::new(PgAuthOps::new(pool.clone()))),
                        Some(Arc::new(PgAdminMasterOps::new(pool.clone()))),
                        Some(Arc::new(PgOps0510::new(pool.clone()))),
                        Some(Arc::new(PgOps1116::new(pool.clone()))),
                        Some(Arc::new(PgOps1721::new(pool.clone()))),
                        Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
                        Some(Arc::new(PgMedallionOps::new(pool))),
                    )
                }
                None => {
                    tracing::warn!("DATABASE_URL not set; running without live PostgreSQL");
                    (None, None, None, None, None, None, None, None, None)
                }
            };

            let redis = match &cfg.redis_url {
                Some(url) => match RedisAdapter::connect(url.expose()).await {
                    Ok(r) => {
                        tracing::info!("connected to Redis");
                        Some(Arc::new(r))
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "Redis unavailable; starting degraded (DB/memory fallback)");
                        None
                    }
                },
                None => {
                    tracing::warn!("REDIS_URL not set; running degraded without distributed cache");
                    None
                }
            };

            let jwt_mgr = if !cfg.jwt_secret.is_empty() {
                Some(Arc::new(JwtManager::new(cfg.jwt_secret.expose())))
            } else {
                tracing::warn!("JWT_SECRET not set; protected endpoints will fail closed if verifier enabled");
                None
            };

            tracing::info!(
                app_addr = %cfg.app_addr,
                ops_addr = %cfg.ops_addr,
                env = %cfg.app_env,
                no_migrate,
                pg_connected = pg.is_some(),
                redis_connected = redis.is_some(),
                "starting garda-inflasi apiv2"
            );

            let cancel = CancellationToken::new();
            let (ews_tx, _) = tokio::sync::broadcast::channel::<String>(256);
            let (ml_jobs_tx, _) = tokio::sync::broadcast::channel::<String>(256);
            let pubsub_handle = cfg.redis_url.as_ref().map(|url| {
                let flag = redis
                    .as_ref()
                    .map(|r| r.pubsub_flag())
                    .unwrap_or_else(|| Arc::new(std::sync::atomic::AtomicBool::new(false)));
                spawn_pubsub_bridge(
                    url.expose().to_string(),
                    vec![
                        (EWS_REDIS_CHANNEL, ews_tx.clone()),
                        (ML_JOBS_REDIS_CHANNEL, ml_jobs_tx.clone()),
                    ],
                    flag,
                    cancel.clone(),
                )
            });

            let upload_dir = std::path::PathBuf::from(
                std::env::var("LAPANGAN_UPLOAD_DIR").unwrap_or_else(|_| "./uploads/lapangan".into()),
            );

            let red_metrics = http_core::RedMetrics::new();
            let ops_state = OpsState {
                pg: pg.clone(),
                redis: redis.clone(),
                metrics: red_metrics.clone(),
            };
            let keyring = security::keyring::Keyring::from_env(
                &std::env::var("AES_KEY").unwrap_or_default(),
                cfg.is_production(),
            )
            .ok()
            .map(Arc::new);
            let email = Arc::new(email_adapter::EmailAdapter::from_env());
            let sso = Arc::new(sso_oidc::SsoOidcAdapter::from_env());
            let geoip = Arc::new(geoip::GeoIpAdapter::from_env());
            // A wrong bucket setting must stop the start; `None` would quietly save photos to local disk.
            let s3 = object_store_adapter::S3ArchiveReader::from_env()?.map(Arc::new);
            let ml_client = http_api::ml_client::MlServiceClient::from_env().map(Arc::new);
            let valhalla = Arc::new(routing_valhalla::ValhallaAdapter::from_env());
            let claude = Arc::new(llm_claude::ClaudeBriefAdapter::from_env());
            let brief_memory = Arc::new(http_api::brief_memory::BriefMemoryRetriever::seeded_default());
            let webpush = Arc::new(webpush::WebPushAdapter::from_env());
            tracing::info!(
                smtp_enabled = email.is_smtp_enabled(),
                sso_enabled = sso.is_enabled(),
                geoip_loaded = geoip.is_loaded(),
                s3_bucket = s3.as_ref().map_or("-", |s| s.bucket()),
                ml_http_enabled = ml_client.is_some(),
                valhalla_enabled = valhalla.is_live_enabled(),
                claude_enabled = claude.is_live_enabled(),
                brief_memory_docs = brief_memory.len(),
                webpush_enabled = webpush.is_configured(),
                pubsub_bridge_started = pubsub_handle.is_some(),
                "initialized optional adapters (email/sso/geoip/s3/ml/valhalla/claude/rag/webpush)"
            );

            let g1_deps = G1LiveDeps {
                pg,
                domain,
                auth_ops,
                master_ops,
                ops_05_10,
                ops_11_16,
                ops_17_21,
                secondary,
                medallion,
                redis,
                jwt: jwt_mgr.clone(),
                keyring,
                email: Some(email),
                sso: Some(sso),
                geoip: Some(geoip),
                s3,
                ml_client,
                valhalla: Some(valhalla),
                claude: Some(claude),
                brief_memory: Some(brief_memory),
                webpush: Some(webpush),
                upload_dir: Some(upload_dir),
                ews_tx: Some(ews_tx),
                ml_jobs_tx: Some(ml_jobs_tx),
            };

            let app_router = build_live_router_with_metrics(
                AdminAccessConfig {
                    required_client_key: cfg.admin_client_key.clone(),
                },
                None,
                g1_deps,
                jwt_mgr,
                cfg.auth_rate_limit_per_min,
                Some(red_metrics),
            )?;
            let app_listener = TcpListener::bind(&cfg.app_addr).await?;
            let ops_listener = TcpListener::bind(&cfg.ops_addr).await?;

            tokio::select! {
                res = axum::serve(
                    app_listener,
                    app_router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
                ) => { res?; }
                res = axum::serve(ops_listener, ops_router(ops_state)) => { res?; }
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!("received SIGINT, shutting down gracefully");
                }
            }
            cancel.cancel();
            if let Some(handle) = pubsub_handle {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
            }
        }
    }

    Ok(())
}
