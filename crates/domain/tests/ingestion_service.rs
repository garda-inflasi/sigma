//! Pure in-memory unit tests for `domain::ingestion::IngestionService`.
#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain::ingestion::{
    ConnectorPort, EksekusiStatus, IngestionRepository, IngestionService, RawPayloadItem,
    SumberData, build_idempotency_key,
};
use kernel::{AuditAppender, AuditEvent, KernelError};
use serde_json::{Value, json};

#[derive(Default)]
struct FakeIngestionRepo {
    active: bool,
    stored: Mutex<Vec<RawPayloadItem>>,
    last_status: Mutex<Option<EksekusiStatus>>,
}

#[async_trait]
impl IngestionRepository for FakeIngestionRepo {
    async fn list_sources(&self) -> Result<Vec<SumberData>, KernelError> {
        Ok(vec![])
    }
    async fn has_active_run(&self, _sumber_id: &str) -> Result<bool, KernelError> {
        Ok(self.active)
    }
    async fn begin_run(&self, _sumber_id: &str, _pemicu: &str) -> Result<i64, KernelError> {
        Ok(42)
    }
    async fn finish_run(
        &self,
        _run_id: i64,
        status: EksekusiStatus,
        _ringkasan: Value,
    ) -> Result<(), KernelError> {
        if let Ok(mut g) = self.last_status.lock() {
            *g = Some(status);
        }
        Ok(())
    }
    async fn store_bronze_batch(
        &self,
        _sumber_kode: &str,
        items: &[RawPayloadItem],
    ) -> Result<usize, KernelError> {
        if let Ok(mut g) = self.stored.lock() {
            g.extend_from_slice(items);
        }
        Ok(items.len())
    }
}

struct FakeConnector;

#[async_trait]
impl ConnectorPort for FakeConnector {
    fn source_code(&self) -> &'static str {
        "pihps"
    }
    async fn fetch_raw_json(&self, _url: &str) -> Result<Value, KernelError> {
        Ok(json!({ "ok": true }))
    }
}

#[derive(Default)]
struct FakeAudit(Mutex<Vec<AuditEvent>>);

#[async_trait]
impl AuditAppender for FakeAudit {
    async fn append(&self, event: &AuditEvent) -> Result<(), KernelError> {
        if let Ok(mut g) = self.0.lock() {
            g.push(event.clone());
        }
        Ok(())
    }
}

#[tokio::test]
async fn deduplicates_batch_and_blocks_double_run() {
    assert_eq!(
        build_idempotency_key(" PIHPS ", "2026-12-21", "ext-1"),
        "pihps:2026-12-21:ext-1"
    );

    let repo = Arc::new(FakeIngestionRepo::default());
    let audit = Arc::new(FakeAudit::default());
    let svc = IngestionService::new(repo.clone(), audit.clone());
    let items = vec![
        RawPayloadItem {
            external_id: "e1".into(),
            komoditas_kode: Some("BRS-MED".into()),
            wilayah_kode: Some("1171".into()),
            tanggal: "2026-12-21".into(),
            payload: json!({ "harga": 14500 }),
        },
        RawPayloadItem {
            external_id: "e1".into(),
            komoditas_kode: Some("BRS-MED".into()),
            wilayah_kode: Some("1171".into()),
            tanggal: "2026-12-21".into(),
            payload: json!({ "harga": 14500 }),
        },
    ];
    let res = svc
        .ingest_batch("src-1", "pihps", "MANUAL", &FakeConnector, items)
        .await
        .expect("ok");
    assert_eq!(res.diterima, 1);
    assert_eq!(res.duplikat, 1);
    assert_eq!(res.status, EksekusiStatus::Berhasil);
    assert_eq!(
        *repo.last_status.lock().expect("ok"),
        Some(EksekusiStatus::Berhasil)
    );
    assert_eq!(audit.0.lock().expect("ok").len(), 1);

    let active_repo = Arc::new(FakeIngestionRepo {
        active: true,
        ..FakeIngestionRepo::default()
    });
    let active_svc = IngestionService::new(active_repo, audit);
    let conflict = active_svc
        .ingest_batch("src-1", "pihps", "MANUAL", &FakeConnector, vec![])
        .await;
    assert!(matches!(conflict, Err(KernelError::Conflict(_))));
}
