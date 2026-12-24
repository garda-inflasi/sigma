//! "Impor data resmi": official figures uploaded by an operator (checked in `ingestion::impor_resmi`) written to
//! `inflasi_bulanan`, `andil_inflasi`, `neraca_pangan`, `neraca_wilayah`, and `ruang_fiskal`.
//!
//! A write is one transaction: an upsert on the natural key of the table (a `DEMO` row with the same key is
//! overwritten) and one `audit_log` entry. The entry also keeps a hash of the `Idempotency-Key`, so the same request
//! sent twice writes once and gets the first answer back.

use chrono::{DateTime, NaiveDate, Utc};
use ingestion::impor_resmi::{DataImpor, Jenis, Master, PROVINSI, RuangFiskal};
use kernel::{KernelError, Principal};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Row};

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::PgOps0510;

/// `audit_log.aksi` of an import.
pub const AKSI_IMPOR: &str = "IMPOR_DATA";
/// How long an `Idempotency-Key` is remembered.
const UMUR_KUNCI_JAM: i32 = 24;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// One write request after its rows passed the checks.
#[derive(Debug, Clone, Copy)]
pub struct PermintaanImpor<'a> {
    pub jenis: Jenis,
    pub sumber: &'a str,
    pub nama_berkas: &'a str,
    pub data: &'a DataImpor,
    /// SHA-256 (hex) of the request body.
    pub sha256: &'a str,
    pub idempotency_key: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HasilImpor {
    pub jenis: &'static str,
    pub jumlah_baris: i64,
    pub ditambah: i64,
    pub diperbarui: i64,
    /// True when the same `Idempotency-Key` was already written: nothing changed this time.
    #[serde(skip)]
    pub diulang: bool,
}

/// Rows of one kind in the database, for the import page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RingkasanImpor {
    pub jenis: &'static str,
    /// Rows not from `DEMO`.
    pub jumlah_baris: i64,
    pub jumlah_demo: i64,
    /// Latest month (for `ruang-fiskal`: latest `per_tanggal`) among the rows not from `DEMO`.
    pub periode_terbaru: Option<NaiveDate>,
    /// Latest `diimpor_pada` among the rows not from `DEMO`; `neraca_wilayah` does not record it.
    pub diimpor_terakhir: Option<DateTime<Utc>>,
    /// Sources of the rows not from `DEMO`.
    pub sumber: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PgImporDataOps {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn impor_data(&self) -> PgImporDataOps {
        PgImporDataOps::new(self.pool.clone())
    }
}

impl PgImporDataOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Regencies of Aceh and commodities a row may name.
    pub async fn master(&self) -> Result<Master, KernelError> {
        let kabupaten: Vec<String> =
            sqlx::query_scalar("SELECT kode::text FROM kabupaten WHERE kode LIKE $1 || '__'")
                .bind(PROVINSI)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| map_db("impor_master_kabupaten", e))?;
        let komoditas: Vec<String> = sqlx::query_scalar("SELECT kode::text FROM komoditas")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("impor_master_komoditas", e))?;
        Ok(Master {
            kabupaten: kabupaten.into_iter().collect(),
            komoditas: komoditas.into_iter().collect(),
        })
    }

    /// Rows of `data` whose natural key is already in the table (`DEMO` rows included): an import updates them.
    pub async fn sudah_ada(&self, data: &DataImpor) -> Result<i64, KernelError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| map_db("impor_sudah_ada_conn", e))?;
        sudah_ada(&mut conn, data).await
    }

    /// Indexes of rows whose `kode` already belongs to another row (another year, instrument, or date).
    pub async fn kode_terpakai(&self, baris: &[RuangFiskal]) -> Result<Vec<usize>, KernelError> {
        let kode: Vec<Option<String>> = baris.iter().map(|b| b.kode.clone()).collect();
        if kode.iter().all(Option::is_none) {
            return Ok(Vec::new());
        }
        let tahun: Vec<i32> = baris.iter().map(|b| b.tahun).collect();
        let instrumen: Vec<String> = baris.iter().map(|b| b.instrumen.clone()).collect();
        let per_tanggal: Vec<NaiveDate> = baris.iter().map(|b| b.per_tanggal).collect();
        let urutan: Vec<i64> = sqlx::query_scalar(
            "SELECT x.urutan - 1
               FROM unnest($1::text[], $2::int[], $3::text[], $4::date[]) WITH ORDINALITY
                    AS x(kode, tahun, instrumen, per_tanggal, urutan)
               JOIN ruang_fiskal r ON r.kode = x.kode
              WHERE (r.tahun, r.instrumen, r.per_tanggal) IS DISTINCT FROM (x.tahun, x.instrumen, x.per_tanggal)
              ORDER BY 1",
        )
        .bind(&kode)
        .bind(&tahun)
        .bind(&instrumen)
        .bind(&per_tanggal)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("impor_kode_terpakai", e))?;
        Ok(urutan
            .into_iter()
            .filter_map(|i| usize::try_from(i).ok())
            .collect())
    }

    /// Writes valid rows in one transaction with their audit entry. A repeated `Idempotency-Key` (same user, within
    /// 24 hours) returns the first result when the body is the same and a conflict when it is not.
    pub async fn simpan(
        &self,
        minta: PermintaanImpor<'_>,
        principal: &Principal,
    ) -> Result<HasilImpor, KernelError> {
        let aktor = uuid::Uuid::parse_str(&principal.user_id).ok();
        let kunci =
            security::sha256_hex(format!("{}:{}", principal.user_id, minta.idempotency_key).as_bytes());
        let mut tx = self.pool.begin().await.map_err(|e| map_db("impor_begin", e))?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("impor-data:{kunci}"))
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("impor_kunci", e))?;
        let lama: Option<Value> = sqlx::query_scalar(
            "SELECT metadata FROM audit_log
              WHERE aksi = $1 AND waktu > NOW() - make_interval(hours => $2)
                AND aktor_id IS NOT DISTINCT FROM $3 AND metadata->>'kunci_idempoten' = $4
              ORDER BY waktu DESC LIMIT 1",
        )
        .bind(AKSI_IMPOR)
        .bind(UMUR_KUNCI_JAM)
        .bind(aktor)
        .bind(&kunci)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("impor_ulang", e))?;
        if let Some(lama) = lama {
            let sama = lama.get("sha256").and_then(Value::as_str) == Some(minta.sha256)
                && lama.get("jenis").and_then(Value::as_str) == Some(minta.jenis.segmen());
            if !sama {
                return Err(KernelError::Conflict(
                    "Idempotency-Key ini sudah dipakai untuk impor lain; ulangi dengan kunci baru".into(),
                ));
            }
            let angka = |k: &str| lama.get(k).and_then(Value::as_i64).unwrap_or(0);
            return Ok(HasilImpor {
                jenis: minta.jenis.segmen(),
                jumlah_baris: angka("jumlah_baris"),
                ditambah: angka("ditambah"),
                diperbarui: angka("diperbarui"),
                diulang: true,
            });
        }

        let (ditambah, jumlah) = upsert(&mut tx, minta.sumber, minta.data).await?;
        let hasil = HasilImpor {
            jenis: minta.jenis.segmen(),
            jumlah_baris: jumlah,
            ditambah,
            diperbarui: jumlah - ditambah,
            diulang: false,
        };
        let mut event = AuditWriteEvent::baru(aktor, AKSI_IMPOR, minta.jenis.tabel(), minta.jenis.segmen())
            .with_principal(Some(principal));
        let rincian = json!({
            "jenis": minta.jenis.segmen(),
            "tabel": minta.jenis.tabel(),
            "sumber": minta.sumber,
            "nama_berkas": minta.nama_berkas,
            "jumlah_baris": hasil.jumlah_baris,
            "ditambah": hasil.ditambah,
            "diperbarui": hasil.diperbarui,
            "sha256": minta.sha256,
            "kunci_idempoten": kunci,
        });
        event.metadata = Some(match event.metadata.take() {
            Some(Value::Object(mut m)) => {
                if let Value::Object(r) = rincian {
                    m.extend(r);
                }
                Value::Object(m)
            }
            _ => rincian,
        });
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("impor_commit", e))?;
        Ok(hasil)
    }

    /// One entry per kind, in the order of [`Jenis::SEMUA`].
    pub async fn ringkasan(&self) -> Result<Vec<RingkasanImpor>, KernelError> {
        let mut hasil = Vec::with_capacity(Jenis::SEMUA.len());
        for jenis in Jenis::SEMUA {
            let (tabel, periode, diimpor) = match jenis {
                Jenis::Inflasi => ("inflasi_bulanan", "periode", "diimpor_pada"),
                Jenis::Andil => ("andil_inflasi", "periode", "diimpor_pada"),
                Jenis::NeracaPangan => ("neraca_pangan", "periode", "diimpor_pada"),
                Jenis::NeracaWilayah => ("neraca_wilayah", "periode", "NULL::timestamptz"),
                Jenis::RuangFiskal => ("ruang_fiskal", "per_tanggal", "diimpor_pada"),
            };
            // Table and column names come from the match above, never from a request.
            let sql = format!(
                "SELECT count(*) FILTER (WHERE sumber <> 'DEMO') AS resmi,
                        count(*) FILTER (WHERE sumber = 'DEMO') AS demo,
                        max({periode}) FILTER (WHERE sumber <> 'DEMO') AS periode_terbaru,
                        max({diimpor}) FILTER (WHERE sumber <> 'DEMO') AS diimpor_terakhir,
                        COALESCE(array_agg(DISTINCT sumber::text ORDER BY sumber::text)
                                 FILTER (WHERE sumber <> 'DEMO'), '{{}}') AS sumber
                   FROM {tabel}"
            );
            let r = sqlx::query(&sql)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| map_db("impor_ringkasan", e))?;
            hasil.push(RingkasanImpor {
                jenis: jenis.segmen(),
                jumlah_baris: r
                    .try_get("resmi")
                    .map_err(|e| map_db("impor_ringkasan_baca", e))?,
                jumlah_demo: r.try_get("demo").map_err(|e| map_db("impor_ringkasan_baca", e))?,
                periode_terbaru: r
                    .try_get("periode_terbaru")
                    .map_err(|e| map_db("impor_ringkasan_baca", e))?,
                diimpor_terakhir: r
                    .try_get("diimpor_terakhir")
                    .map_err(|e| map_db("impor_ringkasan_baca", e))?,
                sumber: r
                    .try_get("sumber")
                    .map_err(|e| map_db("impor_ringkasan_baca", e))?,
            });
        }
        Ok(hasil)
    }
}

async fn sudah_ada(conn: &mut PgConnection, data: &DataImpor) -> Result<i64, KernelError> {
    let q = match data {
        DataImpor::Inflasi(v) => sqlx::query_scalar(
            "SELECT count(*) FROM unnest($1::text[], $2::date[]) AS x(w, p)
               JOIN inflasi_bulanan t ON t.wilayah_kode = x.w AND t.periode = x.p",
        )
        .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>()),
        DataImpor::Andil(v) => sqlx::query_scalar(
            "SELECT count(*) FROM unnest($1::text[], $2::date[], $3::text[]) AS x(w, p, k)
               JOIN andil_inflasi t ON t.wilayah_kode = x.w AND t.periode = x.p AND t.komoditas_kode = x.k",
        )
        .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>()),
        DataImpor::NeracaPangan(v) => sqlx::query_scalar(
            "SELECT count(*) FROM unnest($1::text[], $2::date[], $3::text[]) AS x(w, p, k)
               JOIN neraca_pangan t ON t.wilayah_kode = x.w AND t.periode = x.p AND t.komoditas_kode = x.k",
        )
        .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>()),
        DataImpor::NeracaWilayah(v) => sqlx::query_scalar(
            "SELECT count(*) FROM unnest($1::text[], $2::date[], $3::text[]) AS x(w, p, k)
               JOIN neraca_wilayah t ON t.kabupaten_kode = x.w AND t.periode = x.p AND t.komoditas_kode = x.k",
        )
        .bind(v.iter().map(|b| b.kabupaten_kode.clone()).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>()),
        DataImpor::RuangFiskal(v) => sqlx::query_scalar(
            "SELECT count(*) FROM unnest($1::int[], $2::text[], $3::date[]) AS x(th, i, d)
               JOIN ruang_fiskal t ON t.tahun = x.th AND t.instrumen = x.i AND t.per_tanggal = x.d",
        )
        .bind(v.iter().map(|b| b.tahun).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.instrumen.clone()).collect::<Vec<_>>())
        .bind(v.iter().map(|b| b.per_tanggal).collect::<Vec<_>>()),
    };
    q.fetch_one(conn).await.map_err(|e| map_db("impor_sudah_ada", e))
}

/// Upserts the rows; returns (inserted, written). `xmax = 0` marks a row that was inserted, not updated. A `DEMO`
/// row with the same key takes the new figures and source.
async fn upsert(conn: &mut PgConnection, sumber: &str, data: &DataImpor) -> Result<(i64, i64), KernelError> {
    let hasil = match data {
        DataImpor::Inflasi(v) => {
            sqlx::query_as::<_, (i64, i64)>(
                "WITH t AS (
                    INSERT INTO inflasi_bulanan
                           (wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, sumber, diimpor_pada)
                    SELECT x.w, x.p, x.ihk, x.mtm, x.yoy, x.ytd, $7, NOW()
                      FROM unnest($1::text[], $2::date[], $3::float8[], $4::float8[], $5::float8[], $6::float8[])
                           AS x(w, p, ihk, mtm, yoy, ytd)
                    ON CONFLICT (wilayah_kode, periode) DO UPDATE
                       SET ihk = EXCLUDED.ihk, inflasi_mtm = EXCLUDED.inflasi_mtm, inflasi_yoy = EXCLUDED.inflasi_yoy,
                           inflasi_ytd = EXCLUDED.inflasi_ytd, turunan = FALSE, sumber = EXCLUDED.sumber,
                           diimpor_pada = NOW()
                    RETURNING (xmax = 0) AS baru
                 )
                 SELECT count(*) FILTER (WHERE baru), count(*) FROM t",
            )
            .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.ihk).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.inflasi_mtm).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.inflasi_yoy).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.inflasi_ytd).collect::<Vec<_>>())
            .bind(sumber)
            .fetch_one(conn)
            .await
        }
        DataImpor::Andil(v) => {
            sqlx::query_as::<_, (i64, i64)>(
                "WITH t AS (
                    INSERT INTO andil_inflasi (wilayah_kode, periode, komoditas_kode, andil, inflasi_pct, sumber, diimpor_pada)
                    SELECT x.w, x.p, x.k, x.andil, x.pct, $6, NOW()
                      FROM unnest($1::text[], $2::date[], $3::text[], $4::float8[], $5::float8[]) AS x(w, p, k, andil, pct)
                    ON CONFLICT (periode, wilayah_kode, komoditas_kode) DO UPDATE
                       SET andil = EXCLUDED.andil, inflasi_pct = EXCLUDED.inflasi_pct, sumber = EXCLUDED.sumber,
                           diimpor_pada = NOW()
                    RETURNING (xmax = 0) AS baru
                 )
                 SELECT count(*) FILTER (WHERE baru), count(*) FROM t",
            )
            .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.andil).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.inflasi_pct).collect::<Vec<_>>())
            .bind(sumber)
            .fetch_one(conn)
            .await
        }
        DataImpor::NeracaPangan(v) => {
            sqlx::query_as::<_, (i64, i64)>(
                "WITH t AS (
                    INSERT INTO neraca_pangan
                           (wilayah_kode, komoditas_kode, periode, produksi_ton, konsumsi_ton, stok_ton, sumber, diimpor_pada)
                    SELECT x.w, x.k, x.p, x.produksi, x.konsumsi, x.stok, $7, NOW()
                      FROM unnest($1::text[], $2::text[], $3::date[], $4::float8[], $5::float8[], $6::float8[])
                           AS x(w, k, p, produksi, konsumsi, stok)
                    ON CONFLICT (komoditas_kode, wilayah_kode, periode) DO UPDATE
                       SET produksi_ton = EXCLUDED.produksi_ton, konsumsi_ton = EXCLUDED.konsumsi_ton,
                           stok_ton = EXCLUDED.stok_ton, sumber = EXCLUDED.sumber, diimpor_pada = NOW()
                    RETURNING (xmax = 0) AS baru
                 )
                 SELECT count(*) FILTER (WHERE baru), count(*) FROM t",
            )
            .bind(v.iter().map(|b| b.wilayah_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.produksi_ton).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.konsumsi_ton).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.stok_ton).collect::<Vec<_>>())
            .bind(sumber)
            .fetch_one(conn)
            .await
        }
        DataImpor::NeracaWilayah(v) => {
            sqlx::query_as::<_, (i64, i64)>(
                "WITH t AS (
                    INSERT INTO neraca_wilayah (kabupaten_kode, komoditas_kode, periode, surplus_defisit_ton, delta_harga_pct, sumber)
                    SELECT x.w, x.k, x.p, x.surplus, x.delta, $6
                      FROM unnest($1::text[], $2::text[], $3::date[], $4::float8[], $5::float8[]) AS x(w, k, p, surplus, delta)
                    ON CONFLICT (komoditas_kode, kabupaten_kode, periode) DO UPDATE
                       SET surplus_defisit_ton = EXCLUDED.surplus_defisit_ton, delta_harga_pct = EXCLUDED.delta_harga_pct,
                           sumber = EXCLUDED.sumber
                    RETURNING (xmax = 0) AS baru
                 )
                 SELECT count(*) FILTER (WHERE baru), count(*) FROM t",
            )
            .bind(v.iter().map(|b| b.kabupaten_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.komoditas_kode.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.periode).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.surplus_defisit_ton).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.delta_harga_pct).collect::<Vec<_>>())
            .bind(sumber)
            .fetch_one(conn)
            .await
        }
        DataImpor::RuangFiskal(v) => {
            // A `DEMO` row keeps no seeder code once official figures replace it.
            sqlx::query_as::<_, (i64, i64)>(
                "WITH t AS (
                    INSERT INTO ruang_fiskal (tahun, instrumen, pagu, realisasi, per_tanggal, kode, sumber, diimpor_pada)
                    SELECT x.th, x.i, x.pagu, x.realisasi, x.d, x.kode, $7, NOW()
                      FROM unnest($1::int[], $2::text[], $3::int8[], $4::int8[], $5::date[], $6::text[])
                           AS x(th, i, pagu, realisasi, d, kode)
                    ON CONFLICT (tahun, instrumen, per_tanggal) DO UPDATE
                       SET pagu = EXCLUDED.pagu, realisasi = EXCLUDED.realisasi,
                           kode = COALESCE(EXCLUDED.kode,
                                           CASE WHEN ruang_fiskal.sumber = 'DEMO' THEN NULL ELSE ruang_fiskal.kode END),
                           sumber = EXCLUDED.sumber, diimpor_pada = NOW()
                    RETURNING (xmax = 0) AS baru
                 )
                 SELECT count(*) FILTER (WHERE baru), count(*) FROM t",
            )
            .bind(v.iter().map(|b| b.tahun).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.instrumen.clone()).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.pagu).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.realisasi).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.per_tanggal).collect::<Vec<_>>())
            .bind(v.iter().map(|b| b.kode.clone()).collect::<Vec<_>>())
            .bind(sumber)
            .fetch_one(conn)
            .await
        }
    };
    hasil.map_err(|e| match &e {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => KernelError::Conflict(
            "Kode atau kunci baris bentrok dengan data yang baru saja disimpan; validasi ulang".into(),
        ),
        _ => map_db("impor_upsert", e),
    })
}
