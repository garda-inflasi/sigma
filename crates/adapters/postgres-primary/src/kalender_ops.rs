//! Kalender Aceh in PostgreSQL: events, regulations, disaster phases, copying a year and import.
//!
//! Rows are built as JSON in SQL because their shape is the HTTP contract of `/v1/kalender/*`. The rules are in the
//! `kalender` context. Every change locks its row, checks `versi`, and writes `audit_log` in the same transaction;
//! a change of approved content also raises `kalender_versi`, which every ML cycle records.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate, TimeDelta, Utc};
use kalender::alur::{Aksi, periksa_aksi, periksa_pemutus, periksa_siap_setuju};
use kalender::fase::{mulai_perpanjangan, periksa_fase, periksa_tutup};
use kalender::impor::Rujukan as RujukanImpor;
use kalender::regulasi::IsianRegulasi;
use kalender::salin::{HasilSalin, salin};
use kalender::{BENCANA, Galat, Isian, MIN_KEJADIAN, RincianBencana};
use kernel::{KernelError, Principal};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::PgOps0510;

const ENTITAS: &str = "kalender_peristiwa";
const ENTITAS_REGULASI: &str = "kalender_regulasi";
pub const AKSI_IMPOR_KALENDER: &str = "IMPOR_KALENDER";
/// Days before and after an event whose prices are shown.
const JENDELA_DAMPAK: i32 = 14;

type Tx<'a> = Transaction<'a, Postgres>;

fn map_db(ctx: &'static str) -> impl Fn(sqlx::Error) -> Galat {
    move |e| {
        let kendala = e
            .as_database_error()
            .and_then(|d| d.constraint())
            .unwrap_or_default();
        match kendala {
            "uq_kalender_peristiwa_revisi" => {
                return Galat::Status("Peristiwa ini sudah punya revisi yang belum diputuskan.".into());
            }
            "uq_kalender_peristiwa_disetujui"
            | "uq_kalender_peristiwa_usulan"
            | "kalender_peristiwa_kode_key" => {
                return Galat::Duplikat(
                    "Sudah ada peristiwa dengan seri, tanggal mulai, dan cakupan yang sama.".into(),
                );
            }
            "uq_kalender_regulasi" => {
                return Galat::Duplikat("Regulasi dengan jenis, nomor, dan tahun ini sudah ada.".into());
            }
            "ex_kalender_fase_tumpang_tindih" => {
                return Galat::FaseTumpangTindih(
                    "Fase bertumpuk dengan fase lain di kabupaten yang sama. Tutup fase lama lebih dulu."
                        .into(),
                );
            }
            k if k.contains("kabupaten_kode_fkey") => return tidak_sah("kode kabupaten tidak dikenal"),
            k if k.contains("komoditas_kode_fkey") => return tidak_sah("kode komoditas tidak dikenal"),
            k if k.contains("regulasi_id_fkey") => return tidak_sah("regulasi_id tidak ditemukan"),
            k if k.contains("pengganti_id_fkey") => return tidak_sah("pengganti_id tidak ditemukan"),
            _ => {}
        }
        tracing::error!(context = ctx, error = %e, "postgres query failed");
        Galat::Lain(KernelError::Internal(format!(
            "kesalahan kueri basis data ({ctx})"
        )))
    }
}

fn tidak_sah(pesan: impl Into<String>) -> Galat {
    Galat::Lain(KernelError::Validation(pesan.into()))
}

fn tidak_ada(pesan: &str) -> Galat {
    Galat::Lain(KernelError::NotFound(pesan.into()))
}

/// Today in Aceh (UTC+7).
pub fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(7)).date_naive()
}

/// JSON of one regulation inside another row.
macro_rules! regulasi_json {
    ($a:literal) => {
        concat!(
            "CASE WHEN ",
            $a,
            ".id IS NULL THEN NULL ELSE jsonb_build_object('id', ",
            $a,
            ".id, 'jenis', ",
            $a,
            ".jenis, 'nomor', ",
            $a,
            ".nomor, 'tahun', ",
            $a,
            ".tahun, 'tentang', ",
            $a,
            ".tentang, 'url_sumber', ",
            $a,
            ".url_sumber, 'status', ",
            $a,
            ".status) END"
        )
    };
}

/// `Peristiwa` of the contract for the row `p`.
const PERISTIWA: &str = concat!(
    "SELECT p.tanggal_mulai AS urut, p.kode AS urut_kode, jsonb_build_object(
        'id', p.id, 'kode', p.kode, 'seri_kode', p.seri_kode, 'nama', p.nama, 'deskripsi', p.deskripsi,
        'kategori', p.kategori, 'hari_libur', p.hari_libur, 'tanggal_mulai', p.tanggal_mulai,
        'tanggal_selesai', p.tanggal_selesai, 'tanggal_hijriah', p.tanggal_hijriah, 'kepastian', p.kepastian,
        'diketahui_pada', p.diketahui_pada, 'cakupan', p.cakupan, 'url_sumber', p.url_sumber, 'catatan', p.catatan,
        'status', p.status, 'versi', p.versi, 'asal', p.asal, 'menggantikan_id', p.menggantikan_id)
     || jsonb_build_object(
        'kabupaten', COALESCE((SELECT jsonb_agg(jsonb_build_object('kode', k.kode, 'nama', k.nama) ORDER BY k.kode)
            FROM kalender_peristiwa_wilayah w JOIN kabupaten k ON k.kode = w.kabupaten_kode
           WHERE w.peristiwa_id = p.id), '[]'),
        'komoditas', COALESCE((SELECT jsonb_agg(jsonb_build_object('kode', k.kode, 'nama', k.nama) ORDER BY k.kode)
            FROM kalender_peristiwa_komoditas w JOIN komoditas k ON k.kode = w.komoditas_kode
           WHERE w.peristiwa_id = p.id), '[]'),
        'regulasi', ", regulasi_json!("r"), ",
        'revisi_terbuka_id', (SELECT v.id FROM kalender_peristiwa v
            WHERE v.menggantikan_id = p.id AND v.status IN ('DRAF', 'DIAJUKAN')),
        'diajukan_oleh', CASE WHEN a.id IS NULL THEN NULL ELSE jsonb_build_object('id', a.id, 'nama', a.nama) END,
        'diajukan_pada', p.diajukan_pada,
        'diputuskan_oleh', CASE WHEN d.id IS NULL THEN NULL ELSE jsonb_build_object('id', d.id, 'nama', d.nama) END,
        'diputuskan_pada', p.diputuskan_pada, 'alasan', p.alasan,
        'dibuat_pada', p.dibuat_pada, 'diperbarui_pada', p.diperbarui_pada,
        'bencana', (SELECT jsonb_build_object('jenis', b.jenis, 'keparahan', b.keparahan,
                'dampak_pasokan', b.dampak_pasokan, 'sumber_data', b.sumber_data)
            FROM kalender_bencana b WHERE b.peristiwa_id = p.id)) AS data
       FROM kalender_peristiwa p
       LEFT JOIN kalender_regulasi r ON r.id = p.regulasi_id
       LEFT JOIN pengguna a ON a.id = p.diajukan_oleh
       LEFT JOIN pengguna d ON d.id = p.diputuskan_oleh"
);

const FASE: &str = concat!(
    "SELECT jsonb_build_object('id', f.id, 'bencana_id', f.bencana_id,
        'kabupaten', jsonb_build_object('kode', k.kode, 'nama', k.nama), 'fase', f.fase, 'mulai', f.mulai,
        'selesai', f.selesai, 'diketahui_pada', f.diketahui_pada, 'regulasi', ",
    regulasi_json!("r"),
    ",
        'perpanjangan_dari', f.perpanjangan_dari, 'catatan', f.catatan, 'versi', f.versi) AS data,
        f.bencana_id, f.kabupaten_kode, f.mulai
       FROM kalender_bencana_fase f
       JOIN kabupaten k ON k.kode = f.kabupaten_kode
       LEFT JOIN kalender_regulasi r ON r.id = f.regulasi_id"
);

const REGULASI: &str =
    "SELECT jsonb_build_object('id', r.id, 'jenis', r.jenis, 'nomor', r.nomor, 'tahun', r.tahun,
        'tentang', r.tentang, 'tanggal_penetapan', r.tanggal_penetapan, 'tanggal_berlaku', r.tanggal_berlaku,
        'url_sumber', r.url_sumber, 'status', r.status, 'pengganti_id', r.pengganti_id, 'catatan', r.catatan,
        'versi', r.versi, 'jumlah_peristiwa', (SELECT count(*) FROM kalender_peristiwa p
            WHERE p.regulasi_id = r.id AND p.status <> 'DIARSIPKAN')) AS data
       FROM kalender_regulasi r";

const RINGKAS: &str = "SELECT jsonb_build_object('kode', p.kode, 'seri_kode', p.seri_kode, 'nama', p.nama,
        'kategori', p.kategori, 'tanggal_mulai', p.tanggal_mulai, 'tanggal_selesai', p.tanggal_selesai,
        'kepastian', p.kepastian, 'hari_libur', p.hari_libur) AS data
       FROM kalender_peristiwa p";

/// Conditions of the list and of the export.
#[derive(Debug, Clone, Default)]
pub struct SaringKalender {
    pub dari: Option<NaiveDate>,
    pub sampai: Option<NaiveDate>,
    pub kategori: Vec<String>,
    /// Empty: everything but `DIARSIPKAN`.
    pub status: Vec<String>,
    pub kabupaten: Option<String>,
    pub regulasi_id: Option<Uuid>,
    pub q: Option<String>,
}

const KONDISI: &str = "
  WHERE ($1::date IS NULL OR p.tanggal_selesai IS NULL OR p.tanggal_selesai >= $1)
    AND ($2::date IS NULL OR p.tanggal_mulai <= $2)
    AND (cardinality($3::text[]) = 0 OR p.kategori = ANY ($3))
    AND (CASE WHEN cardinality($4::text[]) = 0 THEN p.status <> 'DIARSIPKAN' ELSE p.status = ANY ($4) END)
    AND ($5::text IS NULL OR p.cakupan = 'PROVINSI' OR EXISTS (SELECT 1 FROM kalender_peristiwa_wilayah w
            WHERE w.peristiwa_id = p.id AND w.kabupaten_kode = $5))
    AND ($6::uuid IS NULL OR p.regulasi_id = $6)
    AND ($7::text IS NULL OR p.nama ILIKE $7 OR p.kode ILIKE $7 OR p.deskripsi ILIKE $7)";

macro_rules! dengan_saring {
    ($kueri:expr, $s:expr) => {
        $kueri
            .bind($s.dari)
            .bind($s.sampai)
            .bind(&$s.kategori)
            .bind(&$s.status)
            .bind(&$s.kabupaten)
            .bind($s.regulasi_id)
            .bind($s.q.as_ref().map(|q| {
                format!(
                    "%{}%",
                    q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
                )
            }))
    };
}

/// New phase for one or more regencies.
#[derive(Debug, Clone)]
pub struct FaseBaru {
    pub kabupaten: Vec<String>,
    pub fase: String,
    pub mulai: NaiveDate,
    pub selesai: Option<NaiveDate>,
    pub diketahui_pada: NaiveDate,
    pub regulasi_id: Option<Uuid>,
    pub catatan: String,
}

/// Closing or completing a phase; `None` keeps the stored value.
#[derive(Debug, Clone, Default)]
pub struct FaseUbah {
    pub versi: i32,
    pub selesai: Option<NaiveDate>,
    pub regulasi_id: Option<Uuid>,
    pub catatan: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Perpanjangan {
    pub selesai: NaiveDate,
    pub diketahui_pada: NaiveDate,
    pub regulasi_id: Option<Uuid>,
    pub catatan: String,
}

/// One import that passed the checks.
#[derive(Debug, Clone, Copy)]
pub struct ImporKalender<'a> {
    pub nama_berkas: &'a str,
    pub isi: &'a [Isian],
    pub sha256: &'a str,
    pub idempotency_key: &'a str,
}

/// The stored row under lock.
struct Baris {
    id: Uuid,
    kode: String,
    status: String,
    versi: i32,
    asal: String,
    menggantikan_id: Option<Uuid>,
    diajukan_oleh: Option<Uuid>,
    isi: Isian,
}

/// Who acts, from the authenticated request.
#[derive(Debug, Clone, Copy)]
pub struct Pelaku<'a> {
    pub id: Uuid,
    pub principal: &'a Principal,
}

#[derive(Debug, Clone)]
pub struct PgKalenderOps {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn kalender(&self) -> PgKalenderOps {
        PgKalenderOps::new(self.pool.clone())
    }
}

async fn catat(
    tx: &mut Tx<'_>,
    siapa: Pelaku<'_>,
    aksi: &str,
    entitas: &str,
    id: Uuid,
    (sebelum, sesudah): (Option<Value>, Option<Value>),
    alasan: Option<&str>,
) -> Result<(), Galat> {
    let event = AuditWriteEvent {
        sebelum,
        sesudah,
        metadata: alasan.map(|a| json!({ "alasan": a })),
        ..AuditWriteEvent::baru(Some(siapa.id), aksi, entitas, id.to_string())
    }
    .with_principal(Some(siapa.principal));
    record_audit_tx(tx, &event).await?;
    Ok(())
}

/// Locks the calendar version before any event row, so two changes never wait for each other's rows.
async fn kunci_versi(tx: &mut Tx<'_>) -> Result<(), Galat> {
    sqlx::query("SELECT versi FROM kalender_versi WHERE id = 1 FOR UPDATE")
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(map_db("kalender_versi_kunci"))
}

/// Raises the calendar version: what the models read has changed.
async fn naikkan_versi(tx: &mut Tx<'_>) -> Result<i64, Galat> {
    sqlx::query_scalar(
        "UPDATE kalender_versi SET versi = versi + 1, diperbarui_pada = now() WHERE id = 1 RETURNING versi",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db("kalender_versi"))
}

async fn kunci_baris(tx: &mut Tx<'_>, id: Uuid) -> Result<Baris, Galat> {
    let ambil = map_db("kalender_kunci");
    let r: PgRow = sqlx::query("SELECT * FROM kalender_peristiwa WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(&ambil)?
        .ok_or_else(|| tidak_ada("Peristiwa tidak ditemukan"))?;
    let kabupaten: Vec<String> = sqlx::query_scalar(
        "SELECT kabupaten_kode::text FROM kalender_peristiwa_wilayah WHERE peristiwa_id = $1 ORDER BY 1",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(&ambil)?;
    let komoditas: Vec<String> = sqlx::query_scalar(
        "SELECT komoditas_kode::text FROM kalender_peristiwa_komoditas WHERE peristiwa_id = $1 ORDER BY 1",
    )
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(&ambil)?;
    let bencana: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT jenis::text, keparahan::text, dampak_pasokan, sumber_data FROM kalender_bencana WHERE peristiwa_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(&ambil)?;
    let baca = || -> Result<Baris, sqlx::Error> {
        Ok(Baris {
            id,
            kode: r.try_get("kode")?,
            status: r.try_get("status")?,
            versi: r.try_get("versi")?,
            asal: r.try_get("asal")?,
            menggantikan_id: r.try_get("menggantikan_id")?,
            diajukan_oleh: r.try_get("diajukan_oleh")?,
            isi: Isian {
                seri_kode: r.try_get("seri_kode")?,
                nama: r.try_get("nama")?,
                deskripsi: r.try_get("deskripsi")?,
                kategori: r.try_get("kategori")?,
                hari_libur: r.try_get("hari_libur")?,
                tanggal_mulai: r.try_get("tanggal_mulai")?,
                tanggal_selesai: r.try_get("tanggal_selesai")?,
                tanggal_hijriah: r.try_get("tanggal_hijriah")?,
                kepastian: r.try_get("kepastian")?,
                diketahui_pada: r.try_get("diketahui_pada")?,
                cakupan: r.try_get("cakupan")?,
                kabupaten,
                komoditas,
                regulasi_id: r.try_get("regulasi_id")?,
                url_sumber: r.try_get("url_sumber")?,
                catatan: r.try_get("catatan")?,
                bencana: bencana.map(|(jenis, keparahan, dampak_pasokan, sumber_data)| RincianBencana {
                    jenis,
                    keparahan,
                    dampak_pasokan,
                    sumber_data,
                }),
            },
        })
    };
    baca().map_err(&ambil)
}

/// An approved row has at most one open revision.
async fn tanpa_revisi_terbuka(tx: &mut Tx<'_>, id: Uuid) -> Result<(), Galat> {
    let ada: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM kalender_peristiwa WHERE menggantikan_id = $1 AND status IN ('DRAF', 'DIAJUKAN'))",
    )
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db("kalender_revisi_terbuka"))?;
    if ada {
        return Err(Galat::Status(
            "Peristiwa ini masih punya revisi terbuka. Selesaikan atau hapus revisinya dulu.".into(),
        ));
    }
    Ok(())
}

fn cek_versi(ada: i32, dikirim: i32) -> Result<(), Galat> {
    if ada == dikirim {
        Ok(())
    } else {
        Err(Galat::VersiBasi)
    }
}

/// First free code: `SERI-2027`, then `SERI-2027-0206`, then numbered. A revision keeps the base and counts `-R2`….
async fn kode_baru(tx: &mut Tx<'_>, isi: &Isian, revisi_dari: Option<&str>) -> Result<String, Galat> {
    let (dasar, awalan) = match revisi_dari {
        Some(k) => {
            let dasar = k
                .rsplit_once("-R")
                .filter(|(_, n)| n.parse::<u32>().is_ok())
                .map_or(k, |(d, _)| d);
            (dasar.to_string(), "-R")
        }
        None => (format!("{}-{}", isi.seri_kode, isi.tanggal_mulai.year()), "-"),
    };
    let ada: Vec<String> =
        sqlx::query_scalar("SELECT kode::text FROM kalender_peristiwa WHERE starts_with(kode, $1)")
            .bind(&dasar)
            .fetch_all(&mut **tx)
            .await
            .map_err(map_db("kalender_kode"))?;
    let ada: BTreeSet<String> = ada.into_iter().collect();
    let hari = format!("{dasar}-{}", isi.tanggal_mulai.format("%m%d"));
    let awal = if revisi_dari.is_some() {
        vec![]
    } else {
        vec![dasar.clone(), hari.clone()]
    };
    let dasar_nomor = if revisi_dari.is_some() { dasar } else { hari };
    awal.into_iter()
        .chain((2..10_000).map(|n| format!("{dasar_nomor}{awalan}{n}")))
        .find(|k| !ada.contains(k))
        .ok_or_else(|| Galat::Duplikat("Kode peristiwa habis untuk seri dan tanggal ini.".into()))
}

async fn tulis_relasi(tx: &mut Tx<'_>, id: Uuid, isi: &Isian) -> Result<(), Galat> {
    let salah = map_db("kalender_relasi");
    sqlx::query(
        "DELETE FROM kalender_peristiwa_wilayah WHERE peristiwa_id = $1 AND NOT kabupaten_kode = ANY ($2)",
    )
    .bind(id)
    .bind(&isi.kabupaten)
    .execute(&mut **tx)
    .await
    .map_err(&salah)?;
    // One statement: the scope key is computed from the complete set.
    sqlx::query(
        "INSERT INTO kalender_peristiwa_wilayah (peristiwa_id, kabupaten_kode) SELECT $1, unnest($2::text[])
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(&isi.kabupaten)
    .execute(&mut **tx)
    .await
    .map_err(&salah)?;
    sqlx::query("DELETE FROM kalender_peristiwa_komoditas WHERE peristiwa_id = $1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(&salah)?;
    sqlx::query("INSERT INTO kalender_peristiwa_komoditas (peristiwa_id, komoditas_kode) SELECT $1, unnest($2::text[])")
        .bind(id)
        .bind(&isi.komoditas)
        .execute(&mut **tx)
        .await
        .map_err(&salah)?;
    match &isi.bencana {
        Some(b) => {
            sqlx::query(
                "INSERT INTO kalender_bencana (peristiwa_id, jenis, keparahan, dampak_pasokan, sumber_data)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (peristiwa_id) DO UPDATE SET jenis = EXCLUDED.jenis, keparahan = EXCLUDED.keparahan,
                    dampak_pasokan = EXCLUDED.dampak_pasokan, sumber_data = EXCLUDED.sumber_data",
            )
            .bind(id)
            .bind(&b.jenis)
            .bind(&b.keparahan)
            .bind(&b.dampak_pasokan)
            .bind(&b.sumber_data)
        }
        None => sqlx::query("DELETE FROM kalender_bencana WHERE peristiwa_id = $1").bind(id),
    }
    .execute(&mut **tx)
    .await
    .map_err(&salah)?;
    Ok(())
}

async fn sisip(
    tx: &mut Tx<'_>,
    siapa: Pelaku<'_>,
    isi: &Isian,
    asal: &str,
    revisi: Option<&Baris>,
) -> Result<Uuid, Galat> {
    let kode = kode_baru(tx, isi, revisi.map(|b| b.kode.as_str())).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO kalender_peristiwa (kode, seri_kode, nama, deskripsi, kategori, hari_libur, tanggal_mulai,
                tanggal_selesai, tanggal_hijriah, kepastian, diketahui_pada, cakupan, regulasi_id, url_sumber, catatan,
                asal, menggantikan_id, dibuat_oleh)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18) RETURNING id",
    )
    .bind(&kode)
    .bind(&isi.seri_kode)
    .bind(&isi.nama)
    .bind(&isi.deskripsi)
    .bind(&isi.kategori)
    .bind(isi.hari_libur)
    .bind(isi.tanggal_mulai)
    .bind(isi.tanggal_selesai)
    .bind(&isi.tanggal_hijriah)
    .bind(&isi.kepastian)
    .bind(isi.diketahui_pada)
    .bind(&isi.cakupan)
    .bind(isi.regulasi_id)
    .bind(&isi.url_sumber)
    .bind(&isi.catatan)
    .bind(asal)
    .bind(revisi.map(|b| b.id))
    .bind(siapa.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db("kalender_sisip"))?;
    tulis_relasi(tx, id, isi).await?;
    let (aksi, sebelum) = match revisi {
        Some(b) => ("REVISI", Some(json!(b.isi))),
        None => ("BUAT", None),
    };
    catat(tx, siapa, aksi, ENTITAS, id, (sebelum, Some(json!(isi))), None).await?;
    Ok(id)
}

impl PgKalenderOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn mulai(&self) -> Result<Tx<'static>, Galat> {
        self.pool.begin().await.map_err(map_db("kalender_begin"))
    }

    /// Commits and reads the row back as the contract shows it.
    async fn selesai(&self, tx: Tx<'_>, id: Uuid) -> Result<Value, Galat> {
        tx.commit().await.map_err(map_db("kalender_commit"))?;
        self.satu(id)
            .await?
            .ok_or_else(|| tidak_ada("Peristiwa tidak ditemukan"))
    }

    // ── Reading ─────────────────────────────────────────────────────────────

    pub async fn daftar(
        &self,
        s: &SaringKalender,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), Galat> {
        let hitung = format!("SELECT count(*) FROM kalender_peristiwa p {KONDISI}");
        let baris = format!(
            "SELECT data FROM ({PERISTIWA} {KONDISI} ORDER BY p.tanggal_mulai, p.kode LIMIT $8 OFFSET $9) t
              ORDER BY urut, urut_kode"
        );
        let (total, data) = tokio::try_join!(
            dengan_saring!(sqlx::query_scalar(&hitung), s).fetch_one(&self.pool),
            dengan_saring!(sqlx::query_scalar(&baris), s)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.pool),
        )
        .map_err(map_db("kalender_daftar"))?;
        Ok((data, total))
    }

    pub async fn satu(&self, id: Uuid) -> Result<Option<Value>, Galat> {
        sqlx::query_scalar(&format!("SELECT data FROM ({PERISTIWA} WHERE p.id = $1) t"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db("kalender_satu"))
    }

    async fn fase_dari(&self, bencana: &[Uuid]) -> Result<Vec<Value>, Galat> {
        sqlx::query_scalar(&format!(
            "SELECT data FROM ({FASE} WHERE f.bencana_id = ANY ($1)) t ORDER BY kabupaten_kode, mulai"
        ))
        .bind(bencana)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_fase"))
    }

    async fn gangguan_dari(&self, bencana: &[Uuid]) -> Result<Vec<(Uuid, Value)>, Galat> {
        sqlx::query_as(
            "SELECT bencana_id, jsonb_build_object('id', id::text, 'kode', kode, 'judul', judul, 'jenis', jenis,
                    'tingkat', tingkat, 'kabupaten_kode', kabupaten_kode, 'aktif', aktif, 'mulai', mulai,
                    'perkiraan_selesai', perkiraan_selesai)
               FROM gangguan_jalan WHERE bencana_id = ANY ($1) ORDER BY mulai DESC",
        )
        .bind(bencana)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_gangguan"))
    }

    pub async fn detail(&self, id: Uuid) -> Result<Option<Value>, Galat> {
        let Some(Value::Object(mut data)) = self.satu(id).await? else {
            return Ok(None);
        };
        let lama = data
            .get("menggantikan_id")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<Uuid>().ok());
        // A revision has no phases of its own until it is approved: show those of the row it replaces.
        let pemilik: Vec<Uuid> = std::iter::once(id).chain(lama).collect();
        let sebelumnya = async {
            match lama {
                Some(l) => self.satu(l).await,
                None => Ok(None),
            }
        };
        let siklus = async {
            sqlx::query_scalar::<_, Value>(
                "SELECT jsonb_build_object('jumlah', count(*), 'terakhir',
                        (array_agg(jsonb_build_object('cycle_id', c.cycle_id, 'pada', c.cycle_timestamp)
                                   ORDER BY c.cycle_timestamp DESC))[1])
                   FROM kalender_peristiwa p JOIN ml_training_cycles c
                     ON c.kalender_versi >= p.berlaku_versi
                    AND (p.berakhir_versi IS NULL OR c.kalender_versi < p.berakhir_versi)
                    AND c.status IN ('BERHASIL', 'SEBAGIAN') AND NOT c.is_synthetic
                  WHERE p.id = $1",
            )
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db("kalender_siklus"))
        };
        let (sebelumnya, fase, gangguan, siklus) = tokio::try_join!(
            sebelumnya,
            self.fase_dari(&pemilik),
            self.gangguan_dari(&pemilik),
            siklus
        )?;
        data.insert("sebelumnya".into(), sebelumnya.unwrap_or(Value::Null));
        data.insert("fase".into(), Value::Array(fase));
        data.insert(
            "gangguan_jalan".into(),
            gangguan.into_iter().map(|(_, g)| g).collect(),
        );
        data.insert("siklus_ml".into(), siklus);
        Ok(Some(Value::Object(data)))
    }

    /// Audit entries of the row and of the rows it replaced, newest first.
    pub async fn riwayat(&self, id: Uuid) -> Result<Option<Vec<Value>>, Galat> {
        let rantai: Vec<String> = sqlx::query_scalar(
            "WITH RECURSIVE r AS (
                 SELECT id, menggantikan_id FROM kalender_peristiwa WHERE id = $1
                 UNION SELECT p.id, p.menggantikan_id FROM kalender_peristiwa p JOIN r ON p.id = r.menggantikan_id)
             SELECT id::text FROM r",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_rantai"))?;
        if rantai.is_empty() {
            return Ok(None);
        }
        sqlx::query_scalar(
            "SELECT jsonb_build_object('waktu', waktu, 'aksi', aksi, 'aktor_nama', aktor_nama,
                    'aktor_peran', aktor_peran, 'sebelum', sebelum, 'sesudah', sesudah,
                    'alasan', metadata->>'alasan')
               FROM audit_log WHERE entitas = $1 AND entitas_id = ANY ($2) ORDER BY id DESC LIMIT 200",
        )
        .bind(ENTITAS)
        .bind(&rantai)
        .fetch_all(&self.pool)
        .await
        .map(Some)
        .map_err(map_db("kalender_riwayat"))
    }

    pub async fn bencana(&self) -> Result<Vec<Value>, Galat> {
        let baris: Vec<(Uuid, Value)> = sqlx::query_as(&format!(
            "SELECT (data->>'id')::uuid, data FROM ({PERISTIWA} WHERE p.kategori = $1 AND p.status <> 'DIARSIPKAN') t
              ORDER BY urut DESC, urut_kode"
        ))
        .bind(BENCANA)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_bencana"))?;
        let id: Vec<Uuid> = baris.iter().map(|b| b.0).collect();
        let (fase, gangguan) = tokio::try_join!(self.fase_dari(&id), self.gangguan_dari(&id))?;
        Ok(baris
            .into_iter()
            .map(|(id, mut b)| {
                let punya: Vec<&Value> = fase
                    .iter()
                    .filter(|f| f["bencana_id"].as_str() == Some(&id.to_string()))
                    .collect();
                b["fase"] = json!(punya);
                b["gangguan_jalan"] = gangguan
                    .iter()
                    .filter(|(g, _)| *g == id)
                    .map(|(_, v)| v.clone())
                    .collect();
                b
            })
            .collect())
    }

    // ── Changing an event ───────────────────────────────────────────────────

    pub async fn buat(&self, isi: &Isian, siapa: Pelaku<'_>) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let id = sisip(&mut tx, siapa, isi, "MANUAL", None).await?;
        self.selesai(tx, id).await
    }

    /// Changes a draft (a refused row becomes a draft again), or opens a revision of an approved row.
    pub async fn ubah(
        &self,
        id: Uuid,
        versi: i32,
        badan: &Map<String, Value>,
        siapa: Pelaku<'_>,
    ) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let lama = kunci_baris(&mut tx, id).await?;
        cek_versi(lama.versi, versi)?;
        periksa_aksi(Aksi::Ubah, &lama.status)?;
        let isi = Isian::baca(badan, Some(&lama.isi), hari_ini_wib()).map_err(KernelError::from)?;
        if lama.isi.kategori == BENCANA && isi.kategori != BENCANA {
            return Err(tidak_sah(
                "kategori bencana tidak dapat diganti; arsipkan lalu buat peristiwa baru",
            ));
        }
        if isi == lama.isi {
            return Err(tidak_sah("tidak ada perubahan yang dikirim"));
        }
        if lama.status == "DISETUJUI" {
            tanpa_revisi_terbuka(&mut tx, id).await?;
            let baru = sisip(&mut tx, siapa, &isi, "MANUAL", Some(&lama)).await?;
            return self.selesai(tx, baru).await;
        }
        sqlx::query(
            "UPDATE kalender_peristiwa SET seri_kode = $2, nama = $3, deskripsi = $4, kategori = $5, hari_libur = $6,
                    tanggal_mulai = $7, tanggal_selesai = $8, tanggal_hijriah = $9, kepastian = $10,
                    diketahui_pada = $11, cakupan = $12, regulasi_id = $13, url_sumber = $14, catatan = $15,
                    status = 'DRAF', diajukan_oleh = NULL, diajukan_pada = NULL, diputuskan_oleh = NULL,
                    diputuskan_pada = NULL, alasan = NULL, versi = versi + 1, diperbarui_pada = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(&isi.seri_kode)
        .bind(&isi.nama)
        .bind(&isi.deskripsi)
        .bind(&isi.kategori)
        .bind(isi.hari_libur)
        .bind(isi.tanggal_mulai)
        .bind(isi.tanggal_selesai)
        .bind(&isi.tanggal_hijriah)
        .bind(&isi.kepastian)
        .bind(isi.diketahui_pada)
        .bind(&isi.cakupan)
        .bind(isi.regulasi_id)
        .bind(&isi.url_sumber)
        .bind(&isi.catatan)
        .execute(&mut *tx)
        .await
        .map_err(map_db("kalender_ubah"))?;
        tulis_relasi(&mut tx, id, &isi).await?;
        catat(
            &mut tx,
            siapa,
            "UBAH",
            ENTITAS,
            id,
            (Some(json!(lama.isi)), Some(json!(isi))),
            None,
        )
        .await?;
        self.selesai(tx, id).await
    }

    pub async fn ajukan(&self, id: Uuid, versi: i32, siapa: Pelaku<'_>) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let b = kunci_baris(&mut tx, id).await?;
        cek_versi(b.versi, versi)?;
        periksa_aksi(Aksi::Ajukan, &b.status)?;
        periksa_siap_setuju(&b.isi)?;
        sqlx::query(
            "UPDATE kalender_peristiwa SET status = 'DIAJUKAN', diajukan_oleh = $2, diajukan_pada = now(),
                    versi = versi + 1, diperbarui_pada = now() WHERE id = $1",
        )
        .bind(id)
        .bind(siapa.id)
        .execute(&mut *tx)
        .await
        .map_err(map_db("kalender_ajukan"))?;
        let (s, d) = (json!({ "status": b.status }), json!({ "status": "DIAJUKAN" }));
        catat(&mut tx, siapa, "AJUKAN", ENTITAS, id, (Some(s), Some(d)), None).await?;
        self.selesai(tx, id).await
    }

    /// Approves or refuses a proposal. Approval puts the row in the calendar the models read and archives the row
    /// it replaces, whose phases and road disruptions move along.
    pub async fn putuskan(
        &self,
        id: Uuid,
        versi: i32,
        setuju: bool,
        alasan: Option<&str>,
        siapa: Pelaku<'_>,
    ) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        kunci_versi(&mut tx).await?;
        let b = kunci_baris(&mut tx, id).await?;
        cek_versi(b.versi, versi)?;
        periksa_aksi(if setuju { Aksi::Setujui } else { Aksi::Tolak }, &b.status)?;
        periksa_pemutus(b.diajukan_oleh, siapa.id)?;
        let mut sebelum = json!({ "status": b.status });
        let mut versi_kalender = None;
        if setuju {
            versi_kalender = Some(naikkan_versi(&mut tx).await?);
            periksa_siap_setuju(&b.isi)?;
            if let Some(lama) = b.menggantikan_id {
                let lama = kunci_baris(&mut tx, lama).await?;
                sebelum = json!(lama.isi);
                self.gantikan(&mut tx, &lama, id, versi_kalender).await?;
            }
        }
        let status = if setuju { "DISETUJUI" } else { "DITOLAK" };
        sqlx::query(
            "UPDATE kalender_peristiwa SET status = $2, diputuskan_oleh = $3, diputuskan_pada = now(), alasan = $4,
                    berlaku_versi = $5, versi = versi + 1, diperbarui_pada = now() WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(siapa.id)
        .bind(alasan)
        .bind(versi_kalender)
        .execute(&mut *tx)
        .await
        .map_err(map_db("kalender_putuskan"))?;
        let sesudah = if setuju {
            json!(b.isi)
        } else {
            json!({ "status": status })
        };
        let aksi = if setuju { "SETUJUI" } else { "TOLAK" };
        catat(
            &mut tx,
            siapa,
            aksi,
            ENTITAS,
            id,
            (Some(sebelum), Some(sesudah)),
            alasan,
        )
        .await?;
        self.selesai(tx, id).await
    }

    async fn gantikan(
        &self,
        tx: &mut Tx<'_>,
        lama: &Baris,
        baru: Uuid,
        versi: Option<i64>,
    ) -> Result<(), Galat> {
        let salah = map_db("kalender_gantikan");
        if lama.status == "DISETUJUI" {
            sqlx::query(
                "UPDATE kalender_peristiwa SET status = 'DIARSIPKAN', berakhir_versi = $2, versi = versi + 1,
                        diperbarui_pada = now() WHERE id = $1",
            )
            .bind(lama.id)
            .bind(versi)
            .execute(&mut **tx)
            .await
            .map_err(&salah)?;
        }
        for sql in [
            "UPDATE kalender_bencana_fase SET bencana_id = $2 WHERE bencana_id = $1",
            "UPDATE gangguan_jalan SET bencana_id = $2 WHERE bencana_id = $1",
        ] {
            sqlx::query(sql)
                .bind(lama.id)
                .bind(baru)
                .execute(&mut **tx)
                .await
                .map_err(&salah)?;
        }
        Ok(())
    }

    /// Deletes a draft that never counted; archives a row that was approved or came from the reference data (the
    /// reference seed would otherwise bring it back).
    pub async fn hapus(
        &self,
        id: Uuid,
        versi: i32,
        alasan: Option<&str>,
        siapa: Pelaku<'_>,
    ) -> Result<&'static str, Galat> {
        let mut tx = self.mulai().await?;
        kunci_versi(&mut tx).await?;
        let b = kunci_baris(&mut tx, id).await?;
        cek_versi(b.versi, versi)?;
        periksa_aksi(Aksi::Hapus, &b.status)?;
        tanpa_revisi_terbuka(&mut tx, id).await?;
        let disetujui = b.status == "DISETUJUI";
        if !disetujui && b.asal != "REFERENSI" {
            sqlx::query("DELETE FROM kalender_peristiwa WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(map_db("kalender_hapus"))?;
            catat(
                &mut tx,
                siapa,
                "HAPUS",
                ENTITAS,
                id,
                (Some(json!(b.isi)), None),
                alasan,
            )
            .await?;
            tx.commit().await.map_err(map_db("kalender_hapus_commit"))?;
            return Ok("DIHAPUS");
        }
        let alasan = alasan.ok_or_else(|| tidak_sah("alasan wajib diisi untuk mengarsipkan"))?;
        let versi_kalender = if disetujui {
            Some(naikkan_versi(&mut tx).await?)
        } else {
            None
        };
        sqlx::query(
            "UPDATE kalender_peristiwa SET status = 'DIARSIPKAN', alasan = $2, versi = versi + 1,
                    berakhir_versi = CASE WHEN berlaku_versi IS NULL THEN NULL ELSE $3 END, diperbarui_pada = now()
              WHERE id = $1",
        )
        .bind(id)
        .bind(alasan)
        .bind(versi_kalender)
        .execute(&mut *tx)
        .await
        .map_err(map_db("kalender_arsip"))?;
        let sesudah = json!({ "status": "DIARSIPKAN" });
        catat(
            &mut tx,
            siapa,
            "ARSIPKAN",
            ENTITAS,
            id,
            (Some(json!(b.isi)), Some(sesudah)),
            Some(alasan),
        )
        .await?;
        tx.commit().await.map_err(map_db("kalender_arsip_commit"))?;
        Ok("DIARSIPKAN")
    }

    // ── Phases of a disaster ────────────────────────────────────────────────

    /// The disaster under lock, when its phases may change. Raises the calendar version when the models read it.
    async fn bencana_terkunci(&self, tx: &mut Tx<'_>, id: Uuid) -> Result<Baris, Galat> {
        kunci_versi(tx).await?;
        let b = kunci_baris(tx, id).await?;
        if b.isi.kategori != BENCANA {
            return Err(tidak_sah("fase hanya berlaku untuk peristiwa kategori BENCANA"));
        }
        if b.menggantikan_id.is_some() && b.status != "DISETUJUI" {
            return Err(Galat::Status(
                "Ubah fase pada bencana yang berlaku, bukan pada revisinya.".into(),
            ));
        }
        if !["DRAF", "DITOLAK", "DISETUJUI"].contains(&b.status.as_str()) {
            return Err(Galat::Status(format!(
                "Fase tidak dapat diubah saat bencana berstatus {}.",
                b.status
            )));
        }
        if b.status == "DISETUJUI" {
            naikkan_versi(tx).await?;
        }
        Ok(b)
    }

    async fn sisip_fase(
        &self,
        tx: &mut Tx<'_>,
        siapa: Pelaku<'_>,
        bencana: &Baris,
        f: &FaseBaru,
        dari: Option<Uuid>,
    ) -> Result<Vec<Uuid>, Galat> {
        periksa_fase(
            &f.fase,
            f.mulai,
            f.selesai,
            f.diketahui_pada,
            bencana.isi.tanggal_mulai,
            hari_ini_wib(),
        )?;
        if bencana.isi.cakupan == "KABUPATEN"
            && let Some(k) = f.kabupaten.iter().find(|k| !bencana.isi.kabupaten.contains(k))
        {
            return Err(tidak_sah(format!(
                "kabupaten {k} tidak termasuk wilayah bencana ini"
            )));
        }
        let id: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO kalender_bencana_fase (bencana_id, kabupaten_kode, fase, mulai, selesai, diketahui_pada,
                    regulasi_id, catatan, perpanjangan_dari, dibuat_oleh)
             SELECT $1, k, $3, $4, $5, $6, $7, $8, $9, $10 FROM unnest($2::text[]) AS k RETURNING id",
        )
        .bind(bencana.id)
        .bind(&f.kabupaten)
        .bind(&f.fase)
        .bind(f.mulai)
        .bind(f.selesai)
        .bind(f.diketahui_pada)
        .bind(f.regulasi_id)
        .bind(&f.catatan)
        .bind(dari)
        .bind(siapa.id)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db("kalender_fase_sisip"))?;
        let sesudah = json!({ "fase": f.fase, "kabupaten": f.kabupaten, "mulai": f.mulai, "selesai": f.selesai,
            "diketahui_pada": f.diketahui_pada, "regulasi_id": f.regulasi_id, "perpanjangan_dari": dari });
        let aksi = if dari.is_some() {
            "PERPANJANG_FASE"
        } else {
            "TAMBAH_FASE"
        };
        catat(tx, siapa, aksi, ENTITAS, bencana.id, (None, Some(sesudah)), None).await?;
        Ok(id)
    }

    async fn fase_selesai(&self, tx: Tx<'_>, id: &[Uuid]) -> Result<Vec<Value>, Galat> {
        tx.commit().await.map_err(map_db("kalender_fase_commit"))?;
        sqlx::query_scalar(&format!(
            "SELECT data FROM ({FASE} WHERE f.id = ANY ($1)) t ORDER BY kabupaten_kode"
        ))
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_fase_baca"))
    }

    pub async fn tambah_fase(
        &self,
        bencana: Uuid,
        f: &FaseBaru,
        siapa: Pelaku<'_>,
    ) -> Result<Vec<Value>, Galat> {
        let mut tx = self.mulai().await?;
        let b = self.bencana_terkunci(&mut tx, bencana).await?;
        let id = self.sisip_fase(&mut tx, siapa, &b, f, None).await?;
        self.fase_selesai(tx, &id).await
    }

    /// The phase with its disaster, both under lock.
    async fn fase_terkunci(&self, tx: &mut Tx<'_>, id: Uuid) -> Result<(Baris, FaseBaru, i32), Galat> {
        let salah = map_db("kalender_fase_kunci");
        let bencana: Uuid = sqlx::query_scalar("SELECT bencana_id FROM kalender_bencana_fase WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(&salah)?
            .ok_or_else(|| tidak_ada("Fase tidak ditemukan"))?;
        let b = self.bencana_terkunci(tx, bencana).await?;
        let r = sqlx::query("SELECT * FROM kalender_bencana_fase WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(&salah)?;
        let baca = || -> Result<(FaseBaru, i32), sqlx::Error> {
            Ok((
                FaseBaru {
                    kabupaten: vec![r.try_get("kabupaten_kode")?],
                    fase: r.try_get("fase")?,
                    mulai: r.try_get("mulai")?,
                    selesai: r.try_get("selesai")?,
                    diketahui_pada: r.try_get("diketahui_pada")?,
                    regulasi_id: r.try_get("regulasi_id")?,
                    catatan: r.try_get("catatan")?,
                },
                r.try_get("versi")?,
            ))
        };
        let (f, versi) = baca().map_err(&salah)?;
        Ok((b, f, versi))
    }

    pub async fn ubah_fase(&self, id: Uuid, u: &FaseUbah, siapa: Pelaku<'_>) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let (b, f, versi) = self.fase_terkunci(&mut tx, id).await?;
        cek_versi(versi, u.versi)?;
        if let Some(s) = u.selesai {
            periksa_tutup(f.mulai, f.selesai, s)?;
        }
        sqlx::query(
            "UPDATE kalender_bencana_fase SET selesai = COALESCE($2, selesai), regulasi_id = COALESCE($3, regulasi_id),
                    catatan = COALESCE($4, catatan), versi = versi + 1, diperbarui_pada = now() WHERE id = $1",
        )
        .bind(id)
        .bind(u.selesai)
        .bind(u.regulasi_id)
        .bind(&u.catatan)
        .execute(&mut *tx)
        .await
        .map_err(map_db("kalender_fase_ubah"))?;
        let kunci = json!({ "fase": f.fase, "kabupaten": f.kabupaten, "mulai": f.mulai });
        let gabung = |selesai: Option<NaiveDate>, reg: Option<Uuid>, catatan: &str| {
            let mut v = kunci.clone();
            v["selesai"] = json!(selesai);
            v["regulasi_id"] = json!(reg);
            v["catatan"] = json!(catatan);
            v
        };
        let sebelum = gabung(f.selesai, f.regulasi_id, &f.catatan);
        let sesudah = gabung(
            u.selesai.or(f.selesai),
            u.regulasi_id.or(f.regulasi_id),
            u.catatan.as_deref().unwrap_or(&f.catatan),
        );
        catat(
            &mut tx,
            siapa,
            "UBAH_FASE",
            ENTITAS,
            b.id,
            (Some(sebelum), Some(sesudah)),
            None,
        )
        .await?;
        let mut data = self.fase_selesai(tx, &[id]).await?;
        data.pop().ok_or_else(|| tidak_ada("Fase tidak ditemukan"))
    }

    /// Extends a phase with a new row, so what was known before the extension stays readable.
    pub async fn perpanjang_fase(
        &self,
        id: Uuid,
        p: &Perpanjangan,
        siapa: Pelaku<'_>,
    ) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let (b, lama, _) = self.fase_terkunci(&mut tx, id).await?;
        let baru = FaseBaru {
            mulai: mulai_perpanjangan(lama.selesai, p.selesai)?,
            selesai: Some(p.selesai),
            diketahui_pada: p.diketahui_pada,
            regulasi_id: p.regulasi_id,
            catatan: p.catatan.clone(),
            ..lama
        };
        let id = self.sisip_fase(&mut tx, siapa, &b, &baru, Some(id)).await?;
        let mut data = self.fase_selesai(tx, &id).await?;
        data.pop().ok_or_else(|| tidak_ada("Fase tidak ditemukan"))
    }

    /// Removes a phase of a disaster that never counted; an approved one is closed instead.
    pub async fn hapus_fase(&self, id: Uuid, versi: i32, siapa: Pelaku<'_>) -> Result<(), Galat> {
        let mut tx = self.mulai().await?;
        let (b, f, ada) = self.fase_terkunci(&mut tx, id).await?;
        cek_versi(ada, versi)?;
        if b.status == "DISETUJUI" {
            return Err(Galat::Status(
                "Fase bencana yang sudah disetujui ditutup, bukan dihapus.".into(),
            ));
        }
        sqlx::query("DELETE FROM kalender_bencana_fase WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_db("kalender_fase_hapus"))?;
        let sebelum =
            json!({ "fase": f.fase, "kabupaten": f.kabupaten, "mulai": f.mulai, "selesai": f.selesai });
        catat(
            &mut tx,
            siapa,
            "HAPUS_FASE",
            ENTITAS,
            b.id,
            (Some(sebelum), None),
            None,
        )
        .await?;
        tx.commit().await.map_err(map_db("kalender_fase_hapus_commit"))
    }

    // ── Regulations ─────────────────────────────────────────────────────────

    pub async fn regulasi(
        &self,
        q: Option<&str>,
        jenis: Option<&str>,
        tahun: Option<i32>,
    ) -> Result<Vec<Value>, Galat> {
        sqlx::query_scalar(&format!(
            "{REGULASI} WHERE ($1::text IS NULL OR strpos(lower(r.nomor || ' ' || r.tentang), lower($1)) > 0)
                AND ($2::text IS NULL OR r.jenis = $2) AND ($3::int IS NULL OR r.tahun = $3)
              ORDER BY r.tahun DESC, r.jenis, r.nomor LIMIT 500"
        ))
        .bind(q)
        .bind(jenis)
        .bind(tahun)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_regulasi"))
    }

    async fn satu_regulasi(&self, tx: &mut Tx<'_>, id: Uuid) -> Result<Value, Galat> {
        sqlx::query_scalar(&format!("{REGULASI} WHERE r.id = $1 FOR UPDATE OF r"))
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db("kalender_regulasi_satu"))?
            .ok_or_else(|| tidak_ada("Regulasi tidak ditemukan"))
    }

    /// Creates a regulation, or replaces the content of `ganti` = (id, version the caller saw).
    pub async fn simpan_regulasi(
        &self,
        isi: &IsianRegulasi,
        ganti: Option<(Uuid, i32)>,
        siapa: Pelaku<'_>,
    ) -> Result<Value, Galat> {
        let mut tx = self.mulai().await?;
        let sebelum = match ganti {
            Some((id, versi)) => {
                let lama = self.satu_regulasi(&mut tx, id).await?;
                if lama["versi"].as_i64() != Some(i64::from(versi)) {
                    return Err(Galat::VersiBasi);
                }
                if isi.pengganti_id == Some(id) {
                    return Err(tidak_sah("regulasi tidak dapat menggantikan dirinya sendiri"));
                }
                Some(lama)
            }
            None => None,
        };
        let sql = if ganti.is_some() {
            "UPDATE kalender_regulasi SET jenis = $1, nomor = $2, tahun = $3, tentang = $4, tanggal_penetapan = $5,
                    tanggal_berlaku = $6, url_sumber = $7, status = $8, pengganti_id = $9, catatan = $10,
                    dibuat_oleh = COALESCE(dibuat_oleh, $11), versi = versi + 1, diperbarui_pada = now()
              WHERE id = $12 RETURNING id"
        } else {
            "INSERT INTO kalender_regulasi (jenis, nomor, tahun, tentang, tanggal_penetapan, tanggal_berlaku,
                    url_sumber, status, pengganti_id, catatan, dibuat_oleh, id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, COALESCE($12, gen_random_uuid())) RETURNING id"
        };
        let id: Uuid = sqlx::query_scalar(sql)
            .bind(&isi.jenis)
            .bind(&isi.nomor)
            .bind(i16::try_from(isi.tahun).unwrap_or_default())
            .bind(&isi.tentang)
            .bind(isi.tanggal_penetapan)
            .bind(isi.tanggal_berlaku)
            .bind(&isi.url_sumber)
            .bind(&isi.status)
            .bind(isi.pengganti_id)
            .bind(&isi.catatan)
            .bind(siapa.id)
            .bind(ganti.map(|g| g.0))
            .fetch_one(&mut *tx)
            .await
            .map_err(map_db("kalender_regulasi_simpan"))?;
        let baru = self.satu_regulasi(&mut tx, id).await?;
        let aksi = if ganti.is_some() { "UBAH" } else { "BUAT" };
        catat(
            &mut tx,
            siapa,
            aksi,
            ENTITAS_REGULASI,
            id,
            (sebelum, Some(baru.clone())),
            None,
        )
        .await?;
        tx.commit().await.map_err(map_db("kalender_regulasi_commit"))?;
        Ok(baru)
    }

    pub async fn hapus_regulasi(&self, id: Uuid, siapa: Pelaku<'_>) -> Result<(), Galat> {
        let mut tx = self.mulai().await?;
        let lama = self.satu_regulasi(&mut tx, id).await?;
        let dirujuk: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM kalender_peristiwa WHERE regulasi_id = $1)
                  + (SELECT count(*) FROM kalender_bencana_fase WHERE regulasi_id = $1)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_db("kalender_regulasi_dirujuk"))?;
        if dirujuk > 0 {
            return Err(Galat::Dirujuk(format!(
                "Regulasi masih menjadi dasar {dirujuk} peristiwa atau fase. Tandai DICABUT bila sudah tidak berlaku."
            )));
        }
        sqlx::query("DELETE FROM kalender_regulasi WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(map_db("kalender_regulasi_hapus"))?;
        catat(
            &mut tx,
            siapa,
            "HAPUS",
            ENTITAS_REGULASI,
            id,
            (Some(lama), None),
            None,
        )
        .await?;
        tx.commit()
            .await
            .map_err(map_db("kalender_regulasi_hapus_commit"))
    }

    // ── Copying a year and import ───────────────────────────────────────────

    /// Drafts of the approved events of `dari` for the next year; what already exists there is skipped.
    pub async fn salin_tahun(&self, dari: i32, pratinjau: bool, siapa: Pelaku<'_>) -> Result<Value, Galat> {
        let ke = dari + 1;
        let mut tx = self.mulai().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('kalender-salin-tahun', 0))")
            .execute(&mut *tx)
            .await
            .map_err(map_db("kalender_salin_kunci"))?;
        let sumber: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, kode::text FROM kalender_peristiwa
              WHERE status = 'DISETUJUI' AND EXTRACT(YEAR FROM tanggal_mulai) = $1 ORDER BY tanggal_mulai, kode",
        )
        .bind(dari)
        .fetch_all(&mut *tx)
        .await
        .map_err(map_db("kalender_salin_sumber"))?;
        let ada: Vec<(String, NaiveDate)> = sqlx::query_as(
            "SELECT seri_kode::text, tanggal_mulai FROM kalender_peristiwa
              WHERE status IN ('DRAF', 'DIAJUKAN', 'DISETUJUI')
                AND tanggal_mulai BETWEEN make_date($1, 1, 1) - 30 AND make_date($1, 12, 31) + 30",
        )
        .bind(ke)
        .fetch_all(&mut *tx)
        .await
        .map_err(map_db("kalender_salin_ada"))?;
        let mut ada: BTreeMap<String, Vec<NaiveDate>> =
            ada.into_iter().fold(BTreeMap::new(), |mut m, (s, d)| {
                m.entry(s).or_default().push(d);
                m
            });
        let hari_ini = hari_ini_wib();
        let (mut dibuat, mut dilewati) = (Vec::new(), Vec::new());
        for (id, kode) in sumber {
            let b = kunci_baris(&mut tx, id).await?;
            let mut lewati = |alasan: &str| {
                dilewati.push(json!({ "kode": kode, "nama": b.isi.nama, "alasan": alasan }));
            };
            let baru = match salin(&b.isi, ke, hari_ini) {
                HasilSalin::Buat(v) => v,
                HasilSalin::Lewati(alasan) => {
                    lewati(alasan);
                    continue;
                }
            };
            for isi in baru {
                // An estimate a few days off an existing row is the same occasion.
                let tanggal = ada.entry(isi.seri_kode.clone()).or_default();
                if tanggal
                    .iter()
                    .any(|d| (*d - isi.tanggal_mulai).num_days().abs() <= 20)
                {
                    lewati("sudah ada di tahun tujuan");
                    continue;
                }
                tanggal.push(isi.tanggal_mulai);
                let id = sisip(&mut tx, siapa, &isi, "SALIN_TAHUN", None).await?;
                dibuat.push(id);
            }
        }
        let ringkas = self.ringkas(&mut tx, &dibuat).await?;
        if pratinjau {
            tx.rollback().await.map_err(map_db("kalender_salin_batal"))?;
        } else {
            tx.commit().await.map_err(map_db("kalender_salin_commit"))?;
        }
        Ok(json!({ "tahun": ke, "pratinjau": pratinjau, "dibuat": ringkas, "dilewati": dilewati }))
    }

    async fn ringkas(&self, tx: &mut Tx<'_>, id: &[Uuid]) -> Result<Vec<Value>, Galat> {
        sqlx::query_scalar(&format!(
            "{RINGKAS} WHERE p.id = ANY ($1) ORDER BY p.tanggal_mulai, p.kode"
        ))
        .bind(id)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db("kalender_ringkas"))
    }

    /// Codes an import row may name.
    pub async fn rujukan_impor(&self) -> Result<RujukanImpor, Galat> {
        let salah = map_db("kalender_impor_rujukan");
        let (regulasi, kabupaten, komoditas) = tokio::try_join!(
            sqlx::query_as::<_, (String, String, i32, Uuid)>(
                "SELECT jenis::text, nomor::text, tahun::int, id FROM kalender_regulasi"
            )
            .fetch_all(&self.pool),
            sqlx::query_scalar::<_, String>("SELECT kode::text FROM kabupaten WHERE kode LIKE '11__'")
                .fetch_all(&self.pool),
            sqlx::query_scalar::<_, String>("SELECT kode::text FROM komoditas").fetch_all(&self.pool),
        )
        .map_err(&salah)?;
        Ok(RujukanImpor {
            regulasi: regulasi
                .into_iter()
                .map(|(j, n, t, id)| ((j, n, i64::from(t)), id))
                .collect(),
            kabupaten: kabupaten.into_iter().collect(),
            komoditas: komoditas.into_iter().collect(),
        })
    }

    /// Positions of rows that already exist as an open proposal or an approved event.
    pub async fn sudah_ada(&self, isi: &[Isian]) -> Result<Vec<usize>, Galat> {
        let kunci: Vec<String> = isi
            .iter()
            .map(|i| {
                if i.cakupan == "PROVINSI" {
                    i.cakupan.clone()
                } else {
                    i.kabupaten.join(",")
                }
            })
            .collect();
        let urutan: Vec<i64> = sqlx::query_scalar(
            "SELECT DISTINCT x.n FROM unnest($1::text[], $2::date[], $3::text[]) WITH ORDINALITY AS x(s, d, k, n)
               JOIN kalender_peristiwa p ON p.seri_kode = x.s AND p.tanggal_mulai = x.d AND p.cakupan_kunci = x.k
                AND p.status IN ('DRAF', 'DIAJUKAN', 'DISETUJUI') ORDER BY 1",
        )
        .bind(isi.iter().map(|i| i.seri_kode.clone()).collect::<Vec<_>>())
        .bind(isi.iter().map(|i| i.tanggal_mulai).collect::<Vec<_>>())
        .bind(&kunci)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_impor_ada"))?;
        Ok(urutan
            .into_iter()
            .filter_map(|n| usize::try_from(n - 1).ok())
            .collect())
    }

    /// Writes the rows as drafts, all or none. The same `Idempotency-Key` within 24 hours writes once; returns the
    /// number of drafts.
    pub async fn impor(&self, minta: ImporKalender<'_>, siapa: Pelaku<'_>) -> Result<i64, Galat> {
        let kunci = security::sha256_hex(format!("{}:{}", siapa.id, minta.idempotency_key).as_bytes());
        let mut tx = self.mulai().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("kalender-impor:{kunci}"))
            .execute(&mut *tx)
            .await
            .map_err(map_db("kalender_impor_kunci"))?;
        let lama: Option<(Option<String>, Option<i64>)> = sqlx::query_as(
            "SELECT metadata->>'sha256', (metadata->>'ditambah')::bigint FROM audit_log
              WHERE aksi = $1 AND waktu > now() - interval '24 hours' AND aktor_id = $2
                AND metadata->>'kunci_idempoten' = $3 ORDER BY id DESC LIMIT 1",
        )
        .bind(AKSI_IMPOR_KALENDER)
        .bind(siapa.id)
        .bind(&kunci)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_db("kalender_impor_ulang"))?;
        if let Some((sha, ditambah)) = lama {
            if sha.as_deref() == Some(minta.sha256) {
                return Ok(ditambah.unwrap_or_default());
            }
            return Err(Galat::Lain(KernelError::Conflict(
                "Idempotency-Key ini sudah dipakai untuk impor lain; ulangi dengan kunci baru".into(),
            )));
        }
        for isi in minta.isi {
            sisip(&mut tx, siapa, isi, "IMPOR", None).await?;
        }
        let ditambah = i64::try_from(minta.isi.len()).unwrap_or(i64::MAX);
        let mut event = AuditWriteEvent::baru(Some(siapa.id), AKSI_IMPOR_KALENDER, ENTITAS, "impor");
        event.metadata = Some(json!({ "nama_berkas": minta.nama_berkas, "ditambah": ditambah,
            "sha256": minta.sha256, "kunci_idempoten": kunci }));
        record_audit_tx(&mut tx, &event.with_principal(Some(siapa.principal))).await?;
        tx.commit().await.map_err(map_db("kalender_impor_commit"))?;
        Ok(ditambah)
    }

    // ── Completeness and effect on the models ───────────────────────────────

    pub async fn kelengkapan(&self, tahun: i32) -> Result<Value, Galat> {
        let kueri = |syarat: &str| {
            format!(
                "{RINGKAS} WHERE p.tanggal_mulai BETWEEN make_date($1, 1, 1) AND make_date($1, 12, 31) AND {syarat}
                  ORDER BY p.tanggal_mulai, p.kode"
            )
        };
        let sql = [
            kueri("p.status = 'DISETUJUI'"),
            kueri("p.status IN ('DRAF', 'DIAJUKAN')"),
            kueri(
                "p.status IN ('DRAF', 'DIAJUKAN') AND p.regulasi_id IS NULL
                 AND p.kategori IN ('LIBUR_NASIONAL', 'CUTI_BERSAMA', 'LIBUR_DAERAH')",
            ),
        ];
        let ambil = |i: usize| {
            sqlx::query_scalar::<_, Value>(&sql[i])
                .bind(tahun)
                .fetch_all(&self.pool)
        };
        let (disetujui, belum, tanpa_dasar) =
            tokio::try_join!(ambil(0), ambil(1), ambil(2)).map_err(map_db("kalender_kelengkapan"))?;
        let kategori = |k: &str| disetujui.iter().filter(|p| p["kategori"] == k).count();
        let belum_ada =
            kalender::kelengkapan::belum_ada(disetujui.iter().filter_map(|p| p["seri_kode"].as_str()));
        let perkiraan: Vec<&Value> = disetujui
            .iter()
            .filter(|p| p["kepastian"] == "PERKIRAAN")
            .collect();
        // Traditions follow the moon and stay an estimate; only official days off make a year incomplete.
        let libur_belum_pasti = perkiraan.iter().any(|p| p["hari_libur"] == true);
        let kurang = !belum_ada.is_empty() || !belum.is_empty() || libur_belum_pasti;
        Ok(json!({
            "tahun": tahun,
            "perlu_perhatian": kurang && kalender::kelengkapan::sudah_waktunya(tahun, hari_ini_wib()),
            "belum_ada": belum_ada.iter().map(|(k, n)| json!({ "seri_kode": k, "nama": n })).collect::<Vec<_>>(),
            "perkiraan": perkiraan,
            "tanpa_dasar_hukum": tanpa_dasar,
            "belum_disetujui": belum,
            "jumlah": { "disetujui": disetujui.len(), "libur_nasional": kategori("LIBUR_NASIONAL"),
                        "cuti_bersama": kategori("CUTI_BERSAMA") },
        }))
    }

    /// Calendar of the last cycle, its accuracy on event days, and past price movement around one series.
    pub async fn dampak(&self, seri: Option<&str>, komoditas: Option<&str>) -> Result<Value, Galat> {
        let salah = map_db("kalender_dampak");
        let (versi, siklus, daftar) = tokio::try_join!(
            sqlx::query_scalar::<_, i64>("SELECT versi FROM kalender_versi WHERE id = 1").fetch_one(&self.pool),
            sqlx::query_scalar::<_, Value>(
                "SELECT jsonb_build_object('cycle_id', cycle_id, 'pada', cycle_timestamp,
                        'kalender_versi', kalender_versi, 'kalender_hash', kalender_hash,
                        'rinci', model_metrics->'kalender')
                   FROM ml_training_cycles
                  WHERE status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic AND run_origin = 'live'
                  ORDER BY cycle_timestamp DESC LIMIT 1"
            )
            .fetch_optional(&self.pool),
            sqlx::query_as::<_, (String, String, i64)>(
                "SELECT p.seri_kode::text, (array_agg(p.nama::text ORDER BY p.tanggal_mulai DESC))[1], count(*)
                   FROM kalender_peristiwa p
                  WHERE p.status = 'DISETUJUI' AND p.tanggal_mulai <= (now() AT TIME ZONE 'Asia/Jakarta')::date
                    AND p.tanggal_mulai - 14 >= (SELECT min(tanggal) FROM harga_eksternal WHERE tipe = 'KONSUMEN')
                  GROUP BY 1 ORDER BY 3 DESC, 1"
            )
            .fetch_all(&self.pool),
        )
        .map_err(&salah)?;
        let dipilih = seri.map(str::to_string).or_else(|| {
            daftar
                .iter()
                .find(|s| s.0 == "MEUGANG_RAMADAN")
                .or(daftar.first())
                .map(|s| s.0.clone())
        });
        let pergerakan = match dipilih {
            Some(s) => self.pergerakan(&s, komoditas).await?,
            None => Vec::new(),
        };
        let rinci = siklus.as_ref().map(|s| s["rinci"].clone()).unwrap_or_default();
        Ok(json!({
            "versi": versi,
            "siklus_terakhir": siklus.map(|s| json!({
                "cycle_id": s["cycle_id"], "pada": s["pada"], "kalender_versi": s["kalender_versi"],
                "kalender_hash": s["kalender_hash"], "sumber": rinci["sumber"], "peringatan": rinci["peringatan"],
                "komponen": rinci["komponen"],
            })),
            "akurasi": rinci["akurasi"],
            "seri": daftar.iter().map(|(k, n, j)| json!({ "seri_kode": k, "nama": n, "jumlah_kejadian": j }))
                .collect::<Vec<_>>(),
            "pergerakan": pergerakan,
        }))
    }

    /// Mean change against the price about 14 days before, per day around the event. Each regency and source is
    /// compared with itself, so a source that starts later does not look like a price change.
    async fn pergerakan(&self, seri: &str, komoditas: Option<&str>) -> Result<Vec<Value>, Galat> {
        let baris: Vec<(String, String, i64, i32, f64)> = sqlx::query_as(
            "WITH e AS (
                 SELECT id, tanggal_mulai AS d, cakupan FROM kalender_peristiwa
                  WHERE status = 'DISETUJUI' AND seri_kode = $1 AND tanggal_mulai <= (now() AT TIME ZONE 'Asia/Jakarta')::date),
             h AS (
                 SELECT e.id, h.komoditas_kode, h.kabupaten_kode, h.sumber_id, (h.tanggal - e.d) AS hari, h.harga
                   FROM e JOIN harga_eksternal h ON h.tanggal BETWEEN e.d - ($3 + 4) AND e.d + $3
                  WHERE h.tipe = 'KONSUMEN' AND h.harga > 0 AND ($2::text IS NULL OR h.komoditas_kode = $2)
                    AND (e.cakupan = 'PROVINSI' OR EXISTS (SELECT 1 FROM kalender_peristiwa_wilayah w
                          WHERE w.peristiwa_id = e.id AND w.kabupaten_kode = h.kabupaten_kode))),
             dasar AS (
                 SELECT DISTINCT ON (id, komoditas_kode, kabupaten_kode, sumber_id)
                        id, komoditas_kode, kabupaten_kode, sumber_id, harga
                   FROM h WHERE hari <= -$3 ORDER BY id, komoditas_kode, kabupaten_kode, sumber_id, hari DESC),
             per AS (
                 SELECT h.id, h.komoditas_kode, h.hari, avg(h.harga / b.harga - 1) * 100 AS pct
                   FROM h JOIN dasar b USING (id, komoditas_kode, kabupaten_kode, sumber_id)
                  WHERE h.hari >= -$3 GROUP BY 1, 2, 3),
             n AS (SELECT komoditas_kode, count(DISTINCT id) AS n FROM per WHERE hari >= 0 GROUP BY 1)
             SELECT per.komoditas_kode::text, k.nama::text, n.n, per.hari, avg(per.pct)::float8
               FROM per JOIN n USING (komoditas_kode) JOIN komoditas k ON k.kode = per.komoditas_kode
              GROUP BY 1, 2, 3, 4 ORDER BY 2, 1, 4",
        )
        .bind(seri)
        .bind(komoditas)
        .bind(JENDELA_DAMPAK)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db("kalender_pergerakan"))?;
        let mut hasil: Vec<Value> = Vec::new();
        for (kode, nama, n, hari, pct) in baris {
            let titik = json!({ "hari": hari, "perubahan_pct": (pct * 100.0).round() / 100.0 });
            match hasil.last_mut().filter(|v| v["komoditas_kode"] == kode.as_str()) {
                Some(v) => {
                    if let Some(t) = v["titik"].as_array_mut() {
                        t.push(titik);
                    }
                }
                None => hasil.push(
                    json!({ "seri_kode": seri, "komoditas_kode": kode, "komoditas_nama": nama,
                    "jumlah_kejadian": n, "cukup": n >= MIN_KEJADIAN, "titik": [titik] }),
                ),
            }
        }
        Ok(hasil)
    }
}
