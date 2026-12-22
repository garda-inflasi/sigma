//! Indicator publishing for `crawler`: every numeric point of a BPS WebAPI (`BPS`) or BPS web table (`BPS_TABLES`)
//! run, written to `public.indikator_makro`, and the metadata of each indicator to `public.katalog_indikator`.
//!
//! Both upserts run in one transaction and are idempotent on the natural key. A row whose value, unit, frequency or
//! URL did not change is not written again, so a daily crawl of unchanged data leaves the tables untouched while a
//! revision by BPS replaces the old figure.

use chrono::NaiveDate;
use kernel::KernelError;
use sqlx::PgPool;

/// One observation of one indicator in one region and period.
#[derive(Debug, Clone, PartialEq)]
pub struct IndikatorMakroRow {
    pub dataset: String,
    /// `BPS`: the indicator key of `source_specs.rs` (`ntp`); `BPS_TABLES`: `<table slug>:<series>`.
    pub kunci: String,
    pub indikator: String,
    /// `0000` (Indonesia), `11` (Aceh) or a regency `11xx`.
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    /// `HARIAN`, `BULANAN`, `TRIWULANAN` or `TAHUNAN`.
    pub frekuensi: String,
    pub nilai: f64,
    pub satuan: String,
    /// Source URL without the API key.
    pub url_sumber: String,
}

/// Metadata of one indicator key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KatalogIndikatorRow {
    pub kunci: String,
    pub dataset: String,
    pub indikator: String,
    pub nama: String,
    pub kategori: String,
    pub satuan: String,
    pub frekuensi: String,
    pub domain_bps: Option<String>,
    pub var_id: Option<String>,
    pub turvar: Option<String>,
    pub judul_tabel: Option<String>,
    pub url_tabel: Option<String>,
}

/// Indicator groups `katalog_indikator.kategori` accepts.
pub const KATEGORI_INDIKATOR: &[&str] = &[
    "INFLASI_HARGA",
    "PERTANIAN",
    "KETENAGAKERJAAN",
    "EKONOMI_REGIONAL",
    "KONSUMSI",
    "SEKTOR_PRIMER",
    "LAINNYA",
];

const FREKUENSI: &[&str] = &["HARIAN", "BULANAN", "TRIWULANAN", "TAHUNAN"];

fn db(ctx: &str, e: sqlx::Error) -> KernelError {
    KernelError::Internal(format!("{ctx} gagal: {e}"))
}

/// A URL that carries a key segment (`/key/…`) is never stored.
fn tanpa_kunci_api(url: &str) -> bool {
    !url.to_ascii_lowercase().contains("/key/")
}

impl IndikatorMakroRow {
    fn layak(&self) -> bool {
        self.nilai.is_finite()
            && !self.kunci.is_empty()
            && !self.wilayah_kode.is_empty()
            && FREKUENSI.contains(&self.frekuensi.as_str())
            && tanpa_kunci_api(&self.url_sumber)
    }
}

impl KatalogIndikatorRow {
    fn layak(&self) -> bool {
        !self.kunci.is_empty()
            && FREKUENSI.contains(&self.frekuensi.as_str())
            && self.url_tabel.as_deref().is_none_or(tanpa_kunci_api)
    }
}

/// Upsert the observations and catalogue rows of one run of `sumber`; returns how many observations were written
/// (inserted or changed). Rows that are not finite numbers, have no key, or carry an API key in their URL are left out.
pub async fn upsert_indikator_makro(
    pool: &PgPool,
    sumber: &str,
    run_id: &str,
    rows: &[IndikatorMakroRow],
    katalog: &[KatalogIndikatorRow],
) -> Result<u64, KernelError> {
    let valid: Vec<&IndikatorMakroRow> = rows.iter().filter(|r| r.layak()).collect();
    let katalog: Vec<&KatalogIndikatorRow> = katalog.iter().filter(|k| k.layak()).collect();
    if valid.is_empty() && katalog.is_empty() {
        return Ok(0);
    }
    let mut tx = pool.begin().await.map_err(|e| db("mulai transaksi indikator_makro", e))?;

    let mut ditulis = 0;
    if !valid.is_empty() {
        let dataset: Vec<&str> = valid.iter().map(|r| r.dataset.as_str()).collect();
        let kunci: Vec<&str> = valid.iter().map(|r| r.kunci.as_str()).collect();
        let indikator: Vec<&str> = valid.iter().map(|r| r.indikator.as_str()).collect();
        let wilayah: Vec<&str> = valid.iter().map(|r| r.wilayah_kode.as_str()).collect();
        let periode: Vec<NaiveDate> = valid.iter().map(|r| r.periode).collect();
        let frekuensi: Vec<&str> = valid.iter().map(|r| r.frekuensi.as_str()).collect();
        let nilai: Vec<f64> = valid.iter().map(|r| r.nilai).collect();
        let satuan: Vec<&str> = valid.iter().map(|r| r.satuan.as_str()).collect();
        let url: Vec<&str> = valid.iter().map(|r| r.url_sumber.as_str()).collect();
        // The last row of a natural key wins, like a later point of the same crawl would.
        let done = sqlx::query(
            "INSERT INTO public.indikator_makro AS m
                    (sumber, dataset, kunci, indikator, wilayah_kode, periode, frekuensi, nilai, satuan, run_id,
                     url_sumber, diambil_pada, diperbarui_pada)
             SELECT DISTINCT ON (x.kunci, x.wilayah_kode, x.periode)
                    $1, x.dataset, x.kunci, x.indikator, x.wilayah_kode, x.periode, x.frekuensi, x.nilai, x.satuan,
                    $2, x.url, NOW(), NOW()
               FROM UNNEST($3::text[], $4::text[], $5::text[], $6::text[], $7::date[], $8::text[], $9::float8[],
                           $10::text[], $11::text[])
                    WITH ORDINALITY AS x(dataset, kunci, indikator, wilayah_kode, periode, frekuensi, nilai, satuan,
                                         url, urutan)
              ORDER BY x.kunci, x.wilayah_kode, x.periode, x.urutan DESC
             ON CONFLICT (sumber, kunci, wilayah_kode, periode) DO UPDATE SET
                    dataset = EXCLUDED.dataset, indikator = EXCLUDED.indikator, frekuensi = EXCLUDED.frekuensi,
                    nilai = EXCLUDED.nilai, satuan = EXCLUDED.satuan, run_id = EXCLUDED.run_id,
                    url_sumber = EXCLUDED.url_sumber, diperbarui_pada = NOW()
              WHERE (m.dataset, m.indikator, m.frekuensi, m.nilai, m.satuan, m.url_sumber)
                    IS DISTINCT FROM (EXCLUDED.dataset, EXCLUDED.indikator, EXCLUDED.frekuensi, EXCLUDED.nilai,
                                      EXCLUDED.satuan, EXCLUDED.url_sumber)",
        )
        .bind(sumber)
        .bind(run_id)
        .bind(dataset)
        .bind(kunci)
        .bind(indikator)
        .bind(wilayah)
        .bind(periode)
        .bind(frekuensi)
        .bind(nilai)
        .bind(satuan)
        .bind(url)
        .execute(&mut *tx)
        .await
        .map_err(|e| db("terbitkan indikator_makro", e))?;
        ditulis = done.rows_affected();
    }

    if !katalog.is_empty() {
        let kunci: Vec<&str> = katalog.iter().map(|k| k.kunci.as_str()).collect();
        let dataset: Vec<&str> = katalog.iter().map(|k| k.dataset.as_str()).collect();
        let indikator: Vec<&str> = katalog.iter().map(|k| k.indikator.as_str()).collect();
        let nama: Vec<&str> = katalog.iter().map(|k| k.nama.as_str()).collect();
        let kategori: Vec<&str> = katalog
            .iter()
            .map(|k| if KATEGORI_INDIKATOR.contains(&k.kategori.as_str()) { k.kategori.as_str() } else { "LAINNYA" })
            .collect();
        let satuan: Vec<&str> = katalog.iter().map(|k| k.satuan.as_str()).collect();
        let frekuensi: Vec<&str> = katalog.iter().map(|k| k.frekuensi.as_str()).collect();
        let domain: Vec<Option<&str>> = katalog.iter().map(|k| k.domain_bps.as_deref()).collect();
        let var_id: Vec<Option<&str>> = katalog.iter().map(|k| k.var_id.as_deref()).collect();
        let turvar: Vec<Option<&str>> = katalog.iter().map(|k| k.turvar.as_deref()).collect();
        let judul: Vec<Option<&str>> = katalog.iter().map(|k| k.judul_tabel.as_deref()).collect();
        let url: Vec<Option<&str>> = katalog.iter().map(|k| k.url_tabel.as_deref()).collect();
        sqlx::query(
            "INSERT INTO public.katalog_indikator AS k
                    (sumber, kunci, dataset, indikator, nama, kategori, satuan, frekuensi, domain_bps, var_id, turvar,
                     judul_tabel, url_tabel, diperbarui_pada)
             SELECT DISTINCT ON (x.kunci)
                    $1, x.kunci, x.dataset, x.indikator, x.nama, x.kategori, x.satuan, x.frekuensi, x.domain_bps,
                    x.var_id, x.turvar, x.judul, x.url, NOW()
               FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[],
                           $9::text[], $10::text[], $11::text[], $12::text[], $13::text[])
                    WITH ORDINALITY AS x(kunci, dataset, indikator, nama, kategori, satuan, frekuensi, domain_bps,
                                         var_id, turvar, judul, url, urutan)
              ORDER BY x.kunci, x.urutan DESC
             ON CONFLICT (sumber, kunci) DO UPDATE SET
                    dataset = EXCLUDED.dataset, indikator = EXCLUDED.indikator, nama = EXCLUDED.nama,
                    kategori = EXCLUDED.kategori, satuan = EXCLUDED.satuan, frekuensi = EXCLUDED.frekuensi,
                    domain_bps = EXCLUDED.domain_bps, var_id = EXCLUDED.var_id, turvar = EXCLUDED.turvar,
                    judul_tabel = EXCLUDED.judul_tabel, url_tabel = EXCLUDED.url_tabel, diperbarui_pada = NOW()
              WHERE (k.dataset, k.indikator, k.nama, k.kategori, k.satuan, k.frekuensi, k.domain_bps, k.var_id,
                     k.turvar, k.judul_tabel, k.url_tabel)
                    IS DISTINCT FROM (EXCLUDED.dataset, EXCLUDED.indikator, EXCLUDED.nama, EXCLUDED.kategori,
                                      EXCLUDED.satuan, EXCLUDED.frekuensi, EXCLUDED.domain_bps, EXCLUDED.var_id,
                                      EXCLUDED.turvar, EXCLUDED.judul_tabel, EXCLUDED.url_tabel)",
        )
        .bind(sumber)
        .bind(kunci)
        .bind(dataset)
        .bind(indikator)
        .bind(nama)
        .bind(kategori)
        .bind(satuan)
        .bind(frekuensi)
        .bind(domain)
        .bind(var_id)
        .bind(turvar)
        .bind(judul)
        .bind(url)
        .execute(&mut *tx)
        .await
        .map_err(|e| db("terbitkan katalog_indikator", e))?;
    }

    tx.commit().await.map_err(|e| db("commit indikator_makro", e))?;
    Ok(ditulis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baris(nilai: f64, url: &str, frekuensi: &str) -> IndikatorMakroRow {
        IndikatorMakroRow {
            dataset: "bps_pertanian".into(),
            kunci: "ntp".into(),
            indikator: "nilai_tukar_petani".into(),
            wilayah_kode: "11".into(),
            periode: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap_or_default(),
            frekuensi: frekuensi.into(),
            nilai,
            satuan: "indeks".into(),
            url_sumber: url.into(),
        }
    }

    #[test]
    fn values_that_are_not_numbers_or_urls_with_a_key_are_never_stored() {
        let url = "https://webapi.bps.go.id/v1/api/list/model/data/lang/ind/domain/1100/var/1741/th/126";
        assert!(baris(128.9, url, "BULANAN").layak());
        for salah in [
            baris(f64::NAN, url, "BULANAN"),
            baris(f64::INFINITY, url, "BULANAN"),
            baris(1.0, "https://webapi.bps.go.id/v1/api/x/KEY/rahasia", "BULANAN"),
            baris(1.0, url, "MINGGUAN"),
        ] {
            assert!(!salah.layak(), "{salah:?}");
        }
        let mut tanpa_kunci = baris(1.0, url, "TAHUNAN");
        tanpa_kunci.kunci.clear();
        assert!(!tanpa_kunci.layak());
    }
}
