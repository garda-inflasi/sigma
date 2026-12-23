//! `/v1/kalender/*`: Kalender Aceh. Holidays, traditions and disasters with their legal basis, decided by two people
//! and read by the ML models. The contract is in `docs/kontrak-dan-rute.md`, the rules in the `kalender` context.

use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use chrono::{Datelike, NaiveDate};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{
    LimitedJson, MAX_JSON_DEPTH, ProblemCode, RoutePolicy, RouteTable, map_kernel_error, validate_json_depth,
};
use kalender::impor::{MAKS_BARIS, periksa};
use kalender::isian::{kabupaten, seri_kode, tanggal};
use kalender::regulasi::{IsianRegulasi, JENIS};
use kalender::{Galat, Isian, KATEGORI, STATUS};
use kernel::{
    KernelError, Principal, normalize_multiline, normalize_single_line, sanitize_csv_cell, validate_code,
    validate_enum, validate_komoditas_kode,
};
use postgres_primary::{
    FaseBaru, FaseUbah, ImporKalender, PelakuKalender, Perpanjangan, PgKalenderOps, SaringKalender,
    hari_ini_wib,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;
use crate::umum::{Halaman, catatan_bersih, galat, galat_kode, ok, pemanggil, teks, tidak_siap};

const LIHAT: &str = "kalender.lihat";
const KELOLA: &str = "kalender.kelola";
const SETUJUI: &str = "kalender.setujui";
const KECIL: usize = 64 * 1024;
/// A file of [`MAKS_BARIS`] rows as JSON stays well under this.
const BATAS_IMPOR: usize = 2 * 1024 * 1024;
/// Rows of one export; the whole calendar is a few hundred.
const MAKS_EKSPOR: i64 = 20_000;

pub const KALENDER_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (
        Method::GET,
        "/v1/kalender",
        LIHAT,
        KECIL,
        10,
        "Daftar peristiwa Kalender Aceh",
    ),
    (
        Method::POST,
        "/v1/kalender",
        KELOLA,
        KECIL,
        10,
        "Buat draf peristiwa",
    ),
    (
        Method::GET,
        "/v1/kalender/regulasi",
        LIHAT,
        KECIL,
        10,
        "Daftar dasar hukum",
    ),
    (
        Method::POST,
        "/v1/kalender/regulasi",
        KELOLA,
        KECIL,
        10,
        "Tambah dasar hukum",
    ),
    (
        Method::PATCH,
        "/v1/kalender/regulasi/{id}",
        KELOLA,
        KECIL,
        10,
        "Ubah dasar hukum",
    ),
    (
        Method::DELETE,
        "/v1/kalender/regulasi/{id}",
        KELOLA,
        KECIL,
        10,
        "Hapus dasar hukum yang tidak dirujuk",
    ),
    (
        Method::GET,
        "/v1/kalender/bencana",
        LIHAT,
        KECIL,
        10,
        "Bencana beserta fase per kabupaten",
    ),
    (
        Method::PATCH,
        "/v1/kalender/fase/{id}",
        KELOLA,
        KECIL,
        10,
        "Tutup atau lengkapi fase bencana",
    ),
    (
        Method::DELETE,
        "/v1/kalender/fase/{id}",
        KELOLA,
        KECIL,
        10,
        "Hapus fase bencana yang belum disetujui",
    ),
    (
        Method::POST,
        "/v1/kalender/fase/{id}/perpanjang",
        KELOLA,
        KECIL,
        10,
        "Perpanjang fase sebagai baris baru",
    ),
    (
        Method::POST,
        "/v1/kalender/salin-tahun",
        KELOLA,
        KECIL,
        30,
        "Salin kalender ke tahun berikutnya sebagai draf",
    ),
    (
        Method::POST,
        "/v1/kalender/impor",
        KELOLA,
        BATAS_IMPOR,
        60,
        "Impor peristiwa dari berkas sebagai draf",
    ),
    (
        Method::GET,
        "/v1/kalender/ekspor",
        LIHAT,
        KECIL,
        30,
        "Ekspor peristiwa (CSV)",
    ),
    (
        Method::GET,
        "/v1/kalender/kelengkapan",
        LIHAT,
        KECIL,
        10,
        "Kelengkapan kalender satu tahun",
    ),
    (
        Method::GET,
        "/v1/kalender/dampak",
        LIHAT,
        KECIL,
        20,
        "Dampak peristiwa ke harga dan model",
    ),
    (
        Method::GET,
        "/v1/kalender/{id}",
        LIHAT,
        KECIL,
        10,
        "Detail peristiwa",
    ),
    (
        Method::PATCH,
        "/v1/kalender/{id}",
        KELOLA,
        KECIL,
        10,
        "Ubah draf atau buat revisi peristiwa yang disetujui",
    ),
    (
        Method::DELETE,
        "/v1/kalender/{id}",
        KELOLA,
        KECIL,
        10,
        "Hapus draf atau arsipkan peristiwa",
    ),
    (
        Method::GET,
        "/v1/kalender/{id}/riwayat",
        LIHAT,
        KECIL,
        10,
        "Riwayat perubahan peristiwa",
    ),
    (
        Method::POST,
        "/v1/kalender/{id}/ajukan",
        KELOLA,
        KECIL,
        10,
        "Ajukan peristiwa untuk disetujui",
    ),
    (
        Method::POST,
        "/v1/kalender/{id}/setujui",
        SETUJUI,
        KECIL,
        10,
        "Setujui peristiwa (bukan pengajunya)",
    ),
    (
        Method::POST,
        "/v1/kalender/{id}/tolak",
        SETUJUI,
        KECIL,
        10,
        "Tolak peristiwa (bukan pengajunya)",
    ),
    (
        Method::POST,
        "/v1/kalender/{id}/fase",
        KELOLA,
        KECIL,
        10,
        "Tambah fase bencana per kabupaten",
    ),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in KALENDER_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/kalender", get(daftar).post(buat))
        .route("/v1/kalender/regulasi", get(regulasi).post(buat_regulasi))
        .route(
            "/v1/kalender/regulasi/{id}",
            patch(ubah_regulasi).delete(hapus_regulasi),
        )
        .route("/v1/kalender/bencana", get(bencana))
        .route(
            "/v1/kalender/fase/{id}",
            patch(ubah_fase).merge(delete(hapus_fase)),
        )
        .route("/v1/kalender/fase/{id}/perpanjang", post(perpanjang_fase))
        .route("/v1/kalender/salin-tahun", post(salin_tahun))
        .route("/v1/kalender/impor", post(impor))
        .route("/v1/kalender/ekspor", get(ekspor))
        .route("/v1/kalender/kelengkapan", get(kelengkapan))
        .route("/v1/kalender/dampak", get(dampak))
        .route("/v1/kalender/{id}", get(detail).patch(ubah).delete(hapus))
        .route("/v1/kalender/{id}/riwayat", get(riwayat))
        .route("/v1/kalender/{id}/ajukan", post(ajukan))
        .route("/v1/kalender/{id}/setujui", post(setujui))
        .route("/v1/kalender/{id}/tolak", post(tolak))
        .route("/v1/kalender/{id}/fase", post(tambah_fase))
}

type Deps = Option<Extension<G1LiveDeps>>;
type Siapa = Option<Extension<Principal>>;
type Hasil<T = Response> = Result<T, Box<Response>>;

fn jawab(hasil: Hasil) -> Response {
    hasil.unwrap_or_else(|r| *r)
}

fn tolak_galat(g: Galat) -> Box<Response> {
    Box::new(match (g.kode(), g) {
        (Some((status, kode)), g) => galat_kode(status, kode, &g.to_string()),
        (None, Galat::Lain(e)) => map_kernel_error(e),
        (None, g) => galat(ProblemCode::ValidationFailed, g.to_string()),
    })
}

fn tolak_kernel(e: KernelError) -> Box<Response> {
    Box::new(map_kernel_error(e))
}

fn salah(pesan: impl Into<String>) -> Box<Response> {
    Box::new(galat(ProblemCode::ValidationFailed, pesan))
}

fn dibuat(data: impl Into<Value>) -> Response {
    (StatusCode::CREATED, ok(data)).into_response()
}

fn ops(deps: &Deps) -> Hasil<PgKalenderOps> {
    deps.as_ref()
        .and_then(|Extension(live)| live.ops_05_10.as_ref())
        .map(|o| o.kalender())
        .ok_or_else(|| Box::new(tidak_siap("kalender")))
}

/// An id in a path; one that cannot exist is `404`, like one that does not.
fn id_jalur(raw: &str, pesan: &str) -> Hasil<Uuid> {
    Uuid::parse_str(raw).map_err(|_| Box::new(galat(ProblemCode::NotFound, pesan)))
}

const TIDAK_ADA: &str = "Peristiwa tidak ditemukan";
const FASE_TIDAK_ADA: &str = "Fase tidak ditemukan";
const REGULASI_TIDAK_ADA: &str = "Regulasi tidak ditemukan";

fn tanggal_opsional(kolom: &'static str, nilai: Option<String>) -> Hasil<Option<NaiveDate>> {
    teks(nilai)
        .map(|s| tanggal(kolom)(&s))
        .transpose()
        .map_err(tolak_kernel)
}

/// Comma-separated values of a query, each one of `boleh`.
fn pilihan(kolom: &str, nilai: Option<String>, boleh: &[&str]) -> Hasil<Vec<String>> {
    teks(nilai)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            validate_enum(kolom, s, boleh)
                .map(str::to_string)
                .map_err(tolak_kernel)
        })
        .collect()
}

#[derive(Debug, Default, Deserialize)]
struct DaftarQuery {
    tahun: Option<i32>,
    dari: Option<String>,
    sampai: Option<String>,
    kategori: Option<String>,
    status: Option<String>,
    kabupaten: Option<String>,
    regulasi_id: Option<String>,
    q: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

impl DaftarQuery {
    fn saring(self) -> Hasil<SaringKalender> {
        let (mut dari, mut sampai) = (
            tanggal_opsional("dari", self.dari)?,
            tanggal_opsional("sampai", self.sampai)?,
        );
        if let Some(t) = self.tahun {
            let batas = |b, h| NaiveDate::from_ymd_opt(t, b, h).filter(|d| (2000..=2100).contains(&d.year()));
            let (Some(awal), Some(akhir)) = (batas(1, 1), batas(12, 31)) else {
                return Err(salah("tahun harus antara 2000 dan 2100"));
            };
            dari = Some(dari.map_or(awal, |d| d.max(awal)));
            sampai = Some(sampai.map_or(akhir, |d| d.min(akhir)));
        }
        if let (Some(d), Some(s)) = (dari, sampai)
            && s < d
        {
            return Err(salah("sampai tidak boleh sebelum dari"));
        }
        Ok(SaringKalender {
            dari,
            sampai,
            kategori: pilihan("kategori", self.kategori, KATEGORI)?,
            status: pilihan("status", self.status, STATUS)?,
            kabupaten: teks(self.kabupaten)
                .map(|k| kabupaten(&k))
                .transpose()
                .map_err(tolak_kernel)?,
            regulasi_id: teks(self.regulasi_id)
                .map(|s| Uuid::parse_str(&s).map_err(|_| salah("regulasi_id tidak valid")))
                .transpose()?,
            q: teks(self.q)
                .map(|q| normalize_single_line("q", &q, 1, 120))
                .transpose()
                .map_err(tolak_kernel)?,
        })
    }
}

async fn daftar(deps: Deps, siapa: Siapa, Query(q): Query<DaftarQuery>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let h = Halaman::baru(q.page, q.limit, 100, 500);
            let saring = q.saring()?;
            let (data, total) = ops(&deps)?
                .daftar(&saring, h.limit, h.offset())
                .await
                .map_err(tolak_galat)?;
            Ok(h.jawab(data, total))
        }
        .await,
    )
}

const KOLOM_EKSPOR: &[&str] = &[
    "kode",
    "seri_kode",
    "nama",
    "kategori",
    "hari_libur",
    "tanggal_mulai",
    "tanggal_selesai",
    "tanggal_hijriah",
    "kepastian",
    "diketahui_pada",
    "cakupan",
    "kabupaten",
    "komoditas",
    "regulasi_jenis",
    "regulasi_nomor",
    "regulasi_tahun",
    "url_sumber",
    "status",
    "deskripsi",
    "catatan",
];

fn sel(p: &Value, kolom: &str) -> String {
    let v = match kolom {
        "regulasi_jenis" => &p["regulasi"]["jenis"],
        "regulasi_nomor" => &p["regulasi"]["nomor"],
        "regulasi_tahun" => &p["regulasi"]["tahun"],
        k => &p[k],
    };
    let teks = match v {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "ya" } else { "tidak" }.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x["kode"].as_str())
            .collect::<Vec<_>>()
            .join(";"),
        lain => lain.to_string(),
    };
    sanitize_csv_cell(&teks)
}

async fn ekspor(deps: Deps, siapa: Siapa, Query(q): Query<DaftarQuery>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let saring = q.saring()?;
            let (data, _) = ops(&deps)?
                .daftar(&saring, MAKS_EKSPOR, 0)
                .await
                .map_err(tolak_galat)?;
            // BOM: spreadsheet programs read the file as UTF-8.
            let mut csv = format!("\u{feff}{}\r\n", KOLOM_EKSPOR.join(","));
            for p in &data {
                csv.push_str(
                    &KOLOM_EKSPOR
                        .iter()
                        .map(|k| sel(p, k))
                        .collect::<Vec<_>>()
                        .join(","),
                );
                csv.push_str("\r\n");
            }
            let mut resp = csv.into_response();
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            h.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"kalender-aceh.csv\""),
            );
            Ok(resp)
        }
        .await,
    )
}

async fn detail(deps: Deps, siapa: Siapa, Path(id): Path<String>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let data = ops(&deps)?.detail(id).await.map_err(tolak_galat)?;
            data.map(ok)
                .ok_or_else(|| Box::new(galat(ProblemCode::NotFound, TIDAK_ADA)))
        }
        .await,
    )
}

async fn riwayat(deps: Deps, siapa: Siapa, Path(id): Path<String>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let data = ops(&deps)?.riwayat(id).await.map_err(tolak_galat)?;
            data.map(ok)
                .ok_or_else(|| Box::new(galat(ProblemCode::NotFound, TIDAK_ADA)))
        }
        .await,
    )
}

async fn bencana(deps: Deps, siapa: Siapa) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            Ok(ok(ops(&deps)?.bencana().await.map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn buat(deps: Deps, siapa: Siapa, LimitedJson(badan): LimitedJson<Map<String, Value>>) -> Response {
    jawab(
        async {
            let (principal, id) = pemanggil(siapa)?;
            let isi = Isian::baca(&badan, None, hari_ini_wib()).map_err(|g| tolak_kernel(g.into()))?;
            let siapa = PelakuKalender {
                id,
                principal: &principal,
            };
            Ok(dibuat(ops(&deps)?.buat(&isi, siapa).await.map_err(tolak_galat)?))
        }
        .await,
    )
}

fn versi_badan(badan: &Map<String, Value>) -> Hasil<i32> {
    badan
        .get("versi")
        .and_then(Value::as_i64)
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| salah("versi wajib diisi dengan versi yang sedang dilihat"))
}

async fn ubah(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(badan): LimitedJson<Map<String, Value>>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let versi = versi_badan(&badan)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(ok(ops(&deps)?
                .ubah(id, versi, &badan, siapa)
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
struct HapusQuery {
    versi: Option<i32>,
    alasan: Option<String>,
}

impl HapusQuery {
    fn versi(&self) -> Hasil<i32> {
        self.versi
            .ok_or_else(|| salah("versi wajib diisi dengan versi yang sedang dilihat"))
    }
}

async fn hapus(deps: Deps, siapa: Siapa, Path(id): Path<String>, Query(q): Query<HapusQuery>) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let alasan = catatan_bersih("alasan", q.alasan.as_deref(), 1000).map_err(tolak_kernel)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            let hasil = ops(&deps)?
                .hapus(id, q.versi()?, alasan.as_deref(), siapa)
                .await
                .map_err(tolak_galat)?;
            Ok(ok(json!({ "id": id, "hasil": hasil })))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeputusanReq {
    versi: i32,
    alasan: Option<String>,
}

async fn ajukan(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<KeputusanReq>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(ok(ops(&deps)?
                .ajukan(id, req.versi, siapa)
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn putuskan(deps: Deps, siapa: Siapa, id: String, req: KeputusanReq, setuju: bool) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let alasan = catatan_bersih("alasan", req.alasan.as_deref(), 1000).map_err(tolak_kernel)?;
            if !setuju && alasan.is_none() {
                return Err(salah("alasan wajib diisi untuk menolak"));
            }
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            let data = ops(&deps)?
                .putuskan(id, req.versi, setuju, alasan.as_deref(), siapa)
                .await;
            Ok(ok(data.map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn setujui(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<KeputusanReq>,
) -> Response {
    putuskan(deps, siapa, id, req, true).await
}

async fn tolak(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<KeputusanReq>,
) -> Response {
    putuskan(deps, siapa, id, req, false).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FaseReq {
    kabupaten: Vec<String>,
    fase: String,
    mulai: NaiveDate,
    selesai: Option<NaiveDate>,
    diketahui_pada: NaiveDate,
    regulasi_id: Option<Uuid>,
    catatan: Option<String>,
}

impl FaseReq {
    fn periksa(self) -> Result<FaseBaru, KernelError> {
        let mut kode = self
            .kabupaten
            .iter()
            .map(|k| kabupaten(k))
            .collect::<Result<Vec<_>, _>>()?;
        kode.sort();
        kode.dedup();
        if kode.is_empty() || kode.len() > 23 {
            return Err(KernelError::Validation("pilih 1 sampai 23 kabupaten/kota".into()));
        }
        Ok(FaseBaru {
            kabupaten: kode,
            fase: validate_enum("fase", &self.fase, kalender::fase::FASE)?.into(),
            mulai: self.mulai,
            selesai: self.selesai,
            diketahui_pada: self.diketahui_pada,
            regulasi_id: self.regulasi_id,
            catatan: catatan_bersih("catatan", self.catatan.as_deref(), 2000)?.unwrap_or_default(),
        })
    }
}

async fn tambah_fase(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<FaseReq>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, TIDAK_ADA)?;
            let fase = req.periksa().map_err(tolak_kernel)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(dibuat(
                ops(&deps)?
                    .tambah_fase(id, &fase, siapa)
                    .await
                    .map_err(tolak_galat)?,
            ))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UbahFaseReq {
    versi: i32,
    selesai: Option<NaiveDate>,
    regulasi_id: Option<Uuid>,
    catatan: Option<String>,
}

async fn ubah_fase(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<UbahFaseReq>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, FASE_TIDAK_ADA)?;
            if req.selesai.is_none() && req.regulasi_id.is_none() && req.catatan.is_none() {
                return Err(salah("tidak ada perubahan yang dikirim"));
            }
            let catatan = req
                .catatan
                .map(|c| normalize_multiline("catatan", &c, 0, 2000, false))
                .transpose()
                .map_err(tolak_kernel)?;
            let ubah = FaseUbah {
                versi: req.versi,
                selesai: req.selesai,
                regulasi_id: req.regulasi_id,
                catatan,
            };
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(ok(ops(&deps)?
                .ubah_fase(id, &ubah, siapa)
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn hapus_fase(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    Query(q): Query<HapusQuery>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, FASE_TIDAK_ADA)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            ops(&deps)?
                .hapus_fase(id, q.versi()?, siapa)
                .await
                .map_err(tolak_galat)?;
            Ok(ok(json!({ "id": id, "hasil": "DIHAPUS" })))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PerpanjangReq {
    selesai: NaiveDate,
    diketahui_pada: NaiveDate,
    regulasi_id: Option<Uuid>,
    catatan: Option<String>,
}

async fn perpanjang_fase(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<PerpanjangReq>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, FASE_TIDAK_ADA)?;
            let p = Perpanjangan {
                selesai: req.selesai,
                diketahui_pada: req.diketahui_pada,
                regulasi_id: req.regulasi_id,
                catatan: catatan_bersih("catatan", req.catatan.as_deref(), 2000)
                    .map_err(tolak_kernel)?
                    .unwrap_or_default(),
            };
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(dibuat(
                ops(&deps)?
                    .perpanjang_fase(id, &p, siapa)
                    .await
                    .map_err(tolak_galat)?,
            ))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
struct RegulasiQuery {
    q: Option<String>,
    jenis: Option<String>,
    tahun: Option<i32>,
}

async fn regulasi(deps: Deps, siapa: Siapa, Query(q): Query<RegulasiQuery>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let kata = teks(q.q)
                .map(|s| normalize_single_line("q", &s, 1, 120))
                .transpose()
                .map_err(tolak_kernel)?;
            let jenis = teks(q.jenis);
            if let Some(j) = &jenis {
                validate_enum("jenis", j, JENIS).map_err(tolak_kernel)?;
            }
            let data = ops(&deps)?
                .regulasi(kata.as_deref(), jenis.as_deref(), q.tahun)
                .await;
            Ok(ok(data.map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn buat_regulasi(deps: Deps, siapa: Siapa, LimitedJson(isi): LimitedJson<IsianRegulasi>) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let isi = isi.periksa().map_err(tolak_kernel)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(dibuat(
                ops(&deps)?
                    .simpan_regulasi(&isi, None, siapa)
                    .await
                    .map_err(tolak_galat)?,
            ))
        }
        .await,
    )
}

/// The change body is the whole content plus the version the caller saw.
async fn ubah_regulasi(
    deps: Deps,
    siapa: Siapa,
    Path(id): Path<String>,
    LimitedJson(mut badan): LimitedJson<Map<String, Value>>,
) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, REGULASI_TIDAK_ADA)?;
            let versi = versi_badan(&badan)?;
            badan.remove("versi");
            let isi: IsianRegulasi = serde_json::from_value(Value::Object(badan))
                .map_err(|e| salah(format!("payload JSON tidak valid: {e}")))?;
            let isi = isi.periksa().map_err(tolak_kernel)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(ok(ops(&deps)?
                .simpan_regulasi(&isi, Some((id, versi)), siapa)
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

async fn hapus_regulasi(deps: Deps, siapa: Siapa, Path(id): Path<String>) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            let id = id_jalur(&id, REGULASI_TIDAK_ADA)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            ops(&deps)?.hapus_regulasi(id, siapa).await.map_err(tolak_galat)?;
            Ok(ok(json!({ "id": id, "hasil": "DIHAPUS" })))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SalinReq {
    dari_tahun: i32,
    #[serde(default)]
    pratinjau: bool,
}

async fn salin_tahun(deps: Deps, siapa: Siapa, LimitedJson(req): LimitedJson<SalinReq>) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            if !(2000..=2099).contains(&req.dari_tahun) {
                return Err(salah("dari_tahun harus antara 2000 dan 2099"));
            }
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            Ok(ok(ops(&deps)?
                .salin_tahun(req.dari_tahun, req.pratinjau, siapa)
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
struct ImporReq {
    nama_berkas: String,
    baris: Vec<Map<String, Value>>,
    /// Checking only is the safe default.
    #[serde(default = "benar")]
    pratinjau: bool,
}

fn benar() -> bool {
    true
}

/// Preview rows sent back at most.
const MAKS_PRATINJAU: usize = 200;

async fn impor(deps: Deps, siapa: Siapa, headers: HeaderMap, badan: Bytes) -> Response {
    jawab(
        async {
            let (principal, uid) = pemanggil(siapa)?;
            validate_json_depth(&badan, MAX_JSON_DEPTH).map_err(|e| Box::new(e.into_response()))?;
            let req: ImporReq = serde_json::from_slice(&badan)
                .map_err(|e| salah(format!("payload JSON tidak valid: {e}")))?;
            let nama_berkas =
                normalize_single_line("nama_berkas", &req.nama_berkas, 1, 255).map_err(tolak_kernel)?;
            if req.baris.is_empty() || req.baris.len() > MAKS_BARIS {
                return Err(salah(format!(
                    "berkas harus berisi 1 sampai {MAKS_BARIS} baris data"
                )));
            }
            let kunci = headers
                .get("idempotency-key")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(|k| validate_code("Idempotency-Key", k, 1, 128).map_err(tolak_kernel))
                .transpose()?;
            if !req.pratinjau && kunci.is_none() {
                return Err(salah("header Idempotency-Key wajib diisi"));
            }
            let ops = ops(&deps)?;
            let siapa = PelakuKalender {
                id: uid,
                principal: &principal,
            };
            let sha256 = security::sha256_hex(&badan);
            let rujukan = ops.rujukan_impor().await.map_err(tolak_galat)?;
            let (isi, galat_baris) = periksa(&req.baris, &rujukan, hari_ini_wib());
            let mut jawaban = json!({
                "jumlah_baris": req.baris.len(), "valid": galat_baris.is_empty(), "galat": galat_baris,
                "pratinjau": isi.iter().take(MAKS_PRATINJAU).map(|i| json!({
                    "kode": "", "seri_kode": i.seri_kode, "nama": i.nama, "kategori": i.kategori,
                    "tanggal_mulai": i.tanggal_mulai, "tanggal_selesai": i.tanggal_selesai,
                    "kepastian": i.kepastian, "hari_libur": i.hari_libur })).collect::<Vec<_>>(),
                "ditambah": 0,
            });
            if req.pratinjau {
                if galat_baris.is_empty() {
                    // Valid rows keep the order of the file, so a position is a file row.
                    let ada = ops.sudah_ada(&isi).await.map_err(tolak_galat)?;
                    jawaban["valid"] = json!(ada.is_empty());
                    jawaban["galat"] = ada
                        .iter()
                        .map(|i| {
                            json!({ "baris": i + 2, "kolom": "seri_kode",
                            "pesan": "peristiwa ini sudah ada di kalender" })
                        })
                        .collect();
                }
                return Ok(ok(jawaban));
            }
            if let Some(g) = galat_baris.first() {
                return Err(salah(format!(
                    "baris {}: {}; perbaiki lalu periksa ulang",
                    g.baris, g.pesan
                )));
            }
            let minta = ImporKalender {
                nama_berkas: &nama_berkas,
                isi: &isi,
                sha256: &sha256,
                idempotency_key: kunci.as_deref().unwrap_or_default(),
            };
            jawaban["ditambah"] = json!(ops.impor(minta, siapa).await.map_err(tolak_galat)?);
            Ok(ok(jawaban))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
struct KelengkapanQuery {
    tahun: Option<i32>,
}

async fn kelengkapan(deps: Deps, siapa: Siapa, Query(q): Query<KelengkapanQuery>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let tahun = q.tahun.unwrap_or_else(|| hari_ini_wib().year() + 1);
            if !(2000..=2100).contains(&tahun) {
                return Err(salah("tahun harus antara 2000 dan 2100"));
            }
            Ok(ok(ops(&deps)?.kelengkapan(tahun).await.map_err(tolak_galat)?))
        }
        .await,
    )
}

#[derive(Debug, Deserialize)]
struct DampakQuery {
    seri: Option<String>,
    komoditas: Option<String>,
}

async fn dampak(deps: Deps, siapa: Siapa, Query(q): Query<DampakQuery>) -> Response {
    jawab(
        async {
            pemanggil(siapa)?;
            let seri = teks(q.seri)
                .map(|s| seri_kode(&s))
                .transpose()
                .map_err(tolak_kernel)?;
            let komoditas = teks(q.komoditas)
                .map(|k| validate_komoditas_kode(&k))
                .transpose()
                .map_err(tolak_kernel)?;
            Ok(ok(ops(&deps)?
                .dampak(seri.as_deref(), komoditas.as_deref())
                .await
                .map_err(tolak_galat)?))
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_filters_are_checked() {
        let q = DaftarQuery {
            tahun: Some(2027),
            dari: Some("2027-03-01".into()),
            kategori: Some("TRADISI, BENCANA".into()),
            ..Default::default()
        };
        let s = q.saring().unwrap();
        assert_eq!(s.dari.unwrap().to_string(), "2027-03-01");
        assert_eq!(s.sampai.unwrap().to_string(), "2027-12-31");
        assert_eq!(s.kategori, ["TRADISI", "BENCANA"]);
        for salah in [
            DaftarQuery {
                status: Some("HILANG".into()),
                ..Default::default()
            },
            DaftarQuery {
                tahun: Some(1800),
                ..Default::default()
            },
            DaftarQuery {
                dari: Some("2027-02-30".into()),
                ..Default::default()
            },
            DaftarQuery {
                kabupaten: Some("1271".into()),
                ..Default::default()
            },
            DaftarQuery {
                dari: Some("2027-02-02".into()),
                sampai: Some("2027-02-01".into()),
                ..Default::default()
            },
        ] {
            assert_eq!(salah.saring().unwrap_err().status(), StatusCode::BAD_REQUEST);
        }
    }

    #[test]
    fn csv_cells_cannot_become_formulas_or_break_a_row() {
        let p = json!({ "nama": "=HYPERLINK(1)", "deskripsi": "a, \"b\"", "hari_libur": true,
            "kabupaten": [{ "kode": "1106" }, { "kode": "1117" }], "regulasi": null });
        assert!(!sel(&p, "nama").trim_start_matches('"').starts_with('='));
        assert_eq!(sel(&p, "deskripsi"), "\"a, \"\"b\"\"\"");
        assert_eq!(
            (sel(&p, "hari_libur"), sel(&p, "kabupaten")),
            ("ya".into(), "\"1106;1117\"".into())
        );
        assert_eq!(sel(&p, "regulasi_nomor"), "");
    }
}
