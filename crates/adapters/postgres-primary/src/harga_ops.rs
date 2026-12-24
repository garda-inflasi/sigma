//! Price entries: scoped list, summary, trend, detail, lineage, input and bulk status changes.
//!
//! Every read takes the caller's [`CakupanPeran`], so the summary counts exactly the rows the table shows.
//! Rows are built as JSON in SQL because their shape is the HTTP contract of `/v1/harga*`.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use harga::transisi::{AksiHarga, SEBAB_PEMISAHAN_TUGAS, SEBAB_TIDAK_DITEMUKAN};
use harga::validasi::{HARI_HISTORI, JENDELA_BENTROK_JAM, KonteksValidasi, acuan_tipe, validasi};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::PgOps0510;
use crate::ops_secondary::CakupanPeran;
use crate::rujukan::Rujukan;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

pub const MAKS_LIMIT_HARGA: i64 = 1000;

/// Filters of `GET /v1/harga`; dates are calendar days in Aceh (UTC+7), `sampai` included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HargaFilter {
    pub status: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub pasar_id: Option<String>,
    pub dari: Option<NaiveDate>,
    pub sampai: Option<NaiveDate>,
    /// Highest anomaly score first, instead of newest first.
    pub urut_skor: bool,
}

/// One price typed by a field officer.
#[derive(Debug, Clone, Default)]
pub struct CreateHargaInput {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: String,
    pub harga: i32,
    pub kualitas: Option<String>,
    pub kode_pedagang: Option<String>,
    pub catatan: Option<String>,
    pub idempotency_key: Option<String>,
    pub dicatat_pada: Option<DateTime<Utc>>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    /// Keep this price although another officer reported a different one within three hours.
    pub pertahankan: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HasilKirimHarga {
    Tersimpan { id: i64, status: String },
    /// Same idempotency key: nothing new was written.
    Diulang { id: i64, status: String },
    /// Another officer's price for the same market: `{id, harga, dicatat_pada, petugas}`.
    Bentrok(Value),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HasilBulkHarga {
    pub berhasil: Vec<i64>,
    /// Skipped rows with their reason code.
    pub dilewati: Vec<(i64, &'static str)>,
}

impl HasilBulkHarga {
    pub fn to_json(&self) -> Value {
        json!({
            "berhasil": self.berhasil.len(),
            "gagal": self.dilewati.len(),
            "rincian": self.dilewati.iter()
                .map(|(id, sebab)| json!({ "id": id.to_string(), "sebab": sebab }))
                .collect::<Vec<_>>(),
        })
    }
}

/// `$1..$3` are the scope: whole province, one regency, own entries. All empty means no rows at all.
const CAKUPAN_SQL: &str = "($1::bool OR ($2::text IS NOT NULL AND p.kabupaten_kode = $2)
                            OR ($3::uuid IS NOT NULL AND e.petugas_id = $3))";

/// `LEFT JOIN`: an entry whose market or commodity is not in the master must stay visible for validation.
const ENTRI_FROM: &str = "FROM entri_harga e
       LEFT JOIN komoditas k ON k.kode = e.komoditas_kode
       LEFT JOIN pasar p ON p.kode = e.pasar_id
       LEFT JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
       LEFT JOIN pengguna u ON u.id = e.petugas_id";

const ENTRI_KOLOM: &str = "e.id::text AS id, e.kode, e.komoditas_kode,
       COALESCE(k.nama, e.komoditas_kode) AS komoditas_nama,
       e.pasar_id, COALESCE(p.nama, e.pasar_id) AS pasar_nama,
       COALESCE(p.kabupaten_kode, '') AS kabupaten_kode,
       COALESCE(kb.nama, p.kabupaten_kode, 'Belum terpetakan') AS wilayah,
       e.tipe::text AS tipe, e.harga, e.satuan, e.kualitas::text AS kualitas, e.sumber::text AS sumber,
       e.petugas_id::text AS petugas_id, u.nama AS petugas_nama, e.dicatat_pada, e.status::text AS status,
       e.deviasi_pct, e.skor_anomali, e.dalam_geofence, e.alasan_penolakan,
       (e.foto_url IS NOT NULL OR EXISTS (SELECT 1 FROM lampiran_entri l WHERE l.entri_id = e.id)) AS ada_foto";

const DETAIL_KOLOM: &str = "e.lat, e.lng, e.foto_url, e.catatan, e.kode_pedagang,
       e.divalidasi_oleh::text AS divalidasi_oleh, e.divalidasi_pada,
       (SELECT nama FROM pengguna WHERE id = e.divalidasi_oleh) AS divalidasi_nama,
       e.dipublikasi_oleh::text AS dipublikasi_oleh, e.dipublikasi_pada,
       (SELECT nama FROM pengguna WHERE id = e.dipublikasi_oleh) AS dipublikasi_nama,
       e.ditolak_oleh::text AS ditolak_oleh, e.ditolak_pada,
       (SELECT nama FROM pengguna WHERE id = e.ditolak_oleh) AS ditolak_nama,
       '{\"di_luar_rentang\":false,\"outlier\":false,\"duplikat\":false,\"luar_geofence\":false,\"tanpa_lokasi\":false,\"bentrok\":false}'::jsonb
           || e.flag_validasi AS flag_validasi,
       e.dibuat_pada, e.diupdate_pada";

const RIWAYAT_SQL: &str = "SELECT to_jsonb(t) FROM (
    SELECT h.id::text AS id, h.dari::text AS dari, h.ke::text AS ke, h.oleh::text AS oleh, u.nama AS oleh_nama,
           h.waktu, h.alasan
      FROM riwayat_status_entri h LEFT JOIN pengguna u ON u.id = h.oleh
     WHERE h.entri_id = $1 ORDER BY h.waktu, h.id) t";

const VERSI_SQL: &str = "SELECT to_jsonb(t) FROM (
    SELECT v.id::text AS id, v.versi, v.aksi, v.status::text AS status, v.harga, v.oleh::text AS oleh,
           u.nama AS oleh_nama, v.waktu, v.perubahan, v.data
      FROM entri_harga_versi v LEFT JOIN pengguna u ON u.id = v.oleh
     WHERE v.entri_id = $1 ORDER BY v.versi) t";

/// Step of the validation chain, `null` while it has not happened.
fn tahap(entri: &Value, nama: &str) -> Value {
    let (oleh, pada) = (&entri[format!("{nama}_oleh")], &entri[format!("{nama}_pada")]);
    if oleh.is_null() && pada.is_null() {
        return Value::Null;
    }
    let mut out = json!({ "oleh": oleh, "nama": entri[format!("{nama}_nama")], "pada": pada });
    if nama == "ditolak" {
        out["alasan"] = entri["alasan_penolakan"].clone();
    }
    out
}

impl PgOps0510 {
    pub async fn list_harga_scoped(
        &self,
        cakupan: &CakupanPeran,
        filter: &HargaFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        let kondisi = format!(
            "{CAKUPAN_SQL}
               AND ($4::text IS NULL OR e.status::text = $4)
               AND ($5::text IS NULL OR p.kabupaten_kode = $5)
               AND ($6::text IS NULL OR e.komoditas_kode = $6)
               AND ($7::text IS NULL OR e.pasar_id = $7)
               AND ($8::date IS NULL OR e.dicatat_pada >= $8::date::timestamp AT TIME ZONE 'Asia/Jakarta')
               AND ($9::date IS NULL OR e.dicatat_pada < ($9::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')"
        );
        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM entri_harga e LEFT JOIN pasar p ON p.kode = e.pasar_id WHERE {kondisi}"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(filter.status.as_deref())
        .bind(filter.kabupaten_kode.as_deref())
        .bind(filter.komoditas_kode.as_deref())
        .bind(filter.pasar_id.as_deref())
        .bind(filter.dari)
        .bind(filter.sampai)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("count_harga_scoped", e))?;

        let urut = if filter.urut_skor {
            "e.skor_anomali DESC, e.dicatat_pada DESC, e.id DESC"
        } else {
            "e.dicatat_pada DESC, e.id DESC"
        };
        let items = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM (
                SELECT {ENTRI_KOLOM} {ENTRI_FROM} WHERE {kondisi} ORDER BY {urut} LIMIT $10 OFFSET $11) t"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(filter.status.as_deref())
        .bind(filter.kabupaten_kode.as_deref())
        .bind(filter.komoditas_kode.as_deref())
        .bind(filter.pasar_id.as_deref())
        .bind(filter.dari)
        .bind(filter.sampai)
        .bind(limit.clamp(1, MAKS_LIMIT_HARGA))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_harga_scoped", e))?;
        Ok((items, total))
    }

    /// Counts per status over the caller's scope; `hari` limits them to the last days, `None` counts everything.
    pub async fn harga_ringkasan(&self, cakupan: &CakupanPeran, hari: Option<i64>) -> Result<Value, KernelError> {
        let sejak = hari.map(|h| Utc::now() - Duration::days(h.clamp(1, 365)));
        sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM (
                SELECT COUNT(*) AS total,
                       COUNT(*) FILTER (WHERE e.status = 'DRAF') AS draf,
                       COUNT(*) FILTER (WHERE e.status = 'DIAJUKAN') AS diajukan,
                       COUNT(*) FILTER (WHERE e.status = 'DIVALIDASI') AS divalidasi,
                       COUNT(*) FILTER (WHERE e.status = 'DIPUBLIKASI') AS dipublikasi,
                       COUNT(*) FILTER (WHERE e.status = 'DITOLAK') AS ditolak,
                       COUNT(*) FILTER (WHERE ABS(e.deviasi_pct) > 25.0) AS anomali
                  FROM entri_harga e LEFT JOIN pasar p ON p.kode = e.pasar_id
                 WHERE {CAKUPAN_SQL} AND ($4::timestamptz IS NULL OR e.dicatat_pada >= $4)) t"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(sejak)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("harga_ringkasan", e))
    }

    /// Average producer and consumer price per day (or week), oldest first.
    ///
    /// Read from the entries themselves, so the chart does not depend on when the materialized view was last
    /// refreshed. A day without a validated field price uses the official price (`sumber = EKSTERNAL`).
    pub async fn harga_tren(
        &self,
        komoditas: &str,
        kabupaten: &str,
        hari: i64,
        mingguan: bool,
    ) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(concat!(
            "WITH batas AS (
                 SELECT (NOW() AT TIME ZONE 'Asia/Jakarta')::date - $3::int AS dari
             ), lapangan AS (
                 SELECT date_trunc($4, e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal,
                        ROUND(AVG(e.harga) FILTER (WHERE e.tipe = 'PRODUSEN'))::float8 AS produsen,
                        ROUND(AVG(e.harga) FILTER (WHERE e.tipe = 'KONSUMEN'))::float8 AS konsumen
                   FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id, batas b
                  WHERE e.komoditas_kode = $1 AND p.kabupaten_kode = $2
                    AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                    AND e.dicatat_pada >= b.dari::timestamp AT TIME ZONE 'Asia/Jakarta'
                  GROUP BY 1
             ), pilih AS (
                 SELECT s.id FROM harga_eksternal x JOIN sumber_data s ON s.id = x.sumber_id, batas b
                  WHERE x.komoditas_kode = $1 AND x.kabupaten_kode = $2 AND x.tipe = 'KONSUMEN' AND x.tanggal >= b.dari
                  GROUP BY s.id, s.kode
                  ORDER BY ", urut_sumber!("s.kode", "MAX(x.tanggal)", "(NOW() AT TIME ZONE 'Asia/Jakarta')::date"), " LIMIT 1
             ), resmi AS (
                 SELECT date_trunc($4, x.tanggal::timestamp)::date AS tanggal, ROUND(AVG(x.harga))::float8 AS konsumen
                   FROM harga_eksternal x, batas b
                  WHERE x.komoditas_kode = $1 AND x.kabupaten_kode = $2 AND x.tipe = 'KONSUMEN' AND x.tanggal >= b.dari
                    AND x.sumber_id = (SELECT id FROM pilih)
                  GROUP BY 1
             )
             SELECT to_jsonb(t) FROM (
                 SELECT tanggal, l.produsen, COALESCE(l.konsumen, r.konsumen) AS konsumen,
                        CASE WHEN l.konsumen IS NULL AND r.konsumen IS NOT NULL THEN 'EKSTERNAL' ELSE 'LAPANGAN' END AS sumber
                   FROM lapangan l FULL JOIN resmi r USING (tanggal)
                  ORDER BY tanggal) t",
        ))
        .bind(komoditas)
        .bind(kabupaten)
        .bind(hari.clamp(1, 365) as i32)
        .bind(if mingguan { "week" } else { "day" })
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("harga_tren", e))
    }

    /// One entry with its evidence and automatic checks; `None` also when it is outside the caller's scope.
    pub async fn get_harga_scoped(
        &self,
        cakupan: &CakupanPeran,
        rujukan: &Rujukan,
    ) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM (
                SELECT {ENTRI_KOLOM}, {DETAIL_KOLOM} {ENTRI_FROM}
                 WHERE {CAKUPAN_SQL} AND (e.id = $4 OR e.kode = $5) LIMIT 1) t"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(rujukan.id)
        .bind(rujukan.kode.as_deref())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_harga_scoped", e))
    }

    pub async fn get_harga_riwayat(&self, id: i64) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(RIWAYAT_SQL)
            .bind(id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("get_harga_riwayat", e))
    }

    pub async fn get_harga_versi(&self, id: i64) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(VERSI_SQL)
            .bind(id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("get_harga_versi", e))
    }

    /// Where the price came from and everything that happened to it; `entri` is a row of [`Self::get_harga_scoped`].
    pub async fn get_harga_lineage(&self, id: i64, entri: &Value) -> Result<Value, KernelError> {
        let versi = self.get_harga_versi(id).await?;
        let riwayat = self.get_harga_riwayat(id).await?;
        let tugas: Vec<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT t.id::text AS id, t.kode, t.judul, te.ditautkan_pada
                  FROM tugas_entri te JOIN tugas_lapangan t ON t.id = te.tugas_id
                 WHERE te.entri_id = $1 ORDER BY te.ditautkan_pada, t.id) t",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("harga_lineage_tugas", e))?;
        let audit: Vec<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT a.id::text AS id, a.waktu, a.aksi, a.aktor_nama, a.aktor_peran::text AS aktor_peran, a.hasil,
                       a.correlation_id
                  FROM audit_log a
                 WHERE a.entitas = 'entri_harga'
                   AND a.waktu >= (SELECT dibuat_pada - INTERVAL '1 day' FROM entri_harga WHERE id = $1)
                   AND (a.entitas_id IN ($1::text, $2) OR a.metadata->'ids' @> jsonb_build_array($1::text)
                        OR a.metadata->'ids' @> jsonb_build_array($1::bigint))
                 ORDER BY a.waktu, a.id LIMIT 100) t",
        )
        .bind(id)
        .bind(entri["kode"].as_str().unwrap_or_default())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("harga_lineage_audit", e))?;

        let ambil = |kunci: &[&str]| -> Value {
            kunci.iter().map(|k| ((*k).to_string(), entri[*k].clone())).collect::<serde_json::Map<_, _>>().into()
        };
        let mut inti = ambil(&[
            "id", "kode", "komoditas_kode", "komoditas_nama", "pasar_id", "pasar_nama", "kabupaten_kode", "tipe",
            "harga", "satuan", "status",
        ]);
        inti["kabupaten_nama"] = entri["wilayah"].clone();
        let mut asal = ambil(&[
            "sumber", "petugas_id", "petugas_nama", "dicatat_pada", "lat", "lng", "dalam_geofence", "kode_pedagang",
        ]);
        asal["diterima_pada"] = entri["dibuat_pada"].clone();
        asal["tugas"] = tugas.into();
        Ok(json!({
            "entri": inti,
            "asal": asal,
            "validasi_otomatis": ambil(&["flag_validasi", "skor_anomali", "deviasi_pct"]),
            "validasi": tahap(entri, "divalidasi"),
            "publikasi": tahap(entri, "dipublikasi"),
            "penolakan": tahap(entri, "ditolak"),
            "versi_terkini": versi.iter().filter_map(|v| v["versi"].as_i64()).max().unwrap_or(0),
            "versi": versi,
            "riwayat": riwayat,
            "audit": audit,
        }))
    }

    /// Unit of the commodity and the data the automatic checks compare with.
    async fn konteks_harga(
        &self,
        input: &CreateHargaInput,
        dicatat: DateTime<Utc>,
    ) -> Result<(String, KonteksValidasi), KernelError> {
        let acuan = sqlx::query(
            "SELECT p.lat, p.lng, p.radius_meter, p.kabupaten_kode, k.harga_acuan, k.satuan
               FROM pasar p, komoditas k
              WHERE p.kode = $1 AND k.kode = $2 AND p.aktif AND k.status::text = 'AKTIF'",
        )
        .bind(&input.pasar_id)
        .bind(&input.komoditas_kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("harga_acuan", e))?
        .ok_or_else(|| KernelError::Validation("komoditas atau pasar tidak dikenal atau tidak aktif".into()))?;
        let kabupaten: String = acuan.get("kabupaten_kode");

        let batas: Option<(i32, i32)> = sqlx::query_as(
            "SELECT batas_min, batas_maks FROM batas_harga
              WHERE komoditas_kode = $1 AND (kabupaten_kode = $2 OR kabupaten_kode IS NULL)
                AND berlaku_dari <= ($3 AT TIME ZONE 'Asia/Jakarta')::date
              ORDER BY (kabupaten_kode IS NULL), berlaku_dari DESC LIMIT 1",
        )
        .bind(&input.komoditas_kode)
        .bind(&kabupaten)
        .bind(dicatat)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("harga_batas", e))?;
        let histori: Vec<i32> = sqlx::query_scalar(
            "SELECT e.harga FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.komoditas_kode = $1 AND e.tipe::text = $2 AND p.kabupaten_kode = $3
                AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada BETWEEN $4 AND $5
              ORDER BY e.dicatat_pada DESC LIMIT 500",
        )
        .bind(&input.komoditas_kode)
        .bind(&input.tipe)
        .bind(&kabupaten)
        .bind(dicatat - Duration::days(HARI_HISTORI))
        .bind(dicatat)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("harga_histori", e))?;
        let duplikat: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM entri_harga e
              WHERE e.pasar_id = $1 AND e.komoditas_kode = $2 AND e.tipe::text = $3
                AND e.kode_pedagang IS NOT DISTINCT FROM $4 AND e.status NOT IN ('DRAF', 'DITOLAK')
                AND e.dicatat_pada BETWEEN $5 AND $6)",
        )
        .bind(&input.pasar_id)
        .bind(&input.komoditas_kode)
        .bind(&input.tipe)
        .bind(input.kode_pedagang.as_deref())
        .bind(dicatat - Duration::hours(JENDELA_BENTROK_JAM))
        .bind(dicatat + Duration::hours(JENDELA_BENTROK_JAM))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("harga_duplikat", e))?;

        let konteks = KonteksValidasi {
            batas,
            pasar_lat: acuan.get("lat"),
            pasar_lng: acuan.get("lng"),
            radius_meter: acuan.get("radius_meter"),
            harga_acuan: acuan_tipe(acuan.get("harga_acuan"), &input.tipe),
            histori,
            duplikat,
        };
        Ok((acuan.get("satuan"), konteks))
    }

    pub async fn create_harga_tx(
        &self,
        petugas_id: Uuid,
        actor_role: &str,
        input: &CreateHargaInput,
        principal: Option<&Principal>,
    ) -> Result<HasilKirimHarga, KernelError> {
        if input.harga <= 0 || input.harga > 100_000_000 {
            return Err(KernelError::Validation("nilai harga harus antara 1 dan 100.000.000 rupiah".into()));
        }
        if !matches!(input.tipe.as_str(), "PRODUSEN" | "KONSUMEN") {
            return Err(KernelError::Validation("tipe harga harus PRODUSEN atau KONSUMEN".into()));
        }
        let kualitas = input.kualitas.as_deref().unwrap_or("MEDIUM");
        if !matches!(kualitas, "PREMIUM" | "MEDIUM" | "ASALAN") {
            return Err(KernelError::Validation("kualitas harus PREMIUM, MEDIUM, atau ASALAN".into()));
        }
        let lokasi = match (input.lat, input.lng) {
            (Some(lat), Some(lng)) => Some((lat, lng)),
            (None, None) => None,
            _ => return Err(KernelError::Validation("lat dan lng harus diisi bersamaan".into())),
        };
        let dicatat = input.dicatat_pada.unwrap_or_else(Utc::now);
        if dicatat > Utc::now() + Duration::minutes(5) {
            return Err(KernelError::Validation("waktu pencatatan di masa depan".into()));
        }

        let mut tx = self.pool.begin().await.map_err(|e| map_db("create_harga_begin", e))?;
        if let Some(ada) = entri_berkunci(&mut tx, petugas_id, input.idempotency_key.as_deref()).await? {
            return Ok(ada);
        }
        let (satuan, konteks) = self.konteks_harga(input, dicatat).await?;
        let mut cek = validasi(input.harga, lokasi, &konteks);

        let bentrok: Option<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('id', e.id::text, 'harga', e.harga, 'dicatat_pada', e.dicatat_pada,
                                       'petugas', COALESCE(u.nama, ''))
               FROM entri_harga e LEFT JOIN pengguna u ON u.id = e.petugas_id
              WHERE e.pasar_id = $1 AND e.komoditas_kode = $2 AND e.tipe::text = $3
                AND e.petugas_id IS DISTINCT FROM $4 AND e.status NOT IN ('DRAF', 'DITOLAK') AND e.harga <> $5
                AND e.dicatat_pada BETWEEN $6 AND $7
              ORDER BY ABS(EXTRACT(epoch FROM e.dicatat_pada - $8)), e.id LIMIT 1",
        )
        .bind(&input.pasar_id)
        .bind(&input.komoditas_kode)
        .bind(&input.tipe)
        .bind(petugas_id)
        .bind(input.harga)
        .bind(dicatat - Duration::hours(JENDELA_BENTROK_JAM))
        .bind(dicatat + Duration::hours(JENDELA_BENTROK_JAM))
        .bind(dicatat)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("harga_bentrok", e))?;
        if let Some(versi_server) = bentrok {
            if !input.pertahankan {
                return Ok(HasilKirimHarga::Bentrok(versi_server));
            }
            cek.flag.bentrok = true;
        }

        let flag = serde_json::to_value(&cek.flag).unwrap_or_else(|_| json!({}));
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO entri_harga
               (komoditas_kode, pasar_id, tipe, harga, satuan, kualitas, sumber, status, lat, lng, catatan,
                idempotency_key, petugas_id, dicatat_pada, kode_pedagang, deviasi_pct, skor_anomali,
                dalam_geofence, flag_validasi)
             VALUES ($1, $2, $3::tipe_harga, $4, $5, $6::kualitas, 'LAPANGAN'::sumber_harga,
                     'DIAJUKAN'::status_entri, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
             ON CONFLICT (petugas_id, idempotency_key) DO NOTHING
             RETURNING id",
        )
        .bind(&input.komoditas_kode)
        .bind(&input.pasar_id)
        .bind(&input.tipe)
        .bind(input.harga)
        .bind(&satuan)
        .bind(kualitas)
        .bind(input.lat)
        .bind(input.lng)
        .bind(input.catatan.as_deref())
        .bind(input.idempotency_key.as_deref())
        .bind(petugas_id)
        .bind(dicatat)
        .bind(input.kode_pedagang.as_deref())
        .bind(cek.deviasi_pct)
        .bind(cek.skor_anomali)
        .bind(cek.dalam_geofence)
        .bind(flag)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("create_harga_insert", e))?;
        let Some(id) = id else {
            // The same key arrived twice at the same time: answer with the row that won.
            return entri_berkunci(&mut tx, petugas_id, input.idempotency_key.as_deref())
                .await?
                .ok_or_else(|| KernelError::Internal("entri harga berkunci tidak ditemukan".into()));
        };

        // `entri_harga_versi` (versi 1) is recorded automatically by DB trigger `trg_entri_harga_versi`.
        sqlx::query(
            "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
             VALUES ($1, NULL, 'DIAJUKAN'::status_entri, $2, 'input harga lapangan')",
        )
        .bind(id)
        .bind(petugas_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("create_harga_riwayat", e))?;
        tautkan_tugas(&mut tx, id, petugas_id, input, dicatat).await?;

        let event = AuditWriteEvent {
            aktor_peran: Some(actor_role.into()),
            sesudah: Some(json!({ "komoditas_kode": input.komoditas_kode, "pasar_id": input.pasar_id, "harga": input.harga })),
            ..AuditWriteEvent::baru(Some(petugas_id), "HARGA_INPUT", "entri_harga", id.to_string())
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("create_harga_commit", e))?;
        Ok(HasilKirimHarga::Tersimpan { id, status: "DIAJUKAN".into() })
    }

    /// Apply one status change to many entries. Entries that may not change are skipped with a reason; the
    /// others go through. Attempts that break the separation of duties are audited as `DITOLAK`.
    pub async fn bulk_harga_tx(
        &self,
        ids: &[i64],
        aksi: AksiHarga,
        actor_id: Uuid,
        cakupan: &CakupanPeran,
        alasan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<HasilBulkHarga, KernelError> {
        let mut unik: Vec<i64> = Vec::with_capacity(ids.len());
        for id in ids {
            if !unik.contains(id) {
                unik.push(*id);
            }
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_harga_begin", e))?;
        // The version trigger records this user as the author of the change.
        sqlx::query("SELECT set_config('garda.aktor_id', $1, true)")
            .bind(actor_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_harga_aktor", e))?;
        let rows = sqlx::query(&format!(
            "SELECT e.id, e.status::text AS status, e.petugas_id, e.divalidasi_oleh
               FROM entri_harga e LEFT JOIN pasar p ON p.kode = e.pasar_id
              WHERE {CAKUPAN_SQL} AND e.id = ANY($4) ORDER BY e.id FOR UPDATE OF e"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(&unik)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("bulk_harga_lock", e))?;

        let mut hasil = HasilBulkHarga::default();
        let mut dari: Vec<String> = Vec::new();
        for id in unik {
            let Some(row) = rows.iter().find(|r| r.get::<i64, _>("id") == id) else {
                hasil.dilewati.push((id, SEBAB_TIDAK_DITEMUKAN));
                continue;
            };
            let status: String = row.get("status");
            let pencatat = row.get::<Option<Uuid>, _>("petugas_id") == Some(actor_id);
            let validator = row.get::<Option<Uuid>, _>("divalidasi_oleh") == Some(actor_id);
            match aksi.periksa(&status, pencatat, validator) {
                Some(sebab) => hasil.dilewati.push((id, sebab)),
                None => {
                    hasil.berhasil.push(id);
                    dari.push(status);
                }
            }
        }

        if !hasil.berhasil.is_empty() {
            let perubahan = match aksi {
                AksiHarga::Ajukan => "",
                AksiHarga::Validasi => ", divalidasi_oleh = $3, divalidasi_pada = NOW()",
                AksiHarga::Publikasi => ", dipublikasi_oleh = $3, dipublikasi_pada = NOW()",
                AksiHarga::Tolak => ", ditolak_oleh = $3, ditolak_pada = NOW(), alasan_penolakan = $4",
                AksiHarga::Kembalikan => ", divalidasi_oleh = NULL, divalidasi_pada = NULL",
            };
            sqlx::query(&format!(
                "UPDATE entri_harga SET status = $2::status_entri, diupdate_pada = NOW(){perubahan}
                  WHERE id = ANY($1) AND ($3::uuid IS NOT NULL OR $4::text IS NULL)"
            ))
            .bind(&hasil.berhasil)
            .bind(aksi.tujuan())
            .bind(actor_id)
            .bind(alasan)
            .execute(&mut *tx)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(db) if db.code().as_deref() == Some("23514") => {
                    KernelError::Forbidden("pelanggaran pemisahan tugas tiga peran pada basis data".into())
                }
                _ => map_db("bulk_harga_update", e),
            })?;
            sqlx::query(
                "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
                 SELECT x.id, x.dari::status_entri, $3::status_entri, $4, $5
                   FROM UNNEST($1::bigint[], $2::text[]) AS x(id, dari)",
            )
            .bind(&hasil.berhasil)
            .bind(&dari)
            .bind(aksi.tujuan())
            .bind(actor_id)
            .bind(alasan)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_harga_riwayat", e))?;
            let ids: Vec<String> = hasil.berhasil.iter().map(i64::to_string).collect();
            let event = AuditWriteEvent {
                metadata: Some(json!({ "ids": ids, "gagal": hasil.dilewati.len(), "alasan": alasan })),
                ..AuditWriteEvent::baru(
                    Some(actor_id),
                    format!("HARGA_{}", aksi.nama()),
                    "entri_harga",
                    format!("{} entri", ids.len()),
                )
            };
            record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        }

        let langgar: Vec<String> = hasil
            .dilewati
            .iter()
            .filter(|(_, sebab)| *sebab == SEBAB_PEMISAHAN_TUGAS)
            .map(|(id, _)| id.to_string())
            .collect();
        if !langgar.is_empty() {
            let event = AuditWriteEvent {
                hasil: "DITOLAK".into(),
                metadata: Some(json!({ "ids": langgar, "sebab": SEBAB_PEMISAHAN_TUGAS })),
                ..AuditWriteEvent::baru(
                    Some(actor_id),
                    format!("HARGA_{}", aksi.nama()),
                    "entri_harga",
                    format!("{} entri", langgar.len()),
                )
            };
            record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        }
        tx.commit().await.map_err(|e| map_db("bulk_harga_commit", e))?;
        Ok(hasil)
    }
}

/// Entry this officer already sent with the same idempotency key.
async fn entri_berkunci(
    tx: &mut Transaction<'_, Postgres>,
    petugas_id: Uuid,
    kunci: Option<&str>,
) -> Result<Option<HasilKirimHarga>, KernelError> {
    let Some(kunci) = kunci else { return Ok(None) };
    let ada: Option<(i64, String)> = sqlx::query_as(
        "SELECT id, status::text FROM entri_harga WHERE petugas_id = $1 AND idempotency_key = $2 LIMIT 1",
    )
    .bind(petugas_id)
    .bind(kunci)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("harga_idemp_check", e))?;
    Ok(ada.map(|(id, status)| HasilKirimHarga::Diulang { id, status }))
}

/// Count the entry towards the officer's open task for this market, type and commodity.
async fn tautkan_tugas(
    tx: &mut Transaction<'_, Postgres>,
    entri_id: i64,
    petugas_id: Uuid,
    input: &CreateHargaInput,
    dicatat: DateTime<Utc>,
) -> Result<(), KernelError> {
    let tugas: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM tugas_lapangan
          WHERE petugas_id = $1 AND pasar_id = $2 AND tipe::text = $3 AND status <> 'SELESAI'
            AND $4 = ANY(komoditas) AND dibuat_pada <= $5
          ORDER BY tenggat, id LIMIT 1 FOR UPDATE",
    )
    .bind(petugas_id)
    .bind(&input.pasar_id)
    .bind(&input.tipe)
    .bind(&input.komoditas_kode)
    .bind(dicatat)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("harga_tugas", e))?;
    let Some(tugas) = tugas else { return Ok(()) };
    sqlx::query("INSERT INTO tugas_entri (tugas_id, entri_id) VALUES ($1, $2)")
        .bind(tugas)
        .bind(entri_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("harga_tugas_tautan", e))?;
    // Progress counts commodities, so a second price of the same commodity adds nothing.
    sqlx::query(
        "UPDATE tugas_lapangan t SET jumlah_selesai = LEAST(t.target, t.jumlah_selesai + 1)
          WHERE t.id = $1 AND NOT EXISTS (
                SELECT 1 FROM tugas_entri te JOIN entri_harga e ON e.id = te.entri_id
                 WHERE te.tugas_id = t.id AND e.komoditas_kode = $2 AND te.entri_id <> $3)",
    )
    .bind(tugas)
    .bind(&input.komoditas_kode)
    .bind(entri_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_db("harga_tugas_progres", e))?;
    Ok(())
}
