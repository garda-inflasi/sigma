//! API of the mobile app: own sign-in and sessions, same features and security stack as `api`, no admin routes.
//! Migrations are run by `api`.

use clap::{Parser, Subcommand};
use http_wiring::Opsi;
use postgres_primary::sesi_ops::Klien;
use runtime::AppConfig;

#[derive(Debug, Parser)]
#[command(name = "api-mobile", version, about = "Garda Inflasi Mobile API")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run HTTP server (`:8080`) and internal ops server (`:9090`).
    Serve,
    /// Print the OpenAPI contract (`openapi/mobile.json`).
    Openapi,
    /// Probe the local ops server for the container healthcheck.
    Healthcheck {
        #[arg(long, default_value = "http://127.0.0.1:9090/readyz")]
        url: String,
    },
}

#[tokio::main]
async fn main() -> Result<(), http_wiring::Galat> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    match Cli::parse().command.unwrap_or(Commands::Serve) {
        Commands::Serve => {
            let cfg = AppConfig::from_env_without_admin()?;
            let (versi, batas) = (api_mobile::config::versi()?, api_mobile::config::batas_laju()?);
            http_wiring::layani(&cfg, Klien::Mobile, |deps, opsi| {
                api_mobile::susun(
                    deps,
                    Opsi {
                        batas: Some(batas),
                        ..opsi
                    },
                    versi,
                )
            })
            .await
        }
        Commands::Openapi => {
            print!("{}", api_mobile::openapi()?);
            Ok(())
        }
        Commands::Healthcheck { url } => http_wiring::healthcheck(&url).await,
    }
}
