//! Spatial map HTTP routes `/v1/spasial/*`: region borders, supply balance, real truck routes (Valhalla on
//! OpenStreetMap) with detours around road disruptions, trips with a ferry, the distribution optimiser, and the
//! inflation spillover analysis with its equalisation plan (`/pemerataan-inflasi`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use http::{Method, StatusCode};
use http_core::{ApiError, DataEnv, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, Principal, normalize_multiline, normalize_single_line, validate_aceh_coords, validate_bounded_int,
    validate_code, validate_enum, validate_iso_date, validate_komoditas_kode, validate_wilayah_kode,
};
use postgres_primary::{GangguanInput, GangguanUbah, PgOps1116, RencanaBaru, RuteRencana, SUMBER_PERKIRAAN, SaldoWilayah};
use routing_valhalla::{
    HasilWilayah, JaringanLaut, PermintaanRute, Profil, StatusMesin, TitikBernama, ValhallaAdapter,
};
use serde::Deserialize;
use serde_json::{Value, json};
use spasial::geometri::{Titik, sederhanakan_garis};
use spasial::optimasi::{
    Batas, FAKTOR_JALAN_BAWAAN, Posisi, TARIF_BAWAAN_TON_KM, bandingkan, optimalkan, pisah_posisi, serakah,
};
use spasial::pemerataan::{
    EFEKTIVITAS_BAWAAN, Parameter as ParameterPemerataan, PenyesuaianNeraca, Skenario, analisis as analisis_pemerataan,
};
use spasial::rute::{KECEPATAN_ESTIMASI_KMJ, SumberRute, bulat1};
use spasial::{Koordinat, haversine_km, route_cache_key};
use uuid::Uuid;

use crate::live::G1LiveDeps;
use crate::umum::tanpa_demo;

pub const SPASIAL_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/spasial/wilayah", "spasial.lihat", 64 * 1024, 10, "Data wilayah spasial"),
    (Method::GET, "/v1/spasial/neraca", "spasial.lihat", 64 * 1024, 10, "Neraca surplus-defisit antar wilayah"),
    (Method::GET, "/v1/spasial/rute", "spasial.lihat", 64 * 1024, 10, "Daftar rute distribusi"),
    (Method::GET, "/v1/spasial/kandidat-cold-storage", "spasial.lihat", 64 * 1024, 10, "Kandidat lokasi cold storage"),
    (Method::GET, "/v1/spasial/geometri", "spasial.lihat", 64 * 1024, 15, "Batas wilayah (GeoJSON FeatureCollection)"),
    (Method::GET, "/v1/spasial/lokasi", "spasial.lihat", 64 * 1024, 10, "Kabupaten/kota dari satu koordinat"),
    (Method::GET, "/v1/spasial/titik-desa", "spasial.lihat", 64 * 1024, 10, "Sentra pertanian dan perkampungan"),
    (Method::GET, "/v1/spasial/jarak", "spasial.lihat", 64 * 1024, 15, "Rute jalan truk (Valhalla) atau darat + kapal, dengan pengalihan gangguan jalan; estimasi garis lurus bila mesin mati"),
    (Method::GET, "/v1/spasial/gangguan-jalan", "spasial.lihat", 64 * 1024, 10, "Daftar gangguan jalan aktif"),
    (Method::POST, "/v1/spasial/gangguan-jalan", "logistik.kelola", 64 * 1024, 10, "Tambah gangguan jalan (+ invalidasi cache)"),
    (Method::PATCH, "/v1/spasial/gangguan-jalan/{id}", "logistik.kelola", 64 * 1024, 10, "Ubah gangguan jalan (+ invalidasi cache)"),
    (Method::DELETE, "/v1/spasial/gangguan-jalan/{id}", "logistik.kelola", 64 * 1024, 10, "Hapus gangguan jalan (+ invalidasi cache)"),
    (Method::POST, "/v1/spasial/optimasi-rute", "spasial.lihat", 256 * 1024, 20, "Rencana distribusi surplus ke defisit berbiaya terendah; `simpan` butuh izin logistik.kelola"),
    (Method::GET, "/v1/spasial/optimasi-rute", "spasial.lihat", 64 * 1024, 10, "Riwayat optimasi rute"),
    (Method::GET, "/v1/spasial/pemerataan-inflasi", "spasial.lihat", 64 * 1024, 20, "Rambatan inflasi antar kab/kota (Moran's I global/lokal) dan paket pemerataan surplus → defisit dengan estimasi dampak kab/kota, provinsi, nasional"),
    (Method::POST, "/v1/spasial/pemerataan-inflasi/simulasi", "spasial.lihat", 256 * 1024, 20, "Simulasi pemerataan inflasi (efektivitas, batas jam, penyesuaian neraca, gangguan tambahan); tidak menyimpan apa pun"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in SPASIAL_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

const EPOCH_SPASIAL: &str = "apiv2:spasial:epoch";
const UMUR_CACHE_JARAK_DETIK: u64 = 300;
const UMUR_CACHE_USULAN_DETIK: u64 = 300;
const FAKTOR_JARAK_BAWAAN: f64 = 1.30;
const JENIS_GANGGUAN: &[&str] = &["LONGSOR", "BANJIR", "JEMBATAN_PUTUS", "JALAN_RUSAK", "PENUTUPAN"];
const TINGKAT_GANGGUAN: &[&str] = &["TUTUP_TOTAL", "TERHAMBAT"];
const MAKS_PENYESUAIAN: usize = 50;
/// The plan answers within the route timeout even when the engine draws the roads slowly.
const TENGGAT_GAMBAR_RENCANA: Duration = Duration::from_secs(7);
/// About 100 m: enough for lines on a map of the whole province.
const TOLERANSI_RENCANA: f64 = 0.001;

type Hasil = Result<Response, Response>;
type Deps = Option<Extension<G1LiveDeps>>;
/// Data environment of the request; production reads leave seed rows (`sumber = 'DEMO'`) out.
type Env = Option<Extension<DataEnv>>;

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

fn salah(pesan: impl Into<String>) -> Response {
    ApiError::new(ProblemCode::ValidationFailed, pesan.into()).into_response()
}

fn tidak_ada(pesan: &str) -> Response {
    ApiError::new(ProblemCode::NotFound, pesan).into_response()
}

fn ok(data: impl serde::Serialize) -> Hasil {
    Ok(Json(json!({ "code": "OK", "data": data })).into_response())
}

fn siap(deps: Deps) -> Result<(G1LiveDeps, Arc<PgOps1116>), Response> {
    deps.and_then(|Extension(d)| d.ops_11_16.clone().map(|ops| (d, ops)))
        .ok_or_else(|| ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response())
}

/// Trimmed text, `None` when empty.
fn isi(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

async fn get_wilayah(deps: Deps, env: Env) -> Hasil {
    let (_, ops) = siap(deps)?;
    ok(ops
        .spasial_wilayah(tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?)
}

#[derive(Debug, Default, Deserialize)]
struct NeracaQuery {
    komoditas: Option<String>,
    komoditas_kode: Option<String>,
    periode: Option<String>,
}

async fn get_neraca(deps: Deps, env: Env, Query(q): Query<NeracaQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    let komoditas = isi(q.komoditas.as_deref()).or(isi(q.komoditas_kode.as_deref()));
    let periode = isi(q.periode.as_deref())
        .map(|p| validate_iso_date("periode", p))
        .transpose()
        .map_err(map_err)?;
    ok(ops
        .neraca_wilayah(komoditas, periode, tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?)
}

async fn get_rute(deps: Deps, env: Env) -> Hasil {
    let (d, ops) = siap(deps)?;
    let tanpa_demo = tanpa_demo(env.as_ref());
    let mut rute = ops.rute_distribusi(tanpa_demo).await.map_err(map_err)?;
    rute.extend(rute_perkiraan(&d, &ops, tanpa_demo).await?);
    ok(rute)
}

/// Proposals for the commodities that have neither an official balance nor a saved route.
pub(crate) async fn rute_perkiraan(d: &G1LiveDeps, ops: &PgOps1116, tanpa_demo: bool) -> Result<Vec<Value>, Response> {
    let perlu = ops.komoditas_perkiraan_tanpa_rute(tanpa_demo).await.map_err(map_err)?;
    if perlu.is_empty() { Ok(Vec::new()) } else { usulan_perkiraan(d, ops, &perlu, tanpa_demo).await }
}

/// Cheapest plan per commodity from its estimated balance, with the defaults of the optimiser. Nothing is stored: the
/// proposals disappear once an official balance is imported or a plan is saved for the commodity.
async fn usulan_perkiraan(
    d: &G1LiveDeps,
    ops: &PgOps1116,
    komoditas: &[String],
    tanpa_demo: bool,
) -> Result<Vec<Value>, Response> {
    let epoch = match &d.redis {
        Some(r) => r.get_epoch(EPOCH_SPASIAL).await,
        None => 0,
    };
    let kunci = format!("spasial:usulan-perkiraan:v1:e{epoch}:{}", komoditas.join(","));
    if let Some(r) = &d.redis
        && let Some(hit) = r.get_string(&kunci).await
        && let Ok(data) = serde_json::from_str(&hit)
    {
        return Ok(data);
    }

    let gangguan = ops.gangguan_aktif().await.map_err(map_err)?;
    let (pelabuhan, lintas) = ops.jaringan_laut().await.map_err(map_err)?;
    let mesin = d.valhalla.clone().unwrap_or_else(|| Arc::new(ValhallaAdapter::new(None)));
    let batas = Batas { tarif_ton_km: TARIF_BAWAAN_TON_KM, maks_jam: 0.0 };
    let mut hasil = Vec::new();
    let mut jarak: Option<(Vec<String>, HasilWilayah)> = None;
    for kode in komoditas {
        let Some(n) = ops.neraca_komoditas(kode, None, tanpa_demo).await.map_err(map_err)? else { continue };
        // Every commodity covers the same regencies, so one distance table normally serves them all.
        let wilayah: Vec<String> = n.wilayah.iter().map(|w| w.kode.clone()).collect();
        if jarak.as_ref().is_none_or(|(w, _)| *w != wilayah) {
            let titik: Vec<(String, Koordinat)> = n.wilayah.iter().map(|w| (w.kode.clone(), w.titik)).collect();
            let laut = JaringanLaut { pelabuhan: &pelabuhan, lintas: &lintas };
            jarak = Some((wilayah, mesin.jarak_wilayah(&titik, FAKTOR_JALAN_BAWAAN, &gangguan, laut).await));
        }
        let Some((_, tabel)) = &jarak else { continue };
        let saldo: Vec<(String, f64)> = n.wilayah.iter().map(|w| (w.kode.clone(), w.ton)).collect();
        let (pasokan, kebutuhan) = pisah_posisi(&saldo);
        let nama = |kode: &str| n.wilayah.iter().find(|w| w.kode == kode).map(|w| w.nama.as_str());
        for a in optimalkan(&pasokan, &kebutuhan, |x: &str, y: &str| tabel.jalur(x, y), batas).alokasi {
            hasil.push(json!({
                "id": format!("perkiraan-{kode}-{}-{}", a.asal_kode, a.tujuan_kode),
                "kode": null, "asal_kode": a.asal_kode, "asal": nama(&a.asal_kode).unwrap_or(&a.asal_kode),
                "tujuan_kode": a.tujuan_kode, "tujuan": nama(&a.tujuan_kode).unwrap_or(&a.tujuan_kode),
                "komoditas_kode": kode, "komoditas_nama": n.komoditas_nama, "volume_ton": a.volume_ton,
                "jarak_km": a.jarak_km, "jam_tempuh": a.jam_tempuh, "biaya": a.biaya, "status": "USULAN",
                "sumber": SUMBER_PERKIRAAN, "perkiraan": true, "optimasi_id": null, "dibuat_pada": null,
            }));
        }
    }
    // Straight-line distances are not kept: the real ones must appear as soon as the engine is back.
    if jarak.is_some_and(|(_, j)| j.status_mesin == StatusMesin::Terhubung)
        && let (Some(r), Ok(raw)) = (&d.redis, serde_json::to_string(&hasil))
    {
        r.set_string_ex(&kunci, &raw, UMUR_CACHE_USULAN_DETIK).await;
    }
    Ok(hasil)
}

async fn get_kandidat_cs(deps: Deps, env: Env) -> Hasil {
    let (_, ops) = siap(deps)?;
    ok(ops
        .kandidat_cold_storage(tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?)
}

#[derive(Debug, Default, Deserialize)]
struct GeometriQuery {
    zoom: Option<i32>,
    /// `min_lng,min_lat,max_lng,max_lat`
    bbox: Option<String>,
}

fn baca_kotak(teks: &str) -> Result<[f64; 4], String> {
    let angka: Option<Vec<f64>> = teks.split(',').map(|a| a.trim().parse().ok().filter(|v: &f64| v.is_finite())).collect();
    let Some(Ok(k)) = angka.map(<[f64; 4]>::try_from) else {
        return Err("bbox harus berisi empat angka: min_lng,min_lat,max_lng,max_lat".into());
    };
    if k[0] > k[2] || k[1] > k[3] || k[0] < -180.0 || k[2] > 180.0 || k[1] < -90.0 || k[3] > 90.0 {
        return Err("bbox di luar rentang atau terbalik".into());
    }
    Ok(k)
}

async fn get_geometri(deps: Deps, Query(q): Query<GeometriQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    let kotak = isi(q.bbox.as_deref()).map(baca_kotak).transpose().map_err(salah)?;
    let zoom = q.zoom.unwrap_or(8);
    validate_bounded_int("zoom", i64::from(zoom), 0, 22).map_err(map_err)?;
    ok(ops.geometri_wilayah(zoom, kotak).await.map_err(map_err)?)
}

#[derive(Debug, Default, Deserialize)]
struct LokasiQuery {
    lat: Option<f64>,
    lng: Option<f64>,
}

async fn get_lokasi(deps: Deps, Query(q): Query<LokasiQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    let titik = match (q.lat, q.lng) {
        (Some(lat), Some(lng)) if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng) => Koordinat { lat, lng },
        _ => return Err(salah("parameter lat dan lng wajib keduanya dan valid")),
    };
    match ops.wilayah_di_titik(titik).await.map_err(map_err)? {
        Some(data) => ok(data),
        None => Err(tidak_ada("wilayah tidak ditemukan")),
    }
}

#[derive(Debug, Default, Deserialize)]
struct TitikDesaQuery {
    jenis: Option<String>,
    kabupaten_kode: Option<String>,
}

async fn get_titik_desa(deps: Deps, Query(q): Query<TitikDesaQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    let jenis = isi(q.jenis.as_deref())
        .map(|j| validate_enum("jenis", j, &["PERTANIAN", "PERKAMPUNGAN"]))
        .transpose()
        .map_err(map_err)?;
    let kabupaten = isi(q.kabupaten_kode.as_deref()).map(validate_wilayah_kode).transpose().map_err(map_err)?;
    ok(ops.titik_desa(jenis, kabupaten.as_deref()).await.map_err(map_err)?)
}

// ── Distance and route ──────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
struct JarakQuery {
    asal_kode: Option<String>,
    asal_lat: Option<f64>,
    asal_lng: Option<f64>,
    tujuan_kode: Option<String>,
    tujuan_lat: Option<f64>,
    tujuan_lng: Option<f64>,
    faktor_jalan: Option<f64>,
    profil: Option<String>,
}

/// Point from explicit coordinates, otherwise from the code of a known place. `None` when neither is given.
async fn cari_titik(
    ops: &PgOps1116,
    sebutan: &str,
    kode: Option<&str>,
    posisi: (Option<f64>, Option<f64>),
) -> Result<Option<TitikBernama>, Response> {
    let kode = isi(kode);
    match posisi {
        (Some(lat), Some(lng)) => {
            validate_aceh_coords(lat, lng).map_err(map_err)?;
            let nama = match kode {
                Some(k) => ops.cari_titik(k).await.map_err(map_err)?.map(|(nama, _)| nama),
                None => None,
            };
            Ok(Some(TitikBernama { nama: nama.unwrap_or_else(|| sebutan.to_string()), titik: Koordinat { lat, lng } }))
        }
        (None, None) => {
            let Some(k) = kode else { return Ok(None) };
            match ops.cari_titik(k).await.map_err(map_err)? {
                Some((nama, titik)) => Ok(Some(TitikBernama { nama, titik })),
                None => Err(tidak_ada(&format!("Titik {} dengan kode {k} tidak ditemukan", sebutan.to_lowercase()))),
            }
        }
        _ => Err(salah(format!("Koordinat {} harus berisi lintang dan bujur", sebutan.to_lowercase()))),
    }
}

fn faktor_valid(faktor: Option<f64>, bawaan: f64) -> Result<f64, Response> {
    match faktor.filter(|f| *f != 0.0) {
        None => Ok(bawaan),
        Some(f) if (1.0..=3.0).contains(&f) => Ok(f),
        Some(_) => Err(salah("faktor_jalan harus di antara 1 dan 3")),
    }
}

/// The nearest facilities of one kind, with road distance and time.
async fn fasilitas_terdekat(mesin: &ValhallaAdapter, asal: Koordinat, isi: &[Value], profil: Profil, faktor: f64) -> Vec<Value> {
    let titik: Vec<Koordinat> = isi
        .iter()
        .map(|f| Koordinat { lat: f["lat"].as_f64().unwrap_or(f64::NAN), lng: f["lng"].as_f64().unwrap_or(f64::NAN) })
        .collect();
    mesin
        .terdekat(asal, &titik, profil, faktor)
        .await
        .into_iter()
        .map(|(i, km, menit)| {
            let mut f = isi[i].clone();
            f["jarak_lurus_km"] = json!(bulat1(haversine_km(asal, titik[i])));
            f["jarak_jalan_km"] = json!(km);
            f["estimasi_menit_tempuh"] = json!(menit);
            f["menit_tempuh"] = json!(menit);
            f
        })
        .collect()
}

async fn get_jarak(deps: Deps, Query(q): Query<JarakQuery>) -> Hasil {
    let (d, ops) = siap(deps)?;
    let faktor = faktor_valid(q.faktor_jalan, FAKTOR_JARAK_BAWAAN)?;
    let profil = match isi(q.profil.as_deref()) {
        None | Some("truck") => Profil::Truk,
        Some("auto") => Profil::Mobil,
        Some(_) => return Err(salah("profil harus truck atau auto")),
    };
    let asal = cari_titik(&ops, "Asal", q.asal_kode.as_deref(), (q.asal_lat, q.asal_lng))
        .await?
        .ok_or_else(|| salah("Isi asal_kode atau asal_lat dan asal_lng"))?;
    let tujuan = cari_titik(&ops, "Tujuan", q.tujuan_kode.as_deref(), (q.tujuan_lat, q.tujuan_lng)).await?;

    let epoch = match &d.redis {
        Some(r) => r.get_epoch(EPOCH_SPASIAL).await,
        None => 0,
    };
    let sebut = |t: &TitikBernama| format!("{:.5},{:.5},{}", t.titik.lat, t.titik.lng, t.nama);
    let kunci = format!(
        "{}:{faktor}:{profil:?}:v2:e{epoch}",
        route_cache_key(&sebut(&asal), &tujuan.as_ref().map(sebut).unwrap_or_default())
    );
    if let Some(r) = &d.redis
        && let Some(hit) = r.get_string(&kunci).await
        && let Ok(data) = serde_json::from_str::<Value>(&hit)
    {
        return Ok(Json(json!({ "code": "OK", "cached": true, "data": data })).into_response());
    }

    let mesin = d.valhalla.clone().unwrap_or_else(|| Arc::new(ValhallaAdapter::new(None)));
    let mut data = json!({});
    let mut dari_mesin = true;
    if let Some(t) = &tujuan {
        let gangguan = ops.gangguan_aktif().await.map_err(map_err)?;
        let (pelabuhan, lintas) = ops.jaringan_laut().await.map_err(map_err)?;
        let permintaan = PermintaanRute {
            asal: &asal,
            tujuan: t,
            profil,
            faktor,
            gangguan: &gangguan,
            laut: JaringanLaut { pelabuhan: &pelabuhan, lintas: &lintas },
            alternatif: 2,
        };
        let hasil = mesin.hitung(&permintaan).await;
        dari_mesin = hasil.status_mesin == StatusMesin::Terhubung;
        data = json!(hasil);
        // Older name of the same route, still read by the map.
        data["rute_diblokir"] = data["rute_terdampak"].clone();
        data["jarak_lurus_km"] = json!(bulat1(haversine_km(asal.titik, t.titik)));
        data["tujuan_lat"] = json!(t.titik.lat);
        data["tujuan_lng"] = json!(t.titik.lng);
        data["tujuan_nama"] = json!(t.nama);
    }
    let (pasar, gudang): (Vec<Value>, Vec<Value>) =
        ops.fasilitas_tujuan().await.map_err(map_err)?.into_iter().partition(|f| f["jenis"] == "PASAR");
    data["asal_kode"] = json!(isi(q.asal_kode.as_deref()));
    data["tujuan_kode"] = json!(isi(q.tujuan_kode.as_deref()));
    data["asal_lat"] = json!(asal.titik.lat);
    data["asal_lng"] = json!(asal.titik.lng);
    data["asal_nama"] = json!(asal.nama);
    data["faktor_jalan"] = json!(faktor);
    data["profil_kendaraan"] = json!(if profil == Profil::Truk { "truck" } else { "auto" });
    data["pasar_terdekat"] = json!(fasilitas_terdekat(&mesin, asal.titik, &pasar, profil, faktor).await);
    data["cold_storage_terdekat"] = json!(fasilitas_terdekat(&mesin, asal.titik, &gudang, profil, faktor).await);

    // An estimate is not kept: the real route must appear as soon as the engine is back.
    if dari_mesin && let (Some(r), Ok(raw)) = (&d.redis, serde_json::to_string(&data)) {
        r.set_string_ex(&kunci, &raw, UMUR_CACHE_JARAK_DETIK).await;
    }
    Ok(Json(json!({ "code": "OK", "cached": false, "data": data })).into_response())
}

// ── Road disruptions ────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
struct GangguanQuery {
    aktif: Option<bool>,
}

async fn list_gangguan(deps: Deps, Query(q): Query<GangguanQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    ok(ops.daftar_gangguan(q.aktif).await.map_err(map_err)?)
}

#[derive(Debug, Default, Deserialize)]
struct GangguanReq {
    judul: Option<String>,
    jenis: Option<String>,
    tingkat: Option<String>,
    kabupaten_kode: Option<String>,
    ruas_jalan: Option<String>,
    lat: Option<f64>,
    lng: Option<f64>,
    radius_m: Option<i32>,
    keterangan: Option<String>,
    aktif: Option<bool>,
    /// Real start; may lie in the past, never in the future.
    mulai: Option<DateTime<Utc>>,
    perkiraan_selesai: Option<DateTime<Utc>>,
    bencana_id: Option<Uuid>,
}

/// A start in the future, before 2000, or after the planned end is refused.
fn periksa_mulai(
    mulai: Option<DateTime<Utc>>,
    selesai: Option<DateTime<Utc>>,
    kini: DateTime<Utc>,
) -> Result<(), KernelError> {
    let Some(m) = mulai else { return Ok(()) };
    if m > kini + chrono::Duration::minutes(5) {
        return Err(KernelError::Validation("mulai tidak boleh di masa depan".into()));
    }
    if m.year() < 2000 {
        return Err(KernelError::Validation("mulai paling awal tahun 2000".into()));
    }
    if selesai.is_some_and(|s| s < m) {
        return Err(KernelError::Validation("perkiraan_selesai tidak boleh sebelum mulai".into()));
    }
    Ok(())
}

impl GangguanReq {
    /// The fields that were sent, checked against the limits of the table.
    fn periksa(self) -> Result<GangguanUbah, KernelError> {
        let pilih = |nama: &str, nilai: &Option<String>, boleh: &[&'static str]| {
            isi(nilai.as_deref()).map(|n| validate_enum(nama, n, boleh).map(str::to_string)).transpose()
        };
        match (self.lat, self.lng) {
            (Some(lat), Some(lng)) => drop(validate_aceh_coords(lat, lng)?),
            (None, None) => {}
            _ => return Err(KernelError::Validation("lat dan lng harus diisi bersama".into())),
        }
        if let Some(r) = self.radius_m {
            validate_bounded_int("radius_m", i64::from(r), 50, 10_000)?;
        }
        periksa_mulai(self.mulai, self.perkiraan_selesai, Utc::now())?;
        Ok(GangguanUbah {
            judul: self.judul.as_deref().map(|j| normalize_single_line("judul gangguan", j, 1, 180)).transpose()?,
            jenis: pilih("jenis gangguan", &self.jenis, JENIS_GANGGUAN)?,
            tingkat: pilih("tingkat gangguan", &self.tingkat, TINGKAT_GANGGUAN)?,
            ruas_jalan: self.ruas_jalan.as_deref().map(|r| normalize_single_line("ruas jalan", r, 0, 160)).transpose()?,
            lat: self.lat,
            lng: self.lng,
            radius_m: self.radius_m,
            keterangan: self
                .keterangan
                .as_deref()
                .map(|k| normalize_multiline("keterangan", k, 0, 1000, false))
                .transpose()?,
            aktif: self.aktif,
            mulai: self.mulai,
            perkiraan_selesai: self.perkiraan_selesai,
            bencana_id: self.bencana_id,
        })
    }
}

fn pelaku(principal: Option<Extension<Principal>>) -> Result<(Principal, Uuid), Response> {
    let Some(Extension(p)) = principal else {
        return Err(ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response());
    };
    let id = Uuid::parse_str(&p.user_id).map_err(|_| salah("user_id tidak valid"))?;
    Ok((p, id))
}

/// Routes in the cache were computed with the old disruptions.
async fn lupakan_rute(d: &G1LiveDeps) {
    if let Some(r) = &d.redis {
        let _ = r.incr_epoch(EPOCH_SPASIAL).await;
    }
}

async fn create_gangguan(
    deps: Deps,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<GangguanReq>,
) -> Hasil {
    let (p, uid) = pelaku(principal)?;
    let (d, ops) = siap(deps)?;
    let kabupaten = isi(body.kabupaten_kode.as_deref()).map(validate_wilayah_kode).transpose().map_err(map_err)?;
    let g = body.periksa().map_err(map_err)?;
    let (Some(judul), Some(lat), Some(lng)) = (g.judul, g.lat, g.lng) else {
        return Err(salah("judul, lat, dan lng wajib diisi"));
    };
    let kabupaten_kode = match kabupaten {
        Some(k) => Some(k),
        None => ops
            .wilayah_di_titik(Koordinat { lat, lng })
            .await
            .map_err(map_err)?
            .and_then(|w| w["kode"].as_str().map(str::to_string)),
    };
    let input = GangguanInput {
        judul,
        jenis: g.jenis.unwrap_or_else(|| "LONGSOR".into()),
        tingkat: g.tingkat.unwrap_or_else(|| "TUTUP_TOTAL".into()),
        kabupaten_kode,
        ruas_jalan: g.ruas_jalan,
        lat,
        lng,
        radius_m: g.radius_m.unwrap_or(350),
        keterangan: g.keterangan,
        aktif: g.aktif.unwrap_or(true),
        mulai: g.mulai,
        perkiraan_selesai: g.perkiraan_selesai,
        bencana_id: g.bencana_id,
    };
    let (id, kode) = ops.create_gangguan_tx(&input, uid, Some(&p)).await.map_err(map_err)?;
    lupakan_rute(&d).await;
    Ok((StatusCode::CREATED, Json(json!({ "code": "OK", "data": { "id": id, "kode": kode } }))).into_response())
}

async fn patch_gangguan(
    deps: Deps,
    principal: Option<Extension<Principal>>,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<GangguanReq>,
) -> Hasil {
    let (p, _) = pelaku(principal)?;
    let (d, ops) = siap(deps)?;
    let ubah = body.periksa().map_err(map_err)?;
    if !ops.ubah_gangguan_tx(id, &ubah, Some(&p)).await.map_err(map_err)? {
        return Err(tidak_ada("gangguan jalan tidak ditemukan"));
    }
    lupakan_rute(&d).await;
    ok(json!({ "id": id, "updated": true }))
}

async fn delete_gangguan(deps: Deps, principal: Option<Extension<Principal>>, Path(id): Path<Uuid>) -> Hasil {
    let (p, uid) = pelaku(principal)?;
    let (d, ops) = siap(deps)?;
    if !ops.delete_gangguan_tx(id, uid, Some(&p)).await.map_err(map_err)? {
        return Err(tidak_ada("gangguan jalan tidak ditemukan"));
    }
    lupakan_rute(&d).await;
    ok(json!({ "id": id, "deleted": true }))
}

// ── Distribution optimiser ──────────────────────────────────────────────────

async fn list_optimasi(deps: Deps) -> Hasil {
    let (_, ops) = siap(deps)?;
    ok(ops.riwayat_optimasi().await.map_err(map_err)?)
}

#[derive(Debug, Deserialize)]
struct Penyesuaian {
    kabupaten_kode: String,
    ton: f64,
}

#[derive(Debug, Deserialize)]
struct OptimasiReq {
    komoditas_kode: String,
    periode: Option<NaiveDate>,
    #[serde(default)]
    penyesuaian: Vec<Penyesuaian>,
    #[serde(alias = "biaya_per_ton_km")]
    tarif_per_ton_km: Option<f64>,
    faktor_jalan: Option<f64>,
    maks_jam_tempuh: Option<f64>,
    #[serde(default)]
    simpan: bool,
}

/// Add the scenario volumes to the balances. Every region may appear once and must have a balance.
fn terapkan_penyesuaian(wilayah: &[SaldoWilayah], ubah: &[Penyesuaian]) -> Result<Vec<(String, f64)>, String> {
    if ubah.len() > MAKS_PENYESUAIAN {
        return Err(format!("penyesuaian paling banyak {MAKS_PENYESUAIAN} wilayah"));
    }
    let mut saldo: Vec<(String, f64)> = wilayah.iter().map(|w| (w.kode.clone(), w.ton)).collect();
    let mut terpakai = HashSet::new();
    for u in ubah {
        let kode = u.kabupaten_kode.trim();
        if !u.ton.is_finite() || u.ton.abs() > 1_000_000.0 {
            return Err(format!("penyesuaian {kode} di luar rentang"));
        }
        if !terpakai.insert(kode) {
            return Err(format!("penyesuaian {kode} diisi lebih dari sekali"));
        }
        let Some(s) = saldo.iter_mut().find(|(k, _)| k == kode) else {
            return Err(format!("wilayah {kode} tidak punya neraca untuk komoditas ini"));
        };
        s.1 += u.ton;
    }
    Ok(saldo)
}

/// Real lines of the planned routes for the map. Routes that miss the time limit stay without a line.
async fn gambar_rencana(
    mesin: &ValhallaAdapter,
    pasangan: &[(TitikBernama, TitikBernama)],
    faktor: f64,
    gangguan: &[spasial::rute::GangguanAktif],
    laut: JaringanLaut<'_>,
) -> Vec<Option<Value>> {
    let mulai = Instant::now();
    let mut hasil = Vec::with_capacity(pasangan.len());
    for (asal, tujuan) in pasangan {
        if mulai.elapsed() > TENGGAT_GAMBAR_RENCANA {
            hasil.push(None);
            continue;
        }
        let p = PermintaanRute { asal, tujuan, profil: Profil::Truk, faktor, gangguan, laut, alternatif: 0 };
        let h = mesin.hitung(&p).await;
        let segmen: Vec<Value> = h
            .segmen
            .iter()
            .map(|s| {
                let garis: Vec<Titik> = sederhanakan_garis(&s.geometry.coordinates, TOLERANSI_RENCANA);
                json!({
                    "moda": s.moda, "dari": s.dari, "ke": s.ke, "sumber": s.sumber, "dialihkan": s.dialihkan,
                    "terblokir": s.terblokir, "geometry": { "type": "LineString", "coordinates": garis },
                })
            })
            .collect();
        hasil.push(Some(json!({ "segmen": segmen, "alasan_dampak": h.alasan_dampak })));
    }
    hasil
}

fn sumber_jarak(jarak: &HasilWilayah, asal: &str, tujuan: &str) -> &'static str {
    match (jarak.sumber(asal, tujuan), jarak.lewat_laut(asal, tujuan)) {
        (SumberRute::Estimasi, _) => "ESTIMASI",
        (SumberRute::Valhalla, true) => "MULTIMODA",
        (SumberRute::Valhalla, false) => "VALHALLA",
    }
}

async fn run_optimasi(
    deps: Deps,
    env: Env,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<OptimasiReq>,
) -> Hasil {
    let (d, ops) = siap(deps)?;
    let principal = principal.map(|Extension(p)| p);
    if body.simpan && !principal.as_ref().is_some_and(|p| p.has_permission("logistik.kelola")) {
        return Err(map_err(KernelError::Forbidden("menyimpan rencana memerlukan izin logistik.kelola".into())));
    }
    if body.simpan && !body.penyesuaian.is_empty() {
        return Err(salah("skenario dengan penyesuaian hanya simulasi dan tidak dapat disimpan"));
    }
    let komoditas = validate_code("komoditas", &body.komoditas_kode, 1, 40).map_err(map_err)?;
    let faktor = faktor_valid(body.faktor_jalan, FAKTOR_JALAN_BAWAAN)?;
    let tarif_ton_km = match body.tarif_per_ton_km.filter(|t| *t != 0.0) {
        None => TARIF_BAWAAN_TON_KM,
        Some(t) if (0.0..=1_000_000.0).contains(&t) => t,
        Some(_) => return Err(salah("tarif_per_ton_km harus di antara 0 dan 1.000.000")),
    };
    let maks_jam = body.maks_jam_tempuh.unwrap_or(0.0);
    if !(0.0..=240.0).contains(&maks_jam) {
        return Err(salah("maks_jam_tempuh harus di antara 0 dan 240"));
    }

    let neraca = ops
        .neraca_komoditas(&komoditas, body.periode, tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?
        .ok_or_else(|| tidak_ada("belum ada neraca atau perkiraan neraca untuk komoditas dan periode ini"))?;
    let saldo = terapkan_penyesuaian(&neraca.wilayah, &body.penyesuaian).map_err(salah)?;
    let (pasokan, kebutuhan) = pisah_posisi(&saldo);

    let gangguan = ops.gangguan_aktif().await.map_err(map_err)?;
    let (pelabuhan, lintas) = ops.jaringan_laut().await.map_err(map_err)?;
    let laut = JaringanLaut { pelabuhan: &pelabuhan, lintas: &lintas };
    let mesin = d.valhalla.clone().unwrap_or_else(|| Arc::new(ValhallaAdapter::new(None)));
    let titik: Vec<(String, Koordinat)> = neraca.wilayah.iter().map(|w| (w.kode.clone(), w.titik)).collect();
    let jarak = mesin.jarak_wilayah(&titik, faktor, &gangguan, laut).await;

    let batas = Batas { tarif_ton_km, maks_jam };
    let jalur = |a: &str, b: &str| jarak.jalur(a, b);
    let rencana = optimalkan(&pasokan, &kebutuhan, jalur, batas);
    let pembanding = bandingkan(&rencana, &serakah(&pasokan, &kebutuhan, jalur, batas));

    let wilayah: HashMap<&str, &SaldoWilayah> = neraca.wilayah.iter().map(|w| (w.kode.as_str(), w)).collect();
    let nama = |kode: &str| wilayah.get(kode).map_or_else(|| kode.to_string(), |w| w.nama.clone());
    let sisa = |daftar: &[Posisi]| -> Vec<Value> {
        daftar.iter().map(|p| json!({ "kode": p.kode, "nama": nama(&p.kode), "ton": p.ton })).collect()
    };

    let sumber_neraca = match (neraca.demo, neraca.perkiraan) {
        (true, _) => "DEMO",
        (_, true) => SUMBER_PERKIRAAN,
        _ => "RESMI",
    };
    let simpanan = if body.simpan {
        let baru = RencanaBaru {
            komoditas_kode: komoditas.clone(),
            periode: neraca.periode,
            demo: neraca.demo,
            parameter: json!({
                "tarif_ton_km": tarif_ton_km, "faktor_jalan": faktor, "kecepatan_km": KECEPATAN_ESTIMASI_KMJ,
                "maks_jam_tempuh": maks_jam, "status_mesin": jarak.status_mesin,
                "sumber_neraca": sumber_neraca,
            }),
            total_volume_ton: rencana.total_volume_ton,
            total_biaya: rencana.total_biaya,
            belum_terpenuhi_ton: rencana.belum_terpenuhi.iter().map(|p| p.ton).sum(),
            biaya_pembanding: pembanding.map(|p| p.0),
            rute: rencana
                .alokasi
                .iter()
                .map(|a| RuteRencana {
                    asal_kode: a.asal_kode.clone(),
                    tujuan_kode: a.tujuan_kode.clone(),
                    volume_ton: a.volume_ton,
                    jarak_km: a.jarak_km,
                    jam_tempuh: a.jam_tempuh,
                    biaya: a.biaya,
                    sumber_jarak: sumber_jarak(&jarak, &a.asal_kode, &a.tujuan_kode),
                })
                .collect(),
        };
        Some(ops.simpan_optimasi_tx(&baru, principal.as_ref()).await.map_err(map_err)?)
    } else {
        None
    };

    let bernama = |kode: &str| TitikBernama { nama: nama(kode), titik: wilayah[kode].titik };
    let pasangan: Vec<_> = rencana.alokasi.iter().map(|a| (bernama(&a.asal_kode), bernama(&a.tujuan_kode))).collect();
    let gambar = gambar_rencana(&mesin, &pasangan, faktor, &gangguan, laut).await;
    let rute: Vec<Value> = rencana
        .alokasi
        .iter()
        .zip(gambar)
        .map(|(a, g)| {
            let mut r = json!(a);
            r["asal"] = json!(nama(&a.asal_kode));
            r["tujuan"] = json!(nama(&a.tujuan_kode));
            r["sumber_jarak"] = json!(sumber_jarak(&jarak, &a.asal_kode, &a.tujuan_kode));
            let g = g.unwrap_or_default();
            r["segmen"] = if g["segmen"].is_array() { g["segmen"].clone() } else { json!([]) };
            r["alasan_dampak"] = g["alasan_dampak"].clone();
            r
        })
        .collect();

    ok(json!({
        "komoditas_kode": komoditas,
        "komoditas_nama": neraca.komoditas_nama,
        "periode": neraca.periode,
        "sumber_neraca": sumber_neraca,
        "rute": rute,
        "total_volume_ton": rencana.total_volume_ton,
        "total_biaya": rencana.total_biaya,
        "belum_terpenuhi": sisa(&rencana.belum_terpenuhi),
        "surplus_sisa": sisa(&rencana.surplus_sisa),
        "biaya_pembanding": pembanding.map(|p| p.0),
        "penghematan_persen": pembanding.map(|p| p.1),
        "optimasi_id": simpanan.as_ref().map(|s| s.0.to_string()),
        "optimasi_kode": simpanan.as_ref().map(|s| &s.1),
        "status_mesin": jarak.status_mesin,
        "keterangan_sumber": jarak.status_mesin.keterangan(),
        "tarif_ton_km": tarif_ton_km,
    }))
}

#[derive(Debug, Default, Deserialize)]
struct PemerataanQuery {
    komoditas: Option<String>,
    komoditas_kode: Option<String>,
    periode: Option<String>,
}

fn komoditas_opsional(kode: Option<&str>) -> Result<Option<String>, Response> {
    isi(kode).map(validate_komoditas_kode).transpose().map_err(map_err)
}

fn periode_opsional(periode: Option<&str>) -> Result<Option<NaiveDate>, Response> {
    isi(periode).map(|p| validate_iso_date("periode", p)).transpose().map_err(map_err)
}

/// Spillover of food-price inflation and the equalisation plan for the newest (or the requested) period.
async fn get_pemerataan(deps: Deps, env: Env, Query(q): Query<PemerataanQuery>) -> Hasil {
    let (_, ops) = siap(deps)?;
    let komoditas = komoditas_opsional(isi(q.komoditas.as_deref()).or(isi(q.komoditas_kode.as_deref())))?;
    let periode = periode_opsional(q.periode.as_deref())?;
    let input = ops
        .input_pemerataan(periode, komoditas.as_deref(), tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?;
    let parameter = ParameterPemerataan { komoditas, ..ParameterPemerataan::default() };
    ok(analisis_pemerataan(&input, &parameter).map_err(map_err)?)
}

#[derive(Debug, Deserialize)]
struct PenyesuaianPemerataanReq {
    kabupaten_kode: String,
    komoditas_kode: Option<String>,
    ton: f64,
}

#[derive(Debug, Deserialize)]
struct SimulasiPemerataanReq {
    komoditas_kode: Option<String>,
    periode: Option<String>,
    efektivitas: Option<f64>,
    maks_jam_tempuh: Option<f64>,
    #[serde(default)]
    penyesuaian: Vec<PenyesuaianPemerataanReq>,
    #[serde(default)]
    gangguan_tambahan: Vec<String>,
}

/// At most every regency of the province.
const MAKS_GANGGUAN_TAMBAHAN: usize = 30;

/// What-if run of the analysis. Nothing is written.
async fn run_simulasi_pemerataan(
    deps: Deps,
    env: Env,
    LimitedJson(body): LimitedJson<SimulasiPemerataanReq>,
) -> Hasil {
    let (_, ops) = siap(deps)?;
    let komoditas = komoditas_opsional(body.komoditas_kode.as_deref())?;
    let periode = periode_opsional(body.periode.as_deref())?;
    let efektivitas = body.efektivitas.unwrap_or(EFEKTIVITAS_BAWAAN);
    if !(0.0..=1.0).contains(&efektivitas) {
        return Err(salah("efektivitas harus di antara 0 dan 1"));
    }
    let maks_jam = body.maks_jam_tempuh.unwrap_or(0.0);
    if !(0.0..=240.0).contains(&maks_jam) {
        return Err(salah("maks_jam_tempuh harus di antara 0 dan 240"));
    }
    if body.penyesuaian.len() > MAKS_PENYESUAIAN {
        return Err(salah(format!("penyesuaian paling banyak {MAKS_PENYESUAIAN} baris")));
    }
    if body.gangguan_tambahan.len() > MAKS_GANGGUAN_TAMBAHAN {
        return Err(salah(format!("gangguan_tambahan paling banyak {MAKS_GANGGUAN_TAMBAHAN} kab/kota")));
    }
    let mut penyesuaian = Vec::with_capacity(body.penyesuaian.len());
    for u in &body.penyesuaian {
        let kabupaten_kode = validate_wilayah_kode(&u.kabupaten_kode).map_err(map_err)?;
        if !u.ton.is_finite() || u.ton.abs() > 1_000_000.0 {
            return Err(salah(format!("penyesuaian {kabupaten_kode} di luar rentang")));
        }
        penyesuaian.push(PenyesuaianNeraca {
            komoditas_kode: komoditas_opsional(u.komoditas_kode.as_deref())?,
            kabupaten_kode,
            ton: u.ton,
        });
    }
    let gangguan_tambahan = body
        .gangguan_tambahan
        .iter()
        .map(|k| validate_wilayah_kode(k).map_err(map_err))
        .collect::<Result<Vec<_>, _>>()?;

    let input = ops
        .input_pemerataan(periode, komoditas.as_deref(), tanpa_demo(env.as_ref()))
        .await
        .map_err(map_err)?;
    let parameter = ParameterPemerataan {
        komoditas,
        efektivitas,
        maks_jam,
        penyesuaian,
        gangguan_tambahan,
        ..ParameterPemerataan::default()
    };
    let mut hasil = analisis_pemerataan(&input, &parameter).map_err(map_err)?;
    hasil.skenario = Some(Skenario::from(&parameter));
    ok(hasil)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/spasial/wilayah", get(get_wilayah))
        .route("/v1/spasial/neraca", get(get_neraca))
        .route("/v1/spasial/rute", get(get_rute))
        .route("/v1/spasial/kandidat-cold-storage", get(get_kandidat_cs))
        .route("/v1/spasial/geometri", get(get_geometri))
        .route("/v1/spasial/lokasi", get(get_lokasi))
        .route("/v1/spasial/titik-desa", get(get_titik_desa))
        .route("/v1/spasial/jarak", get(get_jarak))
        .route(
            "/v1/spasial/gangguan-jalan",
            get(list_gangguan).post(create_gangguan),
        )
        .route(
            "/v1/spasial/gangguan-jalan/{id}",
            patch(patch_gangguan).delete(delete_gangguan),
        )
        .route(
            "/v1/spasial/optimasi-rute",
            get(list_optimasi).post(run_optimasi),
        )
        .route("/v1/spasial/pemerataan-inflasi", get(get_pemerataan))
        .route("/v1/spasial/pemerataan-inflasi/simulasi", post(run_simulasi_pemerataan))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saldo(kode: &str, ton: f64) -> SaldoWilayah {
        SaldoWilayah { kode: kode.into(), nama: kode.into(), titik: Koordinat { lat: 5.0, lng: 96.0 }, ton }
    }

    #[test]
    fn penyesuaian_menolak_wilayah_ganda_dan_yang_tanpa_neraca() {
        let w = [saldo("1171", -20.0), saldo("1106", 50.0)];
        let u = |kode: &str, ton| Penyesuaian { kabupaten_kode: kode.into(), ton };
        let hasil = terapkan_penyesuaian(&w, &[u("1171", -5.5)]).unwrap();
        assert_eq!(hasil, vec![("1171".to_string(), -25.5), ("1106".to_string(), 50.0)]);
        assert!(terapkan_penyesuaian(&w, &[u("1171", 1.0), u(" 1171", 2.0)]).unwrap_err().contains("lebih dari sekali"));
        assert!(terapkan_penyesuaian(&w, &[u("1199", 1.0)]).unwrap_err().contains("tidak punya neraca"));
        assert!(terapkan_penyesuaian(&w, &[u("1171", f64::NAN)]).is_err());
    }

    #[test]
    fn kotak_peta_harus_empat_angka_yang_urut() {
        assert_eq!(baca_kotak("95, 2,98,6"), Ok([95.0, 2.0, 98.0, 6.0]));
        for salah in ["95,2,98", "95,2,98,x", "98,2,95,6", "95,2,NaN,6", "95,2,98,6,7", "95,2,198,6"] {
            assert!(baca_kotak(salah).is_err(), "{salah}");
        }
    }

    #[test]
    fn isian_gangguan_mengikuti_batas_tabel() {
        let sah = GangguanReq { jenis: Some("BANJIR".into()), radius_m: Some(10_000), ..Default::default() };
        assert_eq!(sah.periksa().unwrap().jenis.as_deref(), Some("BANJIR"));
        let mundur = GangguanReq { mulai: Some(Utc::now() - chrono::Duration::days(390)), ..Default::default() };
        assert!(mundur.periksa().unwrap().mulai.is_some());
        let kosongkan = GangguanReq { ruas_jalan: Some(" ".into()), keterangan: Some(String::new()), ..Default::default() };
        let u = kosongkan.periksa().unwrap();
        assert_eq!((u.ruas_jalan.as_deref(), u.keterangan.as_deref()), (Some(""), Some("")));
        for salah in [
            GangguanReq { radius_m: Some(49), ..Default::default() },
            GangguanReq { radius_m: Some(10_001), ..Default::default() },
            GangguanReq { tingkat: Some("SEDANG".into()), ..Default::default() },
            GangguanReq { lat: Some(5.0), ..Default::default() },
            GangguanReq { mulai: Some(Utc::now() + chrono::Duration::days(1)), ..Default::default() },
            GangguanReq {
                mulai: Some(Utc::now()),
                perkiraan_selesai: Some(Utc::now() - chrono::Duration::days(1)),
                ..Default::default()
            },
            GangguanReq { lat: Some(-6.2), lng: Some(106.8), ..Default::default() },
        ] {
            assert!(salah.periksa().is_err());
        }
    }
}
