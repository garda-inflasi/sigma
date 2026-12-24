//! Live SQLx read repositories for the G1 vertical slice:
//! - `GET /v1/dashboard/eksekutif`
//! - `GET /v1/kpi`, `/v1/kpi/export`, `/v1/kpi/{kode}/riwayat`
//! - `GET /v1/siklus/aktif`, `/v1/siklus/aturan`
//! - `GET /v1/master/{komoditas,wilayah,pasar,kecamatan,satuan,pedagang,lokasi-spasial}`
//!
//! Output structs mirror Go `apps/api/internal/*/dto` JSON field names verbatim.

use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spasial::moran::KategoriSpasial;
use spasial::pemerataan::{
    Aliran, HasilPemerataan, MetodeInflasi, Parameter as ParameterPemerataan, StatusNeraca,
    analisis as analisis_pemerataan,
};
use sqlx::{PgPool, Row};

use crate::perkiraan_ops::PerkiraanEksekutif;

const WIB_SECS: i32 = 7 * 3600;
const SUMBER_DEMO: &str = "DEMO";

fn format_wib_date(ts: DateTime<Utc>) -> String {
    let wib = FixedOffset::east_opt(WIB_SECS).expect("UTC+7");
    ts.with_timezone(&wib).format("%Y-%m-%d").to_string()
}

fn map_db_err(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

#[derive(Debug, Clone)]
pub struct PgG1Repo {
    pool: PgPool,
}

impl PgG1Repo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    // ── Master Data ─────────────────────────────────────────────────────────

    pub async fn list_komoditas(&self, search: Option<&str>, limit: i64, offset: i64) -> Result<(Vec<KomoditasRow>, i64), KernelError> {
        let pattern = search.map(|s| format!("%{}%", s.trim().to_ascii_lowercase()));
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM komoditas
              WHERE ($1::text IS NULL OR LOWER(kode) LIKE $1 OR LOWER(nama) LIKE $1)",
        )
        .bind(pattern.as_deref())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db_err("count_komoditas", e))?;

        let rows = sqlx::query(
            "SELECT id, kode, nama, satuan, kategori, harga_acuan, status::text AS status, versi, pilot, shelf_life_hari
               FROM komoditas
              WHERE ($1::text IS NULL OR LOWER(kode) LIKE $1 OR LOWER(nama) LIKE $1)
              ORDER BY kode ASC LIMIT $2 OFFSET $3",
        )
        .bind(pattern.as_deref())
        .bind(limit.clamp(1, 500))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("list_komoditas", e))?;

        let items = rows
            .into_iter()
            .map(|r| KomoditasRow {
                id: r.get::<i64, _>("id").to_string(),
                kode: r.get("kode"),
                nama: r.get("nama"),
                satuan: r.get("satuan"),
                kategori: r.get("kategori"),
                harga_acuan: r.get("harga_acuan"),
                status: r.get("status"),
                versi: r.get("versi"),
                pilot: r.get("pilot"),
                shelf_life_hari: r.get("shelf_life_hari"),
            })
            .collect();
        Ok((items, total))
    }

    pub async fn list_wilayah(&self, provinsi_kode: Option<&str>, limit: i64, offset: i64) -> Result<(Vec<KabupatenRow>, i64), KernelError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM kabupaten WHERE ($1::text IS NULL OR provinsi_kode = $1)",
        )
        .bind(provinsi_kode)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db_err("count_wilayah", e))?;

        let rows = sqlx::query(
            "SELECT id, kode, nama, provinsi_kode, jenis, ibukota, lat, lng
               FROM kabupaten
              WHERE ($1::text IS NULL OR provinsi_kode = $1)
              ORDER BY kode ASC LIMIT $2 OFFSET $3",
        )
        .bind(provinsi_kode)
        .bind(limit.clamp(1, 500))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("list_wilayah", e))?;

        let items = rows
            .into_iter()
            .map(|r| KabupatenRow {
                id: r.get::<i64, _>("id").to_string(),
                kode: r.get("kode"),
                nama: r.get("nama"),
                provinsi_kode: r.get("provinsi_kode"),
                jenis: r.get("jenis"),
                ibukota: r.get("ibukota"),
                lat: r.get("lat"),
                lng: r.get("lng"),
            })
            .collect();
        Ok((items, total))
    }

    pub async fn list_pasar(&self, kabupaten_kode: Option<&str>, limit: i64, offset: i64) -> Result<(Vec<PasarRow>, i64), KernelError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pasar WHERE ($1::text IS NULL OR kabupaten_kode = $1)",
        )
        .bind(kabupaten_kode)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db_err("count_pasar", e))?;

        let rows = sqlx::query(
            "SELECT p.id, p.kode, p.nama, p.kabupaten_kode, p.kecamatan_kode, k.nama AS kecamatan_nama,
                    p.lat, p.lng, p.radius_meter, p.aktif, p.versi
               FROM pasar p
               LEFT JOIN kecamatan k ON k.kode = p.kecamatan_kode
              WHERE ($1::text IS NULL OR p.kabupaten_kode = $1)
              ORDER BY p.id ASC LIMIT $2 OFFSET $3",
        )
        .bind(kabupaten_kode)
        .bind(limit.clamp(1, 500))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("list_pasar", e))?;

        let items = rows
            .into_iter()
            .map(|r| PasarRow {
                id: r.get::<i64, _>("id").to_string(),
                kode: r.get("kode"),
                nama: r.get("nama"),
                kabupaten_kode: r.get("kabupaten_kode"),
                kecamatan_kode: r.get("kecamatan_kode"),
                kecamatan_nama: r.get("kecamatan_nama"),
                lat: r.get("lat"),
                lng: r.get("lng"),
                radius_meter: r.get("radius_meter"),
                aktif: r.get("aktif"),
                versi: r.get("versi"),
            })
            .collect();
        Ok((items, total))
    }

    // ── Siklus Ekonomi ──────────────────────────────────────────────────────

    pub async fn get_siklus_aktif(&self, wilayah_kode: &str) -> Result<Option<SiklusAktifResponse>, KernelError> {
        let row = sqlx::query(
            "SELECT siklus::text AS siklus, mulai_pada, otomatis, COALESCE(penilaian, alasan) AS alasan, dinilai_pada
               FROM siklus_ekonomi
              WHERE wilayah_kode = $1 AND akhir_pada IS NULL
              ORDER BY mulai_pada DESC LIMIT 1",
        )
        .bind(wilayah_kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db_err("get_siklus_aktif", e))?;

        Ok(row.map(|r| {
            let siklus: String = r.get("siklus");
            let mulai_pada: DateTime<Utc> = r.get("mulai_pada");
            let otomatis: bool = r.get("otomatis");
            let mut alasan: Option<Value> = r.get("alasan");
            for daftar in ["pemicu", "ditekan"] {
                let item = alasan.as_mut().and_then(|a| a.get_mut(daftar)).and_then(Value::as_array_mut);
                for p in item.into_iter().flatten().filter_map(Value::as_object_mut) {
                    if let Some(s) = p.get("siklus").and_then(Value::as_str).map(str::to_ascii_lowercase) {
                        p.insert("siklus".into(), s.into());
                    }
                    p.entry("rincian").or_insert_with(|| "".into());
                }
            }
            SiklusAktifResponse {
                siklus: siklus.to_ascii_lowercase(),
                sejak: format_wib_date(mulai_pada),
                otomatis,
                alasan,
                dinilai_pada: r.get("dinilai_pada"),
            }
        }))
    }

    pub async fn list_siklus_aturan(&self) -> Result<Vec<AturanSiklusRow>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, siklus::text AS siklus, indikator,
                    jenis_ews::text AS jenis_ews, severity_min::text AS severity_min,
                    jumlah_min, ambang::float8 AS ambang, prioritas, pulih_jam, aktif, keterangan
               FROM aturan_siklus
              ORDER BY prioritas, CASE siklus WHEN 'TEKANAN' THEN 1 WHEN 'SURPLUS' THEN 2 ELSE 3 END, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("list_siklus_aturan", e))?;

        Ok(rows
            .into_iter()
            .map(|r| AturanSiklusRow {
                id: r.get::<i64, _>("id").to_string(),
                kode: r.get("kode"),
                siklus: r.get::<String, _>("siklus").to_ascii_lowercase(),
                indikator: r.get("indikator"),
                jenis_ews: r.get("jenis_ews"),
                severity_min: r.get("severity_min"),
                jumlah_min: r.get("jumlah_min"),
                ambang: r.get("ambang"),
                prioritas: r.get("prioritas"),
                pulih_jam: r.get("pulih_jam"),
                aktif: r.get("aktif"),
                keterangan: r.get("keterangan"),
            })
            .collect())
    }

    // ── KPI ─────────────────────────────────────────────────────────────────

    pub async fn list_kpi(&self, wilayah: Option<&str>) -> Result<Vec<KpiIndikatorRow>, KernelError> {
        let defs = sqlx::query(
            "SELECT kode, kelompok::text AS kelompok, nama, deskripsi, rumus, satuan,
                    arah_baik, frekuensi, sumber_query
               FROM kpi_definisi ORDER BY urutan, kode",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("kpi_definisi", e))?;

        let nilai_rows = sqlx::query(
            "SELECT kpi_kode, periode, versi, nilai::float8 AS nilai, dihitung_pada
               FROM kpi_nilai k
              WHERE wilayah_kode IS NOT DISTINCT FROM $1
                AND NOT EXISTS (
                    SELECT 1 FROM kpi_nilai b
                     WHERE b.kpi_kode = k.kpi_kode
                       AND b.wilayah_kode IS NOT DISTINCT FROM k.wilayah_kode
                       AND b.periode = k.periode
                       AND b.versi > k.versi
                )
              ORDER BY kpi_kode, periode DESC",
        )
        .bind(wilayah)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("kpi_nilai", e))?;

        let mut by_kpi: BTreeMap<String, Vec<KpiNilaiRow>> = BTreeMap::new();
        for r in nilai_rows {
            let kode: String = r.get("kpi_kode");
            let periode: NaiveDate = r.get("periode");
            by_kpi.entry(kode).or_default().push(KpiNilaiRow {
                periode: periode.format("%Y-%m-%d").to_string(),
                nilai: r.get("nilai"),
                versi: r.get("versi"),
                dihitung_pada: r.get("dihitung_pada"),
            });
        }

        let target_rows = sqlx::query(
            "SELECT DISTINCT ON (kpi_kode) kpi_kode, target::float8 AS target,
                    ambang_waspada::float8 AS ambang_waspada, baseline::float8 AS baseline,
                    periode_mulai
               FROM kpi_target
              WHERE (wilayah_kode IS NULL OR wilayah_kode = $1)
              ORDER BY kpi_kode, (wilayah_kode IS NULL), periode_mulai DESC",
        )
        .bind(wilayah)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("kpi_target", e))?;

        let mut targets: BTreeMap<String, KpiTargetRow> = BTreeMap::new();
        for r in target_rows {
            let kode: String = r.get("kpi_kode");
            let pm: NaiveDate = r.get("periode_mulai");
            targets.insert(
                kode,
                KpiTargetRow {
                    nilai: r.get("target"),
                    ambang_waspada: r.get("ambang_waspada"),
                    baseline: r.get("baseline"),
                    periode_mulai: pm.format("%Y-%m-%d").to_string(),
                },
            );
        }

        let mut out = Vec::with_capacity(defs.len());
        for d in defs {
            let kode: String = d.get("kode");
            let sumber_query: Option<String> = d.get("sumber_query");
            let mut series = by_kpi.remove(&kode).unwrap_or_default();
            let latest = series.first().cloned();
            series.truncate(6);
            series.reverse();
            let target = targets.remove(&kode);
            let arah_baik: String = d.get("arah_baik");
            let status = ::kpi::status_capaian(
                arah_baik == "TURUN",
                latest.as_ref().map(|n| n.nilai),
                target.as_ref().map(|t| (t.nilai, t.ambang_waspada)),
            );
            out.push(KpiIndikatorRow {
                kode,
                kelompok: d.get("kelompok"),
                nama: d.get("nama"),
                deskripsi: d.get("deskripsi"),
                rumus: d.get("rumus"),
                satuan: d.get("satuan"),
                arah_baik,
                frekuensi: d.get("frekuensi"),
                otomatis: sumber_query.is_some(),
                target,
                nilai: latest,
                tren: series,
                status: status.into(),
            });
        }
        Ok(out)
    }

    pub async fn get_kpi_riwayat(&self, kode: &str, wilayah: Option<&str>, limit: i64) -> Result<Vec<KpiNilaiRow>, KernelError> {
        let rows = sqlx::query(
            "SELECT periode, versi, nilai::float8 AS nilai, dihitung_pada
               FROM kpi_nilai k
              WHERE kpi_kode = $1
                AND wilayah_kode IS NOT DISTINCT FROM $2
                AND NOT EXISTS (
                    SELECT 1 FROM kpi_nilai b
                     WHERE b.kpi_kode = k.kpi_kode
                       AND b.wilayah_kode IS NOT DISTINCT FROM k.wilayah_kode
                       AND b.periode = k.periode
                       AND b.versi > k.versi
                )
              ORDER BY periode DESC LIMIT $3",
        )
        .bind(kode)
        .bind(wilayah)
        .bind(limit.clamp(1, 60))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("get_kpi_riwayat", e))?;

        let mut items: Vec<KpiNilaiRow> = rows
            .into_iter()
            .map(|r| {
                let p: NaiveDate = r.get("periode");
                KpiNilaiRow {
                    periode: p.format("%Y-%m-%d").to_string(),
                    nilai: r.get("nilai"),
                    versi: r.get("versi"),
                    dihitung_pada: r.get("dihitung_pada"),
                }
            })
            .collect();
        items.reverse();
        Ok(items)
    }

    // ── Dashboard Eksekutif ─────────────────────────────────────────────────

    /// Executive summary of `wilayah`. With `tanpa_demo` (production data environment) no block is read from seed
    /// rows (`sumber = 'DEMO'`); otherwise official rows still come first and seed rows fill in, flagged by `demo`.
    pub async fn get_eksekutif_summary(
        &self,
        wilayah: &str,
        include_fiskal: bool,
        tanpa_demo: bool,
    ) -> Result<EksekutifResponse, KernelError> {
        let mut demo = false;

        // 1. Inflasi terbaru (resmi lebih dulu daripada DEMO)
        let infl_row = sqlx::query(
            "SELECT periode, sumber, diimpor_pada, turunan, ihk::float8 AS ihk,
                    inflasi_yoy::float8 AS yoy, inflasi_mtm::float8 AS mtm, inflasi_ytd::float8 AS ytd
               FROM inflasi_bulanan
              WHERE wilayah_kode = $1 AND NOT ($3 AND sumber = $2)
              ORDER BY (sumber = $2), periode DESC LIMIT 1",
        )
        .bind(wilayah)
        .bind(SUMBER_DEMO)
        .bind(tanpa_demo)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db_err("inflasi_terbaru", e))?;

        let inflasi = if let Some(r) = infl_row {
            let periode: NaiveDate = r.get("periode");
            let sumber: String = r.get("sumber");
            let is_demo = sumber == SUMBER_DEMO;
            demo |= is_demo;
            let tahun = chrono::Datelike::year(&periode);

            let sasaran_row = sqlx::query(
                "SELECT tahun, batas_bawah::float8 AS bawah, batas_atas::float8 AS atas
                   FROM target_inflasi WHERE tahun <= $1 ORDER BY tahun DESC LIMIT 1",
            )
            .bind(tahun)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db_err("target_inflasi", e))?;

            let sasaran = sasaran_row
                .map(|s| SasaranBlock {
                    tahun: s.get("tahun"),
                    bawah: s.get("bawah"),
                    atas: s.get("atas"),
                })
                .unwrap_or(SasaranBlock {
                    tahun,
                    bawah: 1.5,
                    atas: 3.5,
                });

            let seri_rows = sqlx::query(
                "SELECT periode, inflasi_yoy::float8 AS yoy
                   FROM inflasi_bulanan
                  WHERE wilayah_kode = $1 AND periode <= $2 AND (sumber = $3) = $4
                  ORDER BY periode DESC LIMIT 12",
            )
            .bind(wilayah)
            .bind(periode)
            .bind(SUMBER_DEMO)
            .bind(is_demo)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db_err("seri_inflasi", e))?;

            let mut seri: Vec<TitikSeriItem> = seri_rows
                .into_iter()
                .map(|s| {
                    let p: NaiveDate = s.get("periode");
                    TitikSeriItem {
                        periode: p.format("%Y-%m-%d").to_string(),
                        yoy: s.get("yoy"),
                    }
                })
                .collect();
            seri.reverse();

            let peny_rows = sqlx::query(
                "SELECT a.komoditas_kode AS kode, k.nama, a.andil::float8 AS andil
                   FROM andil_inflasi a
                   JOIN komoditas k ON k.kode = a.komoditas_kode
                  WHERE a.wilayah_kode = $1 AND a.periode = $2 AND (a.sumber = $3) = $4
                  ORDER BY ABS(a.andil) DESC, a.komoditas_kode LIMIT 6",
            )
            .bind(wilayah)
            .bind(periode)
            .bind(SUMBER_DEMO)
            .bind(is_demo)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db_err("penyumbang_inflasi", e))?;

            let penyumbang = peny_rows
                .into_iter()
                .map(|p| PenyumbangItem {
                    kode: p.get("kode"),
                    nama: p.get("nama"),
                    andil: p.get("andil"),
                })
                .collect();

            Some(InflasiBlock {
                periode: periode.format("%Y-%m-%d").to_string(),
                sumber,
                diimpor_pada: r.get("diimpor_pada"),
                turunan: r.get("turunan"),
                ihk: r.get("ihk"),
                yoy: r.get("yoy"),
                mtm: r.get("mtm"),
                ytd: r.get("ytd"),
                sasaran,
                seri,
                penyumbang,
            })
        } else {
            None
        };

        // 2. Neraca pangan terbaru
        let neraca_rows = sqlx::query(
            "SELECT n.komoditas_kode, k.nama, n.periode,
                    n.produksi_ton::float8 AS produksi_ton,
                    n.konsumsi_ton::float8 AS konsumsi_ton,
                    n.stok_ton::float8 AS stok_ton,
                    n.sumber
               FROM neraca_pangan n
               JOIN komoditas k ON k.kode = n.komoditas_kode
              WHERE n.wilayah_kode = $1
                AND (n.sumber = $2, n.periode) = (
                    SELECT sumber = $2, periode FROM neraca_pangan
                     WHERE wilayah_kode = $1 AND NOT ($3 AND sumber = $2)
                     ORDER BY (sumber = $2), periode DESC LIMIT 1
                )
              ORDER BY n.komoditas_kode",
        )
        .bind(wilayah)
        .bind(SUMBER_DEMO)
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("neraca_pangan", e))?;

        let neraca = if let Some(first) = neraca_rows.first() {
            let periode: NaiveDate = first.get("periode");
            let sumber: String = first.get("sumber");
            demo |= sumber == SUMBER_DEMO;
            let items = neraca_rows
                .into_iter()
                .map(|r| NeracaItem {
                    komoditas_kode: r.get("komoditas_kode"),
                    nama: r.get("nama"),
                    produksi_ton: r.get("produksi_ton"),
                    konsumsi_ton: r.get("konsumsi_ton"),
                    stok_ton: r.get("stok_ton"),
                })
                .collect();
            Some(NeracaBlock {
                periode: periode.format("%Y-%m-%d").to_string(),
                sumber,
                items,
            })
        } else {
            None
        };

        // 3. Ruang fiskal (hanya bila pemanggil punya `fiskal.lihat`)
        let fiskal = if include_fiskal {
            let rows = sqlx::query(
                "SELECT instrumen, pagu, realisasi, per_tanggal, sumber
                   FROM ruang_fiskal
                  WHERE (sumber = $1, tahun, per_tanggal) = (
                      SELECT sumber = $1, tahun, per_tanggal FROM ruang_fiskal
                       WHERE NOT ($2 AND sumber = $1)
                       ORDER BY (sumber = $1), tahun DESC, per_tanggal DESC LIMIT 1
                  )
                  ORDER BY pagu DESC, instrumen",
            )
            .bind(SUMBER_DEMO)
            .bind(tanpa_demo)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db_err("ruang_fiskal", e))?;

            if let Some(first) = rows.first() {
                let sumber: String = first.get("sumber");
                let per_tanggal: NaiveDate = first.get("per_tanggal");
                demo |= sumber == SUMBER_DEMO;
                let mut total_pagu: i64 = 0;
                let mut total_real: i64 = 0;
                let instrumen = rows
                    .into_iter()
                    .map(|r| {
                        let pagu: i64 = r.get("pagu");
                        let realisasi: i64 = r.get("realisasi");
                        total_pagu += pagu;
                        total_real += realisasi;
                        InstrumenItem {
                            nama: r.get("instrumen"),
                            pagu,
                            realisasi,
                        }
                    })
                    .collect();
                let skor = if total_pagu > 0 {
                    (((total_pagu - total_real).max(0) as f64 / total_pagu as f64) * 100.0).round() as i32
                } else {
                    0
                };
                let status = if skor >= 60 {
                    "MEMADAI"
                } else if skor >= 30 {
                    "TERBATAS"
                } else {
                    "KRITIS"
                };
                Some(FiskalBlock {
                    sumber,
                    per_tanggal: per_tanggal.format("%Y-%m-%d").to_string(),
                    pagu: total_pagu,
                    realisasi: total_real,
                    skor,
                    status: status.into(),
                    instrumen,
                })
            } else {
                None
            }
        } else {
            None
        };

        // 4. EWS counts
        let ews_rows = sqlx::query(
            "SELECT severity::text AS severity, COUNT(*)::int AS jumlah
               FROM ews_alert WHERE status <> 'SELESAI' GROUP BY severity",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("hitung_ews", e))?;

        let mut ews = BTreeMap::new();
        for r in ews_rows {
            ews.insert(r.get::<String, _>("severity"), r.get::<i32, _>("jumlah"));
        }

        // 5. Intervensi counts
        let int_rows = sqlx::query(
            "SELECT lower(siklus::text) AS siklus,
                    (COUNT(*) FILTER (WHERE tahap NOT LIKE '%-selesai'))::int AS aktif,
                    (COUNT(*) FILTER (WHERE tahap LIKE '%-selesai'))::int AS selesai
               FROM intervensi GROUP BY siklus",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db_err("hitung_intervensi", e))?;

        let mut intervensi = BTreeMap::new();
        for r in int_rows {
            intervensi.insert(
                r.get::<String, _>("siklus"),
                IntervensiHitung {
                    aktif: r.get("aktif"),
                    selesai: r.get("selesai"),
                },
            );
        }

        // 6. Siklus dominan
        let siklus_dominan = self
            .get_siklus_aktif(wilayah)
            .await?
            .map_or_else(|| "normal".into(), |s| s.siklus);

        // 7. Regencies, spillover and equalisation plan (all 23 regencies of the province).
        let pemerataan = self.ringkasan_pemerataan(wilayah, tanpa_demo).await;

        // 8. Published figures that stand in for an empty balance or fiscal block.
        let perkiraan =
            crate::perkiraan_ops::muat(&self.pool, wilayah, neraca.is_none(), include_fiskal && fiskal.is_none())
                .await;

        Ok(EksekutifResponse {
            demo,
            inflasi,
            neraca,
            fiskal,
            ews,
            intervensi,
            siklus_dominan,
            prioritas: pemerataan.prioritas,
            daerah: pemerataan.daerah,
            dampak_agregat: pemerataan.dampak_agregat,
            pemerataan_ringkas: pemerataan.pemerataan_ringkas,
            perkiraan,
        })
    }

    /// Executive view of `spasial::pemerataan`. A failure leaves these blocks empty instead of failing the summary,
    /// so the existing blocks keep working where the neighbour graph is not migrated yet.
    async fn ringkasan_pemerataan(&self, wilayah: &str, tanpa_demo: bool) -> PemerataanEksekutif {
        let hasil =
            match crate::pemerataan_ops::muat_input_pemerataan(&self.pool, None, None, tanpa_demo).await {
                Ok(input) => analisis_pemerataan(&input, &ParameterPemerataan::default()),
                Err(e) => Err(e),
            };
        match hasil {
            Ok(h) => susun_pemerataan_eksekutif(&h, wilayah),
            Err(e) => {
                tracing::warn!(error = ?e, "ringkasan pemerataan untuk dashboard eksekutif tidak tersedia");
                PemerataanEksekutif::default()
            }
        }
    }
}

/// Most urgent packages shown to the steering committee.
const MAKS_PRIORITAS: usize = 10;
const MAKS_ALIRAN_TERATAS: usize = 5;

#[derive(Debug, Clone, Default)]
struct PemerataanEksekutif {
    prioritas: Vec<PrioritasEksekutif>,
    daerah: Vec<DaerahEksekutif>,
    dampak_agregat: DampakAgregat,
    pemerataan_ringkas: PemerataanRingkas,
}

/// Executive blocks from one analysis. A 4-digit `wilayah` narrows the priorities to that regency.
fn susun_pemerataan_eksekutif(h: &HasilPemerataan, wilayah: &str) -> PemerataanEksekutif {
    let satu_kab = wilayah.len() == 4;
    let prioritas = h
        .paket
        .iter()
        .filter(|p| !satu_kab || p.kabupaten_kode == wilayah)
        .take(MAKS_PRIORITAS)
        .map(|p| PrioritasEksekutif {
            prioritas: p.prioritas,
            kabupaten_kode: p.kabupaten_kode.clone(),
            kabupaten_nama: p.kabupaten_nama.clone(),
            komoditas_kode: p.komoditas_kode.clone(),
            komoditas_nama: p.komoditas_nama.clone(),
            // The larger of the observed pressure and the one the deficit implies, which the target is based on.
            tekanan_inflasi_pct: p.tekanan_pct.max(p.tekanan_neraca_pct),
            status_neraca: p.status_neraca,
            penyebab_utama: p.penyebab_utama.clone(),
            aksi_rekomendasi: p.langkah.iter().take(2).map(|l| l.judul.as_str()).collect::<Vec<_>>().join("; "),
            target_penurunan_inflasi_pct: p.estimasi.penurunan_inflasi_kab_pp,
            estimasi_biaya_intervensi: p.total_biaya_rp(),
        })
        .collect();
    let nama_komoditas = |kode: &str| {
        h.paket
            .iter()
            .find(|p| p.komoditas_kode == kode)
            .map(|p| p.komoditas_nama.clone())
            .or_else(|| h.aliran.iter().find(|a| a.komoditas_kode == kode).map(|a| a.komoditas_nama.clone()))
            .unwrap_or_else(|| kode.to_string())
    };
    let daerah = h
        .wilayah
        .iter()
        .map(|w| DaerahEksekutif {
            kabupaten_kode: w.kode.clone(),
            kabupaten_nama: w.nama.clone(),
            lat: w.lat,
            lng: w.lng,
            inflasi_mtm_pct: w.inflasi_mtm_pct,
            inflasi_yoy_pct: w.inflasi_yoy_pct,
            andil_provinsi_pct: ((w.inflasi_mtm_pct * w.porsi_penduduk) * 10_000.0).round() / 10_000.0,
            status_neraca: w.status_neraca,
            surplus_defisit_ton: w.surplus_defisit_ton,
            komoditas_pemicu: w.komoditas_pemicu.iter().map(|k| nama_komoditas(k)).collect(),
            penyebab_ringkas: w.penyebab.iter().map(|p| p.ringkasan.clone()).collect(),
            skor_risiko: w.skor_risiko,
            kategori_spasial: w.kategori,
            metode: w.metode_inflasi,
        })
        .collect();
    let mut aliran_teratas = h.aliran.clone();
    aliran_teratas.sort_by(|a, b| {
        b.volume_ton
            .total_cmp(&a.volume_ton)
            .then_with(|| (&a.asal_kode, &a.tujuan_kode).cmp(&(&b.asal_kode, &b.tujuan_kode)))
    });
    aliran_teratas.truncate(MAKS_ALIRAN_TERATAS);
    PemerataanEksekutif {
        prioritas,
        daerah,
        dampak_agregat: DampakAgregat {
            penurunan_inflasi_kab_pp: h
                .dampak
                .per_kabupaten
                .iter()
                .map(|d| PenurunanKab {
                    kode: d.kode.clone(),
                    pp: d.penurunan_inflasi_pp,
                })
                .collect(),
            penurunan_inflasi_provinsi_pp: h.dampak.provinsi_pp,
            andil_nasional_bps: h.dampak.nasional_bps,
            asumsi: h.asumsi.clone(),
        },
        pemerataan_ringkas: PemerataanRingkas {
            aliran_teratas,
            total_volume_ton: h.ringkasan.total_volume_ton,
            total_biaya_rp: h.ringkasan.total_biaya_rp,
            periode: Some(h.periode.format("%Y-%m-%d").to_string()),
            neraca_tersedia: h.neraca_tersedia,
        },
    }
}

// ── DTOs (exact Go JSON parity) ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KomoditasRow {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub satuan: String,
    pub kategori: String,
    pub harga_acuan: i32,
    pub status: String,
    pub versi: i32,
    pub pilot: bool,
    pub shelf_life_hari: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KabupatenRow {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub provinsi_kode: String,
    pub jenis: String,
    pub ibukota: String,
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasarRow {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub kabupaten_kode: String,
    pub kecamatan_kode: Option<String>,
    pub kecamatan_nama: Option<String>,
    pub lat: f64,
    pub lng: f64,
    pub radius_meter: i32,
    pub aktif: bool,
    pub versi: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiklusAktifResponse {
    pub siklus: String,
    pub sejak: String,
    pub otomatis: bool,
    /// Reason according to the newest evaluation.
    pub alasan: Option<Value>,
    pub dinilai_pada: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AturanSiklusRow {
    pub id: String,
    pub kode: String,
    pub siklus: String,
    pub indikator: String,
    pub jenis_ews: Option<String>,
    pub severity_min: Option<String>,
    pub jumlah_min: Option<i32>,
    pub ambang: Option<f64>,
    pub prioritas: i32,
    pub pulih_jam: i32,
    pub aktif: bool,
    pub keterangan: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KpiTargetRow {
    pub nilai: f64,
    pub ambang_waspada: Option<f64>,
    pub baseline: Option<f64>,
    pub periode_mulai: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KpiNilaiRow {
    pub periode: String,
    pub nilai: f64,
    pub versi: i32,
    pub dihitung_pada: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KpiIndikatorRow {
    pub kode: String,
    pub kelompok: String,
    pub nama: String,
    pub deskripsi: String,
    pub rumus: String,
    pub satuan: String,
    pub arah_baik: String,
    pub frekuensi: String,
    pub otomatis: bool,
    pub target: Option<KpiTargetRow>,
    pub nilai: Option<KpiNilaiRow>,
    pub tren: Vec<KpiNilaiRow>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EksekutifResponse {
    pub demo: bool,
    pub inflasi: Option<InflasiBlock>,
    pub neraca: Option<NeracaBlock>,
    pub fiskal: Option<FiskalBlock>,
    pub ews: BTreeMap<String, i32>,
    pub intervensi: BTreeMap<String, IntervensiHitung>,
    pub siklus_dominan: String,
    /// Most urgent regency × commodity packages of the equalisation plan.
    #[serde(default)]
    pub prioritas: Vec<PrioritasEksekutif>,
    /// All 23 regencies with inflation, balance, causes and spatial category.
    #[serde(default)]
    pub daerah: Vec<DaerahEksekutif>,
    #[serde(default)]
    pub dampak_agregat: DampakAgregat,
    #[serde(default)]
    pub pemerataan_ringkas: PemerataanRingkas,
    /// Published figures shown while `neraca` or `fiskal` is empty; never official balances.
    #[serde(default)]
    pub perkiraan: PerkiraanEksekutif,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrioritasEksekutif {
    pub prioritas: u32,
    pub kabupaten_kode: String,
    pub kabupaten_nama: String,
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub tekanan_inflasi_pct: f64,
    pub status_neraca: StatusNeraca,
    pub penyebab_utama: String,
    pub aksi_rekomendasi: String,
    /// Estimated drop of the regency's monthly inflation, percentage points.
    pub target_penurunan_inflasi_pct: f64,
    /// Rupiah, sum of the priced steps.
    pub estimasi_biaya_intervensi: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaerahEksekutif {
    pub kabupaten_kode: String,
    pub kabupaten_nama: String,
    pub lat: f64,
    pub lng: f64,
    pub inflasi_mtm_pct: f64,
    pub inflasi_yoy_pct: Option<f64>,
    /// Contribution to the province's monthly inflation (population share), percentage points.
    pub andil_provinsi_pct: f64,
    pub status_neraca: StatusNeraca,
    pub surplus_defisit_ton: f64,
    /// Commodity names.
    pub komoditas_pemicu: Vec<String>,
    pub penyebab_ringkas: Vec<String>,
    pub skor_risiko: u8,
    pub kategori_spasial: KategoriSpasial,
    pub metode: MetodeInflasi,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PenurunanKab {
    pub kode: String,
    pub pp: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DampakAgregat {
    pub penurunan_inflasi_kab_pp: Vec<PenurunanKab>,
    pub penurunan_inflasi_provinsi_pp: f64,
    pub andil_nasional_bps: f64,
    pub asumsi: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PemerataanRingkas {
    pub aliran_teratas: Vec<Aliran>,
    pub total_volume_ton: f64,
    pub total_biaya_rp: i64,
    /// Period of the supply balance behind the plan.
    pub periode: Option<String>,
    /// False when no supply balance is loaded; `status_neraca` is then unknown.
    #[serde(default)]
    pub neraca_tersedia: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InflasiBlock {
    pub periode: String,
    pub sumber: String,
    /// The annual or calendar-year rate was computed from the BPS index, ahead of the BPS table.
    #[serde(default)]
    pub turunan: bool,
    pub diimpor_pada: DateTime<Utc>,
    pub ihk: f64,
    pub yoy: f64,
    pub mtm: f64,
    pub ytd: f64,
    pub sasaran: SasaranBlock,
    pub seri: Vec<TitikSeriItem>,
    pub penyumbang: Vec<PenyumbangItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SasaranBlock {
    pub tahun: i32,
    pub bawah: f64,
    pub atas: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitikSeriItem {
    pub periode: String,
    pub yoy: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PenyumbangItem {
    pub kode: String,
    pub nama: String,
    pub andil: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeracaBlock {
    pub periode: String,
    pub sumber: String,
    pub items: Vec<NeracaItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeracaItem {
    pub komoditas_kode: String,
    pub nama: String,
    pub produksi_ton: f64,
    pub konsumsi_ton: f64,
    pub stok_ton: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiskalBlock {
    pub sumber: String,
    pub per_tanggal: String,
    pub pagu: i64,
    pub realisasi: i64,
    pub skor: i32,
    pub status: String,
    pub instrumen: Vec<InstrumenItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumenItem {
    pub nama: String,
    pub pagu: i64,
    pub realisasi: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntervensiHitung {
    pub aktif: i32,
    pub selesai: i32,
}
