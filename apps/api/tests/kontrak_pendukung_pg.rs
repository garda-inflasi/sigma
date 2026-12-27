//! Audit trail, policy brief, field work and cold storage against PostgreSQL: the shapes the web reads and the rules behind them.

use std::sync::Arc;

use chrono::{Duration, NaiveDate, Utc};
use cold_storage::Volume;
use http_api::lapangan::{acuan_json, detail_tugas_json, kode_etik_json, persetujuan_json, tugas_json};
use kernel::{KernelError, Principal};
use lapangan::application::ports::inbound::{DetailTugasQuery, SelesaikanTugasCommand, SetujuiKodeEtikCommand, TugasSayaQuery};
use lapangan::application::{LapanganError, LapanganUseCases};
use lapangan::domain::tugas::{Cakupan, TugasId};
use policy_brief::{Konteks, PENYUSUN_TEMPLAT, render, susun_templat};
use object_store_adapter::foto::FotoLokal;
use postgres_primary::{
    AksiLot, AuditListQuery, AuditWriteEvent, CakupanPeran, DrafBrief, Pembacaan, PermintaanTransaksi, SaringStok, UbahFasilitas, UserListQuery, EKSPOR_PENGGUNA_MAKS_BARIS, PgAdminMasterOps, PgConfig, PgDomainRepo, PgG1Repo, PgOps0510, PgOps1116, PgWorkerOps,
    connect_pool, record_audit_tx, verify_audit_chain_live,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

async fn pool() -> Option<PgPool> {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return None;
    };
    Some(connect_pool(&PgConfig::new(url)).await.unwrap())
}

async fn orang(pool: &PgPool, peran: &str, kabupaten: Option<&str>) -> (Uuid, Principal) {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, kabupaten_kode)
         VALUES ($1, 'Uji Kontrak', $2, 'x', $3::peran, 'OPERASIONAL', 'AKTIF', 'Uji', $4)",
    )
    .bind(id)
    .bind(format!("kontrak-{id}@gardainflasi.local"))
    .bind(peran)
    .bind(kabupaten)
    .execute(pool)
    .await
    .unwrap();
    let principal = Principal {
        user_id: id.to_string(),
        role: peran.into(),
        permissions: vec![],
        session_id: None,
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    };
    (id, principal)
}

#[tokio::test]
async fn audit_rows_are_filtered_compared_and_exported() {
    let Some(pool) = pool().await else { return };
    let repo = PgDomainRepo::new(pool.clone());
    let (id, principal) = orang(&pool, "ADMIN_SISTEM", None).await;
    let jejak = format!("uji-{id}");
    let mut tx = pool.begin().await.unwrap();
    let baris = record_audit_tx(
        &mut tx,
        &AuditWriteEvent {
            correlation_id: Some(jejak.clone()),
            ip: Some("10.20.30.40".into()),
            sebelum: Some(json!({ "nama": "A", "telepon": "+6281234567890", "alamat": { "kota": "Sabang" } })),
            sesudah: Some(json!({ "nama": "A", "telepon": "+6281234999890", "alamat": { "kota": "=Langsa;1" } })),
            ..AuditWriteEvent::baru(Some(id), "UPDATE_USER", "pengguna", id.to_string())
        }
        .with_principal(Some(&principal)),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let saring = || AuditListQuery { correlation_id: Some(&jejak), limit: 10, ..AuditListQuery::default() };
    let (isi, total) = repo.list_audit_query(saring()).await.unwrap();
    assert_eq!((total, isi[0]["id"].as_str()), (1, Some(baris.to_string().as_str())));
    assert_eq!((&isi[0]["aktor_id"], &isi[0]["aktor_peran"]), (&json!(id), &json!("ADMIN_SISTEM")));
    assert!(isi[0].as_object().unwrap().values().all(|v| !v.is_null()) && isi[0].get("user_agent").is_none(), "{}", isi[0]);
    let kini = Utc::now();
    let jam = Duration::hours(1);
    for (dari, sebelum, n) in [(Some(kini - jam), Some(kini + jam), 1), (Some(kini + jam), None, 0), (None, Some(kini - jam), 0)] {
        assert_eq!(repo.list_audit_query(AuditListQuery { dari, sebelum, ..saring() }).await.unwrap().1, n);
    }
    let cari = jejak[..20].to_uppercase();
    assert_eq!(repo.list_audit_query(AuditListQuery { q: Some(&cari), ..saring() }).await.unwrap().1, 1, "search covers the correlation id");
    assert_eq!(repo.list_audit_query(AuditListQuery { peran: Some("OPS_MAHASISWA"), ..saring() }).await.unwrap().1, 0);

    let detail = repo.get_audit(&baris.to_string()).await.unwrap().unwrap();
    assert_eq!(
        detail["perubahan"],
        json!([
            { "path": "alamat.kota", "jenis": "DIUBAH", "sebelum": "Sabang", "sesudah": "=Langsa;1" },
            { "path": "telepon", "jenis": "DIUBAH", "sebelum": "+62********890", "sesudah": "+62********890" },
        ]),
        "a changed number stays visible as a change although both sides are masked"
    );
    assert_eq!(detail["sebelum"]["telepon"], "+62********890");
    assert!(repo.get_audit("TIDAK-ADA").await.unwrap().is_none());

    let (csv, n, terpotong) = repo.ekspor_audit(saring(), "correlation_id=x", Some(&principal)).await.unwrap();
    assert_eq!((n, terpotong, csv.lines().count()), (1, false, 2));
    assert!(csv.starts_with("\u{feff}waktu;aktor_nama;"), "{csv}");
    assert!(csv.contains(";10.20.x.x;") && !csv.contains("81234567890"), "{csv}");
    let (ekspor, _) =
        repo.list_audit_query(AuditListQuery { aksi: Some("EKSPOR_DATA"), aktor: Some(&id.to_string()), limit: 1, ..AuditListQuery::default() }).await.unwrap();
    assert_eq!(ekspor[0]["metadata"], json!({ "baris": 1, "terpotong": false, "query": "correlation_id=x" }));

    let laporan = verify_audit_chain_live(&pool).await.unwrap();
    assert!(laporan.valid, "{laporan:?}");
    PgWorkerOps::new(pool.clone()).run_audit_verifikasi("MANUAL").await.unwrap();
    let status = repo.audit_integritas().await.unwrap();
    let v = &status["verifikasi_terakhir"];
    assert_eq!((&v["status"], &v["pemicu"], &v["masalah_pertama"]), (&json!("VALID"), &json!("MANUAL"), &Value::Null), "{v}");
    assert_eq!(v["hash_akhir"].as_str().map(str::len), Some(64));
    let p = status["partisi"].as_array().unwrap();
    assert!(p.iter().all(|p| p["dari"].is_string() && p["sampai"].as_str() > p["dari"].as_str()), "{p:?}");
}

#[tokio::test]
async fn a_brief_uses_stored_figures_and_is_approved_by_someone_else() {
    let Some(pool) = pool().await else { return };
    let ops = PgOps1116::new(pool.clone());
    let bulan = NaiveDate::from_ymd_opt(2033, 4, 1).unwrap();
    let bersihkan = async || {
        for sql in [
            "DELETE FROM policy_brief_versi WHERE brief_id IN (SELECT id FROM policy_brief WHERE kode = 'PB-2033-04')",
            "DELETE FROM policy_brief WHERE kode = 'PB-2033-04'",
            "DELETE FROM harga_eksternal WHERE tanggal >= '2033-01-01'",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
    };
    bersihkan().await;
    let (kode, nama): (String, String) =
        sqlx::query_as("SELECT kode, nama FROM komoditas ORDER BY kode LIMIT 1").fetch_one(&pool).await.unwrap();
    let harga = |bulan, harga| pg_shared::HargaEksternalRow {
        komoditas_kode: kode.clone(),
        kabupaten_kode: "1171".into(),
        tanggal: NaiveDate::from_ymd_opt(2033, bulan, 5).unwrap(),
        harga,
    };
    pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &[harga(3, 10_000.0), harga(4, 12_500.0)]).await.unwrap();

    let konteks = Konteks::bangun(bulan, &ops.brief_data(bulan, true).await.unwrap());
    let nilai = |id: &str| konteks.cari(id).map(|f| f.nilai.clone());
    assert_eq!((nilai("HARGA_1_KOMODITAS"), nilai("HARGA_1_PERUBAHAN")), (Some(nama), Some("+25%".into())));
    assert!(konteks.cari("HARGA_1_RATA").unwrap().sumber.starts_with("harga_eksternal"));
    assert_eq!(nilai("EWS_TOTAL"), None, "no alerts that month, so the brief names no number of them");
    assert_eq!(nilai("INFLASI_YOY"), None, "demo figures do not reach production briefs");

    let konten = render(&susun_templat(&konteks), &konteks, PENYUSUN_TEMPLAT, None).unwrap();
    let draf = DrafBrief { konteks: &konteks, konten: &konten, llm: None };
    let (penulis, p_penulis) = orang(&pool, "MANAJER_PROGRAM", None).await;
    let (lain, p_lain) = orang(&pool, "MANAJER_PROGRAM", None).await;
    let brief = ops.brief_simpan(draf.clone(), penulis, &p_penulis).await.unwrap();
    assert_eq!((&brief["kode"], &brief["periode"], &brief["status"]), (&json!("PB-2033-04"), &json!("April 2033"), &json!("DRAF")));
    assert_eq!(brief["label_draf"], "Draf otomatis dari templat — wajib ditelaah manusia");
    assert_eq!(brief["konten"]["bagian"].as_array().unwrap().len(), 5);
    assert_eq!(brief["konten"]["lampiran"][0]["id"], "HARGA_1_KOMODITAS");
    ops.brief_simpan(draf.clone(), penulis, &p_penulis).await.unwrap();
    let detail = ops.brief_detail("PB-2033-04").await.unwrap().unwrap();
    let versi: Vec<_> = detail["riwayat_versi"].as_array().unwrap().iter().map(|v| v["versi"].as_i64().unwrap()).collect();
    assert_eq!((versi, detail["riwayat_versi"][0]["oleh"].as_str()), (vec![2, 1], Some("Uji Kontrak")));

    let ids = [brief["id"].as_str().unwrap().to_string()];
    assert_eq!(ops.brief_pindah(&ids, true, lain, &p_lain).await.unwrap(), 0, "a draft must be reviewed first");
    assert_eq!(ops.brief_pindah(&ids, false, penulis, &p_penulis).await.unwrap(), 1);
    assert!(!ops.brief_dapat_disusun(bulan).await.unwrap());
    assert!(matches!(ops.brief_simpan(draf, penulis, &p_penulis).await, Err(KernelError::Conflict(_))));
    assert_eq!(ops.brief_pindah(&ids, true, penulis, &p_penulis).await.unwrap(), 0, "not by its author");
    assert_eq!(ops.brief_pindah(&["PB-2033-04".into()], true, lain, &p_lain).await.unwrap(), 1);
    bersihkan().await;
}

fn cakupan(c: &CakupanPeran) -> Cakupan {
    Cakupan { semua: c.semua, kabupaten_kode: c.kabupaten_kode.clone(), pemilik_id: c.pemilik_id }
}

async fn terjangkau(uc: &LapanganUseCases, ids: &[i64], c: &CakupanPeran) -> usize {
    let ids: Vec<TugasId> = ids.iter().map(|id| TugasId::new(*id).unwrap()).collect();
    uc.jangkauan_tugas.jalankan(&ids, &cakupan(c)).await.unwrap()
}

async fn tandai_selesai(uc: &LapanganUseCases, ids: &[i64], c: &CakupanPeran, aktor_id: Uuid, p: &Principal) -> usize {
    let tugas_ids = ids.iter().map(i64::to_string).collect();
    let cmd = SelesaikanTugasCommand { aktor_id, pelaku: p.clone(), cakupan: cakupan(c), tugas_ids };
    uc.selesaikan_tugas.jalankan(cmd).await.unwrap().diperbarui.len()
}

async fn tugas_daftar(uc: &LapanganUseCases, c: &CakupanPeran) -> Vec<Value> {
    let semua = uc.tugas_saya.jalankan(TugasSayaQuery { cakupan: cakupan(c), status: None }).await.unwrap();
    semua.iter().map(tugas_json).collect()
}

async fn tugas_detail(uc: &LapanganUseCases, rujukan: &str, c: &CakupanPeran) -> Option<Value> {
    let query = DetailTugasQuery { cakupan: cakupan(c), rujukan: rujukan.into() };
    match uc.detail_tugas.jalankan(query).await {
        Ok((tugas, rincian)) => Some(detail_tugas_json(&tugas, &rincian)),
        Err(LapanganError::TugasTidakDitemukan) => None,
        Err(e) => panic!("{e}"),
    }
}

async fn kode_etik(uc: &LapanganUseCases, id: Uuid) -> Option<Value> {
    match uc.kode_etik_aktif.jalankan(id).await {
        Ok(k) => Some(kode_etik_json(&k)),
        Err(LapanganError::KodeEtikTidakAda) => None,
        Err(e) => panic!("{e}"),
    }
}

async fn setujui(uc: &LapanganUseCases, pengguna_id: Uuid, versi: &str, p: &Principal) -> Result<Value, LapanganError> {
    let cmd = SetujuiKodeEtikCommand { pengguna_id, pelaku: p.clone(), versi: versi.into() };
    uc.setujui_kode_etik.jalankan(cmd).await.map(|p| persetujuan_json(&p))
}

#[tokio::test]
async fn field_tasks_close_only_when_filled_and_within_the_scope() {
    let Some(pool) = pool().await else { return };
    let ops = PgOps0510::new(pool.clone());
    let uc = http_wiring::use_cases::lapangan(pool.clone(), None, Arc::new(FotoLokal::new(std::env::temp_dir())));
    let (petugas, principal) = orang(&pool, "OPS_MAHASISWA", Some("1171")).await;
    let tugas = async |kabupaten: &str, selesai: i32| -> i64 {
        sqlx::query_scalar(
            "INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, jumlah_selesai)
             VALUES ('Uji', (SELECT kode FROM pasar WHERE kabupaten_kode = $1 ORDER BY kode LIMIT 1), $2, '{}', 'KONSUMEN', NOW(), 2, $3) RETURNING id",
        )
        .bind(kabupaten)
        .bind(petugas)
        .bind(selesai)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let (penuh, kurang, jauh) = (tugas("1171", 2).await, tugas("1171", 1).await, tugas("1172", 2).await);
    let milik = CakupanPeran { pemilik_id: Some(petugas), ..CakupanPeran::closed() };
    let sabang = CakupanPeran { kabupaten_kode: Some("1172".into()), ..CakupanPeran::closed() };
    assert_eq!(terjangkau(&uc, &[penuh, kurang, jauh], &sabang).await, 1);
    assert_eq!(terjangkau(&uc, &[penuh], &CakupanPeran::closed()).await, 0);
    assert_eq!(tandai_selesai(&uc, &[penuh, jauh], &sabang, petugas, &principal).await, 1);
    assert_eq!(tandai_selesai(&uc, &[penuh, kurang, jauh], &milik, petugas, &principal).await, 1, "one is not filled");

    sqlx::query("UPDATE tugas_lapangan SET komoditas = '{BWM,BRS-MED}', kode = 'UJI-' || id WHERE id = $1").bind(kurang).execute(&pool).await.unwrap();
    let daftar = tugas_daftar(&uc, &milik).await;
    assert_eq!(daftar.len(), 3);
    assert_eq!(daftar[0]["id"], json!(kurang.to_string()), "open tasks come first");
    assert_eq!((&daftar[0]["komoditas"], &daftar[0]["terisi"]), (&json!(["BWM", "BRS-MED"]), &json!(1)));
    assert_eq!(daftar[0]["status"], "TERLAMBAT", "its deadline has passed");
    assert!(daftar[0]["pasar_nama"].is_string());
    assert!(tugas_daftar(&uc, &CakupanPeran::closed()).await.is_empty());
    let detail = tugas_detail(&uc, &kurang.to_string(), &milik).await.expect("own task");
    let kode: Vec<&Value> = detail["rincian_komoditas"].as_array().unwrap().iter().map(|r| &r["kode"]).collect();
    assert_eq!(kode, ["BWM", "BRS-MED"], "in the order of the task");
    assert_eq!(detail["rincian_komoditas"][0]["terisi"], false);
    let lewat_kode = tugas_detail(&uc, &format!("UJI-{kurang}"), &milik).await.unwrap();
    assert_eq!(lewat_kode["id"], detail["id"]);
    assert_eq!(tugas_detail(&uc, &jauh.to_string(), &milik).await.unwrap()["rincian_komoditas"], json!([]));
    for (rujukan, c) in [(kurang.to_string(), &sabang), (format!("0{kurang}"), &milik), ("-1".into(), &milik)] {
        assert_eq!(tugas_detail(&uc, &rujukan, c).await, None, "{rujukan}");
    }

    let kinerja = ops.lapangan_kinerja(&milik).await.unwrap();
    assert_eq!(kinerja.len(), 1, "a field worker sees only themselves");
    assert_eq!((&kinerja[0]["petugas_id"], &kinerja[0]["total_tugas"], &kinerja[0]["tugas_selesai"]), (&json!(petugas), &json!(3), &json!(2)));

    let sebelum = kode_etik(&uc, petugas).await.expect("seeded code of ethics");
    assert_eq!((&sebelum["sudah_setuju"], sebelum.get("disetujui_pada")), (&json!(false), None));
    let versi = sebelum["versi"].as_str().unwrap();
    let a = setujui(&uc, petugas, versi, &principal).await.unwrap();
    assert_eq!(a, setujui(&uc, petugas, versi, &principal).await.unwrap(), "agreeing twice is one agreement");
    assert_eq!(kode_etik(&uc, petugas).await.unwrap()["disetujui_pada"], a["disetujui_pada"]);
    assert!(matches!(setujui(&uc, petugas, "x", &principal).await, Err(LapanganError::KodeEtikVersiLama { .. })));

    let acuan = acuan_json(&uc.acuan.jalankan().await.unwrap());
    assert_eq!(acuan["toleransi"], 0.25);
    let (k, p) = (&acuan["komoditas"][0], &acuan["pasar"][0]);
    assert!(k["harga_acuan"].is_number() && p["lat"].is_number() && p["radius_meter"].is_number(), "{k} {p}");
    assert!(acuan["harga_acuan"].is_array());
    sqlx::query("DELETE FROM tugas_lapangan WHERE petugas_id = $1").bind(petugas).execute(&pool).await.unwrap();
}

#[tokio::test]
async fn stock_moves_between_facilities_and_never_exceeds_what_is_there() {
    let Some(pool) = pool().await else { return };
    let ops = PgOps1116::new(pool.clone());
    let (aktor, p) = orang(&pool, "MANAJER_PROGRAM", None).await;
    let tanda = &aktor.simple().to_string()[..8];
    let fasilitas = async |n: i32, kapasitas: i32| -> String {
        let kode = format!("UJI-{tanda}-{n}");
        sqlx::query(
            "INSERT INTO cold_storage (kode, nama, kabupaten_kode, lat, lng, kapasitas_ton, suhu_target_c, status)
             VALUES ($1, $1, '1171', 5.5, 95.3, $2, 4, 'OPERASIONAL')",
        )
        .bind(&kode)
        .bind(kapasitas)
        .execute(&pool)
        .await
        .unwrap();
        kode
    };
    let (a, b) = (fasilitas(1, 10).await, fasilitas(2, 5).await);
    let pemilik = format!("Uji_{tanda}%");
    let trx = async |m: PermintaanTransaksi, kunci: Option<&str>| ops.cs_transaksi(&m, kunci, aktor, &p).await;
    let kom: String = sqlx::query_scalar("SELECT kode FROM komoditas ORDER BY kode LIMIT 1").fetch_one(&pool).await.unwrap();
    let masuk = |ton| PermintaanTransaksi::Masuk {
        fasilitas: a.clone(), komoditas_kode: kom.clone(), pemilik: pemilik.clone(), volume_ton: ton, kedaluwarsa_pada: None, alasan: String::new(),
    };

    let kunci = format!("uji-{tanda}");
    let (isi, diulang) = trx(masuk(8.0), Some(&kunci)).await.unwrap();
    assert_eq!((&isi["volume_sisa_ton"], &isi["status_lot"], diulang), (&json!(8.0), &json!("AKTIF"), false));
    let (lagi, diulang) = trx(masuk(8.0), Some(&kunci)).await.unwrap();
    assert_eq!((&lagi["transaksi_id"], &lagi["lot_id"], diulang), (&isi["transaksi_id"], &isi["lot_id"], true), "a retry adds nothing");
    assert!(matches!(trx(masuk(2.5), None).await, Err(KernelError::Conflict(_))), "10 tons fit, 8 are taken");

    let lot_id: i64 = isi["lot_id"].as_str().unwrap().parse().unwrap();
    let pindah = |volume| PermintaanTransaksi::Pindah { lot_id, tujuan: b.clone(), volume, alasan: String::new() };
    let keluar = |lot_id, volume| PermintaanTransaksi::Keluar { lot_id, volume, alasan: "uji".into() };
    assert!(matches!(trx(pindah(Volume::Ton(6.0)), None).await, Err(KernelError::Conflict(_))), "the other one holds 5 tons");
    let (sebagian, _) = trx(pindah(Volume::Ton(3.0)), None).await.unwrap();
    assert_eq!(sebagian["volume_sisa_ton"], 5.0);
    let lot_baru: i64 = sebagian["lot_baru_id"].as_str().unwrap().parse().unwrap();
    assert!(matches!(trx(keluar(lot_id, Volume::Ton(5.5)), None).await, Err(KernelError::Conflict(_))));

    let cari = format!("uji_{tanda}%");
    let saring = SaringStok { q: Some(&cari), urut: Some("volume"), menurun: true, page: 1, limit: 1, ..SaringStok::default() };
    let d = ops.cs_daftar(&saring).await.unwrap();
    assert_eq!((&d["meta"]["total"], &d["meta"]["total_pages"], &d["meta"]["volume_hasil_ton"]), (&json!(2), &json!(2), &json!(8.0)));
    assert_eq!(d["stok"][0]["id"], json!(lot_id.to_string()), "largest first");
    let d = ops.cs_daftar(&SaringStok { fasilitas: Some(&b), page: 1, limit: 10, ..SaringStok::default() }).await.unwrap();
    assert_eq!((d["stok"].as_array().unwrap().len(), &d["stok"][0]["id"]), (1, &json!(lot_baru.to_string())));
    let d = ops.cs_daftar(&SaringStok { fasilitas: Some("TIDAK-ADA"), page: 1, limit: 10, ..SaringStok::default() }).await.unwrap();
    assert_eq!(d["meta"]["total"], 0);

    let ubah = |kapasitas_ton, suhu_min_c| UbahFasilitas { kapasitas_ton, suhu_min_c, ..UbahFasilitas::default() };
    assert!(matches!(ops.cs_ubah(&a, &ubah(Some(4), None), &p).await, Err(KernelError::Conflict(_))), "5 tons are stored");
    let f = ops.cs_ubah(&a, &ubah(Some(20), Some(1.0)), &p).await.unwrap();
    assert_eq!((&f["kapasitas_ton"], &f["terisi_ton"], &f["batas_min_c"], &f["batas_maks_c"]), (&json!(20), &json!(5.0), &json!(1), &json!(6)));

    let kini = Utc::now();
    let baca = |menit, suhu_c| Pembacaan { fasilitas: a.clone(), waktu: kini - Duration::minutes(menit), suhu_c, kelembapan_pct: None, sumber: "MANUAL".into() };
    let t = ops.cs_telemetri(&[baca(5, 9.0), baca(9, 4.0)], &p).await.unwrap();
    assert_eq!((&t["diterima"], &t["duplikat"], &t["lot_risiko_diperbarui"]), (&json!(2), &json!(0), &json!(1)));
    assert_eq!(t["di_luar_rentang"][0]["batas_maks_c"], 6.0);
    let t = ops.cs_telemetri(&[baca(5, 9.0)], &p).await.unwrap();
    assert_eq!((&t["diterima"], &t["duplikat"], &t["lot_risiko_diperbarui"]), (&json!(0), &json!(1), &json!(0)), "sent twice, counted once");
    let detail = ops.cs_detail(&a, 48, true).await.unwrap().unwrap();
    assert_eq!((&detail["fasilitas"]["suhu_aktual_c"], &detail["fasilitas"]["alarm_suhu"]), (&json!(9), &json!(true)));
    let luar: Vec<_> = detail["telemetri"].as_array().unwrap().iter().map(|t| t["di_luar_rentang"].as_bool().unwrap()).collect();
    assert_eq!(luar, [false, true], "oldest first");
    assert_eq!(detail["stok"][0]["risiko_food_loss"], 0.2, "0.05 at the start, 3 degrees too warm");
    assert_eq!((detail["transaksi"].as_array().unwrap().len(), &detail["transaksi"][0]["fasilitas_tujuan_kode"]), (2, &json!(b)));

    let r = ops.cs_bulk(AksiLot::TandaiPrioritasJual, &[lot_id, i64::MAX], aktor, &p).await.unwrap();
    assert_eq!((&r["berhasil"], &r["gagal"], &r["rincian"][1]["berhasil"]), (&json!(1), &json!(1), &json!(false)));
    let r = ops.cs_bulk(AksiLot::Buang, &[lot_id, lot_baru], aktor, &p).await.unwrap();
    assert_eq!((&r["berhasil"], &r["volume_ton"]), (&json!(2), &json!(8.0)));
    assert!(matches!(trx(keluar(lot_id, Volume::Semua), None).await, Err(KernelError::Conflict(_))), "the lot is empty");
    assert!(ops.cs_detail("TIDAK-ADA", 48, true).await.unwrap().is_none());

    for sql in [
        "DELETE FROM transaksi_stok WHERE oleh_id = (SELECT id FROM pengguna WHERE id::text = $1)",
        "DELETE FROM cold_storage WHERE kode LIKE 'UJI-' || left(replace($1, '-', ''), 8) || '-%'",
    ] {
        sqlx::query(sql).bind(aktor.to_string()).execute(&pool).await.unwrap();
    }
}

#[tokio::test]
async fn a_region_without_a_balance_is_unknown_and_the_cycle_reason_follows_the_web_contract() {
    let Some(pool) = pool().await else { return };
    let bersih = || async {
        sqlx::raw_sql(
            "DELETE FROM siklus_ekonomi WHERE wilayah_kode = '99';
             DELETE FROM provinsi WHERE kode = '99';
             DELETE FROM kabupaten WHERE kode = '1199'",
        )
            .execute(&pool)
            .await
            .unwrap();
    };
    bersih().await;
    sqlx::raw_sql(
        "INSERT INTO kabupaten (kode, nama, provinsi_kode, jenis, ibukota, lat, lng)
         SELECT '1199', 'UJI', provinsi_kode, jenis, ibukota, lat, lng FROM kabupaten WHERE kode = '1171';
         INSERT INTO provinsi (kode, nama) VALUES ('99', 'UJI')",
    )
        .execute(&pool)
        .await
        .unwrap();
    let alasan = json!({
        "ringkasan": "uji",
        "pemicu": [{ "aturan": "SKL-X", "siklus": "TEKANAN", "indikator": "ALERT_EWS", "nilai": 2.0, "ambang": 1.0,
                     "satuan": "alert", "prioritas": 10, "rujukan": [] }],
        "ditekan": []
    });
    sqlx::query(
        "INSERT INTO siklus_ekonomi (wilayah_kode, siklus, mulai_pada, otomatis, alasan)
         VALUES ('99', 'TEKANAN', now(), true, $1)",
    )
    .bind(&alasan)
    .execute(&pool)
    .await
    .unwrap();

    let wilayah = PgOps1116::new(pool.clone()).spasial_wilayah(true).await.unwrap();
    let siklus = PgG1Repo::new(pool.clone()).get_siklus_aktif("99").await.unwrap().unwrap();
    bersih().await;

    let uji = wilayah.iter().find(|w| w["kode"] == "1199").unwrap();
    assert_eq!((uji["status"].as_str(), uji["komoditas"].as_str()), (Some("tanpa_data"), Some("")));
    let pemicu = &siklus.alasan.unwrap()["pemicu"][0];
    assert_eq!((pemicu["siklus"].as_str(), pemicu["rincian"].as_str()), (Some("tekanan"), Some("")));
}

#[tokio::test]
async fn csv_import_creates_invitations_or_nothing() {
    let Some(pool) = pool().await else { return };
    let ops = PgAdminMasterOps::new(pool.clone());
    let (_, principal) = orang(&pool, "ADMIN_SISTEM", None).await;
    let token = || Uuid::new_v4().to_string();
    let (a, b) = (format!("impor-{}@gardainflasi.local", token()), format!("impor-{}@gardainflasi.local", token()));

    let csv = format!("nama,email,peran,lembaga\nUji Satu,{a},OPS_MAHASISWA,Uji\nUji Dua,bukan-email,OPS_MAHASISWA,Uji\n");
    let (laporan, undangan) =
        ops.import_users_csv_with_options_tx(&csv, false, true, token, Some(&principal)).await.unwrap();
    assert_eq!((laporan["dibuat"].as_u64(), laporan["galat"].as_u64()), (Some(1), Some(1)));
    assert_eq!(undangan.len(), 1);
    let hash: String = sqlx::query_scalar("SELECT token_hash::text FROM undangan_pengguna WHERE user_id = $1")
        .bind(undangan[0].user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hash.trim(), security::sha256_hex(undangan[0].token.as_bytes()));

    // Baris kedua ditolak basis data (kabupaten tidak ada): baris pertama tidak boleh dilaporkan dibuat.
    let csv = format!("nama,email,peran,lembaga,kabupaten_kode\nUji Tiga,{b},OPS_MAHASISWA,Uji,\nUji Empat,x{b},OPS_MAHASISWA,Uji,9999\n");
    let hasil = ops.import_users_csv_with_options_tx(&csv, false, true, token, Some(&principal)).await;
    assert!(matches!(hasil, Err(KernelError::Validation(_))));
    let ada: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pengguna WHERE email = $1)")
        .bind(&b)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!ada);
}

#[tokio::test]
async fn user_export_contains_only_the_selection_and_is_audited() {
    let Some(pool) = pool().await else { return };
    let ops = PgAdminMasterOps::new(pool.clone());
    let (admin, principal) = orang(&pool, "ADMIN_SISTEM", None).await;
    let (terpilih, _) = orang(&pool, "OPS_MAHASISWA", None).await;
    let saring = UserListQuery { ids: Some(&[terpilih]), limit: EKSPOR_PENGGUNA_MAKS_BARIS, ..Default::default() };
    let (items, total) = PgDomainRepo::new(pool.clone()).list_users_query(saring).await.unwrap();
    assert_eq!((items.len(), total), (1, 1));

    let csv = ops.export_users_csv(&items, json!({ "jumlah_id": 1 }), Some(&principal)).await.unwrap();
    assert!(csv.starts_with("\u{feff}id;nama;email;peran;"));
    assert!(csv.contains(&terpilih.to_string()) && !csv.contains(&admin.to_string()));
    let tercatat: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'EKSPOR_DATA' AND entitas = 'pengguna' AND aktor_id = $1",
    )
    .bind(admin)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tercatat, 1);
}
