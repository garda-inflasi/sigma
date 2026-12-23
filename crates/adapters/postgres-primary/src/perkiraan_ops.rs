//! Published figures shown on the executive balance tab while the official balance or fiscal table is still empty:
//! an indicative rice balance (BPS) and the regional budget ratios (DJPK), both already collected by the crawler.

use chrono::{Datelike, NaiveDate};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use spasial::neraca_beras::{PerkiraanBeras, perkirakan_beras};
use sqlx::{PgPool, Row};


const KUNCI_PADI: &str = "produksi_padi";
const KUNCI_KONSUMSI_BERAS: &str = "konsumsi_pengeluaran_komoditi_aceh_2018_2025:\
beras_beras_lokal_kualitas_unggul_impor_konsumsi_perkotaan_perdesaan";
const RUANG: &str = "apbd_ruang_fiskal";
const SERAPAN: &str = "apbd_serapan_belanja";

fn map_db_err(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PerkiraanEksekutif {
    pub beras: Option<PerkiraanBeras>,
    pub apbd: Option<ApbdRingkas>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApbdRingkas {
    pub tahun: i32,
    pub ruang_fiskal_pct: Option<f64>,
    pub serapan_belanja_pct: Option<f64>,
    /// First month of the unchanged absorption figure: DJPK repeats the last report until the region files a new one.
    pub serapan_sejak: Option<String>,
    pub per_kabupaten: Vec<ApbdKabupaten>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApbdKabupaten {
    pub kode: String,
    pub nama: String,
    pub ruang_fiskal_pct: Option<f64>,
    pub serapan_belanja_pct: Option<f64>,
}

/// Latest year that has both paddy production and rice consumption for the region.
pub async fn beras(pool: &PgPool, wilayah: &str) -> Result<Option<PerkiraanBeras>, KernelError> {
    let row = sqlx::query(
        "SELECT p.periode, p.nilai AS produksi, k.nilai AS konsumsi, d.jumlah, d.tahun::int AS tahun_penduduk
           FROM indikator_makro p
           JOIN indikator_makro k ON k.wilayah_kode = p.wilayah_kode AND k.periode = p.periode AND k.kunci = $3
           JOIN LATERAL (SELECT jumlah, tahun FROM penduduk_wilayah
                          WHERE wilayah_kode = p.wilayah_kode ORDER BY tahun DESC LIMIT 1) d ON TRUE
          WHERE p.kunci = $2 AND p.wilayah_kode = $1
          ORDER BY p.periode DESC LIMIT 1",
    )
    .bind(wilayah)
    .bind(KUNCI_PADI)
    .bind(KUNCI_KONSUMSI_BERAS)
    .fetch_optional(pool)
    .await
    .map_err(|e| map_db_err("perkiraan_beras", e))?;
    Ok(row.and_then(|r| {
        perkirakan_beras(
            r.get::<NaiveDate, _>("periode").year(),
            r.get("produksi"),
            r.get("konsumsi"),
            r.get("jumlah"),
            r.get("tahun_penduduk"),
        )
    }))
}

/// Budget ratios of the region in its latest reported year, with every regency next to it.
pub async fn apbd(pool: &PgPool, wilayah: &str) -> Result<Option<ApbdRingkas>, KernelError> {
    let rows = sqlx::query(
        "WITH akhir AS (
             SELECT max(periode) AS periode FROM indikator_makro WHERE wilayah_kode = $1 AND kunci IN ($2, $3)
         )
         SELECT i.wilayah_kode, k.nama, akhir.periode,
                max(i.nilai) FILTER (WHERE i.kunci = $2) AS ruang,
                max(i.nilai) FILTER (WHERE i.kunci = $3) AS serapan,
                (SELECT min(s.periode) FROM indikator_makro s
                  WHERE s.wilayah_kode = i.wilayah_kode AND s.kunci = $3
                    AND s.periode >= date_trunc('year', akhir.periode)::date
                    AND s.nilai = max(i.nilai) FILTER (WHERE i.kunci = $3)) AS sejak
           FROM akhir
           JOIN indikator_makro i ON i.periode = akhir.periode AND i.kunci IN ($2, $3)
           LEFT JOIN kabupaten k ON k.kode = i.wilayah_kode
          WHERE i.wilayah_kode = $1 OR k.kode IS NOT NULL
          GROUP BY i.wilayah_kode, k.nama, akhir.periode
          ORDER BY i.wilayah_kode",
    )
    .bind(wilayah)
    .bind(RUANG)
    .bind(SERAPAN)
    .fetch_all(pool)
    .await
    .map_err(|e| map_db_err("perkiraan_apbd", e))?;

    let mut hasil: Option<ApbdRingkas> = None;
    let mut per_kabupaten = Vec::new();
    for r in rows {
        let kode: String = r.get("wilayah_kode");
        let ruang: Option<f64> = r.get("ruang");
        let serapan: Option<f64> = r.get("serapan");
        if kode == wilayah {
            hasil = Some(ApbdRingkas {
                tahun: r.get::<NaiveDate, _>("periode").year(),
                ruang_fiskal_pct: ruang,
                serapan_belanja_pct: serapan,
                serapan_sejak: r.get::<Option<NaiveDate>, _>("sejak").map(|d| d.format("%Y-%m-%d").to_string()),
                per_kabupaten: Vec::new(),
            });
        }
        if let Some(nama) = r.get::<Option<String>, _>("nama") {
            per_kabupaten.push(ApbdKabupaten { kode, nama, ruang_fiskal_pct: ruang, serapan_belanja_pct: serapan });
        }
    }
    Ok(hasil.map(|h| ApbdRingkas { per_kabupaten, ..h }))
}

/// Never fails the summary: a missing figure only leaves its panel out.
pub(crate) async fn muat(pool: &PgPool, wilayah: &str, perlu_beras: bool, perlu_apbd: bool) -> PerkiraanEksekutif {
    let mut hasil = PerkiraanEksekutif::default();
    if perlu_beras {
        hasil.beras = beras(pool, wilayah).await.unwrap_or_else(|e| {
            tracing::warn!(error = ?e, "perkiraan beras untuk dashboard eksekutif tidak tersedia");
            None
        });
    }
    if perlu_apbd {
        hasil.apbd = apbd(pool, wilayah).await.unwrap_or_else(|e| {
            tracing::warn!(error = ?e, "ringkasan APBD untuk dashboard eksekutif tidak tersedia");
            None
        });
    }
    hasil
}
