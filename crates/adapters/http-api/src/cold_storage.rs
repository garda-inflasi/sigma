//! Cold storage: facilities, stock lots, temperature readings and stock movements.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, TimeDelta, Utc};
use cold_storage::{IZIN_KELOLA, IZIN_LOGISTIK, JenisTransaksi, Volume};
use http::{HeaderMap, Method, StatusCode};
use http_core::{DataEnv, LimitedJson, ProblemCode, RoutePolicy, RouteTable, map_kernel_error};
use kernel::{KernelError, Principal, validate_code};
use postgres_primary::{AksiLot, Pembacaan, PermintaanTransaksi, PgOps1116, SaringStok, UbahFasilitas};
use serde::Deserialize;
use serde_json::json;

use crate::live::G1LiveDeps;
use crate::umum::{
    BulkReq, IdBaris, catatan_bersih, galat, naikkan_epoch_dashboard, ok, pemanggil, tanpa_demo, teks,
    tidak_siap,
};

const FASILITAS_TIDAK_ADA: &str = "Fasilitas tidak ditemukan";
const MAKS_LIMIT: i64 = 100;
const MAKS_LOT_BULK: usize = 500;
const MAKS_PEMBACAAN: usize = 500;
const MAKS_VOLUME_TON: f64 = 1_000_000.0;
const JAM_BAWAAN: i32 = 48;
const JAM_MAKS: i32 = 720;
/// Clocks of sensors may run a little ahead.
const TOLERANSI_JAM: TimeDelta = TimeDelta::minutes(5);
const RENTANG_SUHU_C: std::ops::RangeInclusive<f64> = -80.0..=60.0;

pub const COLD_STORAGE_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/cold-storage", "coldstorage.lihat", 64 * 1024, 10, "Fasilitas, halaman lot, dan ringkasan risiko"),
    (Method::POST, "/v1/cold-storage/bulk", "coldstorage.kelola|logistik.kelola", 256 * 1024, 15, "Aksi massal lot stok (izin per aksi)"),
    (Method::GET, "/v1/cold-storage/fasilitas/{id}", "coldstorage.lihat", 64 * 1024, 10, "Detail fasilitas, lot, telemetri, dan transaksi"),
    (Method::PATCH, "/v1/cold-storage/fasilitas/{id}", "coldstorage.kelola", 64 * 1024, 10, "Ubah kapasitas, batas suhu, atau status"),
    (Method::POST, "/v1/cold-storage/telemetri", "coldstorage.kelola", 256 * 1024, 15, "Catat pembacaan suhu"),
    (Method::POST, "/v1/cold-storage/telemetri/batch", "coldstorage.kelola", 256 * 1024, 15, "Catat pembacaan suhu dari gateway"),
    (Method::POST, "/v1/cold-storage/transaksi", "coldstorage.kelola|logistik.kelola", 64 * 1024, 10, "Stok masuk, keluar, atau pindah (logistik hanya pindah)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in COLD_STORAGE_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

type Hasil<T> = Result<T, Box<Response>>;
type Deps = Option<Extension<G1LiveDeps>>;
type Aktor = Option<Extension<Principal>>;

fn gagal(e: KernelError) -> Box<Response> {
    Box::new(map_kernel_error(e))
}

fn tolak(pesan: impl Into<String>) -> Box<Response> {
    Box::new(galat(ProblemCode::ValidationFailed, pesan))
}

fn ops(deps: Deps) -> Hasil<(G1LiveDeps, Arc<PgOps1116>)> {
    let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("cold-storage"))) };
    match live.ops_11_16.clone() {
        Some(ops) => Ok((live, ops)),
        None => Err(Box::new(tidak_siap("cold-storage"))),
    }
}

#[derive(Debug, Deserialize)]
struct DaftarQuery {
    cold_storage_id: Option<String>,
    q: Option<String>,
    sort: Option<String>,
    order: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

async fn list_cs(deps: Deps, Query(q): Query<DaftarQuery>) -> Response {
    let hasil = async {
        let (fasilitas, cari, urut) = (teks(q.cold_storage_id), teks(q.q), teks(q.sort));
        if cari.as_ref().is_some_and(|c| c.chars().count() > 100) {
            return Err(tolak("q paling banyak 100 karakter"));
        }
        let kolom = ["sisa_masa_simpan", "komoditas", "fasilitas", "volume", "masuk", "risiko", "pemilik"];
        if urut.as_deref().is_some_and(|u| !kolom.contains(&u)) {
            return Err(tolak("sort tidak dikenal"));
        }
        let menurun = match teks(q.order).as_deref() {
            None | Some("asc") => false,
            Some("desc") => true,
            _ => return Err(tolak("order harus asc atau desc")),
        };
        let saring = SaringStok {
            fasilitas: fasilitas.as_deref(),
            q: cari.as_deref(),
            urut: urut.as_deref(),
            menurun,
            page: q.page.unwrap_or(1).clamp(1, 1_000_000),
            limit: q.limit.unwrap_or(10).clamp(1, MAKS_LIMIT),
        };
        Ok(ok(ops(deps)?.1.cs_daftar(&saring).await.map_err(gagal)?))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

#[derive(Debug, Deserialize)]
struct DetailQuery {
    jam: Option<i32>,
}

async fn get_fasilitas(
    deps: Deps,
    env: Option<Extension<DataEnv>>,
    Path(id): Path<String>,
    Query(q): Query<DetailQuery>,
) -> Response {
    let hasil = async {
        let jam = q.jam.unwrap_or(JAM_BAWAAN).clamp(1, JAM_MAKS);
        let detail = ops(deps)?
            .1
            .cs_detail(&id, jam, tanpa_demo(env.as_ref()))
            .await
            .map_err(gagal)?;
        Ok(detail.map_or_else(|| galat(ProblemCode::NotFound, FASILITAS_TIDAK_ADA), ok))
    };
    hasil.await.unwrap_or_else(|r: Box<Response>| *r)
}

#[derive(Debug, Deserialize)]
struct UbahReq {
    kapasitas_ton: Option<i32>,
    #[serde(alias = "batas_min_c")]
    suhu_min_c: Option<f64>,
    #[serde(alias = "batas_maks_c")]
    suhu_maks_c: Option<f64>,
    status: Option<String>,
}

async fn patch_fasilitas(deps: Deps, aktor: Aktor, Path(id): Path<String>, LimitedJson(b): LimitedJson<UbahReq>) -> Response {
    let hasil = async {
        let (p, _) = pemanggil(aktor)?;
        if b.kapasitas_ton.is_none() && b.suhu_min_c.is_none() && b.suhu_maks_c.is_none() && b.status.is_none() {
            return Err(tolak("tidak ada perubahan"));
        }
        if b.kapasitas_ton.is_some_and(|k| k < 1) {
            return Err(tolak("kapasitas_ton harus lebih dari 0"));
        }
        if [b.suhu_min_c, b.suhu_maks_c].iter().flatten().any(|s| !RENTANG_SUHU_C.contains(s)) {
            return Err(tolak("batas suhu harus antara -80 dan 60 °C"));
        }
        if b.status.as_deref().is_some_and(|s| !["OPERASIONAL", "PERAWATAN", "RENCANA"].contains(&s)) {
            return Err(tolak("status harus OPERASIONAL, PERAWATAN, atau RENCANA"));
        }
        let (live, ops) = ops(deps)?;
        let ubah = UbahFasilitas { kapasitas_ton: b.kapasitas_ton, suhu_min_c: b.suhu_min_c, suhu_maks_c: b.suhu_maks_c, status: b.status };
        let fasilitas = ops.cs_ubah(&id, &ubah, &p).await.map_err(gagal)?;
        naikkan_epoch_dashboard(&live).await;
        Ok(ok(fasilitas))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

#[derive(Debug, Deserialize)]
struct PembacaanReq {
    fasilitas_id: String,
    waktu: DateTime<Utc>,
    suhu_c: f64,
    kelembapan_pct: Option<f64>,
    sumber: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TelemetriReq {
    pembacaan: Vec<PembacaanReq>,
}

async fn catat_telemetri(deps: Deps, aktor: Aktor, LimitedJson(b): LimitedJson<TelemetriReq>) -> Response {
    let hasil = async {
        let (p, _) = pemanggil(aktor)?;
        if b.pembacaan.is_empty() || b.pembacaan.len() > MAKS_PEMBACAAN {
            return Err(tolak(format!("jumlah pembacaan harus 1 hingga {MAKS_PEMBACAAN}")));
        }
        let batas = Utc::now() + TOLERANSI_JAM;
        let mut bacaan = Vec::with_capacity(b.pembacaan.len());
        for (i, r) in b.pembacaan.into_iter().enumerate() {
            let sumber = r.sumber.filter(|s| !s.is_empty()).unwrap_or_else(|| "SENSOR".into());
            let salah = if !RENTANG_SUHU_C.contains(&r.suhu_c) {
                "suhu_c harus antara -80 dan 60"
            } else if r.kelembapan_pct.is_some_and(|k| !(0.0..=100.0).contains(&k)) {
                "kelembapan_pct harus antara 0 dan 100"
            } else if r.waktu > batas {
                "waktu di masa depan"
            } else if !["SENSOR", "MANUAL"].contains(&sumber.as_str()) {
                "sumber harus SENSOR atau MANUAL"
            } else {
                bacaan.push(Pembacaan { fasilitas: r.fasilitas_id, waktu: r.waktu, suhu_c: r.suhu_c, kelembapan_pct: r.kelembapan_pct, sumber });
                continue;
            };
            return Err(tolak(format!("pembacaan {}: {salah}", i + 1)));
        }
        let (live, ops) = ops(deps)?;
        let hasil = ops.cs_telemetri(&bacaan, &p).await.map_err(gagal)?;
        naikkan_epoch_dashboard(&live).await;
        Ok(ok(hasil))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

#[derive(Debug, Deserialize)]
struct TransaksiReq {
    jenis: JenisTransaksi,
    lot_id: Option<IdBaris>,
    fasilitas_id: Option<String>,
    fasilitas_tujuan_id: Option<String>,
    komoditas_kode: Option<String>,
    pemilik: Option<String>,
    alasan: Option<String>,
    volume_ton: Option<f64>,
    #[serde(default)]
    semua: bool,
    kedaluwarsa_pada: Option<DateTime<Utc>>,
}

fn permintaan(b: TransaksiReq) -> Hasil<PermintaanTransaksi> {
    let alasan = catatan_bersih("alasan", b.alasan.as_deref(), 500).map_err(gagal)?.unwrap_or_default();
    let ton = b.volume_ton.filter(|v| *v > 0.0 && *v <= MAKS_VOLUME_TON);
    let galat_volume = || tolak(format!("volume_ton harus lebih dari 0 dan paling banyak {MAKS_VOLUME_TON}"));
    let volume = || if b.semua { Ok(Volume::Semua) } else { ton.map(Volume::Ton).ok_or_else(galat_volume) };
    let lot = b.lot_id.map(|IdBaris(id)| id);
    Ok(match b.jenis {
        JenisTransaksi::Masuk => {
            let (Some(fasilitas), Some(komoditas_kode), Some(pemilik)) = (teks(b.fasilitas_id), teks(b.komoditas_kode), teks(b.pemilik)) else {
                return Err(tolak("fasilitas_id, komoditas_kode, dan pemilik wajib diisi untuk MASUK"));
            };
            if pemilik.chars().count() > 255 {
                return Err(tolak("pemilik paling banyak 255 karakter"));
            }
            if b.kedaluwarsa_pada.is_some_and(|k| k <= Utc::now()) {
                return Err(tolak("kedaluwarsa_pada harus di masa depan"));
            }
            let volume_ton = ton.ok_or_else(galat_volume)?;
            PermintaanTransaksi::Masuk { fasilitas, komoditas_kode, pemilik, volume_ton, kedaluwarsa_pada: b.kedaluwarsa_pada, alasan }
        }
        JenisTransaksi::Keluar => {
            let lot_id = lot.ok_or_else(|| tolak("lot_id wajib diisi untuk KELUAR"))?;
            if alasan.is_empty() {
                return Err(tolak("alasan wajib diisi untuk KELUAR"));
            }
            PermintaanTransaksi::Keluar { lot_id, volume: volume()?, alasan }
        }
        JenisTransaksi::Pindah => {
            let volume = volume()?;
            let (Some(lot_id), Some(tujuan)) = (lot, teks(b.fasilitas_tujuan_id)) else {
                return Err(tolak("lot_id dan fasilitas_tujuan_id wajib diisi untuk PINDAH"));
            };
            PermintaanTransaksi::Pindah { lot_id, tujuan, volume, alasan }
        }
    })
}

async fn transaksi(deps: Deps, aktor: Aktor, headers: HeaderMap, LimitedJson(b): LimitedJson<TransaksiReq>) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(aktor)?;
        if !b.jenis.diizinkan(|izin| p.has_permission(izin)) {
            return Err(Box::new(galat(ProblemCode::Forbidden, format!("transaksi {} memerlukan izin {IZIN_KELOLA}", b.jenis.kode()))));
        }
        let kunci = teks(headers.get("idempotency-key").and_then(|v| v.to_str().ok()).map(str::to_string));
        if let Some(k) = &kunci {
            validate_code("idempotency-key", k, 1, 128).map_err(gagal)?;
        }
        let minta = permintaan(b)?;
        let (live, ops) = ops(deps)?;
        let (data, diulang) = ops.cs_transaksi(&minta, kunci.as_deref(), uid, &p).await.map_err(gagal)?;
        naikkan_epoch_dashboard(&live).await;
        let status = if diulang { StatusCode::OK } else { StatusCode::CREATED };
        Ok((status, Json(json!({ "code": "OK", "replayed": diulang, "data": data }))).into_response())
    };
    hasil.await.unwrap_or_else(|r| *r)
}

async fn bulk_cs(deps: Deps, aktor: Aktor, LimitedJson(b): LimitedJson<BulkReq>) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(aktor)?;
        let aksi = AksiLot::parse(&b.action).ok_or_else(|| tolak("Aksi tidak valid"))?;
        let izin = if aksi == AksiLot::RencanakanDistribusi { IZIN_LOGISTIK } else { IZIN_KELOLA };
        if !p.has_permission(izin) {
            return Err(Box::new(galat(ProblemCode::Forbidden, format!("aksi ini memerlukan izin {izin}"))));
        }
        let ids = b.daftar_id(MAKS_LOT_BULK)?;
        let (live, ops) = ops(deps)?;
        let hasil = ops.cs_bulk(aksi, &ids, uid, &p).await.map_err(gagal)?;
        naikkan_epoch_dashboard(&live).await;
        Ok(ok(hasil))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/cold-storage", get(list_cs))
        .route("/v1/cold-storage/bulk", post(bulk_cs))
        .route("/v1/cold-storage/fasilitas/{id}", get(get_fasilitas))
        .route("/v1/cold-storage/fasilitas/{id}", patch(patch_fasilitas))
        .route("/v1/cold-storage/telemetri", post(catat_telemetri))
        .route("/v1/cold-storage/telemetri/batch", post(catat_telemetri))
        .route("/v1/cold-storage/transaksi", post(transaksi))
}
