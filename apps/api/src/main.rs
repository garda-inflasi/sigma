//! Thin composition root & CLI for `apps/apiv2` (Public API + Admin/Backoffice).
#![allow(deprecated)]

use api::build_live_router_with;
use api::config::AppConfig;
use clap::{Parser, Subcommand};
use http_admin::AdminAccessConfig;
use http_wiring::{BatasWeb, Opsi};
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{PgConfig, verify_audit_chain_live, verify_catalog_against_db};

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
        Commands::Healthcheck { url } => http_wiring::healthcheck(&url).await?,
        Commands::VerifyAudit => {
            let url = cfg
                .database_url
                .as_ref()
                .ok_or("DATABASE_URL wajib diisi untuk verify-audit")?;
            let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
            let report = verify_audit_chain_live(&pool).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.valid {
                return Err("integritas rantai hash garda-audit-v1 gagal!".into());
            }
        }
        Commands::Serve { no_migrate } => {
            tracing::info!(no_migrate, "api serve");
            let admin = AdminAccessConfig { required_client_key: cfg.admin_client_key.clone() };
            let batas_web = BatasWeb::from_env()?;
            http_wiring::layani(&cfg, Klien::Web, |deps, opsi| {
                build_live_router_with(admin, deps, Opsi { batas_web, ..opsi })
            })
            .await?;
        }
    }

    Ok(())
}
