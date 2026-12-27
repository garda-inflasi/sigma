#![allow(clippy::unwrap_used)]
//! `PgAppTx` against PostgreSQL. Needs `TEST_DATABASE_URL`; skipped without it.

use std::time::Duration;

use kernel::RepoError;
use pg_app::repos::audit::hitung_audit;
use pg_app::{PgAppTx, repo_error};
use postgres_primary::audit_ops::verify_audit_chain_live;
use postgres_primary::{AuditWriteEvent, record_audit_tx};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

const AKSI: &str = "UJI_PG_APP";

async fn pool() -> Option<PgPool> {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return None;
    };
    Some(PgPool::connect(&dsn).await.unwrap())
}

fn event(id: &str) -> AuditWriteEvent {
    AuditWriteEvent::baru(None, AKSI, "uji", id)
}

#[tokio::test]
async fn a_transaction_that_is_not_committed_leaves_nothing() {
    let Some(pool) = pool().await else { return };
    let mut tx = PgAppTx::mulai(&pool).await.unwrap();
    sqlx::query("CREATE TABLE uji_batal (id int)")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.audit(&event("batal")).await.unwrap();
    drop(tx);
    let ada: bool = sqlx::query_scalar("SELECT to_regclass('uji_batal') IS NOT NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!ada);
    assert_eq!(hitung_audit(&pool, AKSI, "batal").await.unwrap(), 0);
}

#[tokio::test]
async fn audit_rows_of_both_repositories_form_one_valid_chain() {
    let Some(pool) = pool().await else { return };
    for i in 0..3 {
        let mut tx = PgAppTx::mulai(&pool).await.unwrap();
        tx.audit(&event(&format!("baru-{i}"))).await.unwrap();
        tx.commit().await.unwrap();
        let mut lama = pool.begin().await.unwrap();
        record_audit_tx(&mut lama, &event(&format!("lama-{i}")))
            .await
            .unwrap();
        lama.commit().await.unwrap();
    }
    assert_eq!(hitung_audit(&pool, AKSI, "baru-2").await.unwrap(), 1);
    let laporan = verify_audit_chain_live(&pool).await.unwrap();
    assert!(laporan.valid, "{laporan:?}");
}

#[tokio::test]
async fn only_an_outage_is_unavailable() {
    let mati = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(500))
        .connect_lazy("postgres://x:x@127.0.0.1:1/x")
        .unwrap();
    assert!(matches!(
        PgAppTx::mulai(&mati).await,
        Err(RepoError::Unavailable(_))
    ));

    let Some(pool) = pool().await else { return };
    let e = sqlx::query("INSERT INTO audit_log (aksi) VALUES (NULL)")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(matches!(repo_error("uji", &e), RepoError::Internal(_)));
}
