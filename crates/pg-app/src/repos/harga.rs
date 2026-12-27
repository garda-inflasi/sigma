//! Ports of the `harga` context.
//!
//! `KONFLIK`, `DRAF` and `DITOLAK` are never compared with; that list is [`StatusEntri::is_pembanding`] in SQL.

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use harga::application::ports::inbound::EntriTersimpan;
use harga::application::ports::outbound::{
    AcuanKiriman, AsalEntri, DataPeriksa, EntriBaru, EntriBerkunci, EntriDiterima, EntriSaya, EntriTerkunci,
    HargaBaru, HargaQueries, HargaTx, HargaUow, JejakPerubahan, LangkahStatus, RincianEntri, SaringanSaya,
    VersiEntri,
};
use harga::domain::bentrok::{Pembanding, RincianKonflik, Sampel};
use harga::domain::kiriman::{HargaRupiah, IsiKiriman, Kiriman, Kualitas, Lokasi, SumberLokasi, TipeHarga};
use harga::domain::penyelesaian::{Catatan, PerubahanLama};
use harga::domain::perjalanan::Pelaku;
use harga::domain::status::{EntriId, StatusEntri, TugasId};
use harga::domain::validasi::{HARI_HISTORI, JENDELA_BENTROK_JAM};
use kernel::{CakupanPeran, Principal, RepoError};
use notifikasi::domain::push::JenisPush;
use pg_shared::audit_tx::AuditWriteEvent;
use pg_shared::outbox::{self, Peristiwa};
use serde_json::{Value, json};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::PgAppTx;
use crate::galat::di;
use crate::repos::cakupan::cakupan;

fn rusak(apa: &str) -> RepoError {
    RepoError::Internal(format!("isi basis data tidak dikenal: {apa}"))
}

fn entri_id(id: i64) -> Result<EntriId, RepoError> {
    EntriId::new(id).ok_or_else(|| rusak("id entri"))
}

fn status(teks: &str) -> Result<StatusEntri, RepoError> {
    StatusEntri::parse(teks).ok_or_else(|| rusak("status entri"))
}

fn tipe(teks: &str) -> Result<TipeHarga, RepoError> {
    TipeHarga::parse(teks).map_err(|_| rusak("tipe harga"))
}

async fn kandidat(
    db: impl PgExecutor<'_>,
    pasar_id: &str,
    komoditas_kode: &str,
    tipe: TipeHarga,
    dicatat_pada: DateTime<Utc>,
    petugas_id: Option<Uuid>,
) -> Result<Vec<Pembanding>, RepoError> {
    let baris = sqlx::query!(
        r#"SELECT e.id, e.harga, e.dicatat_pada, COALESCE(u.nama, '') AS "petugas_nama!"
             FROM entri_harga e LEFT JOIN pengguna u ON u.id = e.petugas_id
            WHERE e.pasar_id = $1 AND e.komoditas_kode = $2 AND e.tipe = $3::text::tipe_harga
              AND e.petugas_id IS DISTINCT FROM $4
              AND e.status IN ('DIAJUKAN', 'DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada BETWEEN $5 AND $6"#,
        pasar_id,
        komoditas_kode,
        tipe.nama(),
        petugas_id,
        dicatat_pada - Duration::hours(JENDELA_BENTROK_JAM),
        dicatat_pada + Duration::hours(JENDELA_BENTROK_JAM)
    )
    .fetch_all(db)
    .await
    .map_err(di("harga_pembanding"))?;
    baris
        .into_iter()
        .map(|b| {
            Ok(Pembanding {
                id: entri_id(b.id)?,
                harga: b.harga,
                dicatat_pada: b.dicatat_pada,
                petugas_nama: b.petugas_nama,
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct PgHarga {
    pool: PgPool,
}

impl PgHarga {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl HargaUow for PgHarga {
    async fn mulai(&self) -> Result<Box<dyn HargaTx>, RepoError> {
        Ok(Box::new(PgHargaTx {
            tx: PgAppTx::mulai(&self.pool).await?,
        }))
    }
}

struct PgHargaTx {
    tx: PgAppTx,
}

impl PgHargaTx {
    /// The version trigger names this account as the author.
    async fn atas_nama(&mut self, petugas_id: Uuid) -> Result<(), RepoError> {
        sqlx::query!(
            "SELECT set_config('garda.aktor_id', $1, true)",
            petugas_id.to_string()
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("harga_aktor"))?;
        Ok(())
    }

    async fn versi(&mut self, id: EntriId) -> Result<i32, RepoError> {
        let versi = sqlx::query_scalar!(
            "SELECT MAX(versi) FROM entri_harga_versi WHERE entri_id = $1",
            id.nilai()
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("harga_versi"))?;
        versi.ok_or_else(|| rusak("entri tanpa versi"))
    }

    async fn riwayat(
        &mut self,
        id: EntriId,
        dari: StatusEntri,
        petugas_id: Uuid,
        alasan: &str,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
             VALUES ($1, $2::text::status_entri, 'DIAJUKAN', $3, $4)",
            id.nilai(),
            dari.nama(),
            petugas_id,
            alasan
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_riwayat_ubah"))?;
        Ok(())
    }
}

/// First version of an entry, as the version trigger wrote it. `None` when it does not read as a price sent.
fn isi_pertama(v: &Value) -> Option<IsiKiriman> {
    let teks = |k: &str| v[k].as_str().map(ToOwned::to_owned);
    let lokasi = match (v["lat"].as_f64(), v["lng"].as_f64()) {
        (Some(lat), Some(lng)) => Some(Lokasi {
            lat,
            lng,
            akurasi_m: v["akurasi_m"].as_f64(),
            sumber: v["sumber_lokasi"]
                .as_str()
                .and_then(|s| SumberLokasi::parse(s).ok()),
        }),
        _ => None,
    };
    Some(IsiKiriman {
        komoditas_kode: teks("komoditas_kode")?,
        pasar_id: teks("pasar_id")?,
        tipe: TipeHarga::parse(v["tipe"].as_str()?).ok()?,
        harga: HargaRupiah::parse(v["harga"].as_i64()?).ok()?,
        dicatat_pada: v["dicatat_pada"].as_str()?.parse().ok()?,
        lokasi,
    })
}

#[async_trait]
impl HargaTx for PgHargaTx {
    async fn kunci_bentrok(&mut self, isi: &IsiKiriman) -> Result<(), RepoError> {
        let kunci = format!(
            "harga-bentrok:{}:{}:{}",
            isi.pasar_id,
            isi.komoditas_kode,
            isi.tipe.nama()
        );
        sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", kunci)
            .fetch_one(self.tx.conn())
            .await
            .map_err(di("harga_kunci_bentrok"))?;
        Ok(())
    }

    async fn entri_berkunci(
        &mut self,
        petugas_id: Uuid,
        kunci: &str,
    ) -> Result<Option<EntriBerkunci>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT e.id, e.idempotency_key, e.status::text AS "status!", e.dalam_geofence, e.flag_validasi,
                      e.dibuat_pada,
                      (SELECT MAX(v.versi) FROM entri_harga_versi v WHERE v.entri_id = e.id) AS versi,
                      (SELECT v.data FROM entri_harga_versi v WHERE v.entri_id = e.id AND v.versi = 1) AS isi
                 FROM entri_harga e WHERE e.petugas_id = $1 AND e.idempotency_key = $2"#,
            petugas_id,
            kunci
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_berkunci"))?;
        let Some(b) = baris else { return Ok(None) };
        let entri = EntriTersimpan {
            id: entri_id(b.id)?,
            kunci: b.idempotency_key,
            status: status(&b.status)?,
            versi: b.versi.unwrap_or(1),
            dalam_geofence: b.dalam_geofence,
            jarak_m: b.flag_validasi["jarak_meter"].as_i64(),
            diterima_pada: b.dibuat_pada,
        };
        Ok(Some(EntriBerkunci {
            entri,
            isi: b.isi.as_ref().and_then(isi_pertama),
            konflik: serde_json::from_value::<Option<RincianKonflik>>(b.flag_validasi["konflik"].clone())
                .map_err(|_| rusak("rincian konflik"))?,
        }))
    }

    async fn is_kode_etik_disetujui(&mut self, petugas_id: Uuid) -> Result<bool, RepoError> {
        let setuju = sqlx::query_scalar!(
            r#"SELECT p.id IS NOT NULL AS "setuju!"
                 FROM kode_etik k LEFT JOIN persetujuan_kode_etik p ON p.versi = k.versi AND p.user_id = $1
                WHERE k.aktif ORDER BY k.dibuat_pada DESC LIMIT 1"#,
            petugas_id
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_kode_etik"))?;
        Ok(setuju.unwrap_or(true))
    }

    async fn acuan(
        &mut self,
        pasar_id: &str,
        komoditas_kode: &str,
    ) -> Result<Option<AcuanKiriman>, RepoError> {
        sqlx::query_as!(
            AcuanKiriman,
            "SELECT k.satuan, p.kabupaten_kode, p.lat, p.lng, p.radius_meter, k.harga_acuan
               FROM pasar p, komoditas k
              WHERE p.kode = $1 AND k.kode = $2 AND p.aktif AND k.status = 'AKTIF'",
            pasar_id,
            komoditas_kode
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_acuan"))
    }

    async fn data_periksa(
        &mut self,
        kiriman: &Kiriman,
        kabupaten_kode: &str,
        kecuali: Option<EntriId>,
    ) -> Result<DataPeriksa, RepoError> {
        let isi = &kiriman.isi;
        let batas = sqlx::query!(
            "SELECT batas_min, batas_maks FROM batas_harga
              WHERE komoditas_kode = $1 AND (kabupaten_kode = $2 OR kabupaten_kode IS NULL)
                AND berlaku_dari <= ($3::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
              ORDER BY (kabupaten_kode IS NULL), berlaku_dari DESC LIMIT 1",
            isi.komoditas_kode,
            kabupaten_kode,
            isi.dicatat_pada
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_batas"))?;
        let histori = sqlx::query_scalar!(
            "SELECT e.harga FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.komoditas_kode = $1 AND e.tipe = $2::text::tipe_harga AND p.kabupaten_kode = $3
                AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada BETWEEN $4 AND $5
              ORDER BY e.dicatat_pada DESC LIMIT 500",
            isi.komoditas_kode,
            isi.tipe.nama(),
            kabupaten_kode,
            isi.dicatat_pada - Duration::days(HARI_HISTORI),
            isi.dicatat_pada
        )
        .fetch_all(self.tx.conn())
        .await
        .map_err(di("harga_histori"))?;
        let duplikat = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM entri_harga e
                 WHERE e.pasar_id = $1 AND e.komoditas_kode = $2 AND e.tipe = $3::text::tipe_harga
                   AND e.kode_pedagang IS NOT DISTINCT FROM $4::text
                   AND e.status IN ('DIAJUKAN', 'DIVALIDASI', 'DIPUBLIKASI')
                   AND e.dicatat_pada BETWEEN $5 AND $6 AND e.id IS DISTINCT FROM $7) AS "ada!""#,
            isi.pasar_id,
            isi.komoditas_kode,
            isi.tipe.nama(),
            kiriman.kode_pedagang.as_deref(),
            isi.dicatat_pada - Duration::hours(JENDELA_BENTROK_JAM),
            isi.dicatat_pada + Duration::hours(JENDELA_BENTROK_JAM),
            kecuali.map(EntriId::nilai)
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("harga_duplikat"))?;
        Ok(DataPeriksa {
            batas: batas.map(|b| (b.batas_min, b.batas_maks)),
            histori,
            duplikat,
        })
    }

    async fn pembanding(&mut self, isi: &IsiKiriman, petugas_id: Uuid) -> Result<Vec<Pembanding>, RepoError> {
        let (pasar, komoditas) = (&isi.pasar_id, &isi.komoditas_kode);
        kandidat(
            self.tx.conn(),
            pasar,
            komoditas,
            isi.tipe,
            isi.dicatat_pada,
            Some(petugas_id),
        )
        .await
    }

    async fn median(
        &mut self,
        isi: &IsiKiriman,
        kabupaten_kode: &str,
        sejak: DateTime<Utc>,
    ) -> Result<(Option<Sampel>, Option<Sampel>), RepoError> {
        let m = sqlx::query!(
            r#"SELECT ROUND(percentile_cont(0.5) WITHIN GROUP (ORDER BY e.harga)
                            FILTER (WHERE e.pasar_id = $1))::int AS pasar,
                      COUNT(*) FILTER (WHERE e.pasar_id = $1) AS "n_pasar!",
                      ROUND(percentile_cont(0.5) WITHIN GROUP (ORDER BY e.harga))::int AS kabupaten,
                      COUNT(*) AS "n_kabupaten!"
                 FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
                WHERE e.komoditas_kode = $2 AND e.tipe = $3::text::tipe_harga AND p.kabupaten_kode = $4
                  AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada >= $5"#,
            isi.pasar_id,
            isi.komoditas_kode,
            isi.tipe.nama(),
            kabupaten_kode,
            sejak
        )
        .fetch_one(self.tx.conn())
        .await
        .map_err(di("harga_median"))?;
        Ok((
            m.pasar.map(|v| (v, m.n_pasar)),
            m.kabupaten.map(|v| (v, m.n_kabupaten)),
        ))
    }

    async fn tugas(
        &mut self,
        petugas_id: Uuid,
        isi: &IsiKiriman,
        diminta: Option<TugasId>,
    ) -> Result<Option<TugasId>, RepoError> {
        // A task that is found rather than named must have existed when the price was recorded.
        let id = sqlx::query_scalar!(
            "SELECT id FROM tugas_lapangan
              WHERE petugas_id = $1 AND pasar_id = $2 AND tipe = $3::text::tipe_harga AND status <> 'SELESAI'
                AND $4::text = ANY(komoditas) AND (id = $5 OR ($5::bigint IS NULL AND dibuat_pada <= $6))
              ORDER BY tenggat, id LIMIT 1 FOR UPDATE",
            petugas_id,
            isi.pasar_id,
            isi.tipe.nama(),
            isi.komoditas_kode,
            diminta.map(TugasId::nilai),
            isi.dicatat_pada
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_tugas"))?;
        id.map(|id| TugasId::new(id).ok_or_else(|| rusak("id tugas")))
            .transpose()
    }

    async fn simpan(&mut self, e: &EntriBaru<'_>) -> Result<Option<(EntriId, DateTime<Utc>)>, RepoError> {
        let (k, isi) = (e.kiriman, &e.kiriman.isi);
        let flag = serde_json::to_value(&e.cek.flag)
            .map_err(|e| RepoError::Internal(format!("flag validasi: {e}")))?;
        let baru = sqlx::query!(
            "INSERT INTO entri_harga
               (komoditas_kode, pasar_id, tipe, harga, satuan, kualitas, sumber, status, lat, lng, catatan,
                idempotency_key, petugas_id, dicatat_pada, kode_pedagang, deviasi_pct, skor_anomali,
                dalam_geofence, flag_validasi, akurasi_m, sumber_lokasi, perangkat_id, versi_app)
             VALUES ($1, $2, $3::text::tipe_harga, $4, $5, $6::text::kualitas, 'LAPANGAN', $7::text::status_entri,
                     $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22)
             ON CONFLICT (petugas_id, idempotency_key) DO NOTHING
             RETURNING id, dibuat_pada",
            isi.komoditas_kode,
            isi.pasar_id,
            isi.tipe.nama(),
            isi.harga.nilai(),
            e.satuan,
            k.kualitas.nama(),
            e.status.nama(),
            isi.lokasi.map(|l| l.lat),
            isi.lokasi.map(|l| l.lng),
            k.catatan.as_deref(),
            e.kunci,
            e.petugas_id,
            isi.dicatat_pada,
            k.kode_pedagang.as_deref(),
            e.cek.deviasi_pct,
            e.cek.skor_anomali,
            e.cek.dalam_geofence,
            flag,
            isi.lokasi.and_then(|l| l.akurasi_m),
            isi.lokasi.and_then(|l| l.sumber).map(SumberLokasi::nama),
            e.perangkat_id,
            e.versi_app
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_simpan"))?;
        let Some(baru) = baru else { return Ok(None) };
        // Version 1 in `entri_harga_versi` is written by the trigger `trg_entri_harga_versi`.
        sqlx::query!(
            "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
             VALUES ($1, NULL, $2::text::status_entri, $3, 'input harga lapangan')",
            baru.id,
            e.status.nama(),
            e.petugas_id
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_riwayat"))?;
        Ok(Some((entri_id(baru.id)?, baru.dibuat_pada)))
    }

    async fn tautkan_tugas(
        &mut self,
        tugas: TugasId,
        entri: EntriId,
        komoditas_kode: &str,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO tugas_entri (tugas_id, entri_id) VALUES ($1, $2)",
            tugas.nilai(),
            entri.nilai()
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_tugas_tautan"))?;
        // Progress counts commodities, so a second price of the same commodity adds nothing.
        sqlx::query!(
            "UPDATE tugas_lapangan t SET jumlah_selesai = LEAST(t.target, t.jumlah_selesai + 1)
              WHERE t.id = $1 AND NOT EXISTS (
                    SELECT 1 FROM tugas_entri te JOIN entri_harga e ON e.id = te.entri_id
                     WHERE te.tugas_id = t.id AND e.komoditas_kode = $2 AND te.entri_id <> $3)",
            tugas.nilai(),
            komoditas_kode,
            entri.nilai()
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_tugas_progres"))?;
        Ok(())
    }

    async fn umumkan_konflik(&mut self, petugas_id: Uuid, entri: EntriId) -> Result<(), RepoError> {
        let id = entri.to_string();
        let peristiwa = Peristiwa {
            event_id: Uuid::new_v4(),
            event_type: JenisPush::HargaKonflik.nama(),
            aggregate_type: "entri_harga",
            aggregate_id: &id,
            payload: json!({ "pengguna_id": petugas_id, "rujukan": [id] }),
            max_attempts: 5,
        };
        outbox::tulis(self.tx.conn(), &peristiwa)
            .await
            .map_err(di("harga_outbox"))
    }

    async fn audit(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        entri: EntriId,
        isi: &IsiKiriman,
        status: StatusEntri,
    ) -> Result<(), RepoError> {
        let mut sesudah = json!({ "komoditas_kode": isi.komoditas_kode, "pasar_id": isi.pasar_id, "harga": isi.harga.nilai() });
        if status == StatusEntri::Konflik {
            sesudah["status"] = status.nama().into();
        }
        let event = AuditWriteEvent {
            aktor_peran: Some(pelaku.role.clone()),
            sesudah: Some(sesudah),
            ..AuditWriteEvent::baru(Some(petugas_id), "HARGA_INPUT", "entri_harga", entri.to_string())
        };
        self.tx.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn kunci_entri(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
    ) -> Result<Option<EntriTerkunci>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT komoditas_kode, pasar_id, tipe::text AS "tipe!", harga, kualitas::text AS "kualitas!",
                      kode_pedagang, catatan, dicatat_pada, lat, lng, akurasi_m, sumber_lokasi, idempotency_key,
                      status::text AS "status!", dalam_geofence, flag_validasi, dibuat_pada
                 FROM entri_harga WHERE id = $1 AND petugas_id = $2 FOR UPDATE"#,
            id.nilai(),
            petugas_id
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_kunci_entri"))?;
        let Some(b) = baris else { return Ok(None) };
        let lokasi = b.lat.zip(b.lng).map(|(lat, lng)| Lokasi {
            lat,
            lng,
            akurasi_m: b.akurasi_m,
            sumber: b
                .sumber_lokasi
                .as_deref()
                .and_then(|s| SumberLokasi::parse(s).ok()),
        });
        let kiriman = Kiriman {
            isi: IsiKiriman {
                komoditas_kode: b.komoditas_kode,
                pasar_id: b.pasar_id,
                tipe: tipe(&b.tipe)?,
                harga: HargaRupiah::parse(b.harga.into()).map_err(|_| rusak("harga"))?,
                dicatat_pada: b.dicatat_pada,
                lokasi,
            },
            kualitas: Kualitas::parse(Some(&b.kualitas)).map_err(|_| rusak("kualitas"))?,
            kode_pedagang: b.kode_pedagang,
            catatan: b.catatan,
            foto_menyusul: b.flag_validasi["foto_menyusul"].as_bool().unwrap_or(false),
        };
        let entri = EntriTersimpan {
            id,
            kunci: b.idempotency_key,
            status: status(&b.status)?,
            // A statement of its own: the one that waited for the lock still sees the versions from before.
            versi: self.versi(id).await?,
            dalam_geofence: b.dalam_geofence,
            jarak_m: b.flag_validasi["jarak_meter"].as_i64(),
            diterima_pada: b.dibuat_pada,
        };
        Ok(Some(EntriTerkunci { entri, kiriman }))
    }

    async fn perubahan_terakhir(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
    ) -> Result<Option<PerubahanLama>, RepoError> {
        // Both rows of one change carry the time of its transaction.
        sqlx::query_as!(
            PerubahanLama,
            "SELECT v.versi, v.harga,
                    (SELECT r.alasan FROM riwayat_status_entri r
                      WHERE r.entri_id = v.entri_id AND r.oleh = v.oleh AND r.waktu = v.waktu
                      ORDER BY r.id DESC LIMIT 1) AS alasan
               FROM entri_harga_versi v WHERE v.entri_id = $1 AND v.oleh = $2 ORDER BY v.versi DESC LIMIT 1",
            id.nilai(),
            petugas_id
        )
        .fetch_optional(self.tx.conn())
        .await
        .map_err(di("harga_perubahan_terakhir"))
    }

    async fn ubah_harga(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
        baru: &HargaBaru<'_>,
    ) -> Result<i32, RepoError> {
        let flag = serde_json::to_value(&baru.cek.flag)
            .map_err(|e| RepoError::Internal(format!("flag validasi: {e}")))?;
        self.atas_nama(petugas_id).await?;
        sqlx::query!(
            "UPDATE entri_harga
                SET harga = $2, status = 'DIAJUKAN', deviasi_pct = $3, skor_anomali = $4, dalam_geofence = $5,
                    flag_validasi = $6, divalidasi_oleh = NULL, divalidasi_pada = NULL, dipublikasi_oleh = NULL,
                    dipublikasi_pada = NULL, ditolak_oleh = NULL, ditolak_pada = NULL, alasan_penolakan = NULL,
                    diupdate_pada = NOW()
              WHERE id = $1",
            id.nilai(),
            baru.harga.nilai(),
            baru.cek.deviasi_pct,
            baru.cek.skor_anomali,
            baru.cek.dalam_geofence,
            flag
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_ubah"))?;
        self.riwayat(id, baru.dari, petugas_id, baru.alasan.as_str())
            .await?;
        self.versi(id).await
    }

    async fn beri_catatan(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
        catatan: &Catatan,
    ) -> Result<i32, RepoError> {
        self.atas_nama(petugas_id).await?;
        sqlx::query!(
            "UPDATE entri_harga SET catatan = $2, status = 'DIAJUKAN', diupdate_pada = NOW() WHERE id = $1",
            id.nilai(),
            catatan.as_str()
        )
        .execute(self.tx.conn())
        .await
        .map_err(di("harga_catatan"))?;
        self.riwayat(id, StatusEntri::Konflik, petugas_id, catatan.as_str())
            .await?;
        self.versi(id).await
    }

    async fn audit_perubahan(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        id: EntriId,
        jejak: &JejakPerubahan<'_>,
    ) -> Result<(), RepoError> {
        let akhir = StatusEntri::Diajukan.nama();
        let (aksi, sebelum, sesudah) = match jejak {
            JejakPerubahan::Harga {
                status,
                dari,
                ke,
                alasan,
            } => (
                "HARGA_UBAH",
                json!({ "harga": dari.nilai(), "status": status.nama() }),
                json!({ "harga": ke.nilai(), "status": akhir, "alasan": alasan.as_str() }),
            ),
            JejakPerubahan::Catatan { dari, ke } => (
                "HARGA_CATATAN",
                json!({ "catatan": dari, "status": StatusEntri::Konflik.nama() }),
                json!({ "catatan": ke.as_str(), "status": akhir }),
            ),
        };
        let event = AuditWriteEvent {
            aktor_peran: Some(pelaku.role.clone()),
            sebelum: Some(sebelum),
            sesudah: Some(sesudah),
            ..AuditWriteEvent::baru(Some(petugas_id), aksi, "entri_harga", id.to_string())
        };
        self.tx.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.tx.commit().await
    }
}

#[async_trait]
impl HargaQueries for PgHarga {
    async fn milik(&self, s: &SaringanSaya) -> Result<Vec<EntriSaya>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT e.id, e.idempotency_key, e.komoditas_kode, k.nama AS komoditas_nama, e.pasar_id,
                      p.nama AS pasar_nama, e.tipe::text AS "tipe!", e.harga, e.status::text AS "status!",
                      e.dicatat_pada, e.lat, e.lng, e.dalam_geofence, e.alasan_penolakan,
                      (SELECT MAX(v.versi) FROM entri_harga_versi v WHERE v.entri_id = e.id) AS versi,
                      EXISTS (SELECT 1 FROM lampiran_entri l WHERE l.entri_id = e.id) AS "ada_foto!"
                 FROM entri_harga e
                 JOIN komoditas k ON k.kode = e.komoditas_kode
                 JOIN pasar p ON p.kode = e.pasar_id
                WHERE e.petugas_id = $1
                  AND ($2::text IS NULL OR e.status = $2::text::status_entri)
                  AND ($3::timestamptz IS NULL OR (e.dicatat_pada >= $3 AND e.dicatat_pada < $4))
                  AND ($5::timestamptz IS NULL OR (e.dicatat_pada, e.id) < ($5, $6::bigint))
                ORDER BY e.dicatat_pada DESC, e.id DESC LIMIT $7"#,
            s.petugas_id,
            s.status.map(StatusEntri::nama),
            s.rentang.map(|r| r.0),
            s.rentang.map(|r| r.1),
            s.setelah.map(|k| k.0),
            s.setelah.map(|k| k.1.nilai()),
            s.limit
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("harga_saya"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(EntriSaya {
                    id: entri_id(b.id)?,
                    kunci: b.idempotency_key,
                    komoditas_kode: b.komoditas_kode,
                    komoditas_nama: b.komoditas_nama,
                    pasar_id: b.pasar_id,
                    pasar_nama: b.pasar_nama,
                    tipe: tipe(&b.tipe)?,
                    harga: b.harga,
                    status: status(&b.status)?,
                    versi: b.versi.unwrap_or(1),
                    dicatat_pada: b.dicatat_pada,
                    lat: b.lat,
                    lng: b.lng,
                    dalam_geofence: b.dalam_geofence,
                    ada_foto: b.ada_foto,
                    alasan_penolakan: b.alasan_penolakan,
                })
            })
            .collect()
    }

    async fn cakupan(&self, pengguna_id: Uuid) -> Result<CakupanPeran, RepoError> {
        cakupan(&self.pool, pengguna_id).await
    }

    async fn is_terlihat(
        &self,
        id: EntriId,
        pemanggil_id: Uuid,
        cakupan: &CakupanPeran,
    ) -> Result<bool, RepoError> {
        let (semua, kabupaten) = match cakupan {
            CakupanPeran::All => (true, None),
            CakupanPeran::Kabupaten(kode) => (false, Some(kode.as_str())),
            CakupanPeran::OwnOnly(_) => (false, None),
        };
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM entri_harga e LEFT JOIN pasar p ON p.kode = e.pasar_id
                 WHERE e.id = $1 AND ($2 OR e.petugas_id = $3 OR p.kabupaten_kode = $4)) AS "ada!""#,
            id.nilai(),
            semua,
            pemanggil_id,
            kabupaten
        )
        .fetch_one(&self.pool)
        .await
        .map_err(di("harga_terlihat"))
    }

    async fn rincian(&self, id: EntriId) -> Result<Option<RincianEntri>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT e.idempotency_key, e.komoditas_kode, k.nama AS komoditas_nama, e.pasar_id, p.nama AS pasar_nama,
                      e.tipe::text AS "tipe!", e.harga, e.status::text AS "status!", e.dicatat_pada, e.lat, e.lng,
                      e.dalam_geofence, e.alasan_penolakan, e.petugas_id, e.satuan, e.akurasi_m, e.sumber_lokasi,
                      e.catatan, (e.flag_validasi->>'jarak_meter')::float8::bigint AS jarak_m,
                      (SELECT MAX(v.versi) FROM entri_harga_versi v WHERE v.entri_id = e.id) AS versi,
                      EXISTS (SELECT 1 FROM lampiran_entri l WHERE l.entri_id = e.id) AS "ada_foto!"
                 FROM entri_harga e
                 JOIN komoditas k ON k.kode = e.komoditas_kode
                 JOIN pasar p ON p.kode = e.pasar_id
                WHERE e.id = $1"#,
            id.nilai()
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("harga_rincian"))?;
        let Some(b) = baris else { return Ok(None) };
        let sumber_lokasi = b.sumber_lokasi.as_deref().map(SumberLokasi::parse).transpose();
        Ok(Some(RincianEntri {
            entri: EntriSaya {
                id,
                kunci: b.idempotency_key,
                komoditas_kode: b.komoditas_kode,
                komoditas_nama: b.komoditas_nama,
                pasar_id: b.pasar_id,
                pasar_nama: b.pasar_nama,
                tipe: tipe(&b.tipe)?,
                harga: b.harga,
                status: status(&b.status)?,
                versi: b.versi.unwrap_or(1),
                dicatat_pada: b.dicatat_pada,
                lat: b.lat,
                lng: b.lng,
                dalam_geofence: b.dalam_geofence,
                ada_foto: b.ada_foto,
                alasan_penolakan: b.alasan_penolakan,
            },
            petugas_id: b.petugas_id,
            satuan: b.satuan,
            akurasi_m: b.akurasi_m,
            sumber_lokasi: sumber_lokasi.map_err(|_| rusak("sumber lokasi"))?,
            jarak_m: b.jarak_m,
            catatan: b.catatan,
        }))
    }

    async fn pembanding(&self, r: &RincianEntri) -> Result<Vec<Pembanding>, RepoError> {
        let e = &r.entri;
        kandidat(
            &self.pool,
            &e.pasar_id,
            &e.komoditas_kode,
            e.tipe,
            e.dicatat_pada,
            r.petugas_id,
        )
        .await
    }

    async fn riwayat(&self, id: EntriId) -> Result<Vec<LangkahStatus>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT h.ke::text AS "ke!", h.waktu, h.alasan, u.nama AS "nama?",
                      COALESCE(h.oleh = e.petugas_id, false) AS "pemilik!"
                 FROM riwayat_status_entri h
                 JOIN entri_harga e ON e.id = h.entri_id
                 LEFT JOIN pengguna u ON u.id = h.oleh
                WHERE h.entri_id = $1 ORDER BY h.waktu, h.id"#,
            id.nilai()
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("harga_riwayat"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(LangkahStatus {
                    status: status(&b.ke)?,
                    waktu: b.waktu,
                    pelaku: match b.nama {
                        _ if b.pemilik => Pelaku::Pemilik,
                        Some(nama) => Pelaku::Lain { nama },
                        None => Pelaku::Sistem,
                    },
                    alasan: b.alasan,
                })
            })
            .collect()
    }

    async fn versi(&self, id: EntriId) -> Result<Vec<VersiEntri>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT versi, harga, status::text AS "status!", aksi, waktu
                 FROM entri_harga_versi WHERE entri_id = $1 ORDER BY versi"#,
            id.nilai()
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("harga_daftar_versi"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(VersiEntri {
                    versi: b.versi,
                    harga: b.harga,
                    status: status(&b.status)?,
                    aksi: b.aksi,
                    diubah_pada: b.waktu,
                })
            })
            .collect()
    }

    async fn diterima(&self, petugas_id: Uuid, kunci: &[String]) -> Result<Vec<EntriDiterima>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT e.idempotency_key AS "kunci!", e.id, e.status::text AS "status!",
                      (SELECT MAX(v.versi) FROM entri_harga_versi v WHERE v.entri_id = e.id) AS versi,
                      EXISTS (SELECT 1 FROM lampiran_entri l WHERE l.entri_id = e.id) AS "ada_foto!"
                 FROM entri_harga e WHERE e.petugas_id = $1 AND e.idempotency_key = ANY($2)"#,
            petugas_id,
            kunci
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("harga_diterima"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(EntriDiterima {
                    kunci: b.kunci,
                    id: entri_id(b.id)?,
                    status: status(&b.status)?,
                    versi: b.versi.unwrap_or(1),
                    ada_foto: b.ada_foto,
                })
            })
            .collect()
    }

    async fn asal(&self, id: EntriId) -> Result<Option<AsalEntri>, RepoError> {
        let baris = sqlx::query!(
            "SELECT e.idempotency_key, e.perangkat_id, e.versi_app, e.dicatat_pada, e.dibuat_pada,
                    (SELECT t.tugas_id FROM tugas_entri t WHERE t.entri_id = e.id
                      ORDER BY t.ditautkan_pada, t.tugas_id LIMIT 1) AS tugas_id
               FROM entri_harga e WHERE e.id = $1",
            id.nilai()
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("harga_asal"))?;
        Ok(baris.map(|b| AsalEntri {
            kunci: b.idempotency_key,
            perangkat_id: b.perangkat_id,
            versi_app: b.versi_app,
            dicatat_pada: b.dicatat_pada,
            diterima_pada: b.dibuat_pada,
            tugas_id: b.tugas_id.and_then(TugasId::new),
        }))
    }
}
