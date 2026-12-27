//! Ports of the `lapangan` context.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{CakupanPeran, Principal, RepoError};
use lapangan::application::ports::inbound::Persetujuan;
use lapangan::application::ports::outbound::{
    AcuanQueries, FotoBaru, FotoQueries, FotoTx, FotoUow, HargaTugas, KinerjaQueries, KodeEtikQueries,
    KodeEtikTx, KodeEtikUow, RincianKomoditas, RujukanTugas, TugasQueries, TugasTerkunci, TugasTx, TugasUow,
};
use lapangan::domain::acuan::{BahanAcuan, KomoditasAcuan, PasarAcuan, Sampel};
use lapangan::domain::foto::{AksesFoto, EntriFoto, Foto};
use lapangan::domain::kinerja::HitunganKinerja;
use lapangan::domain::kode_etik::KodeEtik;
use lapangan::domain::tugas::{Cakupan, StatusTugas, Tugas, TugasId};
use pg_shared::audit_tx::AuditWriteEvent;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::PgAppTx;
use crate::galat::di;
use crate::repos::cakupan::cakupan;

pub(super) fn rusak(apa: &str) -> RepoError {
    RepoError::Internal(format!("isi basis data tidak dikenal: {apa}"))
}

fn nilai(ids: &[TugasId]) -> Vec<i64> {
    ids.iter().map(|id| id.nilai()).collect()
}

#[derive(Debug, Clone)]
pub struct PgLapangan {
    pool: PgPool,
}

impl PgLapangan {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(super) fn pool(&self) -> &PgPool {
        &self.pool
    }
}

struct Baris {
    id: i64,
    kode: Option<String>,
    judul: String,
    pasar_id: String,
    pasar_nama: String,
    petugas_id: Uuid,
    komoditas: Vec<String>,
    tipe: String,
    tenggat: DateTime<Utc>,
    target: i32,
    jumlah_selesai: i32,
    status: String,
}

impl TryFrom<Baris> for Tugas {
    type Error = RepoError;

    fn try_from(b: Baris) -> Result<Self, RepoError> {
        Ok(Self {
            id: TugasId::new(b.id).ok_or_else(|| rusak("id tugas"))?,
            kode: b.kode,
            judul: b.judul,
            pasar_id: b.pasar_id,
            pasar_nama: b.pasar_nama,
            petugas_id: b.petugas_id,
            komoditas: b.komoditas,
            tipe: b.tipe,
            tenggat: b.tenggat,
            target: b.target,
            jumlah_selesai: b.jumlah_selesai,
            tersimpan: StatusTugas::parse(&b.status).ok_or_else(|| rusak("status tugas"))?,
        })
    }
}

#[async_trait]
impl TugasQueries for PgLapangan {
    async fn daftar(&self, c: &Cakupan) -> Result<Vec<Tugas>, RepoError> {
        let baris = sqlx::query_as!(
            Baris,
            r#"SELECT t.id, t.kode, t.judul, t.pasar_id, p.nama AS pasar_nama, t.petugas_id, t.komoditas, t.tipe::text AS "tipe!",
                      t.tenggat, t.target, t.jumlah_selesai, t.status::text AS "status!"
                 FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
                WHERE $1 OR p.kabupaten_kode = $2::text OR t.petugas_id = $3::uuid
                ORDER BY (t.status = 'SELESAI'), t.tenggat, t.id"#,
            c.semua,
            c.kabupaten_kode.as_deref(),
            c.pemilik_id
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("tugas_daftar"))?;
        baris.into_iter().map(Tugas::try_from).collect()
    }

    async fn detail(
        &self,
        rujukan: &RujukanTugas,
        c: &Cakupan,
    ) -> Result<Option<(Tugas, Vec<RincianKomoditas>)>, RepoError> {
        let (id, kode) = match rujukan {
            RujukanTugas::Id(id) => (Some(id.nilai()), None),
            RujukanTugas::Kode(kode) => (None, Some(kode.as_str())),
        };
        let baris = sqlx::query_as!(
            Baris,
            r#"SELECT t.id, t.kode, t.judul, t.pasar_id, p.nama AS pasar_nama, t.petugas_id, t.komoditas, t.tipe::text AS "tipe!",
                      t.tenggat, t.target, t.jumlah_selesai, t.status::text AS "status!"
                 FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
                WHERE (t.id = $1::bigint OR t.kode = $2::text)
                  AND ($3 OR p.kabupaten_kode = $4::text OR t.petugas_id = $5::uuid)"#,
            id,
            kode,
            c.semua,
            c.kabupaten_kode.as_deref(),
            c.pemilik_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("tugas_detail"))?;
        let Some(baris) = baris else { return Ok(None) };
        let rincian = sqlx::query!(
            r#"SELECT k.kode, k.nama, k.satuan, e.id AS "harga_id?", e.status AS "status?"
                 FROM unnest($2::text[]) WITH ORDINALITY u(kode, urutan)
                 JOIN komoditas k ON k.kode = u.kode
                 LEFT JOIN LATERAL (
                      SELECT x.id, x.status::text AS status
                        FROM tugas_entri te JOIN entri_harga x ON x.id = te.entri_id
                       WHERE te.tugas_id = $1 AND x.komoditas_kode = k.kode
                       ORDER BY x.dicatat_pada DESC, x.id DESC LIMIT 1) e ON TRUE
                ORDER BY u.urutan"#,
            baris.id,
            &baris.komoditas
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("tugas_rincian"))?;
        let rincian = rincian.into_iter().map(|r| RincianKomoditas {
            kode: r.kode,
            nama: r.nama,
            satuan: r.satuan,
            harga: r
                .harga_id
                .zip(r.status)
                .map(|(id, status)| HargaTugas { id, status }),
        });
        let rincian = rincian.collect();
        Ok(Some((baris.try_into()?, rincian)))
    }

    async fn jumlah(&self, ids: &[TugasId], c: &Cakupan) -> Result<usize, RepoError> {
        let n = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "n!" FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
                WHERE t.id = ANY($1) AND ($2 OR p.kabupaten_kode = $3::text OR t.petugas_id = $4::uuid)"#,
            &nilai(ids),
            c.semua,
            c.kabupaten_kode.as_deref(),
            c.pemilik_id
        )
        .fetch_one(&self.pool)
        .await
        .map_err(di("tugas_jumlah"))?;
        usize::try_from(n).map_err(|_| rusak("jumlah tugas"))
    }
}

#[async_trait]
impl KinerjaQueries for PgLapangan {
    async fn hitung(
        &self,
        petugas_id: Uuid,
        dari: DateTime<Utc>,
        sebelum: DateTime<Utc>,
    ) -> Result<HitunganKinerja, RepoError> {
        sqlx::query_as!(
            HitunganKinerja,
            r#"SELECT e.entri AS "entri!", e.lolos AS "lolos!", e.ditolak AS "ditolak!", t.tugas AS "tugas!",
                      t.tugas_selesai AS "tugas_selesai!", t.tugas_tepat_waktu AS "tugas_tepat_waktu!"
                 FROM (SELECT COUNT(*) AS entri,
                              COUNT(*) FILTER (WHERE status IN ('DIVALIDASI', 'DIPUBLIKASI')) AS lolos,
                              COUNT(*) FILTER (WHERE status = 'DITOLAK') AS ditolak
                         FROM entri_harga
                        WHERE petugas_id = $1 AND dicatat_pada >= $2 AND dicatat_pada < $3) e
                CROSS JOIN
                      (SELECT COUNT(*) AS tugas, COUNT(*) FILTER (WHERE status = 'SELESAI') AS tugas_selesai,
                              COUNT(*) FILTER (WHERE status = 'SELESAI'
                                                 AND (selesai_pada IS NULL OR selesai_pada <= tenggat)) AS tugas_tepat_waktu
                         FROM tugas_lapangan
                        WHERE petugas_id = $1 AND tenggat >= $2 AND tenggat < $3) t"#,
            petugas_id,
            dari,
            sebelum
        )
        .fetch_one(&self.pool)
        .await
        .map_err(di("kinerja"))
    }
}

#[async_trait]
impl AcuanQueries for PgLapangan {
    async fn bahan(&self, sejak: DateTime<Utc>, min_sampel: i64) -> Result<BahanAcuan, RepoError> {
        let pasar = sqlx::query_as!(
            PasarAcuan,
            "SELECT kode, nama, kabupaten_kode, lat, lng, radius_meter FROM pasar WHERE aktif ORDER BY kode"
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("acuan_pasar"))?;
        let komoditas = sqlx::query_as!(
            KomoditasAcuan,
            "SELECT kode, nama, satuan, harga_acuan FROM komoditas WHERE status = 'AKTIF' ORDER BY kode"
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("acuan_komoditas"))?;
        // `pasar_id` is null in the rows of a whole regency.
        let sampel = sqlx::query_as!(
            Sampel,
            r#"SELECT e.komoditas_kode, p.kabupaten_kode, e.pasar_id AS "pasar_id?", e.tipe::text AS "tipe!",
                      percentile_cont(0.5) WITHIN GROUP (ORDER BY e.harga) AS "median!", COUNT(*) AS "jumlah!"
                 FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
                WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada >= $1
                GROUP BY GROUPING SETS ((e.komoditas_kode, p.kabupaten_kode, e.tipe),
                                        (e.komoditas_kode, p.kabupaten_kode, e.tipe, e.pasar_id))
               HAVING COUNT(*) >= $2
                ORDER BY e.komoditas_kode, p.kabupaten_kode, e.tipe::text, e.pasar_id"#,
            sejak,
            min_sampel
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("acuan_median"))?;
        Ok(BahanAcuan {
            pasar,
            komoditas,
            sampel,
        })
    }
}

struct PgTugasTx {
    tx: PgAppTx,
}

#[async_trait]
impl TugasUow for PgLapangan {
    async fn mulai(&self) -> Result<Box<dyn TugasTx>, RepoError> {
        Ok(Box::new(PgTugasTx {
            tx: PgAppTx::mulai(&self.pool).await?,
        }))
    }
}

#[async_trait]
impl TugasTx for PgTugasTx {
    async fn kunci(&mut self, ids: &[TugasId], c: &Cakupan) -> Result<Vec<TugasTerkunci>, RepoError> {
        // In the order of the ids, so that two calls cannot wait for each other.
        let baris = sqlx::query!(
            r#"SELECT t.id, t.status = 'SELESAI' AS "is_selesai!", t.jumlah_selesai, t.target
                 FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
                WHERE t.id = ANY($1) AND ($2 OR p.kabupaten_kode = $3::text OR t.petugas_id = $4::uuid)
                ORDER BY t.id FOR UPDATE OF t"#,
            &nilai(ids),
            c.semua,
            c.kabupaten_kode.as_deref(),
            c.pemilik_id
        )
        .fetch_all(self.tx.conn())
        .await
        .map_err(di("tugas_kunci"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(TugasTerkunci {
                    id: TugasId::new(b.id).ok_or_else(|| rusak("id tugas"))?,
                    is_selesai: b.is_selesai,
                    jumlah_selesai: b.jumlah_selesai,
                    target: b.target,
                })
            })
            .collect()
    }

    async fn selesaikan(&mut self, ids: &[TugasId], pada: DateTime<Utc>) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE tugas_lapangan SET status = 'SELESAI', selesai_pada = $2 WHERE id = ANY($1)",
            &nilai(ids),
            pada
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("tugas_selesai"))?;
        Ok(())
    }

    async fn audit(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        selesai: &[TugasId],
        dilewati: usize,
    ) -> Result<(), RepoError> {
        let event = AuditWriteEvent {
            metadata: Some(json!({ "ids": selesai, "gagal": dilewati })),
            ..AuditWriteEvent::baru(
                Some(aktor_id),
                "TUGAS_TANDAI_SELESAI",
                "tugas_lapangan",
                format!("{} tugas", selesai.len()),
            )
        };
        self.tx.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.tx.commit().await
    }
}

#[async_trait]
impl KodeEtikQueries for PgLapangan {
    async fn aktif(&self, pengguna_id: Uuid) -> Result<Option<KodeEtik>, RepoError> {
        sqlx::query_as!(
            KodeEtik,
            r#"SELECT k.versi, k.judul, k.isi, p.disetujui_pada AS "disetujui_pada?"
                 FROM kode_etik k LEFT JOIN persetujuan_kode_etik p ON p.versi = k.versi AND p.user_id = $1
                WHERE k.aktif ORDER BY k.dibuat_pada DESC LIMIT 1"#,
            pengguna_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("kode_etik_aktif"))
    }
}

struct PgKodeEtikTx {
    tx: PgAppTx,
}

#[async_trait]
impl KodeEtikUow for PgLapangan {
    async fn mulai(&self) -> Result<Box<dyn KodeEtikTx>, RepoError> {
        Ok(Box::new(PgKodeEtikTx {
            tx: PgAppTx::mulai(&self.pool).await?,
        }))
    }
}

#[async_trait]
impl KodeEtikTx for PgKodeEtikTx {
    async fn versi_aktif(&mut self) -> Result<Option<String>, RepoError> {
        sqlx::query_scalar!(
            "SELECT versi FROM kode_etik WHERE aktif ORDER BY dibuat_pada DESC LIMIT 1 FOR SHARE"
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("kode_etik_versi"))
    }

    async fn setujui(&mut self, pengguna_id: Uuid, versi: &str) -> Result<(Persetujuan, bool), RepoError> {
        let baru = sqlx::query_as!(
            Persetujuan,
            "INSERT INTO persetujuan_kode_etik (user_id, versi) VALUES ($1, $2)
             ON CONFLICT (user_id, versi) DO NOTHING RETURNING id, versi, disetujui_pada",
            pengguna_id,
            versi
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("kode_etik_setuju"))?;
        if let Some(p) = baru {
            return Ok((p, true));
        }
        let ada = sqlx::query_as!(
            Persetujuan,
            "SELECT id, versi, disetujui_pada FROM persetujuan_kode_etik WHERE user_id = $1 AND versi = $2",
            pengguna_id,
            versi
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("kode_etik_persetujuan"))?;
        Ok((ada, false))
    }

    async fn audit(
        &mut self,
        pelaku: &Principal,
        pengguna_id: Uuid,
        persetujuan: &Persetujuan,
    ) -> Result<(), RepoError> {
        let event = AuditWriteEvent {
            metadata: Some(json!({ "versi": persetujuan.versi })),
            ..AuditWriteEvent::baru(
                Some(pengguna_id),
                "SETUJUI_KODE_ETIK",
                "persetujuan_kode_etik",
                persetujuan.id.to_string(),
            )
        };
        self.tx.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.tx.commit().await
    }
}

async fn foto_terakhir(conn: &mut PgConnection, entri_id: i64) -> Result<Option<Foto>, RepoError> {
    sqlx::query_as!(
        Foto,
        "SELECT id, lokasi_objek AS kunci, mime, checksum FROM lampiran_entri
          WHERE entri_id = $1 ORDER BY dibuat_pada DESC, id DESC LIMIT 1",
        entri_id
    )
    .fetch_optional(conn)
    .await
    .map_err(di("foto_terakhir"))
}

#[async_trait]
impl FotoQueries for PgLapangan {
    async fn entri(&self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError> {
        let mut conn = self.pool.acquire().await.map_err(di("foto_entri"))?;
        let status = sqlx::query_scalar!(
            r#"SELECT status::text AS "status!" FROM entri_harga WHERE id = $1 AND petugas_id = $2"#,
            entri_id,
            petugas_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(di("foto_entri"))?;
        let Some(status) = status else { return Ok(None) };
        let terakhir = foto_terakhir(&mut conn, entri_id).await?;
        Ok(Some(EntriFoto { status, terakhir }))
    }

    async fn foto(&self, entri_id: i64, akses: &AksesFoto) -> Result<Option<Foto>, RepoError> {
        sqlx::query_as!(
            Foto,
            "SELECT l.id, l.lokasi_objek AS kunci, l.mime, l.checksum
               FROM lampiran_entri l
               JOIN entri_harga e ON e.id = l.entri_id
               LEFT JOIN pasar p ON p.kode = e.pasar_id
              WHERE l.entri_id = $1 AND ($2 OR e.petugas_id = $3 OR p.kabupaten_kode = $4)
              ORDER BY l.dibuat_pada DESC, l.id DESC LIMIT 1",
            entri_id,
            akses.semua,
            akses.pemilik_id,
            akses.kabupaten_kode.as_deref()
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("foto"))
    }

    async fn cakupan(&self, pengguna_id: Uuid) -> Result<CakupanPeran, RepoError> {
        cakupan(&self.pool, pengguna_id).await
    }
}

struct PgFotoTx {
    tx: PgAppTx,
}

#[async_trait]
impl FotoUow for PgLapangan {
    async fn mulai(&self) -> Result<Box<dyn FotoTx>, RepoError> {
        Ok(Box::new(PgFotoTx {
            tx: PgAppTx::mulai(&self.pool).await?,
        }))
    }
}

#[async_trait]
impl FotoTx for PgFotoTx {
    async fn kunci_entri(&mut self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError> {
        let status = sqlx::query_scalar!(
            r#"SELECT status::text AS "status!" FROM entri_harga WHERE id = $1 AND petugas_id = $2 FOR UPDATE"#,
            entri_id,
            petugas_id
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("foto_kunci"))?;
        let Some(status) = status else { return Ok(None) };
        let terakhir = foto_terakhir(self.tx.conn(), entri_id).await?;
        Ok(Some(EntriFoto { status, terakhir }))
    }

    async fn tambah(&mut self, entri_id: i64, foto: &FotoBaru) -> Result<i64, RepoError> {
        let ukuran = i32::try_from(foto.ukuran).map_err(|e| RepoError::Internal(e.to_string()))?;
        // The time of this statement, not of the transaction: uploads of one entry take turns on its lock.
        sqlx::query_scalar!(
            "INSERT INTO lampiran_entri (entri_id, lokasi_objek, mime, ukuran, checksum, dibuat_pada)
             VALUES ($1, $2, $3, $4, $5, clock_timestamp()) RETURNING id",
            entri_id,
            foto.kunci,
            foto.mime,
            ukuran,
            foto.checksum
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("foto_tambah"))
    }

    async fn audit(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        entri_id: i64,
        foto_id: i64,
        foto: &FotoBaru,
    ) -> Result<(), RepoError> {
        let event = AuditWriteEvent {
            sesudah: Some(json!({ "entri_id": entri_id, "mime": foto.mime, "ukuran": foto.ukuran })),
            ..AuditWriteEvent::baru(
                Some(petugas_id),
                "UPLOAD_FOTO_HARGA",
                "lampiran_entri",
                foto_id.to_string(),
            )
        };
        self.tx.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.tx.commit().await
    }
}
