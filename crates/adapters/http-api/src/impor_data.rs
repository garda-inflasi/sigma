//! `/v1/impor-data/*`: "Impor data resmi". Official figures that no crawler fetches (BPS, BI, Bapanas, Dinas Pangan,
//! DJPb, BPKA) are uploaded by an operator as CSV/XLSX; the browser sends the rows as JSON. The API checks every row
//! (`ingestion::impor_resmi`), shows the errors and a preview, and when all rows are valid upserts them in one
//! transaction with one audit entry. `DEMO` is never accepted as a source.

use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::Utc;
use http::{HeaderMap, Method};
use http_core::{
    MAX_JSON_DEPTH, ProblemCode, RoutePolicy, RouteTable, map_kernel_error, validate_json_depth,
};
use ingestion::impor_resmi::{DataImpor, Jenis, MAKS_BARIS, MAKS_PRATINJAU, Pemeriksaan, periksa};
use kernel::{KernelError, Principal, normalize_single_line, validate_code};
use postgres_primary::{PermintaanImpor, PgImporDataOps};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::live::G1LiveDeps;
use crate::umum::{galat, naikkan_epoch_dashboard, ok, tidak_siap};

/// A file of 5000 rows as JSON stays well under this.
const BATAS_BADAN: usize = 2 * 1024 * 1024;
const IZIN: &str = "sumber.kelola";

pub const IMPOR_DATA_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (
        Method::GET,
        "/v1/impor-data/ringkasan",
        IZIN,
        64 * 1024,
        10,
        "Ringkasan data resmi & DEMO per jenis impor",
    ),
    (
        Method::POST,
        "/v1/impor-data/{jenis}/validasi",
        IZIN,
        BATAS_BADAN,
        30,
        "Validasi berkas impor data resmi (tanpa menulis)",
    ),
    (
        Method::POST,
        "/v1/impor-data/{jenis}",
        IZIN,
        BATAS_BADAN,
        60,
        "Impor data resmi: UPSERT per kunci alami + audit (wajib Idempotency-Key)",
    ),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in IMPOR_DATA_ROUTE_SPECS {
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
        .route("/v1/impor-data/ringkasan", get(ringkasan))
        .route("/v1/impor-data/{jenis}/validasi", post(validasi))
        .route("/v1/impor-data/{jenis}", post(impor))
}

type Deps = Option<Extension<G1LiveDeps>>;
type Hasil = Result<Response, Box<Response>>;

#[derive(Debug, Deserialize)]
struct PermintaanReq {
    sumber: String,
    nama_berkas: String,
    baris: Vec<Map<String, Value>>,
}

/// A request whose shape, source, and size are fine; the rows are not checked yet.
#[derive(Debug)]
struct Permintaan {
    jenis: Jenis,
    sumber: &'static str,
    nama_berkas: String,
    baris: Vec<Map<String, Value>>,
    sha256: String,
}

fn tolak(e: KernelError) -> Box<Response> {
    Box::new(map_kernel_error(e))
}

fn salah(pesan: impl Into<String>) -> Box<Response> {
    Box::new(galat(ProblemCode::ValidationFailed, pesan))
}

fn jenis(segmen: &str) -> Result<Jenis, Box<Response>> {
    Jenis::dari_segmen(segmen).ok_or_else(|| {
        let semua: Vec<&str> = Jenis::SEMUA.iter().map(|j| j.segmen()).collect();
        Box::new(galat(
            ProblemCode::NotFound,
            format!("jenis impor tidak dikenal; pilih {}", semua.join(", ")),
        ))
    })
}

/// Reads the body of a validation or write request; refuses an unknown kind (404), a source the kind does not take,
/// a blank or oversized file, and a body that is not the expected JSON (400).
fn baca(segmen: &str, badan: &Bytes) -> Result<Permintaan, Box<Response>> {
    let jenis = jenis(segmen)?;
    if badan.iter().all(u8::is_ascii_whitespace) {
        return Err(salah("badan permintaan kosong"));
    }
    validate_json_depth(badan, MAX_JSON_DEPTH).map_err(|e| Box::new(e.into_response()))?;
    let req: PermintaanReq =
        serde_json::from_slice(badan).map_err(|e| salah(format!("payload JSON tidak valid: {e}")))?;
    let sumber = jenis.sumber(&req.sumber).map_err(tolak)?;
    let nama_berkas = normalize_single_line("nama_berkas", &req.nama_berkas, 1, 255).map_err(tolak)?;
    if req.baris.is_empty() {
        return Err(salah("berkas tidak berisi baris data"));
    }
    if req.baris.len() > MAKS_BARIS {
        return Err(salah(format!(
            "berkas berisi {} baris; maksimum {MAKS_BARIS} baris per impor",
            req.baris.len()
        )));
    }
    Ok(Permintaan {
        jenis,
        sumber,
        nama_berkas,
        baris: req.baris,
        sha256: security::sha256_hex(badan),
    })
}

/// The signed-in caller. The authentication layer already refuses a request without one; this keeps the handlers
/// safe when they are mounted without it.
fn pemanggil(principal: Option<Extension<Principal>>) -> Result<Principal, Box<Response>> {
    principal
        .map(|Extension(p)| p)
        .ok_or_else(|| Box::new(galat(ProblemCode::Unauthorized, "tidak terautentikasi")))
}

fn ops(deps: &Deps) -> Result<(G1LiveDeps, PgImporDataOps), Box<Response>> {
    let Some(Extension(live)) = deps else {
        return Err(Box::new(tidak_siap("impor-data")));
    };
    let Some(ops) = live.ops_05_10.as_ref().map(|o| o.impor_data()) else {
        return Err(Box::new(tidak_siap("impor-data")));
    };
    Ok((live.clone(), ops))
}

/// Every rule of the file, including those that need the database: master codes and fiscal codes already taken.
async fn periksa_berkas(ops: &PgImporDataOps, minta: &Permintaan) -> Result<Pemeriksaan, Box<Response>> {
    let master = ops.master().await.map_err(tolak)?;
    // Periods may not lie in the future as seen in Aceh (UTC+7).
    let hari_ini = (Utc::now() + chrono::Duration::hours(7)).date_naive();
    let mut hasil = periksa(minta.jenis, &minta.baris, &master, hari_ini);
    if let DataImpor::RuangFiskal(baris) = &hasil.data {
        let terpakai = ops.kode_terpakai(baris).await.map_err(tolak)?;
        for i in terpakai {
            hasil.tolak(
                i,
                "kode",
                "kode sudah dipakai instrumen, tahun, atau tanggal lain",
            );
        }
    }
    Ok(hasil)
}

async fn validasi(
    deps: Deps,
    principal: Option<Extension<Principal>>,
    Path(segmen): Path<String>,
    badan: Bytes,
) -> Response {
    let hasil: Hasil = async {
        pemanggil(principal)?;
        let minta = baca(&segmen, &badan)?;
        let (_, ops) = ops(&deps)?;
        let p = periksa_berkas(&ops, &minta).await?;
        let akan_diperbarui = ops.sudah_ada(&p.data).await.map_err(tolak)?;
        let jumlah_sah = i64::try_from(p.data.len()).unwrap_or(i64::MAX);
        Ok(ok(json!({
            "jenis": minta.jenis.segmen(),
            "jumlah_baris": minta.baris.len(),
            "valid": p.valid(),
            "galat": p.galat,
            "pratinjau": p.data.pratinjau(MAKS_PRATINJAU),
            "akan_ditambah": (jumlah_sah - akan_diperbarui).max(0),
            "akan_diperbarui": akan_diperbarui,
        })))
    }
    .await;
    hasil.unwrap_or_else(|r| *r)
}

async fn impor(
    deps: Deps,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(segmen): Path<String>,
    badan: Bytes,
) -> Response {
    let hasil: Hasil = async {
        let principal = pemanggil(principal)?;
        let minta = baca(&segmen, &badan)?;
        let kunci = headers
            .get("idempotency-key")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .ok_or_else(|| salah("header Idempotency-Key wajib diisi"))?;
        let kunci = validate_code("Idempotency-Key", kunci, 1, 128).map_err(tolak)?;
        let (live, ops) = ops(&deps)?;
        let p = periksa_berkas(&ops, &minta).await?;
        if !p.valid() {
            return Err(salah(format!(
                "{} baris tidak valid; perbaiki lalu validasi ulang",
                p.baris_tidak_valid
            )));
        }
        let tulis = PermintaanImpor {
            jenis: minta.jenis,
            sumber: minta.sumber,
            nama_berkas: &minta.nama_berkas,
            data: &p.data,
            sha256: &minta.sha256,
            idempotency_key: &kunci,
        };
        let hasil = ops.simpan(tulis, &principal).await.map_err(tolak)?;
        if !hasil.diulang {
            naikkan_epoch_dashboard(&live).await;
        }
        Ok(ok(json!({
            "jenis": hasil.jenis,
            "jumlah_baris": hasil.jumlah_baris,
            "ditambah": hasil.ditambah,
            "diperbarui": hasil.diperbarui,
        })))
    }
    .await;
    hasil.unwrap_or_else(|r| *r)
}

async fn ringkasan(deps: Deps, principal: Option<Extension<Principal>>) -> Response {
    let hasil: Hasil = async {
        pemanggil(principal)?;
        let (_, ops) = ops(&deps)?;
        let daftar = ops.ringkasan().await.map_err(tolak)?;
        let data =
            serde_json::to_value(daftar).map_err(|e| Box::new(http_core::internal_error("impor-data", e)))?;
        Ok(ok(data))
    }
    .await;
    hasil.unwrap_or_else(|r| *r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;

    fn status(r: Result<Permintaan, Box<Response>>) -> StatusCode {
        r.map(|_| StatusCode::OK).unwrap_or_else(|e| e.status())
    }

    #[test]
    fn requests_are_refused_before_any_row_is_read() {
        let badan = |v: Value| Bytes::from(v.to_string());
        let baris = json!([{ "wilayah_kode": "11" }]);
        let sah = badan(json!({ "sumber": "bps", "nama_berkas": "inflasi.csv", "baris": baris }));
        let m = baca("inflasi", &sah).unwrap();
        assert_eq!(
            (m.jenis, m.sumber, m.nama_berkas.as_str(), m.sha256.len()),
            (Jenis::Inflasi, "BPS", "inflasi.csv", 64)
        );

        assert_eq!(status(baca("harga", &sah)), StatusCode::NOT_FOUND);
        assert_eq!(status(baca("ruang-fiskal", &sah)), StatusCode::BAD_REQUEST);
        for salah in [
            Bytes::new(),
            Bytes::from_static(b"  "),
            Bytes::from_static(b"{"),
            badan(json!({ "sumber": "DEMO", "nama_berkas": "x.csv", "baris": baris })),
            badan(json!({ "sumber": "BPS", "nama_berkas": "", "baris": baris })),
            badan(json!({ "sumber": "BPS", "nama_berkas": "x.csv", "baris": [] })),
            badan(
                json!({ "sumber": "BPS", "nama_berkas": "x.csv", "baris": vec![json!({}); MAKS_BARIS + 1] }),
            ),
            badan(json!({ "sumber": "BPS", "nama_berkas": "x.csv", "baris": [[1, 2]] })),
        ] {
            assert_eq!(
                status(baca("inflasi", &salah)),
                StatusCode::BAD_REQUEST,
                "{salah:?}"
            );
        }
    }
}
