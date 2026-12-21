//! Live parity integration tests for Core Domain (`04`, `06`, `07`, `13`, `14`):
//! - `04` master: full `ajukan -> SoD self-approve rejected -> approve by user B -> audit_log`
//! - `06` harga: 3-role SoD DB `000128` (`input A -> validate A DITOLAK -> validate B -> publish B DITOLAK -> publish C`)
//! - `07` lapangan: live S3/R2 upload -> download byte-for-byte -> delete cleanup
//! - `13` cold-storage: real `Idempotency-Key` replay (no double deduction) + `UNNEST` partitioned `telemetri_suhu`
//! - `14` intervensi: SoD approval rejection (`DITOLAK`) + concurrent optimistic-lock conflict on `move_intervensi_tahap_tx`

use chrono::Utc;
use object_store_adapter::{ObjectStoreConfig, S3ArchiveReader};
use postgres_primary::{
    CreateHargaInput, PgAdminMasterOps, PgConfig, PgOps0510, PgOps1116, PgSecondaryOps,
    TelemetriBatchItem, connect_pool,
};
use security::sha256_hex;
use serde_json::json;
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

async fn maybe_pg_pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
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
    let iam = PgAdminMasterOps::new(pool.clone());
    let user_a = make_temp_user(&pool, "msta", "OPS_MAHASISWA").await;
    let user_b = make_temp_user(&pool, "mstb", "ADMIN_SISTEM").await;
    let ent_id = format!("TST-KOM-{}", &Uuid::new_v4().to_string()[..8]);

    let pid = sec
        .create_perubahan_master_tx(
            "komoditas",
            &ent_id,
            "UBAH",
            &json!({ "nama": "Beras Uji Parity" }),
            Some("uji alur penuh master"),
            user_a,
            None,
        )
        .await
        .expect("create_perubahan_master_tx");

    // SoD: user A cannot approve own proposal.
    let self_approve = iam.decide_perubahan_master_tx(pid, user_a, true, None).await;
    assert!(self_approve.is_err(), "SoD must reject self-approval");

    // User B approves -> status DISETUJUI & audit_log recorded.
    iam.decide_perubahan_master_tx(pid, user_b, true, None)
        .await
        .expect("user B approval succeeds");
    let status: String = sqlx::query_scalar("SELECT status::text FROM perubahan_master WHERE id = $1")
        .bind(pid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "DISETUJUI");

    let audited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'SETUJUI_PERUBAHAN_MASTER' AND entitas_id = $1 AND aktor_id = $2",
    )
    .bind(&ent_id)
    .bind(user_b)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audited >= 1, "approval must write transactional audit_log");

    let _ = sqlx::query("DELETE FROM perubahan_master WHERE id = $1").bind(pid).execute(&pool).await;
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

    let kom_kode: String = sqlx::query_scalar("SELECT kode FROM komoditas LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let pasar_id: String = sqlx::query_scalar("SELECT kode FROM pasar LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let idemp_key = format!("harga-sod-{}", Uuid::new_v4().simple());

    // 1. User A inputs price (and verify idempotency replay).
    let input = CreateHargaInput {
        komoditas_kode: kom_kode,
        pasar_id,
        tipe: "KONSUMEN".into(),
        harga: 14500,
        satuan: "kg".into(),
        lat: None,
        lng: None,
        catatan: Some("parity sod test".into()),
        idempotency_key: Some(idemp_key),
    };
    let (eid, replay0) = ops.create_harga_tx(u_petugas, "OPS_MAHASISWA", &input, None).await.expect("create harga");
    assert!(!replay0);
    let (eid_replay, replay1) = ops.create_harga_tx(u_petugas, "OPS_MAHASISWA", &input, None).await.expect("replay harga");
    assert_eq!(eid_replay, eid);
    assert!(replay1);

    // 2. Petugas A tries to validate own entry -> Forbidden + DITOLAK in audit_log!
    assert!(ops.bulk_harga_action(&[eid], "VALIDASI", u_petugas, "OPS_MAHASISWA", None, None).await.is_err());

    // 3. Validator B validates -> succeeds.
    let n_val = ops.bulk_harga_action(&[eid], "VALIDASI", u_validator, "OPS_KOORDINATOR", None, None).await.expect("validate B");
    assert_eq!(n_val, 1);

    // 4. Validator B tries to publish -> Forbidden + DITOLAK in audit_log!
    assert!(ops.bulk_harga_action(&[eid], "PUBLIKASI", u_validator, "OPS_KOORDINATOR", None, None).await.is_err());

    // 5. Publisher C publishes -> succeeds!
    let n_pub = ops.bulk_harga_action(&[eid], "PUBLIKASI", u_publisher, "ADMIN_SISTEM", None, None).await.expect("publish C");
    assert_eq!(n_pub, 1);

    let rejected_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE entitas = 'entri_harga' AND entitas_id = $1 AND hasil = 'DITOLAK'",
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
    let (Ok(endpoint), Ok(bucket), Ok(ak), Ok(sk)) = (
        std::env::var("S3_ENDPOINT"),
        std::env::var("S3_BUCKET"),
        std::env::var("S3_ACCESS_KEY_ID"),
        std::env::var("S3_SECRET_ACCESS_KEY"),
    ) else {
        eprintln!("SKIP: S3_* env vars not set");
        return;
    };
    let region = std::env::var("S3_REGION").unwrap_or_else(|_| "auto".into());
    let adapter = S3ArchiveReader::from_config(&ObjectStoreConfig {
        endpoint,
        region,
        bucket,
        access_key_id: kernel::SecretString::new(ak),
        secret_access_key: kernel::SecretString::new(sk),
    })
    .expect("init S3/R2 adapter");

    // Minimal authentic JPEG magic bytes payload.
    let jpeg_bytes: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0xFF, 0xD9];
    let key = format!("_test/lapangan/parity_{}.jpg", Uuid::new_v4().simple());
    adapter.put_bytes(&key, jpeg_bytes.clone()).await.expect("upload JPEG to S3/R2");

    let downloaded = adapter.get_bytes(&key).await.expect("download JPEG from S3/R2");
    assert_eq!(downloaded, jpeg_bytes, "S3/R2 photo roundtrip must match byte-for-byte");

    adapter.delete_object(&key).await.expect("cleanup test object from S3/R2");
}

#[tokio::test]
async fn cold_storage_idempotency_and_unnest_telemetry_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops11 = PgOps1116::new(pool.clone());
    let sec = PgSecondaryOps::new(pool.clone());
    let actor = make_temp_user(&pool, "cs", "ADMIN_SISTEM").await;

    let fas_id: Uuid = sqlx::query_scalar("SELECT id FROM cold_storage LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let kom_kode: String = sqlx::query_scalar("SELECT kode FROM komoditas LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Isolated synthetic stock lot so real seed lots are never touched.
    let lot_id: i64 = sqlx::query_scalar(
        "INSERT INTO stok_cold_storage (cold_storage_id, komoditas_kode, pemilik, volume_ton, risiko_food_loss, masuk_pada, kedaluwarsa_pada)
         VALUES ($1, $2, 'TestSuite', 10.0, 0.1, NOW(), NOW() + interval '30 days')
         RETURNING id",
    )
    .bind(fas_id)
    .bind(&kom_kode)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 1. Real Idempotency-Key commit replay must deduct ONLY ONCE (10.0 - 2.5 = 7.5).
    let idemp_key = format!("cs-idemp-{}", Uuid::new_v4().simple());
    let (bal1, replay1) = sec
        .transaksi_stok_idempotent_tx(lot_id, "KELUAR", 2.5, actor, Some("uji idemp"), Some(&idemp_key), None)
        .await
        .expect("first tx");
    assert_eq!(bal1, 7.5);
    assert!(!replay1);

    let (bal2, replay2) = sec
        .transaksi_stok_idempotent_tx(lot_id, "KELUAR", 2.5, actor, Some("uji idemp replay"), Some(&idemp_key), None)
        .await
        .expect("replay tx");
    assert!(replay2, "second call with same Idempotency-Key must replay");
    assert!((bal2 - 7.5).abs() < 1e-6, "replayed tx must not double-deduct stock");

    // 2. Efficient `UNNEST` batch insert into partitioned `telemetri_suhu` (`000127`).
    let t0 = Utc::now();
    let batch = vec![
        TelemetriBatchItem {
            fasilitas_id: fas_id,
            waktu: t0 - chrono::TimeDelta::seconds(1),
            suhu_c: -18.4,
            kelembapan_pct: Some(72.0),
            sumber: "SENSOR".into(),
        },
        TelemetriBatchItem {
            fasilitas_id: fas_id,
            waktu: t0,
            suhu_c: -18.2,
            kelembapan_pct: Some(71.5),
            sumber: "SENSOR".into(),
        },
    ];
    let inserted = ops11.ingest_telemetri_batch(&batch).await.expect("UNNEST insert");
    assert_eq!(inserted, 2);

    // Cleanup synthetic lot, transaction, and telemetry.
    let kode = format!("idemp:{}", &sha256_hex(idemp_key.as_bytes())[..40]);
    let _ = sqlx::query("DELETE FROM transaksi_stok WHERE kode = $1").bind(&kode).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM stok_cold_storage WHERE id = $1").bind(lot_id).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM telemetri_suhu WHERE fasilitas_id = $1 AND waktu >= $2 AND sumber = 'SENSOR'")
        .bind(fas_id)
        .bind(t0 - chrono::TimeDelta::seconds(2))
        .execute(&pool)
        .await;
    del_temp_user(&pool, actor).await;
}

#[tokio::test]
async fn intervensi_sod_and_concurrent_optimistic_lock_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops11 = PgOps1116::new(pool.clone());
    let sec = PgSecondaryOps::new(pool.clone());
    let user_a = make_temp_user(&pool, "inta", "OPS_MAHASISWA").await;
    let user_b = make_temp_user(&pool, "intb", "ADMIN_SISTEM").await;
    let kom_kode: String = sqlx::query_scalar("SELECT kode FROM komoditas LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let kab_kode: String = sqlx::query_scalar("SELECT kode FROM wilayah LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    let card_id = sec
        .create_intervensi_tx(
            "TEKANAN",
            "t-verifikasi",
            "Uji Parity Concurrency & SoD",
            &kom_kode,
            &kab_kode,
            "TINGGI",
            None,
            Some("testkit"),
            user_a,
            None,
        )
        .await
        .expect("create intervensi");

    // 1. Concurrent optimistic-lock check: two moves both expecting `versi = 1` -> exactly 1 succeeds, 1 conflicts!
    let ops_a = ops11.clone();
    let ops_b = ops11.clone();
    let (r1, r2) = tokio::join!(
        ops_a.move_intervensi_tahap_tx(card_id, "t-petakan", Some(1), user_a, Some("race-1"), None),
        ops_b.move_intervensi_tahap_tx(card_id, "t-logistik", Some(1), user_b, Some("race-2"), None),
    );
    let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
    let err_count = usize::from(r1.is_err()) + usize::from(r2.is_err());
    assert_eq!(ok_count, 1, "exactly one concurrent optimistic-lock move must win");
    assert_eq!(err_count, 1, "losing concurrent optimistic-lock move must fail with Conflict");

    // 2. SoD approval check: user A proposes approval, user A tries to approve -> rejected + DITOLAK audit, user B succeeds!
    let pid: i64 = sqlx::query_scalar(
        "INSERT INTO intervensi_persetujuan (intervensi_id, jenis, tahap_tujuan, status, diajukan_oleh)
         VALUES ($1, 'PINDAH_TAHAP', 't-fiskal', 'MENUNGGU', $2)
         RETURNING id",
    )
    .bind(card_id)
    .bind(user_a)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(ops11.decide_intervensi_persetujuan_tx(pid, true, user_a, Some("self"), None).await.is_err());
    ops11
        .decide_intervensi_persetujuan_tx(pid, true, user_b, Some("ok"), None)
        .await
        .expect("user B approval succeeds");

    let rejected: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE entitas = 'intervensi_persetujuan' AND entitas_id = $1 AND hasil = 'DITOLAK'",
    )
    .bind(pid.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(rejected >= 1);

    let _ = sqlx::query("DELETE FROM intervensi_persetujuan WHERE id = $1").bind(pid).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM intervensi_riwayat WHERE intervensi_id = $1").bind(card_id).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM intervensi WHERE id = $1").bind(card_id).execute(&pool).await;
    del_temp_user(&pool, user_a).await;
    del_temp_user(&pool, user_b).await;
}
