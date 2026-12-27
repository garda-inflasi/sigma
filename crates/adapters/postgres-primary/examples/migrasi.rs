//! Migrate `DATABASE_URL` for `scripts/uji/rust.sh siapkan`.
//!
//! `api migrate` does the same, but it only compiles when `.sqlx/` is current, and that file is made from the
//! database prepared here.

use std::path::Path;

use postgres_primary::{PgConfig, connect_pool, run_goose_migrations};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pool = connect_pool(&PgConfig::new(std::env::var("DATABASE_URL")?)).await?;
    run_goose_migrations(&pool, Path::new("db/migrations"), false).await?;
    Ok(())
}
