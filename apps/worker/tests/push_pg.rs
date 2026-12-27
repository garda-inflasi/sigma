#![allow(clippy::expect_used, clippy::unwrap_used)]
//! From an event in the outbox to a phone: relay, claim, delivery and what stops it. Needs `TEST_DATABASE_URL`.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use kernel::FixedClock;
use ::notifikasi::application::pengirim;
use ::notifikasi::application::ports::inbound::HasilPutaran;
use ::notifikasi::application::ports::outbound::{AntreanPush, GalatPush, Kiriman, Klaim, PengirimPush};
use ::notifikasi::domain::push::JamTenang;
use lapangan::application::ports::outbound::PenyimpananFoto;
use object_store_adapter::S3ArchiveReader;
use object_store_adapter::foto::FotoS3;
use pg_app::repos::notifikasi::PgNotifikasi;
use postgres_primary::PgWorkerOps;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Remembers what was sent; the token decides the answer.
#[derive(Default)]
struct Hp(Mutex<Vec<(String, String, String, Uuid)>>);

#[async_trait]
impl PengirimPush for Hp {
    fn is_aktif(&self) -> bool {
        true
    }

    async fn kirim(&self, k: &Kiriman<'_>) -> Result<(), GalatPush> {
        let isi = format!("{} {}", k.isi.judul, k.isi.teks);
        self.0.lock().unwrap().push((k.token.buka().into(), format!("{} {}", k.jenis.nama(), k.id), isi, k.kunci));
        match k.token.buka() {
            t if t.starts_with("mati") => Err(GalatPush::TokenMati),
            t if t.starts_with("sibuk") => Err(GalatPush::Sementara { sebab: "sibuk".into(), tunggu: None }),
            _ => Ok(()),
        }
    }
}

impl Hp {
    fn ke(&self, token: &str) -> Vec<String> {
        self.0.lock().unwrap().iter().filter(|k| k.0 == token).map(|k| k.1.clone()).collect()
    }
}

struct Uji {
    pool: PgPool,
    pasar: String,
}

impl Uji {
    /// An officer with a phone. The session is a refresh token as sign-in writes it.
    async fn petugas(&self, awal: &str) -> (Uuid, Uuid, String) {
        let (uid, sesi) = (Uuid::new_v4(), Uuid::new_v4());
        sqlx::query(
            "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
             VALUES ($1, 'Uji Push', $1::text || '@gardainflasi.local', 'x', 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji')",
        )
        .bind(uid)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO refresh_tokens (user_id, token_hash, family_id, expires_at, klien)
             VALUES ($1, $2::text, $2, NOW() + interval '30 days', 'MOBILE')",
        )
        .bind(uid)
        .bind(sesi)
        .execute(&self.pool)
        .await
        .unwrap();
        // Before the phone, so that the code of ethics is never announced to it.
        self.sql("INSERT INTO persetujuan_kode_etik (user_id, versi) SELECT $1, versi FROM kode_etik WHERE aktif", uid).await;
        (uid, sesi, self.hp(uid, sesi, awal).await)
    }

    async fn hp(&self, uid: Uuid, sesi: Uuid, awal: &str) -> String {
        let token = format!("{awal}:{}", Uuid::new_v4());
        sqlx::query(
            "INSERT INTO perangkat_push (pengguna_id, sesi_id, perangkat_id, platform, token)
             VALUES ($1, $2, gen_random_uuid(), 'android', $3)",
        )
        .bind(uid)
        .bind(sesi)
        .bind(&token)
        .execute(&self.pool)
        .await
        .unwrap();
        token
    }

    async fn entri(&self, uid: Uuid, status: &str) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada, status, alasan_penolakan)
             VALUES ($1, $1, 'KONSUMEN', 1000, 'kg', $2, NOW(), $3::status_entri, 'uji') RETURNING id",
        )
        .bind(&self.pasar)
        .bind(uid)
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn tugas(&self, uid: Uuid, tenggat: DateTime<Utc>) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target)
             VALUES ('Uji', $1, $2, '{}', 'KONSUMEN', $3, 1) RETURNING id",
        )
        .bind(&self.pasar)
        .bind(uid)
        .bind(tenggat)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn peristiwa(&self, jenis: &str, payload: Value) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload) VALUES ($1, $2, 'uji', '1', $3)",
        )
        .bind(id)
        .bind(jenis)
        .bind(payload)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    async fn relay(&self) {
        let ops = PgWorkerOps::new(self.pool.clone());
        while ops.run_outbox_relay_once(7_301, 200).await.unwrap().is_some_and(|r| r.picked > 0) {}
    }

    async fn putar(&self, hp: &Arc<Hp>, kini: DateTime<Utc>) -> HasilPutaran {
        let pg = Arc::new(PgNotifikasi::new(self.pool.clone()));
        pengirim(pg, hp.clone(), Arc::new(FixedClock(kini)), JamTenang::parse("21:00-06:00")).jalankan().await.unwrap()
    }

    async fn status(&self, token: &str) -> Vec<(String, i32)> {
        sqlx::query_as(
            "SELECT n.status, n.percobaan FROM notifikasi_perangkat n JOIN perangkat_push p ON p.id = n.perangkat_push_id
              WHERE p.token = $1 ORDER BY n.id",
        )
        .bind(token)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn sql(&self, sql: &str, id: impl for<'q> sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send) {
        sqlx::query(sql).bind(id).execute(&self.pool).await.unwrap();
    }
}

async fn siapkan() -> Option<Uji> {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return None;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let pasar = format!("UJI-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let uji = Uji { pool, pasar };
    uji.sql("INSERT INTO pasar (kode, nama, kabupaten_kode, lat, lng) VALUES ($1, $1, '1171', 5.55, 95.32)", uji.pasar.clone()).await;
    uji.sql(
        "INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari) VALUES ($1, $1, 'kg', 'UJI', 1, 7)",
        uji.pasar.clone(),
    )
    .await;
    Some(uji)
}

fn untuk(uid: Uuid, ids: &[i64]) -> Value {
    json!({ "pengguna_id": uid, "rujukan": ids.iter().map(i64::to_string).collect::<Vec<_>>() })
}

/// One test: rounds claim whatever is waiting in the database, also from a test next to it.
#[tokio::test]
async fn events_reach_the_phones_they_are_for_pg() {
    let Some(u) = siapkan().await else { return };
    // Tomorrow, so that everything written now is due.
    let besok = (Utc::now() + Duration::days(1)).date_naive();
    let siang = besok.and_hms_opt(5, 0, 0).unwrap().and_utc();
    let malam = besok.and_hms_opt(15, 0, 0).unwrap().and_utc();
    let hp = Arc::new(Hp::default());

    let (a, sesi_a, token_a) = u.petugas("baik").await;
    let (b, _, token_b) = u.petugas("sibuk").await;
    let (c, _, token_c) = u.petugas("mati").await;
    let (d, sesi_d, token_d) = u.petugas("keluar").await;
    let topik_lain = u.hp(a, sesi_a, "topik").await;
    u.sql("UPDATE perangkat_push SET topik = '{KODE_ETIK_BARU}' WHERE token = $1", topik_lain.clone()).await;

    let mut kunci = Vec::new();
    let mut entri = Vec::new();
    for uid in [a, b, c, d] {
        let ids = [u.entri(uid, "DITOLAK").await, u.entri(uid, "DITOLAK").await];
        kunci.push(u.peristiwa("HARGA_DITOLAK", untuk(uid, &ids)).await);
        entri.push(ids);
    }
    // Settled before it could be sent.
    let beres = u.entri(a, "DIAJUKAN").await;
    u.peristiwa("HARGA_KONFLIK", untuk(a, &[beres])).await;
    // Broken or unknown events are kept aside and do not stop the others.
    let rusak = [
        u.peristiwa("HARGA_KONFLIK", json!({ "rujukan": ["1"] })).await,
        u.peristiwa("HARGA_DITOLAK", json!({ "pengguna_id": a })).await,
        u.peristiwa("BELUM_ADA", json!({})).await,
    ];
    u.relay().await;
    let tersisa: Vec<String> = sqlx::query_scalar("SELECT status FROM outbox WHERE event_id = ANY($1) AND attempts = 1")
        .bind(rusak.as_slice())
        .fetch_all(&u.pool)
        .await
        .unwrap();
    assert_eq!(tersisa, ["PENDING"; 3]);

    // A task handed to somebody else before the phone heard of it.
    let (e, _, token_e) = u.petugas("tugas").await;
    let [tetap, pindah] = [u.tugas(e, siang + Duration::days(3)).await, u.tugas(e, siang + Duration::days(3)).await];
    for id in [tetap, pindah] {
        u.peristiwa("TUGAS_BARU", untuk(e, &[id])).await;
    }
    u.relay().await;
    u.sql("UPDATE tugas_lapangan SET petugas_id = (SELECT id FROM pengguna WHERE nama <> 'Uji' LIMIT 1) WHERE id = $1", pindah).await;

    // At night only the deadline goes out.
    let tugas = u.tugas(a, malam + Duration::minutes(30)).await;
    let selesai = u.tugas(a, malam + Duration::minutes(40)).await;
    let nanti = u.tugas(a, malam + Duration::hours(3)).await;
    u.putar(&hp, malam).await;
    u.relay().await;
    u.sql("UPDATE tugas_lapangan SET status = 'SELESAI', selesai_pada = NOW() WHERE id = $1", selesai).await;
    u.putar(&hp, malam).await;
    u.relay().await;
    u.putar(&hp, malam).await;
    assert_eq!(hp.ke(&token_a), [format!("TUGAS_TENGGAT {tugas}")], "once, not the finished one or {nanti}");
    assert!(hp.ke(&token_b).is_empty() && hp.ke(&token_e).is_empty());

    // In the morning the rest follows, except where the session has ended.
    let pagi = siang + Duration::days(1);
    u.sql("UPDATE refresh_tokens SET expires_at = NOW() - interval '1 minute' WHERE family_id = $1", sesi_d).await;
    u.putar(&hp, pagi).await;
    assert_eq!(hp.ke(&token_a), [format!("TUGAS_TENGGAT {tugas}"), format!("HARGA_DITOLAK {}", entri[0][0])]);
    assert!(hp.ke(&topik_lain).is_empty());
    assert_eq!(hp.ke(&token_e), [format!("TUGAS_BARU {tetap}")]);
    let harap = [("TERKIRIM", 1), ("DIBATALKAN", 0)];
    assert_eq!(u.status(&token_e).await, harap.map(|(s, n)| (s.to_owned(), n)));
    let status = u.status(&token_a).await;
    let harap = [("TERKIRIM", 1), ("DIBATALKAN", 0), ("TERKIRIM", 1), ("DIBATALKAN", 0)];
    assert_eq!(status, harap.map(|(s, n)| (s.to_owned(), n)));
    assert_eq!(u.status(&token_d).await, [("DIBATALKAN".to_owned(), 0)]);
    assert!(hp.ke(&token_d).is_empty());

    // An unknown token is forgotten, and nothing is tried again.
    let ada: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM perangkat_push WHERE token = $1)")
        .bind(&token_c)
        .fetch_one(&u.pool)
        .await
        .unwrap();
    assert!(!ada);

    // A busy service is tried five times, later each time, always with the same key.
    assert_eq!(u.status(&token_b).await, [("MENUNGGU".to_owned(), 1)]);
    u.putar(&hp, pagi + Duration::seconds(59)).await;
    assert_eq!(hp.ke(&token_b).len(), 1, "too early");
    for n in 1..=5 {
        u.putar(&hp, pagi + Duration::minutes(20 * n)).await;
    }
    assert_eq!(u.status(&token_b).await, [("GAGAL".to_owned(), 5)]);
    {
        let semua = hp.0.lock().unwrap();
        assert!(semua.iter().filter(|k| k.0 == token_b).all(|k| k.3 == kunci[1]));
        for rahasia in ["1000", "Uji", u.pasar.as_str()] {
            assert!(semua.iter().all(|k| !k.2.contains(rahasia)), "{rahasia}");
        }
    }

    // A worker that dies while sending leaves the notification to the next one.
    let ids = [u.entri(a, "DITOLAK").await];
    u.peristiwa("HARGA_DITOLAK", untuk(a, &ids)).await;
    u.relay().await;
    let pg = PgNotifikasi::new(u.pool.clone());
    let k = Klaim { kini: pagi, hanya_mendesak: false, batas: 50, sewa_sampai: pagi + Duration::minutes(10) };
    let diambil = pg.klaim(&k).await.unwrap();
    assert!(diambil.iter().any(|p| p.token.buka() == token_a));
    assert!(pg.klaim(&k).await.unwrap().iter().all(|p| p.token.buka() != token_a), "held by the first worker");
    u.putar(&hp, pagi + Duration::minutes(11)).await;
    assert_eq!(hp.ke(&token_a).last(), Some(&format!("HARGA_DITOLAK {}", ids[0])));
    assert_eq!(u.status(&token_a).await.last(), Some(&("TERKIRIM".to_owned(), 2)));

    // The cleaning job forgets the phone whose session is over, and only that one.
    PgWorkerOps::new(u.pool.clone()).run_auth_pembersihan(7_302, 90, 7, 1000).await.unwrap().unwrap();
    let sisa: Vec<String> = sqlx::query_scalar("SELECT token FROM perangkat_push WHERE token = ANY($1)")
        .bind(vec![token_a.clone(), token_d])
        .fetch_all(&u.pool)
        .await
        .unwrap();
    assert_eq!(sisa, [token_a]);
}

#[tokio::test]
async fn a_new_code_of_ethics_is_announced_once_to_who_has_not_agreed_pg() {
    let Some(u) = siapkan().await else { return };
    let ((baru, _, belum), (_, _, sudah)) = (u.petugas("a").await, u.petugas("b").await);
    u.sql("DELETE FROM persetujuan_kode_etik WHERE user_id = $1", baru).await;
    let versi: String = sqlx::query_scalar("SELECT versi FROM kode_etik WHERE aktif ORDER BY dibuat_pada DESC LIMIT 1")
        .fetch_one(&u.pool)
        .await
        .unwrap();
    let id = u.peristiwa("KODE_ETIK_BARU", json!({ "rujukan": [versi] })).await;
    u.relay().await;
    let penerima: Vec<String> = sqlx::query_scalar(
        "SELECT p.token FROM notifikasi_perangkat n JOIN perangkat_push p ON p.id = n.perangkat_push_id
          WHERE n.event_id = $1 AND p.token = ANY($2)",
    )
    .bind(id)
    .bind(vec![belum.clone(), sudah])
    .fetch_all(&u.pool)
    .await
    .unwrap();
    assert_eq!(penerima, [belum]);

    let pg = PgNotifikasi::new(u.pool.clone());
    let kini = Utc::now();
    let jumlah = async || -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM outbox WHERE event_type = 'KODE_ETIK_BARU' AND aggregate_id = $1")
            .bind(&versi)
            .fetch_one(&u.pool)
            .await
            .unwrap()
    };
    for _ in 0..2 {
        pg.ingatkan(kini, kini).await.unwrap();
        assert_eq!(jumlah().await, 1);
    }
}

#[tokio::test]
async fn only_photos_past_their_time_are_removed_and_the_price_stays_pg() {
    let Some(u) = siapkan().await else { return };
    let (uid, _, _) = u.petugas("foto").await;
    let entri = u.entri(uid, "DIVALIDASI").await;
    let s3 = S3ArchiveReader::in_memory("uji");
    let foto: Arc<dyn PenyimpananFoto> = Arc::new(FotoS3::new(&s3));
    let awal = Uuid::new_v4();
    let kunci = |umur: &str| format!("{awal}-{umur}.jpg");
    for umur in ["41", "39"] {
        for k in [kunci(umur), format!("{awal}-{umur}.thumb.jpg")] {
            foto.simpan(&k, b"isi"[..].into()).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO lampiran_entri (entri_id, lokasi_objek, mime, ukuran, checksum, dibuat_pada)
             VALUES ($1, $2, 'image/jpeg', 3, $2, NOW() - ($3 || ' days')::interval)",
        )
        .bind(entri)
        .bind(kunci(umur))
        .bind(umur)
        .execute(&u.pool)
        .await
        .unwrap();
    }
    // Old too, but nobody has judged the price yet: its evidence stays.
    let menunggu = u.entri(uid, "DIAJUKAN").await;
    let bukti = format!("{awal}-menunggu.jpg");
    foto.simpan(&bukti, b"isi"[..].into()).await.unwrap();
    sqlx::query(
        "INSERT INTO lampiran_entri (entri_id, lokasi_objek, mime, ukuran, checksum, dibuat_pada)
         VALUES ($1, $2, 'image/jpeg', 3, $2, NOW() - INTERVAL '400 days')",
    )
    .bind(menunggu)
    .bind(&bukti)
    .execute(&u.pool)
    .await
    .unwrap();

    // Off, as it is without the variable: nothing is touched.
    assert_eq!(worker::foto::retensi_env(), Ok(None));
    let mati = worker::foto::putaran(&u.pool).await.unwrap();
    assert_eq!(mati, serde_json::json!({ "retensi": "mati" }));
    for k in [kunci("41"), kunci("39"), bukti.clone()] {
        assert!(foto.ambil(&k).await.unwrap().is_some(), "{k}");
    }

    let hasil = worker::foto::hapus(&u.pool, foto.clone(), 40).await.unwrap();
    assert!(hasil["dihapus"].as_u64() >= Some(1), "{hasil}");
    let sisa: Vec<String> = sqlx::query_scalar("SELECT lokasi_objek FROM lampiran_entri WHERE entri_id = $1")
        .bind(entri)
        .fetch_all(&u.pool)
        .await
        .unwrap();
    assert_eq!(sisa, [kunci("39")]);
    assert_eq!(foto.ambil(&kunci("41")).await, Ok(None));
    assert_eq!(foto.ambil(&format!("{awal}-41.thumb.jpg")).await, Ok(None));
    assert!(foto.ambil(&kunci("39")).await.unwrap().is_some());
    assert!(foto.ambil(&bukti).await.unwrap().is_some());
    let ada: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entri_harga WHERE id = $1)").bind(entri).fetch_one(&u.pool).await.unwrap();
    assert!(ada);
    let jejak: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE aksi = 'FOTO_RETENSI'").fetch_one(&u.pool).await.unwrap();
    assert!(jejak >= 1);
}
