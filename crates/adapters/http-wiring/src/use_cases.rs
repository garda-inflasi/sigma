//! Use cases of the contexts that have been moved, over their PostgreSQL adapters.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use harga::application::ports::inbound::{HasilKirim, KirimHarga, KirimHargaCommand};
use harga::application::{HargaDeps, HargaError, HargaUseCases};
use http_api::G1LiveDeps;
use gambar::GambarAdapter;
use kernel::{RepoError, SystemClock};
use lapangan::application::ports::outbound::{CacheAcuan, PenyimpananFoto};
use lapangan::application::{LapanganDeps, LapanganUseCases};
use lapangan::domain::acuan::Acuan;
use object_store_adapter::foto::{FotoLokal, FotoS3};
use pg_app::repos::harga::PgHarga;
use notifikasi::application::NotifikasiUseCases;
use pg_app::repos::lapangan::PgLapangan;
use pg_app::repos::notifikasi::PgNotifikasi;
use redis_adapter::RedisAdapter;
use sqlx::PgPool;

/// Longest one price of a queue may take. The limit of the route is longer than its last start plus this.
const BATAS_PER_ITEM: Duration = Duration::from_secs(8);

/// A price that waits too long, for a lock or a connection, is reported as not stored, and the queue goes on
/// living. When it was stored after all, sending it again finds it by its key.
struct Berbatas(Arc<dyn KirimHarga>);

#[async_trait]
impl KirimHarga for Berbatas {
    async fn jalankan(&self, cmd: KirimHargaCommand) -> Result<HasilKirim, HargaError> {
        tokio::time::timeout(BATAS_PER_ITEM, self.0.jalankan(cmd))
            .await
            .unwrap_or_else(|_| Err(RepoError::Unavailable("satu kiriman terlalu lama".into()).into()))
    }
}

pub fn harga(pool: PgPool) -> HargaUseCases {
    let pg = Arc::new(PgHarga::new(pool));
    harga::application::build(HargaDeps { uow: pg.clone(), queries: pg, clock: Arc::new(SystemClock), batasi: Some(|k| Arc::new(Berbatas(k))) })
}

const KUNCI_ACUAN: &str = "lapangan:acuan:v1";
const UMUR_ACUAN_DETIK: u64 = 60;

struct AcuanRedis(Arc<RedisAdapter>);

#[async_trait]
impl CacheAcuan for AcuanRedis {
    async fn ambil(&self) -> Option<Acuan> {
        serde_json::from_str(&self.0.get_string(KUNCI_ACUAN).await?).ok()
    }

    async fn simpan(&self, acuan: &Acuan) {
        if let Ok(teks) = serde_json::to_string(acuan) {
            self.0.set_string_ex(KUNCI_ACUAN, &teks, UMUR_ACUAN_DETIK).await;
        }
    }
}

/// The bucket when there is one, otherwise a folder.
fn penyimpanan_foto(deps: &G1LiveDeps) -> Arc<dyn PenyimpananFoto> {
    match &deps.s3 {
        Some(s3) => Arc::new(FotoS3::new(s3)),
        None => Arc::new(FotoLokal::new(deps.upload_dir.clone().unwrap_or_else(|| "./uploads/lapangan".into()))),
    }
}

pub fn lapangan(
    pool: PgPool,
    redis: Option<Arc<RedisAdapter>>,
    penyimpanan: Arc<dyn PenyimpananFoto>,
) -> LapanganUseCases {
    let pg = Arc::new(PgLapangan::new(pool));
    let cache = redis.map(|r| Arc::new(AcuanRedis(r)) as Arc<dyn CacheAcuan>);
    lapangan::application::build(LapanganDeps {
        tugas: pg.clone(),
        uow: pg.clone(),
        kelola: pg.clone(),
        penerima: pg.clone(),
        kinerja: pg.clone(),
        acuan: pg.clone(),
        kode_etik: pg.clone(),
        kode_etik_uow: pg.clone(),
        foto: pg.clone(),
        foto_uow: pg,
        penyimpanan,
        gambar: Arc::new(GambarAdapter::default()),
        cache,
        clock: Arc::new(SystemClock),
    })
}

pub fn notifikasi(pool: PgPool) -> NotifikasiUseCases {
    notifikasi::application::build(Arc::new(PgNotifikasi::new(pool)))
}

/// Fill in the use cases that are not there yet, from the database pool of the old operations.
pub fn lengkapi(mut deps: G1LiveDeps) -> G1LiveDeps {
    if let Some(ops) = &deps.ops_05_10 {
        let (pool, redis) = (ops.pool(), deps.redis.clone());
        deps.harga.get_or_insert_with(|| harga(pool.clone()));
        deps.notifikasi.get_or_insert_with(|| notifikasi(pool.clone()));
        let foto = penyimpanan_foto(&deps);
        deps.lapangan.get_or_insert_with(|| lapangan(pool.clone(), redis, foto));
    }
    if deps.identitas.is_none() {
        deps.identitas = crate::identitas::identitas(&deps);
    }
    deps
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use kernel::{Clock, FixedClock};
    use lapangan::domain::acuan::{BahanAcuan, PasarAcuan};
    use lapangan::testing::LapanganMemori;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Enough of Redis for `GET`, `SETEX` and the greeting of the client, with one value. Commands arrive as RESP
    /// arrays, so every `*` at the start of a line is one command.
    async fn layani(listener: TcpListener, isi: Arc<Mutex<Option<String>>>) {
        while let Ok((mut soket, _)) = listener.accept().await {
            let mut buf = vec![0; 64 * 1024];
            while let Ok(n @ 1..) = soket.read(&mut buf).await {
                let teks = String::from_utf8_lossy(&buf[..n]).into_owned();
                let baris: Vec<&str> = teks.split("\r\n").collect();
                let mut jawab = String::new();
                for (i, _) in baris.iter().enumerate().filter(|(_, b)| b.starts_with('*')) {
                    match baris.get(i + 2) {
                        Some(&"GET") => match &*isi.lock().unwrap() {
                            Some(v) => jawab += &format!("${}\r\n{v}\r\n", v.len()),
                            None => jawab += "$-1\r\n",
                        },
                        Some(&"SETEX") => {
                            *isi.lock().unwrap() = baris.get(i + 8).map(|v| (*v).to_owned());
                            jawab += "+OK\r\n";
                        }
                        _ => jawab += "+OK\r\n",
                    }
                }
                if soket.write_all(jawab.as_bytes()).await.is_err() {
                    break;
                }
            }
        }
    }

    #[tokio::test]
    async fn reference_data_survives_a_broken_copy_and_a_dead_redis() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("redis://{}", listener.local_addr().unwrap());
        let isi = Arc::new(Mutex::new(None));
        let server = tokio::spawn(layani(listener, isi.clone()));
        let cache = Arc::new(AcuanRedis(Arc::new(RedisAdapter::connect(&url).await.unwrap())));

        let memori = LapanganMemori::default();
        // Coordinates that a parser without exact floats reads back one step off, which would change the version.
        let pasar = |(lat, lng)| PasarAcuan {
            kode: "P".into(),
            nama: "P".into(),
            kabupaten_kode: "1171".into(),
            lat,
            lng,
            radius_meter: 400,
        };
        let titik = (0..100).map(|i| pasar((5.0 + f64::from(i) / 997.0, 95.0 + f64::from(i) / 991.0)));
        memori.isi().acuan = BahanAcuan { pasar: titik.collect(), ..BahanAcuan::default() };
        let pada = |detik| {
            let m = Arc::new(memori.clone());
            let clock: Arc<dyn Clock> = Arc::new(FixedClock(chrono::DateTime::from_timestamp(detik, 0).unwrap()));
            let deps = LapanganDeps {
                tugas: m.clone(),
                uow: m.clone(),
                kelola: m.clone(),
                penerima: m.clone(),
                kinerja: m.clone(),
                acuan: m.clone(),
                kode_etik: m.clone(),
                kode_etik_uow: m.clone(),
                foto: m.clone(),
                foto_uow: m.clone(),
                penyimpanan: m.clone(),
                gambar: m,
                cache: Some(cache.clone()),
                clock,
            };
            async move { lapangan::application::build(deps).acuan.jalankan().await.unwrap() }
        };
        let pertama = pada(1).await;
        assert_eq!(pada(2).await, pertama, "from Redis, exactly as it was stored");
        *isi.lock().unwrap() = Some("{}".into());
        assert_eq!(pada(3).await.dibuat_pada.timestamp(), 3);
        server.abort();
        assert_eq!(pada(4).await.dibuat_pada.timestamp(), 4);
    }

    struct Macet;

    #[async_trait]
    impl KirimHarga for Macet {
        async fn jalankan(&self, _: KirimHargaCommand) -> Result<HasilKirim, HargaError> {
            std::future::pending().await
        }
    }

    #[tokio::test(start_paused = true)]
    async fn one_price_that_hangs_is_given_up() {
        let cmd = KirimHargaCommand {
            petugas_id: uuid::Uuid::nil(),
            pelaku: kernel::Principal {
                user_id: String::new(),
                role: String::new(),
                permissions: Vec::new(),
                session_id: None,
                password_change_required: false,
                mfa_setup_required: false,
                impersonation: None,
                authenticated_at: chrono::Utc::now(),
            },
            kunci: None,
            tugas_id: None,
            kiriman: harga::domain::kiriman::KirimanMentah::default(),
            perangkat_id: None,
            versi_app: None,
            kebijakan: harga::application::ports::inbound::Kebijakan::Lapangan,
        };
        let mulai = tokio::time::Instant::now();
        let hasil = Berbatas(Arc::new(Macet)).jalankan(cmd).await;
        assert!(matches!(hasil, Err(HargaError::Repo(RepoError::Unavailable(_)))));
        assert_eq!(mulai.elapsed(), BATAS_PER_ITEM);
    }
}
