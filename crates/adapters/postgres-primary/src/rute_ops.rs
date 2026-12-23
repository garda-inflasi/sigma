//! Spatial queries: road disruptions, ports and crossings, places, region borders, supply balance and the
//! saved distribution plans.
//!
//! Rows are built as JSON in SQL because their shape is the HTTP contract of `/v1/spasial/*`. IDs are strings.

use chrono::{DateTime, NaiveDate, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use spasial::feri::{Pelabuhan, Penyeberangan};
use spasial::geometri::{Titik, sederhanakan_cincin, titik_di_poligon};
use spasial::rute::GangguanAktif;
use spasial::{Koordinat, haversine_km};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_11_16::{PgOps1116, map_gangguan};

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// More active closures than this are not sent to the routing engine.
const MAKS_GANGGUAN: i64 = 50;
const MAKS_RIWAYAT: i64 = 20;

/// Changes of one disruption; `None` keeps the stored value.
#[derive(Debug, Clone, Default)]
pub struct GangguanUbah {
    pub judul: Option<String>,
    pub jenis: Option<String>,
    pub tingkat: Option<String>,
    pub ruas_jalan: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub radius_m: Option<i32>,
    pub keterangan: Option<String>,
    pub aktif: Option<bool>,
    pub mulai: Option<DateTime<Utc>>,
    pub perkiraan_selesai: Option<DateTime<Utc>>,
    pub bencana_id: Option<Uuid>,
}

/// Supply balance of one commodity in one period.
#[derive(Debug, Clone)]
pub struct NeracaKomoditas {
    pub komoditas_nama: String,
    pub periode: NaiveDate,
    pub wilayah: Vec<SaldoWilayah>,
    /// Some rows are seed rows (`sumber = 'DEMO'`); only possible outside the production data environment.
    pub demo: bool,
    /// Estimated from published production and consumption because no balance is stored.
    pub perkiraan: bool,
}

/// `sumber` of balances and routes that come from `v_neraca_perkiraan`.
pub const SUMBER_PERKIRAAN: &str = "PERKIRAAN";

#[derive(Debug, Clone)]
pub struct SaldoWilayah {
    pub kode: String,
    pub nama: String,
    pub titik: Koordinat,
    /// Positive is surplus, negative is deficit.
    pub ton: f64,
}

/// One route of a plan to save.
#[derive(Debug, Clone)]
pub struct RuteRencana {
    pub asal_kode: String,
    pub tujuan_kode: String,
    pub volume_ton: f64,
    pub jarak_km: f64,
    pub jam_tempuh: f64,
    pub biaya: i64,
    /// `VALHALLA`, `MULTIMODA` or `ESTIMASI`.
    pub sumber_jarak: &'static str,
}

#[derive(Debug, Clone)]
pub struct RencanaBaru {
    pub komoditas_kode: String,
    pub periode: NaiveDate,
    /// Planned from a seed balance: its routes are saved as `DEMO`, so production reads never show them.
    pub demo: bool,
    pub parameter: Value,
    pub total_volume_ton: f64,
    pub total_biaya: i64,
    pub belum_terpenuhi_ton: f64,
    pub biaya_pembanding: Option<i64>,
    pub rute: Vec<RuteRencana>,
}

impl PgOps1116 {
    // ── Road disruptions ────────────────────────────────────────────────────

    pub async fn daftar_gangguan(&self, aktif: Option<bool>) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT g.id::text AS id, g.kode, g.judul, g.jenis, g.tingkat, g.kabupaten_kode,
                       k.nama AS kabupaten_nama, g.ruas_jalan, g.lat, g.lng, g.radius_m, g.keterangan,
                       g.aktif, g.mulai, g.perkiraan_selesai, g.bencana_id
                  FROM gangguan_jalan g
                  LEFT JOIN kabupaten k ON k.kode = g.kabupaten_kode
                 WHERE $1::boolean IS NULL OR g.aktif = $1
                 ORDER BY g.aktif DESC, g.mulai DESC, g.kode
                 LIMIT 200) t",
        )
        .bind(aktif)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("daftar_gangguan", e))
    }

    pub async fn gangguan_aktif(&self) -> Result<Vec<GangguanAktif>, KernelError> {
        let rows = sqlx::query(
            "SELECT g.id::text AS id, g.kode, g.judul, g.jenis, g.tingkat, g.kabupaten_kode,
                    k.nama AS kabupaten_nama, g.ruas_jalan, g.lat, g.lng, g.radius_m, g.keterangan,
                    g.mulai, g.perkiraan_selesai
               FROM gangguan_jalan g
               LEFT JOIN kabupaten k ON k.kode = g.kabupaten_kode
              WHERE g.aktif
              ORDER BY (g.tingkat = 'TUTUP_TOTAL') DESC, g.mulai DESC, g.kode
              LIMIT $1",
        )
        .bind(MAKS_GANGGUAN)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("gangguan_aktif", e))?;
        Ok(rows
            .into_iter()
            .map(|r| GangguanAktif {
                id: r.get("id"),
                kode: r.get("kode"),
                judul: r.get("judul"),
                jenis: r.get("jenis"),
                tingkat: r.get("tingkat"),
                kabupaten_kode: r.get("kabupaten_kode"),
                kabupaten_nama: r.get("kabupaten_nama"),
                ruas_jalan: r.get("ruas_jalan"),
                lat: r.get("lat"),
                lng: r.get("lng"),
                radius_m: r.get("radius_m"),
                keterangan: r.get("keterangan"),
                aktif: true,
                mulai: Some(r.get::<DateTime<Utc>, _>("mulai").to_rfc3339()),
                perkiraan_selesai: r.get::<Option<DateTime<Utc>>, _>("perkiraan_selesai").map(|t| t.to_rfc3339()),
            })
            .collect())
    }

    /// `false` when the disruption does not exist.
    pub async fn ubah_gangguan_tx(
        &self,
        id: Uuid,
        u: &GangguanUbah,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("ubah_gangguan_begin", e))?;
        let foto = "SELECT to_jsonb(t) FROM (SELECT kode, judul, jenis, tingkat, ruas_jalan, lat, lng, radius_m,
                           keterangan, aktif, mulai, perkiraan_selesai, bencana_id
                      FROM gangguan_jalan WHERE id = $1 FOR UPDATE) t";
        let baca = |ctx: &'static str| move |e| map_db(ctx, e);
        let Some(sebelum) = sqlx::query_scalar::<_, Value>(foto)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(baca("ubah_gangguan_sebelum"))?
        else {
            return Ok(false);
        };
        sqlx::query(
            "UPDATE gangguan_jalan
                SET judul = COALESCE($2, judul), jenis = COALESCE($3, jenis), tingkat = COALESCE($4, tingkat),
                    ruas_jalan = COALESCE($5, ruas_jalan), lat = COALESCE($6, lat), lng = COALESCE($7, lng),
                    radius_m = COALESCE($8, radius_m), keterangan = COALESCE($9, keterangan),
                    aktif = COALESCE($10, aktif), perkiraan_selesai = COALESCE($11, perkiraan_selesai),
                    mulai = COALESCE($12, mulai), bencana_id = COALESCE($13, bencana_id),
                    diperbarui_pada = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(u.judul.as_deref())
        .bind(u.jenis.as_deref())
        .bind(u.tingkat.as_deref())
        .bind(u.ruas_jalan.as_deref())
        .bind(u.lat)
        .bind(u.lng)
        .bind(u.radius_m)
        .bind(u.keterangan.as_deref())
        .bind(u.aktif)
        .bind(u.perkiraan_selesai)
        .bind(u.mulai)
        .bind(u.bencana_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_gangguan("ubah_gangguan", e))?;
        let terbalik: Option<bool> =
            sqlx::query_scalar("SELECT perkiraan_selesai < mulai FROM gangguan_jalan WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(baca("ubah_gangguan_rentang"))?;
        if (u.mulai.is_some() || u.perkiraan_selesai.is_some()) && terbalik == Some(true) {
            return Err(KernelError::Validation("perkiraan_selesai tidak boleh sebelum mulai".into()));
        }
        let sesudah: Value = sqlx::query_scalar(foto)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(baca("ubah_gangguan_sesudah"))?;
        let event = AuditWriteEvent {
            sebelum: Some(sebelum),
            sesudah: Some(sesudah),
            ..catatan("UBAH_GANGGUAN_JALAN", "gangguan_jalan", id.to_string())
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("ubah_gangguan_commit", e))?;
        Ok(true)
    }

    // ── Ports and crossings ─────────────────────────────────────────────────

    pub async fn jaringan_laut(&self) -> Result<(Vec<Pelabuhan>, Vec<Penyeberangan>), KernelError> {
        let pelabuhan = sqlx::query("SELECT kode, nama, lat, lng FROM pelabuhan WHERE aktif ORDER BY kode")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("pelabuhan", e))?
            .into_iter()
            .map(|r| Pelabuhan { kode: r.get("kode"), nama: r.get("nama"), lat: r.get("lat"), lng: r.get("lng") })
            .collect();
        let lintas = sqlx::query(
            "SELECT kode, asal_kode, tujuan_kode, nama_kapal, jenis_kapal, jarak_laut_km::float8 AS jarak_laut_km,
                    durasi_layar_menit, waktu_tunggu_pelabuhan_menit, waktu_bongkar_muat_menit,
                    frekuensi_harian::float8 AS frekuensi_harian, kolom_estimasi, sumber, keterangan, jejak
               FROM rute_penyeberangan WHERE aktif ORDER BY kode",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("rute_penyeberangan", e))?
        .into_iter()
        .map(|r| Penyeberangan {
            kode: r.get("kode"),
            asal_kode: r.get("asal_kode"),
            tujuan_kode: r.get("tujuan_kode"),
            nama_kapal: r.get("nama_kapal"),
            jenis_kapal: r.get("jenis_kapal"),
            jarak_laut_km: r.get("jarak_laut_km"),
            durasi_layar_menit: f64::from(r.get::<i32, _>("durasi_layar_menit")),
            waktu_tunggu_menit: f64::from(r.get::<i32, _>("waktu_tunggu_pelabuhan_menit")),
            waktu_bongkar_muat_menit: f64::from(r.get::<i32, _>("waktu_bongkar_muat_menit")),
            frekuensi_harian: r.get("frekuensi_harian"),
            kolom_estimasi: r.get("kolom_estimasi"),
            sumber: r.get("sumber"),
            keterangan: r.get("keterangan"),
            jejak: serde_json::from_value(r.get("jejak")).unwrap_or_default(),
        })
        .collect();
        Ok((pelabuhan, lintas))
    }

    // ── Places ──────────────────────────────────────────────────────────────

    pub async fn titik_desa(
        &self,
        jenis: Option<&str>,
        kabupaten_kode: Option<&str>,
    ) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT l.id::text AS id, l.kode, l.jenis, l.nama, l.kabupaten_kode,
                       COALESCE(k.nama, l.kabupaten_kode) AS kabupaten_nama, l.kecamatan_kode, l.komoditas_utama,
                       l.luas_ha::float8 AS luas_ha, l.estimasi_panen_ton::float8 AS estimasi_panen_ton,
                       l.populasi, l.lat, l.lng
                  FROM lokasi_spasial l
                  LEFT JOIN kabupaten k ON k.kode = l.kabupaten_kode
                 WHERE l.aktif
                   AND ($1::text IS NULL OR l.jenis = $1)
                   AND ($2::text IS NULL OR l.kabupaten_kode = $2)
                 ORDER BY l.jenis, l.kode
                 LIMIT 500) t",
        )
        .bind(jenis)
        .bind(kabupaten_kode)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("titik_desa", e))
    }

    /// Name and position of a farm centre, village, market, cold storage or region by its code.
    pub async fn cari_titik(&self, kode: &str) -> Result<Option<(String, Koordinat)>, KernelError> {
        let row = sqlx::query(
            "SELECT nama, lat, lng FROM (
                SELECT 1 AS urut, nama, lat, lng FROM lokasi_spasial WHERE kode = $1 AND aktif
                UNION ALL SELECT 2, nama, lat, lng FROM pasar WHERE kode = $1 AND aktif
                UNION ALL SELECT 3, nama, lat, lng FROM cold_storage WHERE kode = $1
                UNION ALL SELECT 4, nama, lat, lng FROM kabupaten WHERE kode = $1) t
              ORDER BY urut LIMIT 1",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("cari_titik", e))?;
        Ok(row.map(|r| (r.get("nama"), Koordinat { lat: r.get("lat"), lng: r.get("lng") })))
    }

    /// Active markets and working cold storages with their position.
    pub async fn fasilitas_tujuan(&self) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT 'PASAR' AS jenis, p.kode, p.nama, p.kabupaten_kode, k.nama AS kabupaten_nama, p.lat, p.lng,
                       NULL::int AS kapasitas_ton, NULL::text AS status
                  FROM pasar p JOIN kabupaten k ON k.kode = p.kabupaten_kode WHERE p.aktif
                UNION ALL
                SELECT 'COLD_STORAGE', COALESCE(c.kode, c.id::text), c.nama, c.kabupaten_kode, k.nama, c.lat, c.lng,
                       c.kapasitas_ton, c.status::text
                  FROM cold_storage c JOIN kabupaten k ON k.kode = c.kabupaten_kode
                 WHERE c.status::text = 'OPERASIONAL'
                 ORDER BY 1, 2) t",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("fasilitas_tujuan", e))
    }

    /// GeoJSON FeatureCollection of the region borders, simplified for the zoom level.
    pub async fn geometri_wilayah(&self, zoom: i32, kotak: Option<[f64; 4]>) -> Result<Value, KernelError> {
        let k = kotak.map(|k| k.to_vec());
        let mut fitur: Vec<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('type', 'Feature', 'id', g.kabupaten_kode, 'properties', jsonb_build_object(
                        'kode', g.kabupaten_kode, 'nama', w.nama, 'level', w.level, 'sumber', g.sumber,
                        'perkiraan', g.sumber <> 'RESMI', 'keterangan', g.keterangan), 'geometry', g.geojson)
               FROM wilayah_geometri g JOIN wilayah w ON w.kode = g.kabupaten_kode
              WHERE $1::float8[] IS NULL
                 OR (g.max_lng >= $1[1] AND g.max_lat >= $1[2] AND g.min_lng <= $1[3] AND g.min_lat <= $1[4])
              ORDER BY g.kabupaten_kode",
        )
        .bind(k)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("geometri_wilayah", e))?;
        let toleransi = match zoom {
            ..=6 => 0.05,
            7..=8 => 0.02,
            9..=10 => 0.008,
            _ => 0.0,
        };
        if toleransi > 0.0 {
            for f in &mut fitur {
                sederhanakan_geometri(&mut f["geometry"], toleransi);
            }
        }
        Ok(json!({ "type": "FeatureCollection", "features": fitur }))
    }

    /// Region of a point: the border that holds it, otherwise the nearest region centre.
    pub async fn wilayah_di_titik(&self, titik: Koordinat) -> Result<Option<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT k.kode, k.nama, k.lat, k.lng,
                    CASE WHEN $1 BETWEEN g.min_lat AND g.max_lat AND $2 BETWEEN g.min_lng AND g.max_lng
                         THEN g.geojson END AS geojson
               FROM kabupaten k LEFT JOIN wilayah_geometri g ON g.kabupaten_kode = k.kode",
        )
        .bind(titik.lat)
        .bind(titik.lng)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("wilayah_di_titik", e))?;
        Ok(rows
            .iter()
            .map(|r| {
                let dalam = r
                    .get::<Option<Value>, _>("geojson")
                    .is_some_and(|g| poligon_dari(&g).iter().any(|p| titik_di_poligon(titik, p)));
                (dalam, haversine_km(titik, Koordinat { lat: r.get("lat"), lng: r.get("lng") }), r)
            })
            .min_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)))
            .map(|(dalam, km, r)| {
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "di_dalam": dalam,
                    "jarak_pusat_km": (km * 10.0).round() / 10.0,
                })
            }))
    }

    /// Cold-storage site candidates; with `tanpa_demo` seed rows are left out.
    pub async fn kandidat_cold_storage(&self, tanpa_demo: bool) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT id::text AS id, kode, kabupaten_kode, lokasi, skor, komponen_skor, alasan, status, sumber
                  FROM kandidat_cold_storage WHERE NOT ($1 AND sumber = 'DEMO') ORDER BY skor DESC, id LIMIT 200) t",
        )
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("kandidat_cold_storage", e))
    }

    // ── Supply balance and distribution routes ──────────────────────────────

    /// Balance rows of one period; without `periode` the newest period of the chosen commodity. With `tanpa_demo`
    /// seed rows are not read, so the newest period is the newest official one. When nothing is stored for the newest
    /// period, the estimates of [`Self::neraca_perkiraan`] are returned instead.
    pub async fn neraca_wilayah(
        &self,
        komoditas_kode: Option<&str>,
        periode: Option<NaiveDate>,
        tanpa_demo: bool,
    ) -> Result<Vec<Value>, KernelError> {
        let resmi: Vec<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT n.id::text AS id, n.komoditas_kode, COALESCE(k.nama, n.komoditas_kode) AS komoditas_nama,
                       n.kabupaten_kode, COALESCE(w.nama, n.kabupaten_kode) AS wilayah, n.periode,
                       n.surplus_defisit_ton::float8 AS surplus_defisit_ton,
                       n.delta_harga_pct::float8 AS delta_harga_pct, n.sumber
                  FROM neraca_wilayah n
                  LEFT JOIN komoditas k ON k.kode = n.komoditas_kode
                  LEFT JOIN wilayah w ON w.kode = n.kabupaten_kode
                 WHERE ($1::text IS NULL OR n.komoditas_kode = $1) AND NOT ($3 AND n.sumber = 'DEMO')
                   AND n.periode = COALESCE($2, (SELECT MAX(periode) FROM neraca_wilayah
                                                  WHERE ($1::text IS NULL OR komoditas_kode = $1)
                                                    AND NOT ($3 AND sumber = 'DEMO')))
                 ORDER BY n.komoditas_kode, n.kabupaten_kode
                 LIMIT 1000) t",
        )
        .bind(komoditas_kode)
        .bind(periode)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("neraca_wilayah", e))?;
        if resmi.is_empty() && periode.is_none() { self.neraca_perkiraan(komoditas_kode).await } else { Ok(resmi) }
    }

    /// Indicative monthly balance: BPS production minus Susenas household consumption (`v_neraca_perkiraan`). Never
    /// an official figure, so every row says `PERKIRAAN` and carries both sides with their years.
    async fn neraca_perkiraan(&self, komoditas_kode: Option<&str>) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT 'perkiraan-' || n.komoditas_kode || '-' || n.kabupaten_kode AS id, n.komoditas_kode,
                       k.nama AS komoditas_nama, n.kabupaten_kode, w.nama AS wilayah,
                       make_date(n.tahun_produksi, 1, 1) AS periode, n.surplus_defisit_ton,
                       NULL::float8 AS delta_harga_pct, $2::text AS sumber,
                       n.produksi_ton, n.konsumsi_ton, n.tahun_produksi, n.tahun_konsumsi
                  FROM v_neraca_perkiraan n
                  JOIN komoditas k ON k.kode = n.komoditas_kode
                  JOIN kabupaten w ON w.kode = n.kabupaten_kode
                 WHERE $1::text IS NULL OR n.komoditas_kode = $1
                 ORDER BY n.komoditas_kode, n.kabupaten_kode
                 LIMIT 1000) t",
        )
        .bind(komoditas_kode)
        .bind(SUMBER_PERKIRAAN)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("neraca_perkiraan", e))
    }

    /// Input of the optimiser. Without a stored balance (no official one with `tanpa_demo`) and without a requested
    /// period the estimate is used; `None` when that does not cover the commodity either.
    pub async fn neraca_komoditas(
        &self,
        komoditas_kode: &str,
        periode: Option<NaiveDate>,
        tanpa_demo: bool,
    ) -> Result<Option<NeracaKomoditas>, KernelError> {
        let rows = sqlx::query(
            "SELECT n.periode, k.nama AS komoditas_nama, n.kabupaten_kode, w.nama, w.lat, w.lng,
                    n.surplus_defisit_ton::float8 AS ton, n.sumber = 'DEMO' AS demo
               FROM neraca_wilayah n
               JOIN komoditas k ON k.kode = n.komoditas_kode
               JOIN kabupaten w ON w.kode = n.kabupaten_kode
              WHERE n.komoditas_kode = $1 AND NOT ($3 AND n.sumber = 'DEMO')
                AND n.periode = COALESCE($2, (SELECT MAX(periode) FROM neraca_wilayah
                                               WHERE komoditas_kode = $1 AND NOT ($3 AND sumber = 'DEMO')))
              ORDER BY n.kabupaten_kode",
        )
        .bind(komoditas_kode)
        .bind(periode)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("neraca_komoditas", e))?;
        if !rows.is_empty() || periode.is_some() {
            return Ok(susun_neraca(&rows, false));
        }
        let rows = sqlx::query(
            "SELECT make_date(n.tahun_produksi, 1, 1) AS periode, k.nama AS komoditas_nama, n.kabupaten_kode, w.nama,
                    w.lat, w.lng, n.surplus_defisit_ton AS ton, false AS demo
               FROM v_neraca_perkiraan n
               JOIN komoditas k ON k.kode = n.komoditas_kode
               JOIN kabupaten w ON w.kode = n.kabupaten_kode
              WHERE n.komoditas_kode = $1
              ORDER BY n.kabupaten_kode",
        )
        .bind(komoditas_kode)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("neraca_komoditas_perkiraan", e))?;
        Ok(susun_neraca(&rows, true))
    }

    /// Commodities that only have an estimate and no open proposal: the ones `GET /v1/spasial/rute` plans itself.
    pub async fn komoditas_perkiraan_tanpa_rute(&self, tanpa_demo: bool) -> Result<Vec<String>, KernelError> {
        sqlx::query_scalar(
            "SELECT DISTINCT n.komoditas_kode
               FROM v_neraca_perkiraan n
              WHERE NOT EXISTS (SELECT 1 FROM neraca_wilayah r
                                 WHERE r.komoditas_kode = n.komoditas_kode AND NOT ($1 AND r.sumber = 'DEMO'))
                AND NOT EXISTS (SELECT 1 FROM rute_distribusi d
                                 WHERE d.komoditas_kode = n.komoditas_kode AND d.status <> 'DIGANTIKAN'
                                   AND NOT ($1 AND d.sumber = 'DEMO'))
              ORDER BY 1",
        )
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("komoditas_perkiraan", e))
    }

    /// Routes that are not replaced; with `tanpa_demo` seed routes are left out.
    pub async fn rute_distribusi(&self, tanpa_demo: bool) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT r.id::text AS id, r.kode, r.asal_kode, a.nama AS asal, r.tujuan_kode, z.nama AS tujuan,
                       r.komoditas_kode, k.nama AS komoditas_nama, r.volume_ton::float8 AS volume_ton, r.jarak_km,
                       r.jam_tempuh::float8 AS jam_tempuh, r.biaya, r.status, r.sumber,
                       COALESCE(o.parameter->>'sumber_neraca' = 'PERKIRAAN', false) AS perkiraan,
                       r.optimasi_id::text AS optimasi_id
                  FROM rute_distribusi r
                  JOIN kabupaten a ON a.kode = r.asal_kode
                  JOIN kabupaten z ON z.kode = r.tujuan_kode
                  JOIN komoditas k ON k.kode = r.komoditas_kode
                  LEFT JOIN optimasi_rute o ON o.id = r.optimasi_id
                 WHERE r.status <> 'DIGANTIKAN' AND NOT ($1 AND r.sumber = 'DEMO')
                 ORDER BY r.biaya DESC, r.id
                 LIMIT 500) t",
        )
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("rute_distribusi", e))
    }

    pub async fn riwayat_optimasi(&self) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT o.id::text AS id, o.kode, o.komoditas_kode, COALESCE(k.nama, o.komoditas_kode) AS komoditas_nama,
                       o.periode, o.total_volume_ton::float8 AS total_volume_ton, o.total_biaya,
                       o.belum_terpenuhi_ton::float8 AS belum_terpenuhi_ton, o.biaya_pembanding,
                       p.nama AS dibuat_oleh, o.dibuat_pada,
                       CASE WHEN o.parameter->>'sumber_neraca' IN ('DEMO', 'PERKIRAAN')
                            THEN o.parameter->>'sumber_neraca' END AS sumber
                  FROM optimasi_rute o
                  LEFT JOIN komoditas k ON k.kode = o.komoditas_kode
                  LEFT JOIN pengguna p ON p.id = o.dibuat_oleh
                 ORDER BY o.dibuat_pada DESC, o.id DESC
                 LIMIT $1) t",
        )
        .bind(MAKS_RIWAYAT)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("riwayat_optimasi", e))
    }

    /// Save a plan with its proposed routes and return its ID and code. Older proposals of the same commodity and
    /// period are marked as replaced.
    pub async fn simpan_optimasi_tx(
        &self,
        r: &RencanaBaru,
        principal: Option<&Principal>,
    ) -> Result<(i64, String), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("simpan_optimasi_begin", e))?;
        let pembuat = principal.and_then(|p| Uuid::parse_str(&p.user_id).ok());
        let row = sqlx::query(
            "WITH baru AS (
                INSERT INTO optimasi_rute (komoditas_kode, periode, parameter, total_volume_ton, total_biaya,
                                           belum_terpenuhi_ton, biaya_pembanding, dibuat_oleh)
                VALUES ($1, $2, $3, $4::numeric(12,1), $5, $6::numeric(12,1), $7,
                        (SELECT id FROM pengguna WHERE id = $8))
                RETURNING id)
             SELECT id, 'OPT-' || lpad(id::text, 6, '0') AS kode FROM baru",
        )
        .bind(&r.komoditas_kode)
        .bind(r.periode)
        .bind(&r.parameter)
        .bind(r.total_volume_ton)
        .bind(r.total_biaya)
        .bind(r.belum_terpenuhi_ton)
        .bind(r.biaya_pembanding)
        .bind(pembuat)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("simpan_optimasi", e))?;
        let (id, kode): (i64, String) = (row.get("id"), row.get("kode"));
        sqlx::query("UPDATE optimasi_rute SET kode = $2 WHERE id = $1")
            .bind(id)
            .bind(&kode)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("simpan_optimasi_kode", e))?;
        sqlx::query(
            "UPDATE rute_distribusi r SET status = 'DIGANTIKAN'
               FROM optimasi_rute o
              WHERE o.id = r.optimasi_id AND o.id <> $1 AND o.komoditas_kode = $2 AND o.periode = $3
                AND r.sumber IN ('OPTIMASI', 'DEMO') AND r.status = 'USULAN'",
        )
        .bind(id)
        .bind(&r.komoditas_kode)
        .bind(r.periode)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("gantikan_rute", e))?;
        for x in &r.rute {
            sqlx::query(
                "INSERT INTO rute_distribusi (asal_kode, tujuan_kode, komoditas_kode, volume_ton, jarak_km, jam_tempuh,
                                              biaya, status, sumber, optimasi_id)
                 VALUES ($1, $2, $3, $4::numeric(10,1), $5, $6::numeric(5,1), $7, 'USULAN', $9, $8)",
            )
            .bind(&x.asal_kode)
            .bind(&x.tujuan_kode)
            .bind(&r.komoditas_kode)
            .bind(x.volume_ton)
            .bind(x.jarak_km.round() as i32)
            .bind(x.jam_tempuh)
            .bind(x.biaya)
            .bind(id)
            .bind(if r.demo { "DEMO" } else { "OPTIMASI" })
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("simpan_rute", e))?;
            // An estimate never replaces a measured distance.
            sqlx::query(
                "INSERT INTO jarak_antar_wilayah AS j (asal_kode, tujuan_kode, jarak_km, jam_tempuh, sumber)
                 VALUES ($1, $2, $3::numeric(8,1), $4::numeric(5,1), $5)
                 ON CONFLICT (asal_kode, tujuan_kode) DO UPDATE
                    SET jarak_km = EXCLUDED.jarak_km, jam_tempuh = EXCLUDED.jam_tempuh, sumber = EXCLUDED.sumber,
                        diperbarui_pada = now()
                  WHERE EXCLUDED.sumber <> 'ESTIMASI' OR j.sumber = 'ESTIMASI'",
            )
            .bind(&x.asal_kode)
            .bind(&x.tujuan_kode)
            .bind(x.jarak_km)
            .bind(x.jam_tempuh)
            .bind(x.sumber_jarak)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("simpan_jarak", e))?;
        }
        let event = AuditWriteEvent {
            metadata: Some(json!({
                "kode": kode, "komoditas": r.komoditas_kode, "periode": r.periode, "rute": r.rute.len(),
                "total_volume_ton": r.total_volume_ton, "total_biaya": r.total_biaya,
            })),
            ..catatan("OPTIMASI_RUTE", "optimasi_rute", id.to_string())
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("simpan_optimasi_commit", e))?;
        Ok((id, kode))
    }
}

fn susun_neraca(rows: &[PgRow], perkiraan: bool) -> Option<NeracaKomoditas> {
    let awal = rows.first()?;
    Some(NeracaKomoditas {
        komoditas_nama: awal.get("komoditas_nama"),
        periode: awal.get("periode"),
        demo: rows.iter().any(|r| r.get::<bool, _>("demo")),
        perkiraan,
        wilayah: rows
            .iter()
            .map(|r| SaldoWilayah {
                kode: r.get("kabupaten_kode"),
                nama: r.get("nama"),
                titik: Koordinat { lat: r.get("lat"), lng: r.get("lng") },
                ton: r.get("ton"),
            })
            .collect(),
    })
}

fn catatan(aksi: &str, entitas: &str, entitas_id: String) -> AuditWriteEvent {
    AuditWriteEvent {
        aktor_id: None,
        aktor_nama: None,
        aktor_email: None,
        aktor_peran: None,
        aksi: aksi.into(),
        entitas: entitas.into(),
        entitas_id,
        hasil: "BERHASIL".into(),
        ip: None,
        user_agent: None,
        correlation_id: None,
        sebelum: None,
        sesudah: None,
        metadata: None,
    }
}

/// Polygons (outer ring, then holes) of a GeoJSON Polygon or MultiPolygon; empty when the shape is unknown.
fn poligon_dari(g: &Value) -> Vec<Vec<Vec<Titik>>> {
    match g["type"].as_str() {
        Some("Polygon") => serde_json::from_value(g["coordinates"].clone()).map(|p| vec![p]).unwrap_or_default(),
        Some("MultiPolygon") => serde_json::from_value(g["coordinates"].clone()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn sederhanakan_geometri(g: &mut Value, toleransi: f64) {
    let mut poligon = poligon_dari(g);
    if poligon.is_empty() {
        return;
    }
    for cincin in poligon.iter_mut().flatten() {
        *cincin = sederhanakan_cincin(cincin, toleransi);
    }
    g["coordinates"] = if g["type"] == "Polygon" { json!(poligon[0]) } else { json!(poligon) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometri_disederhanakan_tanpa_mengubah_jenisnya() {
        let lingkaran: Vec<Titik> = (0..=360)
            .map(|d| f64::from(d % 360).to_radians())
            .map(|r| [96.0 + r.cos(), 4.0 + r.sin()])
            .collect();
        let mut satu = json!({ "type": "Polygon", "coordinates": [lingkaran] });
        let mut banyak = json!({ "type": "MultiPolygon", "coordinates": [[lingkaran], [lingkaran]] });
        sederhanakan_geometri(&mut satu, 0.05);
        sederhanakan_geometri(&mut banyak, 0.05);
        assert!(satu["coordinates"][0].as_array().unwrap().len() < 40);
        assert_eq!(banyak["coordinates"].as_array().unwrap().len(), 2);
        assert!(banyak["coordinates"][1][0].as_array().unwrap().len() < 40);
        assert!(titik_di_poligon(Koordinat { lat: 4.0, lng: 96.0 }, &poligon_dari(&satu)[0]));
        // Z values and unknown shapes stay untouched.
        let mut lain = json!({ "type": "Point", "coordinates": [96.0, 4.0] });
        sederhanakan_geometri(&mut lain, 0.05);
        assert_eq!(lain["coordinates"], json!([96.0, 4.0]));
    }
}
