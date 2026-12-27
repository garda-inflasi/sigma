//! Live parity integration tests for Core Domain (`04`, `06`, `07`, `13`):
//! - `04` master: full `ajukan -> SoD self-approve rejected -> approve by user B -> audit_log`
//! - `06` harga: 3-role SoD DB `000128` (`input A -> validate A DITOLAK -> validate B -> publish B DITOLAK -> publish C`)
//! - `07` lapangan: live S3/R2 upload -> download byte-for-byte -> delete cleanup

use harga::application::ports::inbound::{HasilKirim, Kebijakan, KirimHargaCommand};
use harga::domain::kiriman::KirimanMentah;
use harga::transisi::AksiHarga;
use master::usulan::{GalatMaster, Keputusan, Penolakan};
use object_store_adapter::S3ArchiveReader;
use postgres_primary::{
    CakupanPeran, PgConfig, PgOps0510, PgSecondaryOps,
    UsulanBaru, connect_pool,
};
use serde_json::json;
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

async fn maybe_pg_pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
}

fn petugas(id: Uuid) -> kernel::Principal {
    kernel::Principal {
        user_id: id.to_string(),
        role: "OPS_MAHASISWA".into(),
        permissions: Vec::new(),
        session_id: None,
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: chrono::Utc::now(),
    }
}

async fn make_temp_user(pool: &PgPool, tag: &str, role: &str) -> Uuid {
    let id = Uuid::new_v4();
    let email = format!("core-{tag}-{}@gardainflasi.local", &id.to_string()[..8]);
    let lapis = if role == "ADMIN_SISTEM" { "SISTEM" } else { "OPERASIONAL" };
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, $2, $3, '$2b$12$dummyhashdummyhashdummyhashdummyhashdummyhashdummyha', $4::peran, $5::lapis, 'AKTIF', 'CoreTest')",
    )
    .bind(id)
    .bind(format!("Core {tag}"))
    .bind(&email)
    .bind(role)
    .bind(lapis)
    .execute(pool)
    .await
    .expect("insert temp user");
    id
}

async fn del_temp_user(pool: &PgPool, id: Uuid) {
    let _ = sqlx::query("DELETE FROM pengguna WHERE id = $1").bind(id).execute(pool).await;
}

#[tokio::test]
async fn master_propose_sod_approve_and_audit_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let sec = PgSecondaryOps::new(pool.clone());
    let user_a = make_temp_user(&pool, "msta", "OPS_MAHASISWA").await;
    let user_b = make_temp_user(&pool, "mstb", "ADMIN_SISTEM").await;
    let kode = format!("TST-{}", Uuid::new_v4().to_string()[..8].to_uppercase());

    let baru = json!({ "nama": "Beras Uji Parity", "kategori": "Uji", "satuan": "kg", "harga_acuan": 12000,
                       "shelf_life_hari": 30, "pilot": false });
    let usul = |jenis: &'static str, isi: serde_json::Value| (jenis, isi);
    let ajukan = async |(jenis, isi): (&'static str, serde_json::Value)| {
        let perubahan = isi.as_object().expect("object").clone();
        let usulan = UsulanBaru {
            entitas: "komoditas",
            entitas_id: &kode,
            jenis,
            perubahan: &perubahan,
            alasan: Some("uji alur penuh master"),
        };
        sec.create_perubahan_master_tx(&usulan, user_a, None).await
    };
    let ditolak = |r: Result<(), GalatMaster>| match r {
        Err(GalatMaster::Ditolak(p)) => p,
        lain => panic!("expected a refusal, got {lain:?}"),
    };

    // Adding: the proposer cannot approve it, another user can, and then the commodity exists.
    let tambah = ajukan(usul("TAMBAH", baru)).await.expect("propose a new commodity");
    let sendiri = sec.decide_perubahan_master_tx(tambah, Keputusan::Setujui, user_a, None, None).await;
    assert_eq!(ditolak(sendiri), Penolakan::PemisahanTugas);
    sec.decide_perubahan_master_tx(tambah, Keputusan::Setujui, user_b, None, None).await.expect("approve");

    // Changing: the approved value reaches the master table and raises the version.
    let ubah = ajukan(usul("UBAH", json!({ "harga_acuan": 13500, "nama": "Beras Uji Parity" }))).await.unwrap();
    let usulan = sec.get_perubahan_detail(ubah).await.unwrap();
    assert_eq!(usulan["perubahan"], json!({ "harga_acuan": 13500 }), "unchanged fields are dropped");
    assert_eq!(usulan["diff"], json!([{ "bidang": "harga_acuan", "sebelum": 12000, "sesudah": 13500 }]));
    assert!(ajukan(usul("UBAH", json!({ "harga_acuan": 1 }))).await.is_err(), "one pending proposal at a time");
    sec.decide_perubahan_master_tx(ubah, Keputusan::Setujui, user_b, None, None).await.expect("approve change");
    let detail = sec.get_komoditas_detail(&kode).await.unwrap().expect("commodity exists");
    assert_eq!((&detail["harga_acuan"], &detail["versi"]), (&json!(13500), &json!(2)));
    assert_eq!(detail["status"], "AKTIF");
    assert_eq!(detail["riwayat_versi"].as_array().map(Vec::len), Some(2));
    assert!(detail["perubahan_menunggu"].is_null());

    // Rejecting keeps the reason and the old value.
    let tolak = ajukan(usul("UBAH", json!({ "harga_acuan": 99000 }))).await.unwrap();
    assert!(sec.decide_perubahan_master_tx(tolak, Keputusan::Tolak, user_b, None, None).await.is_err());
    sec.decide_perubahan_master_tx(tolak, Keputusan::Tolak, user_b, Some("terlalu tinggi"), None).await.unwrap();
    let usulan = sec.get_perubahan_detail(tolak).await.unwrap();
    assert_eq!((&usulan["status"], &usulan["alasan_penolakan"]), (&json!("DITOLAK"), &json!("terlalu tinggi")));
    let lagi = sec.decide_perubahan_master_tx(tolak, Keputusan::Setujui, user_b, None, None).await;
    assert_eq!(ditolak(lagi), Penolakan::BukanMenunggu);
    assert_eq!(sec.get_komoditas_detail(&kode).await.unwrap().unwrap()["harga_acuan"], json!(13500));

    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'SETUJUI_PERUBAHAN_MASTER' AND entitas_id = $1 AND aktor_id = $2",
    )
    .bind(&kode)
    .bind(user_b)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 2, "each approval must write transactional audit_log");

    let _ = sqlx::query("DELETE FROM perubahan_master WHERE entitas_id = $1").bind(&kode).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM komoditas WHERE kode = $1").bind(&kode).execute(&pool).await;
    del_temp_user(&pool, user_a).await;
    del_temp_user(&pool, user_b).await;
}

#[tokio::test]
async fn harga_three_role_sod_and_rejected_audit_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops = PgOps0510::new(pool.clone());
    let u_petugas = make_temp_user(&pool, "h_a", "OPS_MAHASISWA").await;
    let u_validator = make_temp_user(&pool, "h_b", "OPS_KOORDINATOR").await;
    let u_publisher = make_temp_user(&pool, "h_c", "ADMIN_SISTEM").await;

    let kom_kode: String = sqlx::query_scalar("SELECT kode FROM komoditas WHERE status::text = 'AKTIF' LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let pasar_id: String = sqlx::query_scalar("SELECT kode FROM pasar WHERE aktif LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let semua = CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None };

    // 1. User A inputs price (and verify idempotency replay).
    let kirim = http_wiring::use_cases::harga(pool.clone()).kirim;
    let input = KirimHargaCommand {
        petugas_id: u_petugas,
        pelaku: petugas(u_petugas),
        kunci: Some(format!("harga-sod-{}", Uuid::new_v4().simple())),
        tugas_id: None,
        kiriman: KirimanMentah {
            komoditas_kode: kom_kode,
            pasar_id,
            tipe: "KONSUMEN".into(),
            harga: 14500,
            catatan: Some("parity sod test".into()),
            ..KirimanMentah::default()
        },
        perangkat_id: None,
        versi_app: None,
        kebijakan: Kebijakan::Web { pertahankan: true },
    };
    let HasilKirim::Tersimpan(entri) = kirim.jalankan(input.clone()).await.expect("create harga") else {
        panic!("the first send must create the entry");
    };
    assert_eq!(entri.status.nama(), "DIAJUKAN");
    let eid = entri.id.nilai();
    let ulang = kirim.jalankan(input).await.expect("replay harga");
    assert_eq!(ulang, HasilKirim::Diulang(entri));

    // 2. Petugas A tries to validate own entry -> skipped with a reason + DITOLAK in audit_log!
    let sendiri = ops.bulk_harga_tx(&[eid], AksiHarga::Validasi, u_petugas, &semua, None, None).await.unwrap();
    assert_eq!(sendiri.dilewati, [(eid, "pemisahan_tugas")]);

    // Publishing straight from DIAJUKAN skips the validation step.
    let lompat = ops.bulk_harga_tx(&[eid], AksiHarga::Publikasi, u_publisher, &semua, None, None).await.unwrap();
    assert_eq!(lompat.dilewati, [(eid, "status_tidak_sesuai")]);

    // 3. Validator B validates -> succeeds; an unknown id is reported, not silently dropped.
    let sah = ops.bulk_harga_tx(&[eid, i64::MAX], AksiHarga::Validasi, u_validator, &semua, None, None).await.unwrap();
    assert_eq!((sah.berhasil, sah.dilewati), (vec![eid], vec![(i64::MAX, "tidak_ditemukan")]));

    // 4. Validator B tries to publish -> skipped + DITOLAK in audit_log!
    let rangkap = ops.bulk_harga_tx(&[eid], AksiHarga::Publikasi, u_validator, &semua, None, None).await.unwrap();
    assert_eq!(rangkap.dilewati, [(eid, "pemisahan_tugas")]);

    // 5. Publisher C publishes -> succeeds!
    let terbit = ops.bulk_harga_tx(&[eid], AksiHarga::Publikasi, u_publisher, &semua, None, None).await.unwrap();
    assert_eq!(terbit.berhasil, [eid]);

    let entri = ops.get_harga_scoped(&semua, &eid.into()).await.unwrap().expect("entry in scope");
    let jejak = ops.get_harga_lineage(eid, &entri).await.unwrap();
    assert_eq!(jejak["riwayat"].as_array().map(Vec::len), Some(3));
    assert!(jejak["validasi"]["oleh"].is_string() && jejak["publikasi"]["oleh"].is_string());
    assert!(jejak["penolakan"].is_null());

    let rejected_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE entitas = 'entri_harga' AND metadata->'ids' @> jsonb_build_array($1::text) AND hasil = 'DITOLAK'",
    )
    .bind(eid.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(rejected_audits >= 2, "both SoD violations must be persistently audited as DITOLAK");

    // Cleanup synthetic harga rows (append-only entri_harga_versi may have trigger; ignore if blocked).
    let _ = sqlx::query("DELETE FROM riwayat_status_entri WHERE entri_id = $1").bind(eid).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM entri_harga_versi WHERE entri_id = $1").bind(eid).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM entri_harga WHERE id = $1").bind(eid).execute(&pool).await;
    del_temp_user(&pool, u_petugas).await;
    del_temp_user(&pool, u_validator).await;
    del_temp_user(&pool, u_publisher).await;
}

#[tokio::test]
async fn lapangan_photo_live_s3_r2_roundtrip() {
    let Some(adapter) = S3ArchiveReader::from_env().expect("pengaturan S3 tidak valid") else {
        eprintln!("SKIP: S3_* env vars not set");
        return;
    };

    // Minimal authentic JPEG magic bytes payload.
    let jpeg_bytes: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0xFF, 0xD9];
    let key = format!("_test/lapangan/parity_{}.jpg", Uuid::new_v4().simple());
    adapter.put_bytes(&key, jpeg_bytes.clone()).await.expect("upload JPEG to S3/R2");

    let downloaded = adapter.get_bytes(&key).await.expect("download JPEG from S3/R2");
    assert_eq!(downloaded, jpeg_bytes, "S3/R2 photo roundtrip must match byte-for-byte");

    adapter.delete_object(&key).await.expect("cleanup test object from S3/R2");
}
