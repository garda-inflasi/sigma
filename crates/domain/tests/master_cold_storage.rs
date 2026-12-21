//! Pure unit tests for `domain::master` & `domain::cold_storage`.
#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain::cold_storage::{
    ColdStorageRepository, ColdStorageService, JenisTransaksiStok, TelemetriPoint, TransaksiStok,
    is_out_of_temp_range,
};
use domain::master::{
    MasterRepository, MasterService, UsulanPerubahan, UsulanStatus, validate_etag_match,
};
use kernel::{AuditAppender, AuditEvent, KernelError};
use uuid::Uuid;

struct FakeMasterRepo(Mutex<Option<UsulanPerubahan>>);

#[async_trait]
impl MasterRepository for FakeMasterRepo {
    async fn get_usulan(&self, _id: Uuid) -> Result<Option<UsulanPerubahan>, KernelError> {
        Ok(self.0.lock().ok().and_then(|g| g.clone()))
    }
    async fn save_usulan(&self, u: &UsulanPerubahan) -> Result<(), KernelError> {
        if let Ok(mut g) = self.0.lock() {
            *g = Some(u.clone());
        }
        Ok(())
    }
}

struct FakeCsRepo;

#[async_trait]
impl ColdStorageRepository for FakeCsRepo {
    async fn record_stock_movement(&self, _tx: &TransaksiStok) -> Result<Uuid, KernelError> {
        Ok(Uuid::new_v4())
    }
}

#[derive(Default)]
struct FakeAudit(Mutex<Vec<AuditEvent>>);

#[async_trait]
impl AuditAppender for FakeAudit {
    async fn append(&self, ev: &AuditEvent) -> Result<(), KernelError> {
        if let Ok(mut g) = self.0.lock() {
            g.push(ev.clone());
        }
        Ok(())
    }
}

#[tokio::test]
async fn master_usulan_sod_and_etag_locking() {
    let pengaju = Uuid::new_v4();
    let penyetuju = Uuid::new_v4();
    let id = Uuid::new_v4();
    let repo = Arc::new(FakeMasterRepo(Mutex::new(Some(UsulanPerubahan {
        id,
        entitas: "pasar".into(),
        kode: "PSR-001".into(),
        status: UsulanStatus::Menunggu,
        diajukan_oleh: pengaju,
        diputuskan_oleh: None,
        versi: 2,
    }))));
    let audit = Arc::new(FakeAudit::default());
    let svc = MasterService::new(repo, audit.clone());

    let self_approve = svc.putuskan_usulan(id, true, pengaju).await;
    assert!(matches!(self_approve, Err(KernelError::Forbidden(_))));
    assert_eq!(audit.0.lock().expect("ok")[0].hasil, "DITOLAK");

    let ok = svc.putuskan_usulan(id, true, penyetuju).await.expect("ok");
    assert_eq!(ok.status, UsulanStatus::Disetujui);
    assert_eq!(ok.versi, 3);

    assert!(validate_etag_match(3, Some("\"3\"")).is_ok());
    assert!(matches!(
        validate_etag_match(3, Some("\"2\"")),
        Err(KernelError::Conflict(_))
    ));
}

#[tokio::test]
async fn cold_storage_validates_lokasi_idempotency_and_temp_range() {
    let audit = Arc::new(FakeAudit::default());
    let svc = ColdStorageService::new(Arc::new(FakeCsRepo), audit);

    let bad_keluar = TransaksiStok {
        fasilitas_asal_id: None,
        fasilitas_tujuan_id: None,
        jenis: JenisTransaksiStok::Keluar,
        jumlah_kg: 50.0,
        idempotency_key: "idem-1".into(),
        sumber: "APLIKASI".into(),
    };
    assert!(matches!(
        svc.catat_transaksi(&bad_keluar).await,
        Err(KernelError::Validation(_))
    ));

    let ok_masuk = TransaksiStok {
        fasilitas_asal_id: None,
        fasilitas_tujuan_id: Some(Uuid::new_v4()),
        jenis: JenisTransaksiStok::Masuk,
        jumlah_kg: 120.5,
        idempotency_key: "idem-2".into(),
        sumber: "APLIKASI".into(),
    };
    assert!(svc.catat_transaksi(&ok_masuk).await.is_ok());

    assert!(is_out_of_temp_range(&TelemetriPoint {
        fasilitas_id: Uuid::new_v4(),
        suhu_c: 9.5,
        batas_min_c: Some(2.0),
        batas_maks_c: Some(8.0),
    }));
}
