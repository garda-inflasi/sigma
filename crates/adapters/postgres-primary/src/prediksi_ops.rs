//! Registry models and their projections: reading, training results, refresh, evaluation, promotion and simulations.
//!
//! This side owns `model_registry`, `prediksi_harga` and `prediksi_evaluasi`; the ML service is stateless and only
//! computes. Commodities without a registry projection fall back to the published ML cycle (`ml_terbit_ops`), always
//! marked with its own source. Days are counted in WIB, the day a field officer writes down.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use backoffice::sanitize_csv_cell;
use chrono::{DateTime, Days, NaiveDate, SecondsFormat, TimeDelta, Utc};
use kernel::{KernelError, Principal};
use prediksi::kesegaran::{
    Asal, KonteksProyeksi, RingkasModel, baca_faktor, kartu_dari_json, model_terpilih_bawaan,
    model_terpilih_dari_json, peringatan_dari_json, pilih_terbaru, seri_dari_json,
};
use prediksi::komoditas::nama_di_luar_master;
use prediksi::pelatihan::{
    MetrikModel, ModelBaru, ProyeksiBaru, SUMBER_ENTRI, SeriHarga, TitikHarga,
};
use prediksi::proyeksi::{BahanProyeksi, HargaHarian, TitikProyeksi};
use prediksi::{ProyeksiDasar, SimulasiHasil, SimulasiInput};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ml_terbit_ops::{PgMlTerbitOps, SiklusMl};
use crate::rujukan::Rujukan;

const RIWAYAT_GRAFIK_HARI: u64 = 30;

/// Validated field entries as (regency, day, average consumer price). `$1` commodity, `$2` first day.
const HARGA_ENTRI: &str = "
    SELECT ps.kabupaten_kode, 'ENTRI' AS sumber, (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal,
           ROUND(AVG(e.harga))::float8 AS harga
      FROM entri_harga e JOIN pasar ps ON ps.kode = e.pasar_id
     WHERE e.komoditas_kode = $1 AND e.tipe = 'KONSUMEN' AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
       AND e.dicatat_pada >= ($2::date::timestamp AT TIME ZONE 'Asia/Jakarta')
     GROUP BY 1, 3";

/// Official consumer prices, one series per source.
const HARGA_RESMI: &str = "
    SELECT h.kabupaten_kode, s.kode AS sumber, h.tanggal, h.harga::float8 AS harga
      FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
     WHERE h.komoditas_kode = $1 AND h.tipe = 'KONSUMEN' AND h.tanggal >= $2::date";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn kode_galat(e: &sqlx::Error) -> Option<String> {
    e.as_database_error().and_then(|d| d.code()).map(|c| c.into_owned())
}

/// Today as a field officer in Aceh writes it down.
fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(7)).date_naive()
}

/// One projection per commodity: the one with the newest data, seed data only when nothing else exists.
fn pilih_per_komoditas(calon: Vec<BahanProyeksi>) -> Vec<BahanProyeksi> {
    let mut per: BTreeMap<String, Vec<BahanProyeksi>> = BTreeMap::new();
    for b in calon {
        per.entry(b.komoditas_kode.clone()).or_default().push(b);
    }
    per.into_values().filter_map(pilih_satu).collect()
}

fn pilih_satu(mut calon: Vec<BahanProyeksi>) -> Option<BahanProyeksi> {
    let kunci: Vec<(Asal, Option<NaiveDate>)> = calon.iter().map(|b| (b.asal(), b.cutoff())).collect();
    pilih_terbaru(&kunci).map(|i| calon.swap_remove(i))
}

/// Production model of one commodity.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelProduksi {
    pub id: i64,
    pub versi: String,
    pub sumber: String,
    pub metrics: Value,
}

impl ModelProduksi {
    pub fn metrik(&self) -> Result<MetrikModel, KernelError> {
        serde_json::from_value(self.metrics.clone())
            .map_err(|e| KernelError::Internal(format!("metrics model {} tidak terbaca: {e}", self.id)))
    }
}

/// Bulk action on registry models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiModel {
    Promosi,
    Arsip,
}

/// Outcome of a bulk action: how many succeeded, and why each of the others was left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HasilAksiModel {
    pub berhasil: usize,
    pub gagal: Vec<(String, String)>,
}

/// Why one model was left out, or a failure that stops the whole action.
enum Dilewati {
    Alasan(String),
    Galat(KernelError),
}

impl From<KernelError> for Dilewati {
    fn from(e: KernelError) -> Self {
        Self::Galat(e)
    }
}

fn persen(v: f64) -> String {
    format!("{v:.2}").replace('.', ",")
}

fn audit(
    principal: Option<&Principal>,
    aksi: &str,
    entitas: &str,
    entitas_id: String,
    sebelum: Option<Value>,
    sesudah: Value,
) -> AuditWriteEvent {
    AuditWriteEvent {
        sebelum,
        sesudah: Some(sesudah),
        ..AuditWriteEvent::baru(None, aksi, entitas, entitas_id)
    }
    .with_principal(principal)
}

fn aktor(principal: Option<&Principal>) -> Result<Uuid, KernelError> {
    principal
        .and_then(|p| Uuid::parse_str(&p.user_id).ok())
        .ok_or_else(|| KernelError::Unauthorized("tidak terautentikasi".into()))
}

#[derive(Debug, Clone)]
pub struct PgPrediksiOps {
    pool: PgPool,
    terbit: PgMlTerbitOps,
}

impl PgPrediksiOps {
    pub fn new(pool: PgPool) -> Self {
        Self { terbit: PgMlTerbitOps::new(pool.clone()), pool }
    }

    // ── Reading ─────────────────────────────────────────────────────────────

    /// Newest projection of every commodity in one regency: per commodity the production registry model or the
    /// published ML cycle, whichever has the newer data. Seed models only fill commodities that have nothing else.
    pub async fn daftar(
        &self,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
    ) -> Result<Vec<Value>, KernelError> {
        let hari_ini = hari_ini_wib();
        let mut calon = self.proyeksi_registri(None, kabupaten, horizon, tanpa_demo).await?;
        let siklus = self.terbit.siklus_terbaru().await?;
        if let Some(siklus) = &siklus {
            let forecast = self.terbit.forecast(&siklus.cycle_id, Some(kabupaten), None).await?;
            calon.extend(forecast.iter().filter_map(|f| f.bahan(siklus, horizon, vec![])));
        }
        let mut tersedia = self.kabupaten_tersedia(None, horizon, tanpa_demo, siklus.as_ref()).await?;
        let mut bahan = pilih_per_komoditas(calon);
        for b in &mut bahan {
            b.konteks.kabupaten_tersedia = tersedia.remove(&b.komoditas_kode).unwrap_or_default();
            b.lengkapi(hari_ini);
        }
        Ok(bahan.iter().filter_map(BahanProyeksi::ringkasan).collect())
    }

    /// One projection with its chart, factors, narration, suggested actions, the prices observed around it and
    /// how old its data is.
    pub async fn detail(
        &self,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
    ) -> Result<Option<Value>, KernelError> {
        let hari_ini = hari_ini_wib();
        let (bahan, siklus) = self.pilih(komoditas, kabupaten, horizon, tanpa_demo).await?;
        let Some(mut bahan) = bahan else {
            return Ok(None);
        };
        let k = &mut bahan.konteks;
        if k.seri_crawler.is_empty() || k.seri_lapangan.is_empty() {
            let (crawler, lapangan) = self.terbit.seri_observasi(komoditas, kabupaten, hari_ini).await?;
            if k.seri_crawler.is_empty() {
                k.seri_crawler = crawler;
            }
            if k.seri_lapangan.is_empty() {
                k.seri_lapangan = lapangan;
            }
        }
        k.kabupaten_tersedia = self
            .kabupaten_tersedia(Some(komoditas), horizon, tanpa_demo, siklus.as_ref())
            .await?
            .remove(komoditas)
            .unwrap_or_default();
        bahan.lengkapi(hari_ini);
        Ok(bahan.detail())
    }

    /// The projection of one commodity and regency that readers see, with the newest published cycle.
    async fn pilih(
        &self,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
    ) -> Result<(Option<BahanProyeksi>, Option<SiklusMl>), KernelError> {
        let mut calon = self.proyeksi_registri(Some(komoditas), kabupaten, horizon, tanpa_demo).await?;
        let siklus = self.terbit.siklus_terbaru().await?;
        if let Some(siklus) = &siklus
            && let Some(b) = self.terbit.proyeksi_siklus(siklus, komoditas, kabupaten, horizon).await?
        {
            calon.push(b);
        }
        Ok((pilih_satu(calon), siklus))
    }

    /// Regencies with a projection at `horizon`, per commodity: production registry models and the newest cycle.
    async fn kabupaten_tersedia(
        &self,
        komoditas: Option<&str>,
        horizon: i32,
        tanpa_demo: bool,
        siklus: Option<&SiklusMl>,
    ) -> Result<BTreeMap<String, Vec<String>>, KernelError> {
        let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
            "SELECT p.komoditas_kode::text, array_agg(DISTINCT p.kabupaten_kode::text)
               FROM prediksi_harga p JOIN model_registry m ON m.id = p.model_id
              WHERE m.status = 'PRODUKSI' AND p.horizon_hari = $1
                AND ($2::text IS NULL OR p.komoditas_kode = $2)
                AND NOT ($3 AND (p.sumber = 'DEMO' OR m.sumber = 'DEMO'))
              GROUP BY p.komoditas_kode",
        )
        .bind(horizon)
        .bind(komoditas)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("kabupaten_tersedia", e))?;
        let mut per: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (kode, wilayah) in rows {
            per.entry(kode).or_default().extend(wilayah);
        }
        if let Some(siklus) = siklus {
            for (kode, wilayah) in self.terbit.wilayah_forecast(&siklus.cycle_id, komoditas, horizon).await? {
                per.entry(kode).or_default().extend(wilayah);
            }
        }
        Ok(per.into_iter().map(|(kode, wilayah)| (kode, wilayah.into_iter().collect())).collect())
    }

    /// Newest projection of the production model per commodity. With `komoditas`, the path to the horizon and the
    /// recent prices are loaded too.
    async fn proyeksi_registri(
        &self,
        komoditas: Option<&str>,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
    ) -> Result<Vec<BahanProyeksi>, KernelError> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (p.komoditas_kode)
                    p.model_id, p.komoditas_kode, k.nama AS komoditas_nama, p.kabupaten_kode,
                    kb.nama AS kabupaten_nama, p.tanggal_target, p.horizon_hari, p.nilai, p.bawah, p.atas,
                    p.harga_dasar, p.faktor,
                    CASE WHEN p.sumber = 'DEMO' OR m.sumber = 'DEMO' THEN 'DEMO' ELSE p.sumber END AS sumber,
                    m.nama AS model_nama, m.versi AS model_versi, m.mape, m.dilatih_pada, m.algorithm, m.metrics
               FROM prediksi_harga p
               JOIN komoditas k ON k.kode = p.komoditas_kode
               JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
               JOIN model_registry m ON m.id = p.model_id
              WHERE m.status = 'PRODUKSI' AND p.kabupaten_kode = $1 AND p.horizon_hari = $2
                AND ($3::text IS NULL OR p.komoditas_kode = $3)
                AND NOT ($4 AND (p.sumber = 'DEMO' OR m.sumber = 'DEMO'))
              ORDER BY p.komoditas_kode, p.tanggal_target DESC",
        )
        .bind(kabupaten)
        .bind(horizon)
        .bind(komoditas)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("proyeksi_registri", e))?;

        let mut hasil = Vec::with_capacity(rows.len());
        for r in rows {
            let target: NaiveDate = r.get("tanggal_target");
            let dasar = target.checked_sub_days(Days::new(u64::from(horizon.unsigned_abs()))).unwrap_or(target);
            let kode: String = r.get("komoditas_kode");
            let sumber: String = r.get("sumber");
            let model_id: i64 = r.get("model_id");
            let (riwayat, jalur) = if komoditas.is_some() {
                (
                    self.riwayat(&kode, kabupaten, model_id, dasar).await?,
                    self.jalur(&kode, kabupaten, model_id, horizon, dasar).await?,
                )
            } else {
                let titik = TitikProyeksi {
                    horizon_hari: horizon,
                    tanggal: target,
                    nilai: r.get::<i32, _>("nilai").into(),
                    bawah: Some(r.get::<i32, _>("bawah").into()),
                    atas: Some(r.get::<i32, _>("atas").into()),
                };
                (Vec::new(), vec![titik])
            };
            let (faktor, kartu) = baca_faktor(&r.get::<Value, _>("faktor"), hari_ini_wib());
            let dilatih: DateTime<Utc> = r.get("dilatih_pada");
            let metrics: Value = r.get("metrics");
            let mape: f64 = r.get("mape");
            let asal = Asal::dari_sumber(&sumber);
            let model_nama: String = r.get("model_nama");
            let model_versi: String = r.get("model_versi");
            // A promoted model of an ML cycle keeps what the cycle published about it.
            let lampiran = match metrics["cycle_id"].as_str() {
                Some(cycle_id) if metrics["sumber"] == "SIKLUS_ML" => {
                    self.terbit.lampiran_seri(cycle_id, kabupaten, &kode).await?
                }
                _ => None,
            };
            let lampiran = lampiran.unwrap_or_default();
            let (seri_crawler, seri_lapangan) = seri_dari_json(&lampiran.seri_sumber);
            let model_terpilih =
                model_terpilih_dari_json(&lampiran.model_terpilih, asal).unwrap_or_else(|| {
                    let kandidat = metrics["baseline_mape"]
                        .as_f64()
                        .map(|b| vec![("naive".to_string(), "Baseline naif".to_string(), Some(b))])
                        .unwrap_or_default();
                    let ringkas = RingkasModel {
                        nama: model_nama.clone(),
                        family: r.get("algorithm"),
                        versi: model_versi.clone(),
                        mape: Some(mape),
                        rmse: metrics["rmse"].as_f64(),
                        horizon_hari: Some(horizon),
                        dilatih_pada: Some(dilatih.to_rfc3339_opts(SecondsFormat::Secs, true)),
                        cutoff_data: lampiran.cutoff_data.or(Some(dasar)),
                        kandidat,
                        metode_seleksi: Some(
                            if asal == Asal::Demo {
                                "data contoh (seed demo)"
                            } else {
                                "uji mundur model registri"
                            }
                            .to_string(),
                        ),
                    };
                    model_terpilih_bawaan(&ringkas, asal)
                });
            let kartu_lampiran = kartu_dari_json(&lampiran.kartu_kendala, hari_ini_wib());
            hasil.push(BahanProyeksi {
                komoditas_kode: kode,
                komoditas_nama: r.get("komoditas_nama"),
                kabupaten_kode: r.get("kabupaten_kode"),
                kabupaten_nama: r.get("kabupaten_nama"),
                harga_dasar: Some(r.get::<i32, _>("harga_dasar").into()),
                tanggal_dasar: Some(dasar),
                riwayat,
                jalur,
                faktor,
                model_nama,
                model_versi,
                mape: Some(mape),
                dilatih: dilatih.date_naive(),
                sumber,
                catatan: None,
                konteks: KonteksProyeksi {
                    cutoff_data: lampiran.cutoff_data.or(Some(dasar)),
                    model_terpilih: Some(model_terpilih),
                    seri_crawler,
                    seri_lapangan,
                    kartu_kendala: if kartu_lampiran.is_empty() { kartu } else { kartu_lampiran },
                    peringatan: peringatan_dari_json(&lampiran.peringatan),
                    ..KonteksProyeksi::default()
                },
            });
        }
        Ok(hasil)
    }

    /// Prices of the last days before the base date, from the source the model was trained on; a model trained on
    /// fused prices shows the daily average of every source.
    async fn riwayat(
        &self,
        komoditas: &str,
        kabupaten: &str,
        model_id: i64,
        dasar: NaiveDate,
    ) -> Result<Vec<HargaHarian>, KernelError> {
        let rows: Vec<(NaiveDate, f64)> = sqlx::query_as(&format!(
            "SELECT h.tanggal, AVG(h.harga)::float8 FROM ({HARGA_ENTRI} UNION ALL {HARGA_RESMI}) h
              CROSS JOIN (SELECT COALESCE(
                    (SELECT m.metrics->'seri'->$3->>'sumber_harga' FROM model_registry m WHERE m.id = $5),
                    'ENTRI') AS kode) s
              WHERE h.kabupaten_kode = $3 AND h.tanggal < $4 AND (s.kode = 'FUSI' OR h.sumber = s.kode)
              GROUP BY h.tanggal
              ORDER BY h.tanggal"
        ))
        .bind(komoditas)
        .bind(dasar.checked_sub_days(Days::new(RIWAYAT_GRAFIK_HARI)).unwrap_or(dasar))
        .bind(kabupaten)
        .bind(dasar)
        .bind(model_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("riwayat_proyeksi", e))?;
        Ok(rows.into_iter().map(|(tanggal, harga)| HargaHarian { tanggal, harga }).collect())
    }

    async fn jalur(
        &self,
        komoditas: &str,
        kabupaten: &str,
        model_id: i64,
        horizon: i32,
        dasar: NaiveDate,
    ) -> Result<Vec<TitikProyeksi>, KernelError> {
        let rows: Vec<(NaiveDate, i32, i32, i32, i32)> = sqlx::query_as(
            "SELECT tanggal_target, horizon_hari, nilai, bawah, atas FROM prediksi_harga
              WHERE komoditas_kode = $1 AND kabupaten_kode = $2 AND model_id = $3 AND horizon_hari <= $4
                AND tanggal_target - horizon_hari = $5
              ORDER BY horizon_hari",
        )
        .bind(komoditas)
        .bind(kabupaten)
        .bind(model_id)
        .bind(horizon)
        .bind(dasar)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("jalur_proyeksi", e))?;
        Ok(rows
            .into_iter()
            .map(|(tanggal, horizon_hari, nilai, bawah, atas)| TitikProyeksi {
                horizon_hari,
                tanggal,
                nilai: nilai.into(),
                bawah: Some(bawah.into()),
                atas: Some(atas.into()),
            })
            .collect())
    }

    /// CSV of a projection (`;` separated, UTF-8 BOM, as spreadsheets in Indonesian expect); the export is audited.
    pub async fn ekspor(
        &self,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
        principal: Option<&Principal>,
    ) -> Result<Option<String>, KernelError> {
        let Some(p) = self.detail(komoditas, kabupaten, horizon, tanpa_demo).await? else {
            return Ok(None);
        };
        let teks = |v: &Value| match v {
            Value::Null => String::new(),
            Value::String(s) => sanitize_csv_cell(s).replace([';', '\n', '\r'], " "),
            lain => lain.to_string(),
        };
        let seri = p["seri"].as_array().cloned().unwrap_or_default();
        let mut csv = String::from(
            "\u{feff}komoditas_kode;komoditas_nama;kabupaten_kode;horizon_hari;tanggal;aktual;proyeksi;bawah;atas;\
             model_versi;sumber\n",
        );
        for t in &seri {
            let baris = [
                &p["komoditas_kode"], &p["komoditas_nama"], &p["kabupaten_kode"], &p["horizon_hari"], &t["tanggal"],
                &t["aktual"], &t["proyeksi"], &t["bawah"], &t["atas"], &p["model"]["versi"], &p["sumber"],
            ];
            csv.push_str(&baris.map(teks).join(";"));
            csv.push('\n');
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("ekspor_begin", e))?;
        let isi = json!({ "kabupaten": kabupaten, "horizon_hari": horizon, "baris": seri.len() });
        record_audit_tx(&mut tx, &audit(principal, "EKSPOR_DATA", "proyeksi_harga", komoditas.into(), None, isi))
            .await?;
        tx.commit().await.map_err(|e| map_db("ekspor_commit", e))?;
        Ok(Some(csv))
    }

    /// Registry rows with their backtest and realized errors. Without `id`, the published cycle adds a read-only row
    /// for every commodity that has no production model.
    pub async fn model(&self, id: Option<i64>, kabupaten: &str, tanpa_demo: bool) -> Result<Vec<Value>, KernelError> {
        let mut rows = sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(t) FROM (
                 SELECT m.id::text AS id, m.kode, m.komoditas_kode, k.nama AS komoditas_nama, m.nama, m.versi, m.mape,
                        m.drift, m.status, m.dilatih_pada, m.sumber, m.catatan,
                        (m.metrics->>'baseline_mape')::float8 AS baseline_mape, ev.mape_realisasi,
                        COALESCE(ev.n_evaluasi, 0) AS n_evaluasi,
                        CASE WHEN m.sumber = 'DEMO' THEN 'DEMO'
                             WHEN m.metrics->>'sumber' = 'SIKLUS_ML' THEN 'SIKLUS_ML'
                             ELSE 'PELATIHAN' END AS asal_model,
                        CASE WHEN m.sumber = 'DEMO' THEN 'Data demo (seed)'
                             WHEN m.metrics->>'sumber' = 'SIKLUS_ML'
                                  THEN 'Siklus ML · ' || COALESCE(m.metrics->>'cycle_id', m.versi)
                             ELSE 'Pelatihan registri' END AS label_sumber,
                        m.metrics->>'cycle_id' AS cycle_id, m.metrics->>'cutoff_data' AS cutoff_data
                   FROM model_registry m
                   JOIN komoditas k ON k.kode = m.komoditas_kode
                   LEFT JOIN (SELECT p.model_id, ROUND(AVG(ABS(e.galat_pct)), 2)::float8 AS mape_realisasi,
                                     COUNT(*)::int AS n_evaluasi
                                FROM prediksi_evaluasi e JOIN prediksi_harga p ON p.id = e.prediksi_id
                               GROUP BY p.model_id) ev ON ev.model_id = m.id
                  WHERE ($1::bigint IS NULL OR m.id = $1) AND NOT ($2 AND m.sumber = 'DEMO')
                  ORDER BY m.komoditas_kode, m.dilatih_pada DESC, m.versi DESC) t",
        )
        .bind(id)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("registri_model", e))?;
        if id.is_none() {
            let terbit = self.terbit.model(kabupaten).await?;
            // A cycle that already wrote its own registry rows needs no read-only copy of them.
            let siklus_terbit = terbit.first().and_then(|m| m["cycle_id"].as_str()).map(str::to_string);
            let ada: HashSet<String> = rows
                .iter()
                .filter(|m| {
                    m["status"] == "PRODUKSI"
                        || siklus_terbit.as_deref().is_some_and(|c| m["cycle_id"].as_str() == Some(c))
                })
                .filter_map(|m| m["komoditas_kode"].as_str().map(str::to_string))
                .collect();
            rows.extend(
                terbit.into_iter().filter(|m| m["komoditas_kode"].as_str().is_some_and(|k| !ada.contains(k))),
            );
            rows.sort_by(|a, b| a["komoditas_kode"].as_str().cmp(&b["komoditas_kode"].as_str()));
        }
        Ok(rows)
    }

    /// Promotions and archivals that touched a model, newest first; `None` when the model does not exist.
    pub async fn riwayat_promosi(&self, model: &str) -> Result<Option<Vec<Value>>, KernelError> {
        let Some(Rujukan { id, kode }) = Rujukan::parse(model) else {
            return Ok(None);
        };
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM model_registry WHERE id = $1 OR kode = $2")
            .bind(id)
            .bind(kode)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("promosi_model", e))?;
        let Some(id) = id else {
            return Ok(None);
        };
        sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_strip_nulls(to_jsonb(t)) FROM (
                 SELECT p.id::text AS id, p.kode, p.model_id::text AS model_id, p.komoditas_kode, p.aksi,
                        p.status_lama, p.status_baru, p.model_digantikan_id::text AS model_digantikan_id,
                        d.kode AS model_digantikan_kode, p.oleh::text AS oleh, u.nama AS oleh_nama, p.waktu
                   FROM model_promosi p
                   LEFT JOIN model_registry d ON d.id = p.model_digantikan_id
                   LEFT JOIN pengguna u ON u.id = p.oleh
                  WHERE p.model_id = $1 OR p.model_digantikan_id = $1
                  ORDER BY p.waktu DESC, p.id DESC) t",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map(Some)
        .map_err(|e| map_db("riwayat_promosi", e))
    }

    // ── Training and refresh ────────────────────────────────────────────────

    /// Whether the commodity exists in the master table.
    pub async fn komoditas_ada(&self, komoditas: &str) -> Result<bool, KernelError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM komoditas WHERE kode = $1)")
            .bind(komoditas)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("komoditas_ada", e))
    }

    /// Daily consumer prices per regency and source since `sejak`, with the weather and calendar of each day.
    /// Unvalidated entries never appear here.
    pub async fn seri_harga(&self, komoditas: &str, sejak: NaiveDate) -> Result<Vec<SeriHarga>, KernelError> {
        let rows: Vec<(String, String, NaiveDate, f64, bool)> = sqlx::query_as(&format!(
            "WITH cuaca AS (
                 SELECT kabupaten_kode, tanggal,
                        BOOL_OR(anomali) OR COALESCE(MAX(curah_hujan_mm), 0) >= 50 AS hujan_lebat
                   FROM cuaca_harian WHERE tanggal >= $2::date GROUP BY 1, 2)
             SELECT h.kabupaten_kode, h.sumber, h.tanggal, h.harga, COALESCE(c.hujan_lebat, false)
               FROM ({HARGA_ENTRI} UNION ALL {HARGA_RESMI}) h
               LEFT JOIN cuaca c ON c.kabupaten_kode = h.kabupaten_kode AND c.tanggal = h.tanggal
              WHERE h.harga > 0
              ORDER BY 1, 2, 3"
        ))
        .bind(komoditas)
        .bind(sejak)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("seri_harga", e))?;

        // Public holidays only: the weekly pattern of the models already covers Sundays.
        let libur: Vec<(Option<String>, NaiveDate)> = sqlx::query_as(
            "SELECT DISTINCT w.kabupaten_kode::text, d::date
               FROM kalender_peristiwa p
               LEFT JOIN kalender_peristiwa_wilayah w ON w.peristiwa_id = p.id
              CROSS JOIN LATERAL generate_series(p.tanggal_mulai, p.tanggal_selesai, INTERVAL '1 day') d
              WHERE p.status = 'DISETUJUI' AND p.hari_libur AND p.tanggal_selesai >= $1::date
              ORDER BY 2",
        )
        .bind(sejak)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("seri_harga_libur", e))?;
        let berlaku = |kab: &str, wilayah: &Option<String>| wilayah.as_deref().is_none_or(|w| w == kab);
        let hari_libur = |kab: &str, t: NaiveDate| libur.iter().any(|(w, d)| *d == t && berlaku(kab, w));

        let mut seri: BTreeMap<(String, String), Vec<TitikHarga>> = BTreeMap::new();
        for (kabupaten, sumber, tanggal, nilai, hujan_lebat) in rows {
            let hari_libur = hari_libur(&kabupaten, tanggal);
            seri.entry((kabupaten, sumber)).or_default().push(TitikHarga {
                tanggal,
                nilai,
                hujan_lebat,
                hari_libur,
            });
        }
        Ok(seri
            .into_iter()
            .map(|((kabupaten_kode, sumber), titik)| {
                let akhir = titik.last().map(|t| t.tanggal);
                let libur_mendatang = libur
                    .iter()
                    .filter(|(w, d)| akhir.is_some_and(|a| *d > a) && berlaku(&kabupaten_kode, w))
                    .map(|(_, d)| *d)
                    .collect();
                SeriHarga { kabupaten_kode, sumber, titik, libur_mendatang }
            })
            .collect())
    }

    /// Store a trained candidate together with its first projections; returns its id.
    pub async fn simpan_model(&self, m: &ModelBaru, principal: Option<&Principal>) -> Result<i64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("simpan_model_begin", e))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO model_registry
                    (kode, komoditas_kode, nama, versi, mape, drift, status, dilatih_pada, algorithm, metrics,
                     feature_importance, sumber, artefak_uri, catatan)
             VALUES ($1, $2, $3, $4, $5, 0, 'KANDIDAT', $6, $7, $8, $9, 'MODEL', $10, $11)
             RETURNING id",
        )
        .bind(&m.kode)
        .bind(&m.komoditas_kode)
        .bind(&m.nama)
        .bind(&m.versi)
        .bind(m.mape)
        .bind(m.dilatih_pada)
        .bind(&m.algorithm)
        .bind(&m.metrics)
        .bind(&m.feature_importance)
        .bind(&m.artefak_uri)
        .bind(&m.catatan)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match kode_galat(&e).as_deref() {
            Some("23505") => KernelError::Conflict(
                "Model dengan versi ini sudah ada; tunggu sebentar lalu coba lagi.".into(),
            ),
            _ => map_db("simpan_model", e),
        })?;
        simpan_proyeksi_tx(&mut tx, &m.komoditas_kode, id, &m.versi, &m.proyeksi).await?;
        let sesudah = json!({
            "kode": m.kode, "versi": m.versi, "status": "KANDIDAT", "mape": m.mape,
            "baseline_mape": m.metrics["baseline_mape"], "n_seri": m.metrics["n_seri_ok"],
        });
        record_audit_tx(&mut tx, &audit(principal, "LATIH_MODEL", "model_registry", id.to_string(), None, sesudah))
            .await?;
        tx.commit().await.map_err(|e| map_db("simpan_model_commit", e))?;
        Ok(id)
    }

    /// Whether the newest published cycle has a projection of this commodity in any regency.
    pub async fn terbit_untuk(&self, komoditas: &str) -> Result<bool, KernelError> {
        let Some(siklus) = self.terbit.siklus_terbaru().await? else {
            return Ok(false);
        };
        Ok(!self.terbit.forecast(&siklus.cycle_id, None, Some(komoditas)).await?.is_empty())
    }

    pub async fn model_produksi(&self, komoditas: &str) -> Result<Option<ModelProduksi>, KernelError> {
        let row = sqlx::query(
            "SELECT id, versi, sumber, metrics FROM model_registry WHERE komoditas_kode = $1 AND status = 'PRODUKSI'",
        )
        .bind(komoditas)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("model_produksi", e))?;
        Ok(row.map(|r| ModelProduksi {
            id: r.get("id"),
            versi: r.get("versi"),
            sumber: r.get("sumber"),
            metrics: r.get("metrics"),
        }))
    }

    /// Rewrite the projections of a production model; running it twice leaves the same rows.
    pub async fn segarkan(
        &self,
        komoditas: &str,
        model: &ModelProduksi,
        proyeksi: &[ProyeksiBaru],
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("segarkan_begin", e))?;
        let n = simpan_proyeksi_tx(&mut tx, komoditas, model.id, &model.versi, proyeksi).await?;
        let sesudah = json!({ "versi": model.versi, "proyeksi": n });
        let event = audit(principal, "SEGARKAN_PROYEKSI", "model_registry", model.id.to_string(), None, sesudah);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("segarkan_commit", e))?;
        Ok(n)
    }

    /// Compare every due projection with the price that was observed on its target day, taken from the source the
    /// model was trained on. Projections without a price stay open; evaluated ones are never counted twice.
    pub async fn evaluasi(&self, hari_ini: NaiveDate, principal: Option<&Principal>) -> Result<u64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("evaluasi_begin", e))?;
        let n = sqlx::query(
            "INSERT INTO prediksi_evaluasi (prediksi_id, realisasi, galat_pct)
             SELECT p.id, a.harga, ROUND((p.nilai - a.harga)::numeric / a.harga * 100, 2)
               FROM prediksi_harga p
               JOIN model_registry m ON m.id = p.model_id
               CROSS JOIN LATERAL (
                    SELECT COALESCE(m.metrics->'seri'->p.kabupaten_kode->>'sumber_harga', $2) AS kode) s
               CROSS JOIN LATERAL (
                    SELECT CASE WHEN s.kode = $2 THEN
                        (SELECT ROUND(AVG(e.harga))::int
                           FROM entri_harga e JOIN pasar ps ON ps.kode = e.pasar_id
                          WHERE e.komoditas_kode = p.komoditas_kode AND ps.kabupaten_kode = p.kabupaten_kode
                            AND e.tipe = 'KONSUMEN' AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                            AND e.dicatat_pada >= (p.tanggal_target::timestamp AT TIME ZONE 'Asia/Jakarta')
                            AND e.dicatat_pada < ((p.tanggal_target + 1)::timestamp AT TIME ZONE 'Asia/Jakarta'))
                    ELSE
                        (SELECT ROUND(AVG(h.harga))::int
                           FROM harga_eksternal h JOIN sumber_data sd ON sd.id = h.sumber_id
                          WHERE sd.kode = s.kode AND h.komoditas_kode = p.komoditas_kode
                            AND h.kabupaten_kode = p.kabupaten_kode AND h.tipe = 'KONSUMEN'
                            AND h.tanggal = p.tanggal_target)
                    END AS harga) a
              WHERE p.sumber = 'MODEL' AND p.tanggal_target < $1 AND a.harga > 0
                AND NOT EXISTS (SELECT 1 FROM prediksi_evaluasi x WHERE x.prediksi_id = p.id)
             ON CONFLICT (prediksi_id) DO NOTHING",
        )
        .bind(hari_ini)
        .bind(SUMBER_ENTRI)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("evaluasi", e))?
        .rows_affected();
        let event =
            audit(principal, "EVALUASI_PREDIKSI", "prediksi_evaluasi", "-".into(), None, json!({ "dievaluasi": n }));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("evaluasi_commit", e))?;
        Ok(n)
    }

    // ── Promotion ───────────────────────────────────────────────────────────

    /// Apply one action to every referenced model, each in its own transaction, and report why models were left out.
    pub async fn aksi_model(
        &self,
        aksi: AksiModel,
        ids: &[String],
        principal: Option<&Principal>,
    ) -> Result<HasilAksiModel, KernelError> {
        let oleh = aktor(principal)?;
        let mut hasil = HasilAksiModel::default();
        for id in ids {
            match self.aksi_satu(aksi, id, oleh, principal).await {
                Ok(()) => hasil.berhasil += 1,
                Err(Dilewati::Alasan(alasan)) => hasil.gagal.push((id.clone(), alasan)),
                Err(Dilewati::Galat(e)) => return Err(e),
            }
        }
        Ok(hasil)
    }

    async fn aksi_satu(
        &self,
        aksi: AksiModel,
        ref_model: &str,
        oleh: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(), Dilewati> {
        let lewati = |alasan: &str| Err(Dilewati::Alasan(alasan.to_string()));
        // `cycle:commodity:regency` names a published model, which no person promotes.
        if ref_model.starts_with('C') && ref_model.matches(':').count() == 2 {
            return lewati("model ini terbit otomatis dari siklus ML; tidak perlu dipromosikan atau diarsipkan");
        }
        let Some(Rujukan { id, kode }) = Rujukan::parse(ref_model) else {
            return lewati("model tidak ditemukan");
        };
        let mut tx = self.pool.begin().await.map_err(|e| map_db("aksi_model_begin", e))?;
        let row = sqlx::query(
            "SELECT id, kode, komoditas_kode, versi, status::text AS status, sumber,
                    (metrics->>'mape')::float8 AS mape, (metrics->>'baseline_mape')::float8 AS baseline_mape,
                    EXISTS (SELECT 1 FROM prediksi_harga p WHERE p.model_id = m.id) AS punya_proyeksi
               FROM model_registry m WHERE id = $1 OR kode = $2 FOR UPDATE",
        )
        .bind(id)
        .bind(kode)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("aksi_model_kunci", e))?;
        let Some(m) = row else {
            return lewati("model tidak ditemukan");
        };
        let id: i64 = m.get("id");
        let komoditas: String = m.get("komoditas_kode");
        let lama: String = m.get("status");
        let mut digantikan: Option<i64> = None;

        let (status_baru, aksi_riwayat, aksi_audit) = match aksi {
            AksiModel::Promosi => {
                if lama == "PRODUKSI" {
                    return lewati("status model tidak memungkinkan aksi ini");
                }
                let mape: Option<f64> = m.get("mape");
                let baseline: Option<f64> = m.get("baseline_mape");
                if m.get::<String, _>("sumber") == "MODEL"
                    && let (Some(mape), Some(baseline)) = (mape, baseline)
                    && mape > baseline
                {
                    return lewati(&format!(
                        "MAPE model lebih buruk dari baseline: MAPE {}% > baseline naif {}%",
                        persen(mape),
                        persen(baseline)
                    ));
                }
                if !m.get::<bool, _>("punya_proyeksi") {
                    return lewati(
                        "model belum punya proyeksi; latih atau segarkan dulu agar komoditas tidak kehilangan proyeksi",
                    );
                }
                digantikan = sqlx::query_scalar(
                    "UPDATE model_registry SET status = 'ARSIP'
                      WHERE komoditas_kode = $1 AND status = 'PRODUKSI' RETURNING id",
                )
                .bind(&komoditas)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| map_db("arsipkan_produksi_lama", e))?;
                let hasil = sqlx::query(
                    "UPDATE model_registry SET status = 'PRODUKSI', deployed_at = NOW(), dipromosikan_oleh = $2,
                            dipromosikan_pada = NOW() WHERE id = $1",
                )
                .bind(id)
                .bind(oleh)
                .execute(&mut *tx)
                .await;
                match hasil {
                    Ok(_) => {}
                    // Another promotion of the same commodity finished first.
                    Err(e) if kode_galat(&e).as_deref() == Some("23505") => {
                        return lewati("model lain baru saja dipromosikan; muat ulang lalu coba lagi");
                    }
                    Err(e) => return Err(map_db("promosikan_model", e).into()),
                }
                ("PRODUKSI", "PROMOSI", "PROMOSI_MODEL")
            }
            AksiModel::Arsip => {
                if lama != "KANDIDAT" {
                    return lewati("status model tidak memungkinkan aksi ini");
                }
                sqlx::query("UPDATE model_registry SET status = 'ARSIP' WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| map_db("arsipkan_model", e))?;
                ("ARSIP", "ARSIP", "ARSIP_MODEL")
            }
        };
        sqlx::query(
            "INSERT INTO model_promosi (model_id, komoditas_kode, aksi, status_lama, status_baru, model_digantikan_id, oleh)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(&komoditas)
        .bind(aksi_riwayat)
        .bind(&lama)
        .bind(status_baru)
        .bind(digantikan)
        .bind(oleh)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("catat_promosi", e))?;
        let sesudah = json!({
            "status": status_baru, "versi": m.get::<String, _>("versi"), "kode": m.get::<Option<String>, _>("kode"),
            "komoditas": komoditas, "menggantikan": digantikan.map(|d| d.to_string()),
        });
        let sebelum = Some(json!({ "status": lama }));
        let event = audit(principal, aksi_audit, "model_registry", id.to_string(), sebelum, sesudah);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("aksi_model_commit", e))?;
        Ok(())
    }

    // ── Simulation ──────────────────────────────────────────────────────────

    /// Projection a scenario starts from. `Conflict` explains why a commodity with a projection cannot be simulated.
    pub async fn dasar_simulasi(
        &self,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
        tanpa_demo: bool,
    ) -> Result<Option<ProyeksiDasar>, KernelError> {
        if let Some(nama) = nama_di_luar_master(komoditas) {
            return Err(KernelError::Conflict(format!(
                "{nama} belum terdaftar di master komoditas, jadi simulasinya belum dapat disimpan."
            )));
        }
        let Some(mut bahan) = self.pilih(komoditas, kabupaten, horizon, tanpa_demo).await?.0 else {
            return Ok(None);
        };
        bahan.lengkapi(hari_ini_wib());
        let Some(harga) = bahan.harga_dasar else {
            return Err(KernelError::Conflict(format!(
                "Harga terakhir {} belum tercatat. Coba lagi setelah siklus ML berikutnya selesai (tiap jam).",
                bahan.komoditas_nama
            )));
        };
        let Some(t) = bahan.jalur.last() else {
            return Ok(None);
        };
        let bulat = |v: f64| v.round() as i64;
        Ok(Some(ProyeksiDasar {
            komoditas_kode: bahan.komoditas_kode.clone(),
            komoditas_nama: bahan.komoditas_nama.clone(),
            kabupaten_kode: bahan.kabupaten_kode.clone(),
            horizon_hari: t.horizon_hari,
            harga_dasar: bulat(harga),
            nilai: bulat(t.nilai),
            bawah: bulat(t.bawah.unwrap_or(t.nilai)),
            atas: bulat(t.atas.unwrap_or(t.nilai)),
            model_versi: bahan.model_versi.clone(),
            sumber_model: bahan.sumber.clone(),
        }))
    }

    /// Store a scenario and return its id.
    pub async fn simpan_simulasi(
        &self,
        input: SimulasiInput,
        hasil: &SimulasiHasil,
        principal: Option<&Principal>,
    ) -> Result<String, KernelError> {
        let oleh = aktor(principal)?;
        let mut tx = self.pool.begin().await.map_err(|e| map_db("simulasi_begin", e))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO skenario_simulasi (komoditas_kode, kabupaten_kode, horizon_hari, parameter, hasil, dibuat_oleh)
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(&hasil.komoditas_kode)
        .bind(&hasil.kabupaten_kode)
        .bind(hasil.horizon_hari)
        .bind(json!(input))
        .bind(json!(hasil))
        .bind(oleh)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("simpan_simulasi", e))?;
        let sesudah = json!({
            "komoditas": hasil.komoditas_kode, "kabupaten": hasil.kabupaten_kode, "parameter": input,
            "hasil_pct": hasil.hasil_pct,
        });
        let event = audit(principal, "SIMULASI_SKENARIO", "skenario_simulasi", id.to_string(), None, sesudah);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("simulasi_commit", e))?;
        Ok(id.to_string())
    }
}

async fn simpan_proyeksi_tx(
    tx: &mut Transaction<'_, Postgres>,
    komoditas: &str,
    model_id: i64,
    versi: &str,
    proyeksi: &[ProyeksiBaru],
) -> Result<u64, KernelError> {
    let mut n = 0;
    for p in proyeksi {
        n += sqlx::query(
            "INSERT INTO prediksi_harga
                    (komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, nilai, bawah, atas, harga_dasar,
                     model_id, model_versi, faktor, sumber)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'MODEL')
             ON CONFLICT (komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, model_versi) DO UPDATE SET
                    nilai = EXCLUDED.nilai, bawah = EXCLUDED.bawah, atas = EXCLUDED.atas,
                    harga_dasar = EXCLUDED.harga_dasar, faktor = EXCLUDED.faktor, sumber = EXCLUDED.sumber,
                    model_id = EXCLUDED.model_id, dibuat_pada = NOW()",
        )
        .bind(komoditas)
        .bind(&p.kabupaten_kode)
        .bind(p.tanggal_target)
        .bind(p.horizon_hari)
        .bind(p.nilai)
        .bind(p.bawah)
        .bind(p.atas)
        .bind(p.harga_dasar)
        .bind(model_id)
        .bind(versi)
        .bind(&p.faktor)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("simpan_proyeksi", e))?
        .rows_affected();
    }
    Ok(n)
}
