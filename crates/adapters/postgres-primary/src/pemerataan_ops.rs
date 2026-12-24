//! Inputs of the inflation spillover and equalisation analysis (`/v1/spasial/pemerataan-inflasi` and the executive
//! summary): regencies with their population and official inflation, the neighbour graph with its ports, active
//! road disruptions, supply balances, price changes from the newest live ML cycle and from observed prices, the
//! ML explanation cards, and the stock of operating cold storages.
//!
//! Read only; every query is bounded. The analysis itself is pure (`spasial::pemerataan`).

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Utc};
use domain::read_models::prediksi::bukti_dari_demo;
use kernel::KernelError;
use prediksi::komoditas::kode_tampilan;
use serde_json::Value;
use spasial::graf::{Moda, TepiWilayah};
use spasial::pemerataan::{
    GangguanWilayah, InflasiResmi, InputPemerataan, KartuPenyebab, KomoditasDasar, NeracaKab, PerubahanHarga,
    StokCs, WilayahDasar,
};
use spasial::{Koordinat, haversine_km};
use sqlx::{PgPool, Row};

use crate::ops_11_16::PgOps1116;

const PROVINSI: &str = "11";
const NASIONAL: &str = "0000";
/// A disruption without a regency code belongs to the nearest regency centre within this distance.
const RADIUS_GANGGUAN_KM: f64 = 60.0;
const MAKS_GANGGUAN: i64 = 50;
/// Official regency inflation older than this many days before the reference day is not used.
const UMUR_INFLASI_RESMI_HARI: i32 = 120;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + Duration::hours(7)).date_naive()
}

fn awal_bulan(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn akhir_bulan(d: NaiveDate) -> NaiveDate {
    let (tahun, bulan) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(tahun, bulan, 1)
        .and_then(|x| x.pred_opt())
        .unwrap_or(d)
}

/// `KABUPATEN ACEH BARAT DAYA` → `Kabupaten Aceh Barat Daya`, for the recommendation texts.
fn nama_rapi(nama: &str) -> String {
    nama.split_whitespace()
        .map(|kata| {
            let kecil = kata.to_lowercase();
            let mut huruf = kecil.chars();
            huruf
                .next()
                .map(|h| h.to_uppercase().chain(huruf).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Percent change over 30 days from a forecast at `horizon` days.
fn perubahan_30_hari(harga: f64, yhat: f64, horizon: i32) -> Option<f64> {
    let pct = (yhat / harga - 1.0) * 100.0 * 30.0 / f64::from(horizon.max(1));
    (harga > 0.0 && yhat > 0.0 && pct.is_finite()).then_some(pct)
}

/// Cards of one series that push prices up; tolerant of older cycles without cards. With `tanpa_demo`, cards whose
/// evidence came from seed rows (cycles run before ML ignored them) are left out.
fn kartu_naik(kab: &str, kom: &str, kartu: &Value, tanpa_demo: bool, hari_ini: NaiveDate) -> Vec<KartuPenyebab> {
    let teks = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    kartu
        .as_array()
        .into_iter()
        .flatten()
        .filter(|k| k.get("arah").and_then(Value::as_str) != Some("TURUN"))
        .filter(|k| !(tanpa_demo && bukti_dari_demo(k)))
        .filter_map(|k| {
            let kelompok = teks(k, "kelompok");
            let tersimpan = teks(k, "ringkasan");
            let terkini = (kelompok == "KALENDER")
                .then(|| kernel::waktu::kartu_kalender(&tersimpan, &k["bukti"], hari_ini))
                .flatten();
            let ringkasan = Some(terkini.map_or(tersimpan, |(teks, _)| teks))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| teks(k, "judul"));
            (!ringkasan.is_empty() && !kelompok.is_empty()).then(|| KartuPenyebab {
                kabupaten_kode: kab.to_string(),
                komoditas_kode: kom.to_string(),
                kelompok,
                ringkasan: ringkasan.chars().take(240).collect(),
                skor: k
                    .get("skor")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0),
                kontribusi_pct: k
                    .get("kontribusi_pct")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite()),
            })
        })
        .take(8)
        .collect()
}

impl PgOps1116 {
    /// Inputs of the analysis for one period (newest balance when `None`) and optionally one commodity.
    pub async fn input_pemerataan(
        &self,
        periode: Option<NaiveDate>,
        komoditas: Option<&str>,
        tanpa_demo: bool,
    ) -> Result<InputPemerataan, KernelError> {
        muat_input_pemerataan(&self.pool, periode, komoditas, tanpa_demo).await
    }
}

/// Loads every input of `spasial::pemerataan::analisis`. Prices are read up to the end of the requested month (or
/// today, WIB), so a past period is not mixed with newer prices. With `tanpa_demo` (production data environment)
/// seed balances (`neraca_wilayah.sumber = 'DEMO'`) are not read, so the analysis falls back to prices alone when no
/// official balance exists; official inflation never comes from seed rows.
pub async fn muat_input_pemerataan(
    pool: &PgPool,
    periode: Option<NaiveDate>,
    komoditas: Option<&str>,
    tanpa_demo: bool,
) -> Result<InputPemerataan, KernelError> {
    let hari_ini = hari_ini_wib();
    let acuan = periode.map_or(hari_ini, |p| akhir_bulan(p).min(hari_ini));

    let wilayah_rows = sqlx::query(
        "SELECT k.kode, k.nama, k.lat::float8 AS lat, k.lng::float8 AS lng, p.jumlah::float8 AS penduduk
           FROM kabupaten k
           LEFT JOIN penduduk_wilayah p ON p.wilayah_kode = k.kode
          WHERE k.provinsi_kode = $1
          ORDER BY k.kode
          LIMIT 100",
    )
    .bind(PROVINSI)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_wilayah", e))?;

    let resmi_rows = sqlx::query(
        "SELECT DISTINCT ON (wilayah_kode) wilayah_kode, periode, inflasi_mtm::float8 AS mtm,
                inflasi_yoy::float8 AS yoy
           FROM inflasi_bulanan
          WHERE length(wilayah_kode) = 4 AND wilayah_kode LIKE $1 || '%' AND sumber <> 'DEMO'
            AND periode <= $2 AND periode > $2 - $3
          ORDER BY wilayah_kode, periode DESC
          LIMIT 100",
    )
    .bind(PROVINSI)
    .bind(acuan)
    .bind(UMUR_INFLASI_RESMI_HARI)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_inflasi_resmi", e))?;
    let resmi: HashMap<String, InflasiResmi> = resmi_rows
        .iter()
        .map(|r| {
            (
                r.get::<String, _>("wilayah_kode"),
                InflasiResmi {
                    periode: r.get("periode"),
                    mtm: r.get("mtm"),
                    yoy: r.get("yoy"),
                },
            )
        })
        .collect();

    let wilayah: Vec<WilayahDasar> = wilayah_rows
        .iter()
        .map(|r| {
            let kode: String = r.get("kode");
            WilayahDasar {
                inflasi_resmi: resmi.get(&kode).cloned(),
                nama: nama_rapi(r.get("nama")),
                titik: Koordinat {
                    lat: r.get("lat"),
                    lng: r.get("lng"),
                },
                penduduk: r.get("penduduk"),
                kode,
            }
        })
        .collect();

    let penduduk_rows = sqlx::query(
        "SELECT wilayah_kode, jumlah::float8 AS jumlah FROM penduduk_wilayah WHERE wilayah_kode IN ($1, $2)",
    )
    .bind(PROVINSI)
    .bind(NASIONAL)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_penduduk", e))?;
    let penduduk = |kode: &str| {
        penduduk_rows
            .iter()
            .find(|r| r.get::<String, _>("wilayah_kode") == kode)
            .map(|r| r.get::<f64, _>("jumlah"))
    };

    // Sea edges carry the ports at both ends, in travel order.
    let tepi_rows = sqlx::query(
        "SELECT v.asal_kode, v.tujuan_kode, v.jenis, v.jarak_km::float8 AS jarak_km, v.jam_tempuh::float8 AS jam,
                pa.lat AS pa_lat, pa.lng AS pa_lng, pt.lat AS pt_lat, pt.lng AS pt_lng
           FROM v_ketetanggaan_wilayah v
           LEFT JOIN rute_penyeberangan r ON r.kode = v.rute_penyeberangan_kode
           LEFT JOIN pelabuhan pa ON pa.kode IN (r.asal_kode, r.tujuan_kode) AND pa.kabupaten_kode = v.asal_kode
           LEFT JOIN pelabuhan pt ON pt.kode IN (r.asal_kode, r.tujuan_kode) AND pt.kabupaten_kode = v.tujuan_kode
          ORDER BY v.asal_kode, v.tujuan_kode, v.jenis
          LIMIT 2000",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_tepi", e))?;
    let tepi: Vec<TepiWilayah> = tepi_rows
        .iter()
        .filter_map(|r| {
            let (km, jam): (Option<f64>, Option<f64>) = (r.get("jarak_km"), r.get("jam"));
            let laut = r.get::<String, _>("jenis") == "LAUT";
            let pelabuhan = |lat: &str, lng: &str| -> Option<Koordinat> {
                Some(Koordinat {
                    lat: r.get::<Option<f64>, _>(lat)?,
                    lng: r.get::<Option<f64>, _>(lng)?,
                })
            };
            let titik_antara = if laut {
                [pelabuhan("pa_lat", "pa_lng"), pelabuhan("pt_lat", "pt_lng")]
                    .into_iter()
                    .flatten()
                    .collect()
            } else {
                Vec::new()
            };
            Some(TepiWilayah {
                asal: r.get("asal_kode"),
                tujuan: r.get("tujuan_kode"),
                moda: if laut { Moda::Laut } else { Moda::Darat },
                jarak_km: km?,
                jam: jam?,
                titik_antara,
            })
        })
        .collect();

    let gangguan_rows = sqlx::query(
        "SELECT kabupaten_kode, lat, lng, tingkat, judul
           FROM gangguan_jalan
          WHERE aktif
          ORDER BY (tingkat = 'TUTUP_TOTAL') DESC, mulai DESC, kode
          LIMIT $1",
    )
    .bind(MAKS_GANGGUAN)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_gangguan", e))?;
    let gangguan: Vec<GangguanWilayah> = gangguan_rows
        .iter()
        .filter_map(|r| {
            let kab: Option<String> = r.get("kabupaten_kode");
            let titik = Koordinat {
                lat: r.get("lat"),
                lng: r.get("lng"),
            };
            let kab = kab.filter(|k| wilayah.iter().any(|w| w.kode == *k)).or_else(|| {
                wilayah
                    .iter()
                    .map(|w| (w, haversine_km(w.titik, titik)))
                    .filter(|(_, km)| *km <= RADIUS_GANGGUAN_KM)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(w, _)| w.kode.clone())
            })?;
            Some(GangguanWilayah {
                kabupaten_kode: kab,
                tingkat: r.get("tingkat"),
                judul: r.get("judul"),
            })
        })
        .collect();

    let neraca_rows = sqlx::query(
        "SELECT n.periode, n.komoditas_kode, n.kabupaten_kode, n.surplus_defisit_ton::float8 AS ton,
                n.delta_harga_pct::float8 AS delta, n.sumber
           FROM neraca_wilayah n
          WHERE ($2::text IS NULL OR n.komoditas_kode = $2) AND NOT ($3 AND n.sumber = 'DEMO')
            AND n.periode = (SELECT MAX(periode) FROM neraca_wilayah
                              WHERE ($1::date IS NULL OR periode <= $1) AND ($2::text IS NULL OR komoditas_kode = $2)
                                AND NOT ($3 AND sumber = 'DEMO'))
          ORDER BY n.komoditas_kode, n.kabupaten_kode
          LIMIT 2000",
    )
    .bind(periode)
    .bind(komoditas)
    .bind(tanpa_demo)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_neraca", e))?;
    let periode_neraca: NaiveDate = neraca_rows
        .first()
        .map(|r| r.get("periode"))
        .unwrap_or_else(|| awal_bulan(periode.unwrap_or(acuan)));
    let neraca: Vec<NeracaKab> = neraca_rows
        .iter()
        .map(|r| NeracaKab {
            kabupaten_kode: r.get("kabupaten_kode"),
            komoditas_kode: r.get("komoditas_kode"),
            ton: r.get("ton"),
            delta_harga_pct: r.get("delta"),
        })
        .collect();
    let mut sumber_neraca: Vec<String> = neraca_rows.iter().map(|r| r.get::<String, _>("sumber")).collect();
    sumber_neraca.sort();
    sumber_neraca.dedup();
    // Newest finished live cycle up to the reference day, with the longest horizon ≤ 30 days per series. A fallback
    // series only holds the last price: that is no projected change, and it would hide the observed one as 0%.
    let ml_rows = sqlx::query(
        "WITH siklus AS (
             SELECT cycle_id FROM ml_training_cycles
              WHERE status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic AND run_origin = 'live'
                AND cycle_id NOT LIKE '%-SHADOW'
                AND cycle_timestamp < (($1::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
              ORDER BY cycle_timestamp DESC
              LIMIT 1)
         SELECT s.kode_bps, s.komoditas_kode, s.harga_terakhir,
                COALESCE(s.cutoff_data, s.tanggal_terakhir) AS dasar, s.kartu_kendala, p.yhat, p.horizon_hari
           FROM ml_forecast_series s
           JOIN siklus c ON c.cycle_id = s.cycle_id
           LEFT JOIN LATERAL (
                SELECT x.yhat, x.horizon_hari FROM ml_predictions x
                 WHERE x.cycle_id = s.cycle_id AND x.kode_bps = s.kode_bps AND x.komoditas_kode = s.komoditas_kode
                   AND NOT s.is_fallback AND x.task_type = 'FORECAST' AND x.yhat IS NOT NULL AND x.horizon_hari BETWEEN 1 AND 30
                 ORDER BY x.horizon_hari DESC, x.created_at DESC
                 LIMIT 1) p ON true
          WHERE length(s.kode_bps) = 4 AND s.kode_bps LIKE $2 || '%'
          ORDER BY s.kode_bps, s.komoditas_kode
          LIMIT 3000",
    )
    .bind(acuan)
    .bind(PROVINSI)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_proyeksi", e))?;
    let mut proyeksi = Vec::new();
    let mut kartu = Vec::new();
    for r in &ml_rows {
        let kab: String = r.get("kode_bps");
        let kom = kode_tampilan(r.get::<&str, _>("komoditas_kode")).to_string();
        let tanggal: NaiveDate = r.get("dasar");
        let (yhat, h): (Option<f64>, Option<i32>) = (r.get("yhat"), r.get("horizon_hari"));
        if let (Some(yhat), Some(h)) = (yhat, h)
            && let Some(pct) = perubahan_30_hari(r.get("harga_terakhir"), yhat, h)
        {
            proyeksi.push(PerubahanHarga {
                kabupaten_kode: kab.clone(),
                komoditas_kode: kom.clone(),
                perubahan_pct: pct,
                tanggal,
            });
        }
        kartu.extend(kartu_naik(
            &kab,
            &kom,
            &r.get::<Value, _>("kartu_kendala"),
            tanpa_demo,
            hari_ini,
        ));
    }

    // Observed consumer prices. Official ones come from the change over 30 days the other pages show too; validated
    // field prices fill the rest with the mean of the last 7 days against the 7 days ending 30 days earlier.
    let resmi = crate::PgMlTerbitOps::new(pool.clone()).perubahan_harga(acuan).await?;
    let harga_rows = sqlx::query(
        "WITH harga AS (
             SELECT e.komoditas_kode, p.kabupaten_kode,
                    (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal, e.harga::float8 AS harga
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.tipe = 'KONSUMEN'
                AND e.dicatat_pada >= (($1::date - 60)::timestamp AT TIME ZONE 'Asia/Jakarta')
                AND e.dicatat_pada < (($1::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
                AND p.kabupaten_kode LIKE $2 || '%'
         ), akhir AS (
             SELECT komoditas_kode, kabupaten_kode, MAX(tanggal) AS t FROM harga GROUP BY 1, 2
         )
         SELECT komoditas_kode, kabupaten_kode, a.t,
                AVG(h.harga) FILTER (WHERE h.tanggal > a.t - 7) AS kini,
                AVG(h.harga) FILTER (WHERE h.tanggal <= a.t - 30 AND h.tanggal > a.t - 37) AS lalu
           FROM harga h
           JOIN akhir a USING (komoditas_kode, kabupaten_kode)
          WHERE a.t >= $1::date - 14
          GROUP BY 1, 2, 3
          ORDER BY 2, 1
          LIMIT 3000",
    )
    .bind(acuan)
    .bind(PROVINSI)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_harga", e))?;
    let mut aktual: HashMap<(String, String), PerubahanHarga> = resmi
        .into_iter()
        .filter(|p| p.jendela_hari == 30 && p.kabupaten_kode.starts_with(PROVINSI))
        .map(|p| {
            let x = PerubahanHarga {
                kabupaten_kode: p.kabupaten_kode,
                komoditas_kode: p.komoditas_kode,
                perubahan_pct: p.perubahan_pct,
                tanggal: p.tanggal,
            };
            ((x.kabupaten_kode.clone(), x.komoditas_kode.clone()), x)
        })
        .collect();
    for r in &harga_rows {
        let (kini, lalu): (Option<f64>, Option<f64>) = (r.get("kini"), r.get("lalu"));
        let (Some(kini), Some(lalu)) = (kini, lalu) else {
            continue;
        };
        if kini <= 0.0 || lalu <= 0.0 {
            continue;
        }
        let x = PerubahanHarga {
            kabupaten_kode: r.get("kabupaten_kode"),
            komoditas_kode: r.get("komoditas_kode"),
            perubahan_pct: (kini / lalu - 1.0) * 100.0,
            tanggal: r.get("t"),
        };
        let kunci = (x.kabupaten_kode.clone(), x.komoditas_kode.clone());
        aktual.entry(kunci).or_insert(x);
    }
    let mut harga_aktual: Vec<PerubahanHarga> = aktual.into_values().collect();
    harga_aktual
        .sort_by(|a, b| (&a.kabupaten_kode, &a.komoditas_kode).cmp(&(&b.kabupaten_kode, &b.komoditas_kode)));

    // Names and reference prices of every commodity the analysis can cover: those with a balance and, when the
    // period has none, those with a projection or an observed price.
    let mut kode_komoditas: Vec<String> = neraca
        .iter()
        .map(|x| x.komoditas_kode.clone())
        .chain(proyeksi.iter().map(|x| x.komoditas_kode.clone()))
        .chain(harga_aktual.iter().map(|x| x.komoditas_kode.clone()))
        .collect();
    kode_komoditas.sort();
    kode_komoditas.dedup();
    let komoditas_rows = sqlx::query(
        "SELECT kode, nama, harga_acuan::float8 AS harga_acuan FROM komoditas WHERE kode = ANY($1) ORDER BY kode LIMIT 200",
    )
    .bind(&kode_komoditas)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_komoditas", e))?;
    let daftar_komoditas: Vec<KomoditasDasar> = komoditas_rows
        .iter()
        .map(|r| KomoditasDasar {
            kode: r.get("kode"),
            nama: r.get("nama"),
            harga_acuan: r.get("harga_acuan"),
        })
        .collect();

    let stok_rows = sqlx::query(
        "SELECT COALESCE(c.kode, c.id::text) AS kode, c.nama, c.kabupaten_kode, s.komoditas_kode,
                SUM(s.volume_ton)::float8 AS ton
           FROM stok_cold_storage s
           JOIN cold_storage c ON c.id = s.cold_storage_id
          WHERE s.status <> 'HABIS' AND s.volume_ton > 0 AND s.kedaluwarsa_pada > now()
            AND c.status = 'OPERASIONAL'
          GROUP BY 1, 2, 3, 4
          ORDER BY 3, 1, 4
          LIMIT 500",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| map_db("pemerataan_stok_cs", e))?;
    let stok_cs: Vec<StokCs> = stok_rows
        .iter()
        .map(|r| StokCs {
            kode: r.get("kode"),
            nama: r.get("nama"),
            kabupaten_kode: r.get("kabupaten_kode"),
            komoditas_kode: r.get("komoditas_kode"),
            ton: r.get("ton"),
        })
        .collect();

    Ok(InputPemerataan {
        periode: periode_neraca,
        acuan,
        dibuat_pada: Utc::now(),
        wilayah,
        penduduk_provinsi: penduduk(PROVINSI),
        penduduk_nasional: penduduk(NASIONAL),
        tepi,
        gangguan,
        komoditas: daftar_komoditas,
        neraca,
        sumber_neraca,
        proyeksi,
        harga_aktual,
        kartu,
        stok_cs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn batas_bulan_dan_perubahan_proyeksi() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(akhir_bulan(d("2026-12-05")), d("2026-12-31"));
        assert_eq!(akhir_bulan(d("2028-02-10")), d("2028-02-29"));
        assert_eq!(awal_bulan(d("2026-11-17")), d("2026-11-01"));
        // +2% in 14 days is about +4.29% in 30 days.
        let pct = perubahan_30_hari(10_000.0, 10_200.0, 14).unwrap();
        assert!((pct - 2.0 * 30.0 / 14.0).abs() < 1e-9);
        assert_eq!(perubahan_30_hari(0.0, 1.0, 30), None);
        assert_eq!(
            nama_rapi("KABUPATEN ACEH BARAT  DAYA"),
            "Kabupaten Aceh Barat Daya"
        );
        assert_eq!(nama_rapi("KOTA BANDA ACEH"), "Kota Banda Aceh");
    }

    #[test]
    fn kartu_kalender_dibaca_menurut_hari_ini() {
        let kartu = json!([{"kelompok": "KALENDER", "arah": "NETRAL", "ringkasan": "Natal 2 hari lagi.",
                            "bukti": {"peristiwa": ["Natal (25-12-2026)"]}}]);
        let teks = |h| {
            let hari = NaiveDate::from_ymd_opt(2026, 12, h).unwrap();
            kartu_naik("1114", "BWM", &kartu, true, hari)[0].ringkasan.clone()
        };
        assert_eq!((teks(24).as_str(), teks(25).as_str()), ("Natal besok (25 Des 2026).", "Natal hari ini."));
    }

    #[test]
    fn hanya_kartu_yang_menaikkan_harga_yang_dibaca() {
        let hari = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let kartu = json!([
            {"kelompok": "CUACA", "judul": "Hujan lebat", "arah": "NAIK", "skor": 0.7, "kontribusi_pct": 1.2,
             "ringkasan": "Curah hujan tinggi mengganggu panen"},
            {"kelompok": "TREN", "judul": "Tren turun", "arah": "TURUN", "skor": 0.9},
            {"kelompok": "LOGISTIK", "judul": "Jalan rusak", "skor": "x"},
            {"judul": "tanpa kelompok"}
        ]);
        let k = kartu_naik("1171", "BRS-MED", &kartu, true, hari);
        assert_eq!(k.len(), 2);
        assert_eq!(
            (k[0].kelompok.as_str(), k[0].kontribusi_pct),
            ("CUACA", Some(1.2))
        );
        assert_eq!((k[1].ringkasan.as_str(), k[1].skor), ("Jalan rusak", 0.0));
        assert!(kartu_naik("1171", "BRS-MED", &json!({}), true, hari).is_empty());
    }

    #[test]
    fn kartu_dari_neraca_demo_hanya_terbaca_di_staging() {
        let hari = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        let kartu = json!([
            {"kelompok": "NERACA", "judul": "Neraca", "arah": "NAIK", "ringkasan": "Neraca wilayah defisit 40 ton.",
             "sumber_bukti": ["neraca_wilayah", "neraca_wilayah:DEMO"], "bukti": {"sumber_neraca": "DEMO"}},
            {"kelompok": "CUACA", "judul": "Hujan", "arah": "NAIK", "ringkasan": "Hujan lebat",
             "sumber_bukti": ["OPEN_METEO"]}
        ]);
        let prod = kartu_naik("1171", "BRS-MED", &kartu, true, hari);
        assert_eq!(
            prod.iter().map(|k| k.kelompok.as_str()).collect::<Vec<_>>(),
            ["CUACA"]
        );
        assert_eq!(kartu_naik("1171", "BRS-MED", &kartu, false, hari).len(), 2);
    }
}
