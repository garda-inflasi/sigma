//! Pure in-memory unit tests for `domain::harga::HargaService` (zero DB/Redis/Axum).
#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use domain::harga::{
    BulkHargaAction, EntriHarga, EntriHargaVersi, HargaRepository, HargaScopeRepository,
    HargaService, LineageNode, StatusHarga,
};
use kernel::{
    AuditAppender, AuditEvent, CacheEpochPort, CakupanPeran, KernelError, Rupiah,
};
use uuid::Uuid;

#[derive(Default)]
struct FakeRepo {
    entry: Mutex<Option<EntriHarga>>,
}

#[async_trait]
impl HargaRepository for FakeRepo {
    async fn get_by_id(&self, _id: Uuid) -> Result<Option<EntriHarga>, KernelError> {
        Ok(self.entry.lock().ok().and_then(|g| g.clone()))
    }
    async fn save(&self, entry: &EntriHarga) -> Result<(), KernelError> {
        if let Ok(mut g) = self.entry.lock() {
            *g = Some(entry.clone());
        }
        Ok(())
    }
    async fn list_versi_batch(&self, _ids: &[i64]) -> Result<Vec<EntriHargaVersi>, KernelError> {
        Ok(vec![])
    }
    async fn list_lineage_batch(&self, _ids: &[i64]) -> Result<Vec<LineageNode>, KernelError> {
        Ok(vec![])
    }
}

struct FakeScope(CakupanPeran);

#[async_trait]
impl HargaScopeRepository for FakeScope {
    async fn load_scope(&self, _user_id: Uuid, _role: &str) -> Result<CakupanPeran, KernelError> {
        Ok(self.0.clone())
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

#[derive(Default)]
struct FakeEpoch(Mutex<u64>);

#[async_trait]
impl CacheEpochPort for FakeEpoch {
    async fn current_epoch(&self, _key: &str) -> Result<u64, KernelError> {
        Ok(self.0.lock().ok().map(|g| *g).unwrap_or(0))
    }
    async fn incr_epoch(&self, _key: &str) -> Result<u64, KernelError> {
        let mut g = self.0.lock().map_err(|_| KernelError::Internal("lock".into()))?;
        *g += 1;
        Ok(*g)
    }
}

#[tokio::test]
async fn enforces_three_role_sod_records_ditolak_audit_and_bumps_epoch() {
    let recorder = Uuid::new_v4();
    let validator = Uuid::new_v4();
    let publisher = Uuid::new_v4();
    let entry_id = Uuid::new_v4();

    let repo = Arc::new(FakeRepo {
        entry: Mutex::new(Some(EntriHarga {
            id: entry_id,
            wilayah_kode: "1171".into(),
            pasar_kode: "PSR-001".into(),
            komoditas_kode: "CBM-KRT".into(),
            harga: Rupiah::new(50_000).expect("valid rupiah"),
            versi: 1,
            status: StatusHarga::Diajukan,
            pencatat_id: recorder,
            validator_id: None,
            penerbit_id: None,
            created_at: Utc::now(),
        })),
    });
    let audit = Arc::new(FakeAudit::default());
    let epoch = Arc::new(FakeEpoch::default());
    let svc = HargaService::new(
        repo,
        Arc::new(FakeScope(CakupanPeran::All)),
        audit.clone(),
        epoch.clone(),
    );

    // 1. Recorder cannot validate own entry -> Forbidden + DITOLAK audit
    let err = svc.apply_bulk_action(entry_id, BulkHargaAction::Validasi, recorder, "OPERATOR").await;
    assert!(matches!(err, Err(KernelError::Forbidden(_))));
    assert_eq!(audit.0.lock().expect("ok").last().expect("ev").hasil, "DITOLAK");

    // 2. Different validator succeeds & bumps epoch
    let v = svc.apply_bulk_action(entry_id, BulkHargaAction::Validasi, validator, "VALIDATOR").await.expect("valid");
    assert_eq!(v.status, StatusHarga::Divalidasi);
    assert_eq!(epoch.current_epoch("apiv2:dash:epoch").await.expect("ok"), 1);

    // 3. Same validator cannot publish -> Forbidden + DITOLAK audit
    let err2 = svc.apply_bulk_action(entry_id, BulkHargaAction::Publikasi, validator, "PUBLISHER").await;
    assert!(matches!(err2, Err(KernelError::Forbidden(_))));
    assert_eq!(audit.0.lock().expect("ok").last().expect("ev").hasil, "DITOLAK");

    // 4. Third actor publishes cleanly & bumps epoch again
    let p = svc.apply_bulk_action(entry_id, BulkHargaAction::Publikasi, publisher, "PUBLISHER").await.expect("pub");
    assert_eq!(p.status, StatusHarga::Dipublikasi);
    assert_eq!(epoch.current_epoch("apiv2:dash:epoch").await.expect("ok"), 2);
}

#[tokio::test]
async fn scope_outside_kabupaten_returns_not_found_fail_closed() {
    let recorder = Uuid::new_v4();
    let other_user = Uuid::new_v4();
    let entry_id = Uuid::new_v4();
    let repo = Arc::new(FakeRepo {
        entry: Mutex::new(Some(EntriHarga {
            id: entry_id,
            wilayah_kode: "1174".into(),
            pasar_kode: "PSR-010".into(),
            komoditas_kode: "BRS-MED".into(),
            harga: Rupiah::new(14_000).expect("valid"),
            versi: 1,
            status: StatusHarga::Diajukan,
            pencatat_id: recorder,
            validator_id: None,
            penerbit_id: None,
            created_at: Utc::now(),
        })),
    });
    let svc = HargaService::new(
        repo,
        Arc::new(FakeScope(CakupanPeran::Kabupaten("1171".into()))),
        Arc::new(FakeAudit::default()),
        Arc::new(FakeEpoch::default()),
    );
    let err = svc.apply_bulk_action(entry_id, BulkHargaAction::Validasi, other_user, "OPS_KOORDINATOR").await;
    assert!(matches!(err, Err(KernelError::NotFound(_))));
}
