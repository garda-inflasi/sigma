//! Cold storage: facilities with their stock lots, temperature readings and stock movements.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use cold_storage::{
    AMBANG_RISIKO_TINGGI, EPSILON_TON, JenisTransaksi, RISIKO_AWAL, TOLERANSI_SUHU_C, Volume, bulat3, deviasi_suhu,
    kenaikan_risiko, volume_bergerak,
};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::domain::escape_like_pattern;
use crate::ops_11_16::PgOps1116;

const FASILITAS_TIDAK_ADA: &str = "Fasilitas tidak ditemukan";
const LOT_TIDAK_ADA: &str = "Lot tidak ditemukan atau sudah habis";
const TITIK_TELEMETRI_MAKS: i64 = 1000;
const TRANSAKSI_DETAIL_MAKS: i64 = 20;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Facilities as the web reads them. Limits left empty follow the target temperature.
fn sql_fasilitas(syarat: &str) -> String {
    format!(
        "SELECT jsonb_build_object('id', c.id, 'kode', c.kode, 'nama', c.nama, 'kabupaten_kode', c.kabupaten_kode,
                'kabupaten_nama', kb.nama, 'lat', c.lat, 'lng', c.lng, 'kapasitas_ton', c.kapasitas_ton,
                'terisi_ton', ROUND(t.ton::numeric, 1), 'utilisasi_persen', ROUND((t.ton / c.kapasitas_ton * 100)::numeric, 1),
                'suhu_target_c', c.suhu_target_c, 'suhu_aktual_c', c.suhu_aktual_c, 'status', c.status,
                'batas_min_c', b.lo, 'batas_maks_c', b.hi,
                'alarm_suhu', COALESCE(c.suhu_aktual_c < b.lo OR c.suhu_aktual_c > b.hi, false),
                'kelembapan_aktual_pct', c.kelembapan_aktual_pct, 'telemetri_pada', c.telemetri_pada)
           FROM cold_storage c JOIN kabupaten kb ON kb.kode = c.kabupaten_kode
          CROSS JOIN LATERAL (SELECT COALESCE(SUM(volume_ton), 0) AS ton FROM stok_cold_storage WHERE cold_storage_id = c.id AND status <> 'HABIS') t
          CROSS JOIN LATERAL (SELECT COALESCE(c.suhu_min_c, c.suhu_target_c - {TOLERANSI_SUHU_C}) AS lo,
                                     COALESCE(c.suhu_maks_c, c.suhu_target_c + {TOLERANSI_SUHU_C}) AS hi) b
          {syarat}
          ORDER BY CASE c.status WHEN 'OPERASIONAL' THEN 0 WHEN 'PERAWATAN' THEN 1 ELSE 2 END, c.kode NULLS LAST, c.nama, c.id"
    )
}

const LOT: &str = "jsonb_build_object('id', s.id::text, 'kode', s.kode, 'cold_storage_id', s.cold_storage_id, 'cold_storage_nama', c.nama,
    'komoditas_kode', s.komoditas_kode, 'komoditas_nama', k.nama, 'volume_ton', ROUND(s.volume_ton::numeric, 1), 'masuk_pada', s.masuk_pada,
    'kedaluwarsa_pada', s.kedaluwarsa_pada,
    'sisa_masa_simpan_hari', GREATEST(0, CEIL(EXTRACT(EPOCH FROM s.kedaluwarsa_pada - NOW()) / 86400))::int,
    'risiko_food_loss', s.risiko_food_loss, 'pemilik', s.pemilik, 'status', s.status)";
const LOT_DARI: &str = "stok_cold_storage s JOIN cold_storage c ON c.id = s.cold_storage_id JOIN komoditas k ON k.kode = s.komoditas_kode
    WHERE s.status <> 'HABIS'";

/// Filters, order and page of the lot table.
#[derive(Debug, Clone, Default)]
pub struct SaringStok<'a> {
    /// Facility by id or code.
    pub fasilitas: Option<&'a str>,
    pub q: Option<&'a str>,
    pub urut: Option<&'a str>,
    pub menurun: bool,
    pub page: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, Default)]
pub struct UbahFasilitas {
    pub kapasitas_ton: Option<i32>,
    pub suhu_min_c: Option<f64>,
    pub suhu_maks_c: Option<f64>,
    pub status: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Pembacaan {
    /// Facility by id or code.
    pub fasilitas: String,
    pub waktu: DateTime<Utc>,
    pub suhu_c: f64,
    pub kelembapan_pct: Option<f64>,
    /// `SENSOR` or `MANUAL`.
    pub sumber: String,
}

#[derive(Debug, Clone)]
pub enum PermintaanTransaksi {
    Masuk { fasilitas: String, komoditas_kode: String, pemilik: String, volume_ton: f64, kedaluwarsa_pada: Option<DateTime<Utc>>, alasan: String },
    Keluar { lot_id: i64, volume: Volume, alasan: String },
    Pindah { lot_id: i64, tujuan: String, volume: Volume, alasan: String },
}

impl PermintaanTransaksi {
    pub fn jenis(&self) -> JenisTransaksi {
        match self {
            Self::Masuk { .. } => JenisTransaksi::Masuk,
            Self::Keluar { .. } => JenisTransaksi::Keluar,
            Self::Pindah { .. } => JenisTransaksi::Pindah,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiLot {
    RencanakanDistribusi,
    RekomendasiOlahan,
    TandaiPrioritasJual,
    Buang,
}

impl AksiLot {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "rencanakan_distribusi" => Self::RencanakanDistribusi,
            "rekomendasi_olahan" => Self::RekomendasiOlahan,
            "tandai_prioritas_jual" => Self::TandaiPrioritasJual,
            "buang" => Self::Buang,
            _ => return None,
        })
    }

    fn aksi_audit(self) -> &'static str {
        match self {
            Self::RencanakanDistribusi => "BULK_rencanakan_distribusi",
            Self::RekomendasiOlahan => "BULK_rekomendasi_olahan",
            Self::TandaiPrioritasJual => "BULK_tandai_prioritas_jual",
            Self::Buang => "BULK_buang",
        }
    }
}

/// A locked lot that still holds stock.
#[derive(sqlx::FromRow)]
struct Lot {
    id: i64,
    cold_storage_id: Uuid,
    volume_ton: f64,
    status: String,
}

impl Lot {
    fn keadaan(&self) -> Value {
        json!({ "fasilitas_id": self.cold_storage_id, "volume_ton": self.volume_ton, "status": self.status })
    }
}

/// Row of `transaksi_stok` to write.
struct Catatan<'a> {
    kode: Option<&'a str>,
    jenis: JenisTransaksi,
    lot_id: i64,
    lot_baru_id: Option<i64>,
    volume: f64,
    asal: Option<Uuid>,
    tujuan: Option<Uuid>,
    alasan: &'a str,
    aktor: Uuid,
}

async fn catat(tx: &mut PgConnection, c: Catatan<'_>) -> Result<i64, KernelError> {
    sqlx::query_scalar(
        "INSERT INTO transaksi_stok (kode, lot_id, lot_baru_id, jenis, volume_ton, fasilitas_asal_id, fasilitas_tujuan_id, oleh_id, alasan, sumber)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'APLIKASI') RETURNING id",
    )
    .bind(c.kode)
    .bind(c.lot_id)
    .bind(c.lot_baru_id)
    .bind(c.jenis.kode())
    .bind(c.volume)
    .bind(c.asal)
    .bind(c.tujuan)
    .bind(c.aktor)
    .bind(c.alasan)
    .fetch_one(tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
            KernelError::Conflict("Permintaan dengan Idempotency-Key ini sedang diproses".into())
        }
        _ => map_db("cs_catat", e),
    })
}

async fn kunci_lot(tx: &mut PgConnection, id: i64) -> Result<Lot, KernelError> {
    let lot: Option<Lot> =
        sqlx::query_as("SELECT id, cold_storage_id, volume_ton, status FROM stok_cold_storage WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(tx)
            .await
            .map_err(|e| map_db("cs_kunci_lot", e))?;
    match lot {
        None => Err(KernelError::NotFound("Lot tidak ditemukan".into())),
        Some(l) if l.status == "HABIS" => Err(KernelError::Conflict("Lot sudah habis".into())),
        Some(l) => Ok(l),
    }
}

/// Locks a facility and checks that it runs and has room for `tambahan` tons.
async fn pastikan_muat(tx: &mut PgConnection, fasilitas: Uuid, tambahan: f64) -> Result<(), KernelError> {
    let (kapasitas, status): (i32, String) =
        sqlx::query_as("SELECT kapasitas_ton, status::text FROM cold_storage WHERE id = $1 FOR UPDATE")
            .bind(fasilitas)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| map_db("cs_kunci_fasilitas", e))?;
    if status != "OPERASIONAL" {
        return Err(KernelError::Conflict("Fasilitas tidak sedang beroperasi".into()));
    }
    let terisi: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(volume_ton), 0) FROM stok_cold_storage WHERE cold_storage_id = $1 AND status <> 'HABIS'",
    )
    .bind(fasilitas)
    .fetch_one(tx)
    .await
    .map_err(|e| map_db("cs_terisi", e))?;
    if terisi + tambahan > f64::from(kapasitas) + EPSILON_TON {
        return Err(KernelError::Conflict("Kapasitas fasilitas tidak cukup".into()));
    }
    Ok(())
}

async fn beri_kode_lot(tx: &mut PgConnection, id: i64) -> Result<(), KernelError> {
    sqlx::query("UPDATE stok_cold_storage SET kode = 'STK-' || lpad(id::text, GREATEST(6, length(id::text)), '0') WHERE id = $1")
        .bind(id)
        .execute(tx)
        .await
        .map_err(|e| map_db("cs_kode_lot", e))?;
    Ok(())
}

/// Takes stock out of a locked lot; an emptied lot is closed.
async fn kurangi(tx: &mut PgConnection, lot: &Lot, sisa: f64) -> Result<&'static str, KernelError> {
    let status = match lot.status.as_str() {
        _ if sisa == 0.0 => "HABIS",
        "PRIORITAS_JUAL" => "PRIORITAS_JUAL",
        _ => "AKTIF",
    };
    sqlx::query("UPDATE stok_cold_storage SET volume_ton = $2, status = $3 WHERE id = $1")
        .bind(lot.id)
        .bind(sisa)
        .bind(status)
        .execute(tx)
        .await
        .map_err(|e| map_db("cs_kurangi", e))?;
    Ok(status)
}

impl PgOps1116 {
    /// Facility id from an id or a code.
    async fn cs_id(&self, rujukan: &str) -> Result<Option<Uuid>, KernelError> {
        let rujukan = rujukan.trim();
        sqlx::query_scalar("SELECT id FROM cold_storage WHERE id = $1 OR ($1 IS NULL AND kode = $2)")
            .bind(Uuid::parse_str(rujukan).ok())
            .bind(rujukan)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("cs_id", e))
    }

    async fn cs_id_wajib(&self, rujukan: &str) -> Result<Uuid, KernelError> {
        self.cs_id(rujukan).await?.ok_or_else(|| KernelError::NotFound(FASILITAS_TIDAK_ADA.into()))
    }

    /// All facilities, one page of lots, and totals over every lot.
    pub async fn cs_daftar(&self, s: &SaringStok<'_>) -> Result<Value, KernelError> {
        let fasilitas: Vec<Value> =
            sqlx::query_scalar(&sql_fasilitas("")).fetch_all(&self.pool).await.map_err(|e| map_db("cs_fasilitas", e))?;
        let pilihan = match s.fasilitas {
            // An unknown facility has no lots.
            Some(f) => Some(self.cs_id(f).await?.unwrap_or_default()),
            None => None,
        };
        let pola = s.q.map(|q| format!("%{}%", escape_like_pattern(q)));
        let syarat = r"AND ($1::uuid IS NULL OR s.cold_storage_id = $1) AND ($2::text IS NULL OR k.nama ILIKE $2 ESCAPE '\' OR s.pemilik ILIKE $2 ESCAPE '\')";
        let (total, volume): (i64, f64) =
            sqlx::query_as(&format!("SELECT COUNT(*), COALESCE(ROUND(SUM(s.volume_ton)::numeric, 1), 0)::float8 FROM {LOT_DARI} {syarat}"))
                .bind(pilihan)
                .bind(&pola)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| map_db("cs_jumlah", e))?;
        let kolom = match s.urut {
            Some("komoditas") => "LOWER(k.nama)",
            Some("fasilitas") => "LOWER(c.nama)",
            Some("volume") => "s.volume_ton",
            Some("masuk") => "s.masuk_pada",
            Some("risiko") => "s.risiko_food_loss",
            Some("pemilik") => "LOWER(s.pemilik)",
            _ => "s.kedaluwarsa_pada",
        };
        let arah = if s.menurun { "DESC" } else { "ASC" };
        let stok: Vec<Value> =
            sqlx::query_scalar(&format!("SELECT {LOT} FROM {LOT_DARI} {syarat} ORDER BY {kolom} {arah}, s.id LIMIT $3 OFFSET $4"))
                .bind(pilihan)
                .bind(&pola)
                .bind(s.limit)
                .bind((s.page - 1) * s.limit)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| map_db("cs_stok", e))?;
        let ringkasan: Value = sqlx::query_scalar(
            "SELECT jsonb_build_object('total_lot', COUNT(*), 'total_volume_ton', COALESCE(ROUND(SUM(volume_ton)::numeric, 1), 0),
                    'risiko_tinggi_lot', COUNT(*) FILTER (WHERE risiko_food_loss > $1),
                    'risiko_tinggi_ton', COALESCE(ROUND((SUM(volume_ton) FILTER (WHERE risiko_food_loss > $1))::numeric, 1), 0),
                    'ambang_risiko_tinggi', $1)
               FROM stok_cold_storage WHERE status <> 'HABIS'",
        )
        .bind(AMBANG_RISIKO_TINGGI)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("cs_ringkasan", e))?;
        Ok(json!({
            "fasilitas": fasilitas,
            "stok": stok,
            "meta": { "page": s.page, "limit": s.limit, "total": total, "total_pages": (total + s.limit - 1) / s.limit, "volume_hasil_ton": volume },
            "ringkasan": ringkasan,
        }))
    }

    /// One facility with its readings of the last `jam` hours, its lots and its latest movements. With `tanpa_demo`
    /// seed readings and movements are left out.
    pub async fn cs_detail(
        &self,
        rujukan: &str,
        jam: i32,
        tanpa_demo: bool,
    ) -> Result<Option<Value>, KernelError> {
        let Some(id) = self.cs_id(rujukan).await? else {
            return Ok(None);
        };
        let fasilitas = self.cs_fasilitas(id).await?;
        let telemetri: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('waktu', waktu, 'suhu_c', suhu_c, 'kelembapan_pct', kelembapan_pct, 'sumber', sumber,
                    'di_luar_rentang', suhu_c < $3 OR suhu_c > $4)
               FROM (SELECT * FROM telemetri_suhu WHERE fasilitas_id = $1 AND waktu >= NOW() - make_interval(hours => $2)
                        AND NOT ($6 AND sumber = 'DEMO')
                      ORDER BY waktu DESC LIMIT $5) t ORDER BY waktu",
        )
        .bind(id)
        .bind(jam)
        .bind(fasilitas["batas_min_c"].as_f64())
        .bind(fasilitas["batas_maks_c"].as_f64())
        .bind(TITIK_TELEMETRI_MAKS)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("cs_telemetri", e))?;
        let stok: Vec<Value> =
            sqlx::query_scalar(&format!("SELECT {LOT} FROM {LOT_DARI} AND s.cold_storage_id = $1 ORDER BY s.kedaluwarsa_pada, s.id"))
                .bind(id)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| map_db("cs_stok_fasilitas", e))?;
        let transaksi: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('id', t.id::text, 'kode', t.kode, 'lot_id', t.lot_id::text, 'lot_baru_id', t.lot_baru_id::text,
                    'jenis', t.jenis, 'volume_ton', t.volume_ton, 'komoditas_kode', s.komoditas_kode, 'komoditas_nama', k.nama,
                    'fasilitas_asal_id', t.fasilitas_asal_id, 'fasilitas_asal_kode', fa.kode,
                    'fasilitas_tujuan_id', t.fasilitas_tujuan_id, 'fasilitas_tujuan_kode', ft.kode,
                    'oleh_nama', p.nama, 'waktu', t.waktu, 'alasan', t.alasan)
               FROM transaksi_stok t
               JOIN stok_cold_storage s ON s.id = t.lot_id
               JOIN komoditas k ON k.kode = s.komoditas_kode
               LEFT JOIN cold_storage fa ON fa.id = t.fasilitas_asal_id
               LEFT JOIN cold_storage ft ON ft.id = t.fasilitas_tujuan_id
               LEFT JOIN pengguna p ON p.id = t.oleh_id
              WHERE (t.fasilitas_asal_id = $1 OR t.fasilitas_tujuan_id = $1) AND NOT ($3 AND t.sumber = 'DEMO')
              ORDER BY t.waktu DESC, t.id DESC LIMIT $2",
        )
        .bind(id)
        .bind(TRANSAKSI_DETAIL_MAKS)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("cs_transaksi", e))?;
        Ok(Some(json!({ "fasilitas": fasilitas, "telemetri": telemetri, "stok": stok, "transaksi": transaksi })))
    }

    async fn cs_fasilitas(&self, id: Uuid) -> Result<Value, KernelError> {
        sqlx::query_scalar(&sql_fasilitas("WHERE c.id = $1"))
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("cs_fasilitas_satu", e))
    }

    /// Changes capacity, temperature limits or status, and returns the facility.
    pub async fn cs_ubah(&self, rujukan: &str, u: &UbahFasilitas, principal: &Principal) -> Result<Value, KernelError> {
        let id = self.cs_id_wajib(rujukan).await?;
        let mut tx = self.pool.begin().await.map_err(|e| map_db("cs_ubah_begin", e))?;
        const KEADAAN: &str =
            "jsonb_build_object('kapasitas_ton', kapasitas_ton, 'suhu_min_c', suhu_min_c, 'suhu_maks_c', suhu_maks_c, 'status', status)";
        let sebelum: Value = sqlx::query_scalar(&format!("SELECT {KEADAAN} FROM cold_storage WHERE id = $1 FOR UPDATE"))
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| map_db("cs_ubah_kunci", e))?;
        let terisi: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(volume_ton), 0) FROM stok_cold_storage WHERE cold_storage_id = $1 AND status <> 'HABIS'",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("cs_ubah_terisi", e))?;
        if u.kapasitas_ton.is_some_and(|k| f64::from(k) + EPSILON_TON < terisi) {
            return Err(KernelError::Conflict("Kapasitas baru lebih kecil dari stok yang tersimpan".into()));
        }
        let lo = u.suhu_min_c.or_else(|| sebelum["suhu_min_c"].as_f64());
        let hi = u.suhu_maks_c.or_else(|| sebelum["suhu_maks_c"].as_f64());
        if lo.zip(hi).is_some_and(|(lo, hi)| lo >= hi) {
            return Err(KernelError::Validation("Suhu minimum harus lebih kecil dari suhu maksimum".into()));
        }
        let sesudah: Value = sqlx::query_scalar(&format!(
            "UPDATE cold_storage SET kapasitas_ton = COALESCE($2, kapasitas_ton), suhu_min_c = COALESCE($3, suhu_min_c),
                    suhu_maks_c = COALESCE($4, suhu_maks_c), status = COALESCE($5::status_fasilitas, status)
              WHERE id = $1 RETURNING {KEADAAN}"
        ))
        .bind(id)
        .bind(u.kapasitas_ton)
        .bind(u.suhu_min_c)
        .bind(u.suhu_maks_c)
        .bind(&u.status)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("cs_ubah", e))?;
        let event = AuditWriteEvent {
            sebelum: Some(sebelum),
            sesudah: Some(sesudah),
            ..AuditWriteEvent::baru(None, "UBAH_FASILITAS_COLD_STORAGE", "cold_storage", id.to_string())
        }
        .with_principal(Some(principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cs_ubah_commit", e))?;
        self.cs_fasilitas(id).await
    }

    /// Stores temperature readings, shows the newest one on the facility and raises the risk of its lots when a new
    /// reading is outside the limits. A reading sent twice counts once.
    pub async fn cs_telemetri(&self, bacaan: &[Pembacaan], principal: &Principal) -> Result<Value, KernelError> {
        let mut kenal: HashMap<&str, (Uuid, f64, f64)> = HashMap::new();
        let mut ids = Vec::with_capacity(bacaan.len());
        let mut di_luar = Vec::new();
        for (i, b) in bacaan.iter().enumerate() {
            let (id, lo, hi) = match kenal.get(b.fasilitas.as_str()) {
                Some(f) => *f,
                None => {
                    let id = self.cs_id(&b.fasilitas).await?;
                    let id = id.ok_or_else(|| KernelError::NotFound(format!("pembacaan {}: {FASILITAS_TIDAK_ADA}", i + 1)))?;
                    let f = self.cs_fasilitas(id).await?;
                    if f["status"] == "RENCANA" {
                        return Err(KernelError::Conflict(format!("pembacaan {}: Fasilitas tidak sedang beroperasi", i + 1)));
                    }
                    let batas = (id, f["batas_min_c"].as_f64().unwrap_or(f64::MIN), f["batas_maks_c"].as_f64().unwrap_or(f64::MAX));
                    kenal.insert(&b.fasilitas, batas);
                    batas
                }
            };
            ids.push(id);
            if deviasi_suhu(b.suhu_c, lo, hi) > 0.0 {
                di_luar.push(json!({ "fasilitas_id": id, "waktu": b.waktu, "suhu_c": b.suhu_c, "batas_min_c": lo, "batas_maks_c": hi }));
            }
        }
        let batas: BTreeMap<Uuid, (f64, f64)> = kenal.values().map(|(id, lo, hi)| (*id, (*lo, *hi))).collect();
        let fasilitas: Vec<Uuid> = batas.keys().copied().collect();

        let mut tx = self.pool.begin().await.map_err(|e| map_db("cs_telemetri_begin", e))?;
        sqlx::query("SELECT id FROM cold_storage WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(&fasilitas)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("cs_telemetri_kunci", e))?;
        let baru: Vec<(Uuid, f64)> = sqlx::query_as(
            "INSERT INTO telemetri_suhu (fasilitas_id, waktu, suhu_c, kelembapan_pct, sumber)
             SELECT * FROM UNNEST($1::uuid[], $2::timestamptz[], $3::float8[], $4::float8[], $5::varchar[])
             ON CONFLICT (fasilitas_id, waktu) DO NOTHING RETURNING fasilitas_id, suhu_c",
        )
        .bind(&ids)
        .bind(bacaan.iter().map(|b| b.waktu).collect::<Vec<_>>())
        .bind(bacaan.iter().map(|b| b.suhu_c).collect::<Vec<_>>())
        .bind(bacaan.iter().map(|b| b.kelembapan_pct).collect::<Vec<_>>())
        .bind(bacaan.iter().map(|b| b.sumber.as_str()).collect::<Vec<_>>())
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("cs_telemetri_simpan", e))?;
        sqlx::query(
            "UPDATE cold_storage c SET suhu_aktual_c = t.suhu_c, kelembapan_aktual_pct = t.kelembapan_pct, telemetri_pada = t.waktu
               FROM (SELECT DISTINCT ON (fasilitas_id) fasilitas_id, waktu, suhu_c, kelembapan_pct
                       FROM telemetri_suhu WHERE fasilitas_id = ANY($1) ORDER BY fasilitas_id, waktu DESC) t
              WHERE c.id = t.fasilitas_id",
        )
        .bind(&fasilitas)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("cs_telemetri_aktual", e))?;

        let mut lot_berubah = 0;
        for (id, (lo, hi)) in &batas {
            let deviasi = baru.iter().filter(|(f, _)| f == id).map(|(_, suhu)| deviasi_suhu(*suhu, *lo, *hi)).fold(0.0, f64::max);
            let naik = kenaikan_risiko(deviasi);
            if naik > 0.0 {
                lot_berubah += sqlx::query(
                    "UPDATE stok_cold_storage SET risiko_food_loss = LEAST(1.0, ROUND((risiko_food_loss + $2)::numeric, 2)::float8)
                      WHERE cold_storage_id = $1 AND status <> 'HABIS' AND risiko_food_loss < 1.0",
                )
                .bind(id)
                .bind(naik)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("cs_telemetri_risiko", e))?
                .rows_affected();
            }
        }
        let hasil = json!({
            "diterima": baru.len(), "duplikat": bacaan.len() - baru.len(), "lot_risiko_diperbarui": lot_berubah, "di_luar_rentang": di_luar,
        });
        let entitas = match fasilitas.as_slice() {
            [satu] => satu.to_string(),
            banyak => format!("{} fasilitas", banyak.len()),
        };
        let event = AuditWriteEvent {
            metadata: Some(json!({
                "fasilitas_ids": fasilitas, "diterima": hasil["diterima"], "duplikat": hasil["duplikat"],
                "di_luar_rentang": di_luar.len(), "lot_risiko_diperbarui": lot_berubah,
            })),
            ..AuditWriteEvent::baru(None, "INGEST_TELEMETRI", "cold_storage", entitas)
        }
        .with_principal(Some(principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cs_telemetri_commit", e))?;
        Ok(hasil)
    }

    /// Records one stock movement. A repeated `Idempotency-Key` returns the first movement and changes nothing;
    /// the flag says so.
    pub async fn cs_transaksi(
        &self,
        minta: &PermintaanTransaksi,
        kunci: Option<&str>,
        aktor: Uuid,
        principal: &Principal,
    ) -> Result<(Value, bool), KernelError> {
        let kode = kunci.map(|k| format!("idemp:{}", &security::sha256_hex(k.as_bytes())[..40]));
        let kode = kode.as_deref();
        let jenis = minta.jenis();
        if let Some(kode) = kode
            && let Some(lama) = sqlx::query_scalar::<_, Value>(
                "SELECT jsonb_build_object('transaksi_id', t.id::text, 'jenis', t.jenis, 'lot_id', t.lot_id::text, 'lot_baru_id', t.lot_baru_id::text,
                        'volume_ton', t.volume_ton, 'volume_sisa_ton', s.volume_ton, 'status_lot', s.status)
                   FROM transaksi_stok t JOIN stok_cold_storage s ON s.id = t.lot_id WHERE t.kode = $1",
            )
            .bind(kode)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("cs_ulang", e))?
        {
            return Ok((lama, true));
        }
        let tujuan = match minta {
            PermintaanTransaksi::Masuk { fasilitas, .. } => Some(self.cs_id_wajib(fasilitas).await?),
            PermintaanTransaksi::Pindah { tujuan, .. } => Some(self.cs_id_wajib(tujuan).await?),
            PermintaanTransaksi::Keluar { .. } => None,
        };

        let mut tx = self.pool.begin().await.map_err(|e| map_db("cs_trx_begin", e))?;
        let mut c = Catatan { kode, jenis, lot_id: 0, lot_baru_id: None, volume: 0.0, asal: None, tujuan, alasan: "", aktor };
        let sebelum;
        let (sisa, status, letak): (f64, &str, Uuid);
        match minta {
            PermintaanTransaksi::Masuk { komoditas_kode, pemilik, volume_ton, kedaluwarsa_pada, alasan, .. } => {
                let fasilitas = tujuan.unwrap_or_default();
                let simpan: Option<i32> = sqlx::query_scalar("SELECT shelf_life_hari FROM komoditas WHERE kode = $1")
                    .bind(komoditas_kode)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| map_db("cs_komoditas", e))?;
                let simpan = simpan.ok_or_else(|| KernelError::NotFound("Komoditas tidak ditemukan".into()))?;
                pastikan_muat(&mut tx, fasilitas, *volume_ton).await?;
                c.volume = bulat3(*volume_ton);
                c.lot_id = sqlx::query_scalar(
                    "INSERT INTO stok_cold_storage (cold_storage_id, komoditas_kode, volume_ton, masuk_pada, kedaluwarsa_pada, pemilik, risiko_food_loss, status)
                     VALUES ($1, $2, $3, NOW(), COALESCE($4, NOW() + make_interval(days => $5)), $6, $7, 'AKTIF') RETURNING id",
                )
                .bind(fasilitas)
                .bind(komoditas_kode)
                .bind(c.volume)
                .bind(kedaluwarsa_pada)
                .bind(simpan)
                .bind(pemilik)
                .bind(RISIKO_AWAL)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| map_db("cs_masuk", e))?;
                beri_kode_lot(&mut tx, c.lot_id).await?;
                c.alasan = alasan;
                sebelum = None;
                (sisa, status, letak) = (c.volume, "AKTIF", fasilitas);
            }
            PermintaanTransaksi::Keluar { lot_id, volume, alasan } => {
                let lot = kunci_lot(&mut tx, *lot_id).await?;
                let (keluar, tersisa) = volume_bergerak(lot.volume_ton, *volume)?;
                (sisa, status, letak) = (tersisa, kurangi(&mut tx, &lot, tersisa).await?, lot.cold_storage_id);
                (c.lot_id, c.volume, c.asal, c.alasan) = (lot.id, keluar, Some(letak), alasan);
                sebelum = Some(lot.keadaan());
            }
            PermintaanTransaksi::Pindah { lot_id, volume, alasan, .. } => {
                let lot = kunci_lot(&mut tx, *lot_id).await?;
                let fasilitas = tujuan.unwrap_or_default();
                if lot.cold_storage_id == fasilitas {
                    return Err(KernelError::Validation("Fasilitas asal dan tujuan sama".into()));
                }
                let (pindah, tersisa) = volume_bergerak(lot.volume_ton, *volume)?;
                pastikan_muat(&mut tx, fasilitas, pindah).await?;
                (c.lot_id, c.volume, c.asal, c.alasan) = (lot.id, pindah, Some(lot.cold_storage_id), alasan);
                sebelum = Some(lot.keadaan());
                if tersisa == 0.0 {
                    // The whole lot moves and stays the same lot.
                    sqlx::query("UPDATE stok_cold_storage SET cold_storage_id = $2 WHERE id = $1")
                        .bind(lot.id)
                        .bind(fasilitas)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| map_db("cs_pindah", e))?;
                    let tetap = if lot.status == "PRIORITAS_JUAL" { "PRIORITAS_JUAL" } else { "AKTIF" };
                    (sisa, status, letak) = (pindah, tetap, fasilitas);
                } else {
                    (sisa, status, letak) = (tersisa, kurangi(&mut tx, &lot, tersisa).await?, lot.cold_storage_id);
                    let baru: i64 = sqlx::query_scalar(
                        "INSERT INTO stok_cold_storage (cold_storage_id, komoditas_kode, volume_ton, masuk_pada, kedaluwarsa_pada, pemilik, risiko_food_loss, status)
                         SELECT $2, komoditas_kode, $3, masuk_pada, kedaluwarsa_pada, pemilik, risiko_food_loss, status
                           FROM stok_cold_storage WHERE id = $1 RETURNING id",
                    )
                    .bind(lot.id)
                    .bind(fasilitas)
                    .bind(pindah)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| map_db("cs_lot_baru", e))?;
                    beri_kode_lot(&mut tx, baru).await?;
                    c.lot_baru_id = Some(baru);
                }
            }
        }
        let (lot_id, lot_baru_id, volume, alasan) = (c.lot_id, c.lot_baru_id, c.volume, c.alasan);
        let id = catat(&mut tx, c).await?;
        let event = AuditWriteEvent {
            sebelum,
            sesudah: Some(json!({ "fasilitas_id": letak, "volume_ton": sisa, "status": status })),
            metadata: Some(json!({ "transaksi_id": id.to_string(), "volume_ton": volume, "alasan": alasan, "lot_baru_id": lot_baru_id.map(|l| l.to_string()) })),
            ..AuditWriteEvent::baru(Some(aktor), format!("TRANSAKSI_STOK_{}", jenis.kode()), "stok_cold_storage", lot_id.to_string())
        }
        .with_principal(Some(principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cs_trx_commit", e))?;
        let hasil = json!({
            "transaksi_id": id.to_string(), "jenis": jenis, "lot_id": lot_id.to_string(), "lot_baru_id": lot_baru_id.map(|l| l.to_string()),
            "volume_ton": volume, "volume_sisa_ton": sisa, "status_lot": status,
        });
        Ok((hasil, false))
    }

    /// One action on several lots, with an answer per lot. Planning actions change nothing and are only recorded.
    pub async fn cs_bulk(&self, aksi: AksiLot, ids: &[i64], aktor: Uuid, principal: &Principal) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("cs_bulk_begin", e))?;
        let lot: Vec<Lot> = sqlx::query_as(
            "SELECT id, cold_storage_id, volume_ton, status FROM stok_cold_storage WHERE id = ANY($1) AND status <> 'HABIS' ORDER BY id FOR UPDATE",
        )
        .bind(ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("cs_bulk_kunci", e))?;
        let mut transaksi = Vec::new();
        match aksi {
            AksiLot::RencanakanDistribusi | AksiLot::RekomendasiOlahan => {}
            AksiLot::TandaiPrioritasJual => {
                sqlx::query("UPDATE stok_cold_storage SET status = 'PRIORITAS_JUAL' WHERE id = ANY($1)")
                    .bind(lot.iter().map(|l| l.id).collect::<Vec<_>>())
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| map_db("cs_bulk_prioritas", e))?;
            }
            AksiLot::Buang => {
                for l in &lot {
                    kurangi(&mut tx, l, 0.0).await?;
                    if l.volume_ton > 0.0 {
                        let c = Catatan {
                            kode: None, jenis: JenisTransaksi::Keluar, lot_id: l.id, lot_baru_id: None, volume: l.volume_ton,
                            asal: Some(l.cold_storage_id), tujuan: None, alasan: "Dibuang (aksi massal)", aktor,
                        };
                        transaksi.push(catat(&mut tx, c).await?.to_string());
                    }
                }
            }
        }
        let volume = (lot.iter().map(|l| l.volume_ton).sum::<f64>() * 10.0).round() / 10.0;
        let gagal = ids.len() - lot.len();
        let event = AuditWriteEvent {
            hasil: if lot.is_empty() { "GAGAL" } else { "BERHASIL" }.into(),
            metadata: Some(json!({ "ids": ids, "gagal": gagal, "volume_ton": volume, "transaksi_ids": transaksi })),
            ..AuditWriteEvent::baru(Some(aktor), aksi.aksi_audit(), "stok_cold_storage", format!("{} lot", lot.len()))
        }
        .with_principal(Some(principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cs_bulk_commit", e))?;
        let rincian: Vec<Value> = ids
            .iter()
            .map(|id| {
                let ada = lot.iter().any(|l| l.id == *id);
                json!({ "id": id.to_string(), "berhasil": ada, "pesan": if ada { "" } else { LOT_TIDAK_ADA } })
            })
            .collect();
        Ok(json!({ "berhasil": lot.len(), "gagal": gagal, "volume_ton": volume, "rincian": rincian }))
    }
}
