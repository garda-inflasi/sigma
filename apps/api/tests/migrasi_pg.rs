//! The migration runner against PostgreSQL: a database from scratch, a second run, and an account without rights.

use std::path::PathBuf;

use postgres_primary::{PgConfig, connect_pool, run_goose_migrations};
use testkit::InfraConfig;
use uuid::Uuid;

#[tokio::test]
async fn an_empty_database_is_built_once_and_an_unreadable_version_table_stops_the_run() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let admin = connect_pool(&PgConfig::new(url.clone())).await.unwrap();
    let pemilik: bool =
        sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = current_user").fetch_one(&admin).await.unwrap();
    if !pemilik {
        eprintln!("SKIP: TEST_DATABASE_URL is not a superuser");
        return;
    }
    let nama = format!("uji_migrasi_{}", Uuid::new_v4().simple());
    let peran = format!("{nama}_peran");
    sqlx::raw_sql(&format!("CREATE DATABASE {nama}")).execute(&admin).await.unwrap();
    sqlx::raw_sql(&format!("CREATE ROLE {peran}")).execute(&admin).await.unwrap();

    let (dasar, _) = url.rsplit_once('/').unwrap();
    let url_baru = format!("{dasar}/{nama}?sslmode=disable");
    let opsi = format!("&options=-c%20role%3D{peran}");
    let uji = async move {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations");
        let pool = connect_pool(&PgConfig::new(url_baru.clone())).await.unwrap();

        let rencana = run_goose_migrations(&pool, &dir, true).await.unwrap();
        assert!(rencana.applied_now.is_empty() && !rencana.pending.is_empty());
        let pertama = run_goose_migrations(&pool, &dir, false).await.unwrap();
        assert_eq!(pertama.applied_now.len(), rencana.pending.len());
        let kedua = run_goose_migrations(&pool, &dir, false).await.unwrap();
        assert!(kedua.applied_now.is_empty() && kedua.pending.is_empty());

        // A role that may not read the version table gets an error; it must not look like an empty database.
        let terbatas = connect_pool(&PgConfig::new(format!("{url_baru}{opsi}"))).await.unwrap();
        let galat = run_goose_migrations(&terbatas, &dir, false).await.unwrap_err().to_string();
        assert!(galat.contains("baca goose_db_version gagal"), "{galat}");
        terbatas.close().await;
        pool.close().await;
    };
    let hasil = tokio::task::LocalSet::new().run_until(async { tokio::task::spawn_local(uji).await }).await;

    sqlx::raw_sql(&format!("DROP DATABASE {nama} WITH (FORCE)")).execute(&admin).await.unwrap();
    sqlx::raw_sql(&format!("DROP ROLE {peran}")).execute(&admin).await.unwrap();
    hasil.unwrap();
}
