//! Indicator catalogue (`/v1/indikator*`), the schedule and validity of every crawled dataset (`/v1/jadwal-data`), and
//! the macro tab of the executive summary (`/v1/dashboard/eksekutif/makro`).
//!
//! The crawler publishes BPS indicators to `indikator_makro` / `katalog_indikator`; the schedule of each indicator and
//! dataset is computed here from what `crawl_runs` say (`ingestion::jadwal_rilis`). Macro data is the same in both data
//! environments (it has no seed rows), so `X-Garda-Data-Env` is accepted and changes nothing.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, Path, Query};
use axum::response::Response;
use axum::routing::get;
use chrono::{NaiveDate, Utc};
use http::Method;
use http_core::{ProblemCode, RoutePolicy, RouteTable};
use ingestion::indikator_makro::{
    Agregat, KATEGORI, KODE_NASIONAL, Titik, bulat2, nama_wilayah, per_kabkota, perubahan, seri_utama,
    tampil_di_eksekutif, urutan_kategori, urutan_kunci_bps,
};
use ingestion::jadwal_rilis::{
    FaktaTarik, Frekuensi, Jadwal, MasukanJadwal, RingkasanJadwal, StatusJadwal, hari_ini_wib, hitung_jadwal,
    info_dataset, paling_mendesak,
};
use kernel::{KernelError, Principal, normalize_single_line, validate_code, validate_enum};
use postgres_primary::{FaktaRunDataset, IndikatorBaris, ObservasiBaris, PgIndikatorOps};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::umum::{galat, ok, teks, tidak_siap};

pub const INDIKATOR_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (
        Method::GET,
        "/v1/indikator",
        "sumber.lihat",
        64 * 1024,
        15,
        "Katalog indikator (BPS WebAPI & tabel BPS) dengan nilai terakhir, cakupan, dan jadwal validitasnya",
    ),
    (
        Method::GET,
        "/v1/indikator/{id}",
        "sumber.lihat",
        64 * 1024,
        10,
        "Detail indikator: seri semua wilayah, metadata tabel/variabel BPS, jadwal, dan 10 run terakhir",
    ),
    (
        Method::GET,
        "/v1/jadwal-data",
        "sumber.lihat",
        64 * 1024,
        15,
        "Jadwal rilis & validitas tiap dataset crawler (periode terakhir, rilis berikutnya, wajib tarik)",
    ),
    (
        Method::GET,
        "/v1/dashboard/eksekutif/makro",
        "dashboard.eksekutif",
        64 * 1024,
        10,
        "Ringkasan Dewan tab Makro: indikator BPS per kelompok dengan tren, pembanding nasional, dan kab/kota",
    ),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in INDIKATOR_ROUTE_SPECS {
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
        .route("/v1/indikator", get(daftar_indikator))
        .route("/v1/indikator/{id}", get(detail_indikator))
        .route("/v1/jadwal-data", get(jadwal_data))
        .route("/v1/dashboard/eksekutif/makro", get(eksekutif_makro))
}

type Deps = Option<Extension<G1LiveDeps>>;
type Pemanggil = Option<Extension<Principal>>;

/// Observations sent for one indicator in its detail.
const MAKS_TITIK_DETAIL: i64 = 20_000;
/// Observations read for the executive summary (17 BPS keys, 25 regions, a few years).
const MAKS_TITIK_MAKRO: i64 = 50_000;
/// Points of the headline trend in the executive summary.
const MAKS_TREN: usize = 24;
/// Runs listed in an indicator detail.
const RIWAYAT_TARIK: i64 = 10;
const MAKS_Q: usize = 100;
const MAKS_ID: usize = 200;
const PESAN_TIDAK_ADA: &str = "Indikator tidak ditemukan";

fn galat_kernel(e: KernelError) -> Response {
    match e {
        KernelError::Validation(m) => galat(ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => galat(ProblemCode::NotFound, m),
        other => http_core::internal_error("indikator", other),
    }
}

/// Refuses a request without a caller (the stack authenticates bearer routes; this holds when it is not configured).
fn tanpa_pemanggil(principal: &Pemanggil) -> Option<Response> {
    principal.is_none().then(|| galat(ProblemCode::Unauthorized, "tidak terautentikasi"))
}

fn siapkan(deps: &Deps) -> Result<PgIndikatorOps, Box<Response>> {
    deps.as_ref()
        .and_then(|Extension(live)| live.ops_05_10.as_ref().map(|o| o.indikator()))
        .ok_or_else(|| Box::new(tidak_siap("indikator")))
}

/// What every answer needs besides the catalogue: today in WIB, the crawl facts per dataset, regency names.
struct Konteks {
    hari_ini: NaiveDate,
    fakta: BTreeMap<(String, String), FaktaRunDataset>,
    peta: BTreeMap<String, String>,
}

impl Konteks {
    async fn muat(ops: &PgIndikatorOps) -> Result<Self, KernelError> {
        let fakta = ops
            .fakta_run()
            .await?
            .into_iter()
            .map(|f| ((f.sumber.clone(), f.dataset.clone()), f))
            .collect();
        Ok(Self { hari_ini: hari_ini_wib(Utc::now()), fakta, peta: ops.nama_kabupaten().await? })
    }

    fn fakta_tarik(&self, sumber: &str, dataset: &str) -> FaktaTarik {
        self.fakta
            .get(&(sumber.to_string(), dataset.to_string()))
            .map(|f| FaktaTarik {
                tarik_terakhir: f.tarik_terakhir,
                status_tarik_terakhir: f.status_terakhir.clone(),
                pesan_terakhir: f.pesan_terakhir.clone(),
                tarik_berhasil_terakhir: f.tarik_berhasil_terakhir,
                pesan_segar_terakhir: f.pesan_segar_terakhir.clone(),
                jumlah_gagal: f.jumlah_gagal,
            })
            .unwrap_or_default()
    }

    fn jadwal(&self, b: &IndikatorBaris) -> Jadwal {
        let info = info_dataset(&b.sumber, &b.dataset);
        let fakta = self.fakta_tarik(&b.sumber, &b.dataset);
        hitung_jadwal(&MasukanJadwal {
            sumber: &b.sumber,
            dataset: &b.dataset,
            kunci: Some(&b.kunci),
            frekuensi: Frekuensi::dari_kode(&b.frekuensi).unwrap_or(info.frekuensi),
            periode_terakhir: b.periode_terakhir,
            fakta: &fakta,
            sla_hari: info.sla_hari,
            hari_ini: self.hari_ini,
        })
    }

    fn nama(&self, kode: &str) -> String {
        nama_wilayah(kode, &self.peta)
    }
}

fn kode_frekuensi(raw: &str) -> String {
    Frekuensi::dari_kode(raw).map_or_else(|| raw.to_string(), |f| f.kode().to_string())
}

fn id_indikator(b: &IndikatorBaris) -> String {
    format!("{}:{}", b.sumber, b.kunci)
}

/// `{nilai, nilai_sebelumnya, perubahan, jenis_perubahan}` of a figure.
fn nilai_dan_perubahan(satuan: &str, nilai: f64, sebelumnya: Option<f64>) -> Value {
    let ubah = sebelumnya.and_then(|s| perubahan(satuan, nilai, s));
    json!({
        "nilai": nilai,
        "nilai_sebelumnya": sebelumnya,
        "perubahan": ubah.map(|(v, _)| v),
        "jenis_perubahan": ubah.map(|(_, j)| j),
    })
}

fn gabung(mut dasar: Value, tambahan: Value) -> Value {
    if let (Some(d), Value::Object(t)) = (dasar.as_object_mut(), tambahan) {
        d.extend(t);
    }
    dasar
}

/// `IndikatorRingkas` of the contract.
fn ringkas_json(b: &IndikatorBaris, jadwal: &Jadwal, k: &Konteks) -> Value {
    let nilai_terakhir = match (&b.utama_kode, b.utama_periode, b.utama_nilai) {
        (Some(kode), Some(periode), Some(nilai)) => gabung(
            json!({ "wilayah_kode": kode, "wilayah_nama": k.nama(kode), "periode": periode }),
            nilai_dan_perubahan(&b.satuan, nilai, b.utama_sebelumnya),
        ),
        _ => Value::Null,
    };
    json!({
        "id": id_indikator(b),
        "sumber": b.sumber,
        "dataset": b.dataset,
        "kunci": b.kunci,
        "indikator": b.indikator,
        "nama": b.nama,
        "kategori": b.kategori,
        "satuan": b.satuan,
        "frekuensi": kode_frekuensi(&b.frekuensi),
        "tabel_sumber": {
            "domain": b.domain_bps,
            "var_id": b.var_id,
            "turvar": b.turvar,
            "judul": b.judul_tabel,
            "url": b.url_tabel,
        },
        "cakupan_wilayah": b.cakupan_wilayah,
        "jumlah_wilayah": b.cakupan_wilayah.len(),
        "jumlah_observasi": b.jumlah_observasi,
        "periode_awal": b.periode_awal,
        "periode_terakhir": b.periode_terakhir,
        "nilai_terakhir": nilai_terakhir,
        "jadwal": jadwal,
    })
}

/// Plain description of where an indicator comes from.
fn deskripsi(b: &IndikatorBaris, jadwal: &Jadwal) -> String {
    let asal = match (b.sumber.as_str(), b.var_id.as_deref()) {
        ("BPS", Some(var)) => {
            let mut s = format!("WebAPI BPS, variabel {var}");
            if let Some(d) = &b.domain_bps {
                s.push_str(&format!(" domain {d}"));
            }
            if let Some(t) = b.turvar.as_deref().filter(|t| *t != "0") {
                s.push_str(&format!(", kolom turvar {t}"));
            }
            if let Some(j) = &b.judul_tabel {
                s.push_str(&format!(" ({j})"));
            }
            s
        }
        ("BPS", None) => "WebAPI BPS; variabelnya belum tercatat karena indikator ini belum pernah ditarik".into(),
        ("BPS_TABLES", _) => match &b.judul_tabel {
            Some(j) => format!("tabel statistik BPS \"{j}\""),
            None => "tabel statistik BPS".into(),
        },
        (lain, _) => format!("sumber {lain}"),
    };
    let satuan = if b.satuan.is_empty() { String::new() } else { format!(" Satuan: {}.", b.satuan) };
    format!("{}. Sumber: {asal}, dataset {}.{satuan} Jadwal rilis: {}.", b.nama, b.dataset, jadwal.jadwal_rilis)
}

#[derive(Debug, Default, Deserialize)]
struct DaftarQuery {
    sumber: Option<String>,
    kategori: Option<String>,
    status: Option<String>,
    q: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct SaringDaftar {
    sumber: Option<String>,
    kategori: Option<String>,
    status: Option<StatusJadwal>,
    q: Option<String>,
}

fn saring_daftar(q: DaftarQuery) -> Result<SaringDaftar, KernelError> {
    let kategori: Vec<&str> = KATEGORI.iter().map(|(k, _)| *k).collect();
    let status = teks(q.status)
        .map(|s| {
            StatusJadwal::dari_kode(&s).ok_or_else(|| {
                KernelError::Validation(format!(
                    "status tidak valid; nilai yang diizinkan: {}",
                    StatusJadwal::SEMUA.map(StatusJadwal::kode).join(", ")
                ))
            })
        })
        .transpose()?;
    Ok(SaringDaftar {
        sumber: teks(q.sumber).map(|s| validate_code("sumber", &s, 1, 32).map(|s| s.to_ascii_uppercase())).transpose()?,
        kategori: teks(q.kategori)
            .map(|k| validate_enum("kategori", &k.to_ascii_uppercase(), &kategori).map(str::to_string))
            .transpose()?,
        status,
        q: teks(q.q).map(|v| normalize_single_line("q", &v, 1, MAKS_Q).map(|v| v.to_lowercase())).transpose()?,
    })
}

fn cocok_cari(b: &IndikatorBaris, q: &str) -> bool {
    [&b.nama, &b.kunci, &b.indikator].iter().any(|t| t.to_lowercase().contains(q))
}

fn ringkasan_json(r: &RingkasanJadwal, nama_total: &str, total: usize) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_else(|_| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert(nama_total.into(), json!(total));
    }
    v
}

/// `GET /v1/indikator`. The summary counts what `sumber`, `kategori` and `q` select, before `status` narrows the
/// items, so the status cards keep their numbers while one of them filters the list.
async fn daftar_indikator(deps: Deps, principal: Pemanggil, Query(q): Query<DaftarQuery>) -> Response {
    if let Some(r) = tanpa_pemanggil(&principal) {
        return r;
    }
    let saring = match saring_daftar(q) {
        Ok(s) => s,
        Err(e) => return galat_kernel(e),
    };
    let ops = match siapkan(&deps) {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let (baris, konteks) = match tokio::try_join!(ops.daftar(saring.sumber.as_deref(), None), Konteks::muat(&ops)) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let mut terpilih: Vec<(IndikatorBaris, Jadwal)> = baris
        .into_iter()
        .filter(|b| saring.kategori.as_deref().is_none_or(|k| b.kategori == k))
        .filter(|b| saring.q.as_deref().is_none_or(|q| cocok_cari(b, q)))
        .map(|b| {
            let j = konteks.jadwal(&b);
            (b, j)
        })
        .collect();
    let mut ringkasan = RingkasanJadwal::default();
    for (_, j) in &terpilih {
        ringkasan.tambah(j);
    }
    let jumlah = terpilih.len();
    terpilih.retain(|(_, j)| saring.status.is_none_or(|s| j.status == s));
    terpilih.sort_by(|(a, _), (b, _)| {
        a.sumber
            .cmp(&b.sumber)
            .then(urutan_kategori(&a.kategori).cmp(&urutan_kategori(&b.kategori)))
            .then(urutan_kunci_bps(&a.kunci).cmp(&urutan_kunci_bps(&b.kunci)))
            .then_with(|| a.nama.cmp(&b.nama))
            .then_with(|| a.kunci.cmp(&b.kunci))
    });
    ok(json!({
        "dihitung_pada": Utc::now(),
        "ringkasan": ringkasan_json(&ringkasan, "indikator", jumlah),
        "items": terpilih.iter().map(|(b, j)| ringkas_json(b, j, &konteks)).collect::<Vec<_>>(),
    }))
}

/// `<sumber>:<kunci>` of a path, or `None` when it cannot be an indicator id.
fn urai_id(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAKS_ID {
        return None;
    }
    let (sumber, kunci) = raw.split_once(':')?;
    let sumber_ok = (1..=32).contains(&sumber.len())
        && sumber.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    let kunci_ok = (1..=160).contains(&kunci.len())
        && !kunci.contains("..")
        && kunci.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'.' | b'-'));
    (sumber_ok && kunci_ok).then(|| (sumber.to_string(), kunci.to_string()))
}

/// Province first, then the nation, then the regencies by code.
fn urutan_wilayah(kode: &str) -> (u8, String) {
    let kelas = match kode {
        "11" => 0,
        KODE_NASIONAL => 1,
        _ => 2,
    };
    (kelas, kode.to_string())
}

/// `GET /v1/indikator/{id}`.
async fn detail_indikator(deps: Deps, principal: Pemanggil, Path(id): Path<String>) -> Response {
    if let Some(r) = tanpa_pemanggil(&principal) {
        return r;
    }
    let Some((sumber, kunci)) = urai_id(&id) else {
        return galat(ProblemCode::NotFound, PESAN_TIDAK_ADA);
    };
    let ops = match siapkan(&deps) {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let baris = match ops.daftar(Some(&sumber), Some(&kunci)).await {
        Ok(mut v) if !v.is_empty() => v.swap_remove(0),
        Ok(_) => return galat(ProblemCode::NotFound, PESAN_TIDAK_ADA),
        Err(e) => return galat_kernel(e),
    };
    let kunci_list = [baris.kunci.clone()];
    let hasil = tokio::try_join!(
        Konteks::muat(&ops),
        ops.observasi(&sumber, &kunci_list, MAKS_TITIK_DETAIL),
        ops.riwayat_tarik(&baris.sumber, &baris.dataset, RIWAYAT_TARIK),
    );
    let (konteks, titik, riwayat) = match hasil {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let jadwal = konteks.jadwal(&baris);

    let mut per_wilayah: BTreeMap<(u8, String), Vec<Value>> = BTreeMap::new();
    for t in &titik {
        per_wilayah
            .entry(urutan_wilayah(&t.wilayah_kode))
            .or_default()
            .push(json!({ "periode": t.periode, "nilai": t.nilai }));
    }
    let seri: Vec<Value> = per_wilayah
        .into_iter()
        .map(|((_, kode), titik)| json!({ "wilayah_kode": kode, "wilayah_nama": konteks.nama(&kode), "titik": titik }))
        .collect();
    let riwayat: Vec<Value> = riwayat
        .iter()
        .map(|r| {
            json!({
                "run_id": r.run_id,
                "mulai": r.mulai,
                "status": r.status,
                "jumlah_baru": r.jumlah_baru,
                "pesan": r.pesan,
            })
        })
        .collect();
    let mut data = ringkas_json(&baris, &jadwal, &konteks);
    if let Some(o) = data.as_object_mut() {
        o.insert("deskripsi".into(), json!(deskripsi(&baris, &jadwal)));
        o.insert("seri".into(), json!(seri));
        o.insert("riwayat_tarik".into(), json!(riwayat));
    }
    ok(data)
}

/// Name of a dataset in the schedule: the known name, a BPS table by its title (by its slug until it is published,
/// `bps_tbl_37_konsumsi_ikan` → `Tabel BPS: Konsumsi ikan`), otherwise the dataset itself.
fn nama_dataset(sumber: &str, dataset: &str, kunci: &[(IndikatorBaris, Jadwal)]) -> String {
    if sumber == "BPS_TABLES" {
        if let Some(judul) = kunci.iter().find_map(|(b, _)| b.judul_tabel.clone()) {
            return judul;
        }
        let inti = dataset.strip_prefix("bps_tbl_").unwrap_or(dataset);
        let inti = inti.split_once('_').filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit())).map_or(inti, |(_, r)| r);
        let teks = inti.replace('_', " ");
        let mut huruf = teks.chars();
        if let Some(awal) = huruf.next() {
            return format!("Tabel BPS: {}{}", awal.to_uppercase(), huruf.as_str());
        }
    }
    let info = info_dataset(sumber, dataset);
    if info.nama.is_empty() { dataset.to_string() } else { info.nama.to_string() }
}

/// `GET /v1/jadwal-data`: one row per `(sumber, dataset)` of `crawl_runs`. A dataset with published indicators takes
/// the schedule of its most urgent indicator with data; any other one is judged on its crawl runs alone.
async fn jadwal_data(deps: Deps, principal: Pemanggil) -> Response {
    if let Some(r) = tanpa_pemanggil(&principal) {
        return r;
    }
    let ops = match siapkan(&deps) {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let (baris, konteks) = match tokio::try_join!(ops.daftar(None, None), Konteks::muat(&ops)) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let mut per_dataset: BTreeMap<(String, String), Vec<(IndikatorBaris, Jadwal)>> = BTreeMap::new();
    for b in baris {
        let j = konteks.jadwal(&b);
        per_dataset.entry((b.sumber.clone(), b.dataset.clone())).or_default().push((b, j));
    }

    let mut items: Vec<(Jadwal, Value)> = Vec::new();
    for ((sumber, dataset), fakta) in &konteks.fakta {
        let kunci = per_dataset.get(&(sumber.clone(), dataset.clone())).map(Vec::as_slice).unwrap_or(&[]);
        let info = info_dataset(sumber, dataset);
        let jadwal_kunci: Vec<Jadwal> = kunci.iter().map(|(_, j)| j.clone()).collect();
        // Until the crawler has published a key of the dataset, its crawl runs are all there is to judge.
        let ada_data = jadwal_kunci.iter().any(|j| j.periode_terakhir.is_some());
        let jadwal = match paling_mendesak(&jadwal_kunci).filter(|_| ada_data) {
            Some(i) => {
                let mut j = jadwal_kunci[i].clone();
                if kunci.len() > 1
                    && let Some((b, _)) = kunci.get(i)
                {
                    j.rekomendasi = format!("{}: {}", b.nama, j.rekomendasi);
                }
                j
            }
            None => {
                let fakta_tarik = konteks.fakta_tarik(sumber, dataset);
                hitung_jadwal(&MasukanJadwal {
                    sumber,
                    dataset,
                    kunci: None,
                    frekuensi: info.frekuensi,
                    periode_terakhir: fakta.last_available_date,
                    fakta: &fakta_tarik,
                    sla_hari: info.sla_hari,
                    hari_ini: konteks.hari_ini,
                })
            }
        };
        let item = json!({
            "sumber": sumber,
            "dataset": dataset,
            "nama": nama_dataset(sumber, dataset, kunci),
            "frekuensi": info.frekuensi.kode(),
            "jumlah_indikator": kunci.len(),
            "jadwal": jadwal,
        });
        items.push((jadwal, item));
    }
    let mut ringkasan = RingkasanJadwal::default();
    for (j, _) in &items {
        ringkasan.tambah(j);
    }
    // What must be pulled first, then by status, then by source and dataset.
    items.sort_by(|(ja, a), (jb, b)| {
        jb.wajib_tarik
            .cmp(&ja.wajib_tarik)
            .then(ja.status.peringkat().cmp(&jb.status.peringkat()))
            .then_with(|| a["sumber"].as_str().cmp(&b["sumber"].as_str()))
            .then_with(|| a["dataset"].as_str().cmp(&b["dataset"].as_str()))
    });
    ok(json!({
        "dihitung_pada": Utc::now(),
        "ringkasan": ringkasan_json(&ringkasan, "dataset", items.len()),
        "items": items.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
    }))
}

fn titik_dari(obs: &[&ObservasiBaris]) -> Vec<Titik> {
    obs.iter()
        .map(|o| Titik { wilayah_kode: o.wilayah_kode.clone(), periode: o.periode, nilai: o.nilai })
        .collect()
}

/// `IndikatorEksekutif` of one BPS key with data, and the note its aggregate needs.
fn indikator_eksekutif(
    b: &IndikatorBaris,
    titik: &[Titik],
    adhk: &[Titik],
    k: &Konteks,
) -> Option<(Value, Option<String>)> {
    let utama = seri_utama(&b.kunci, titik, adhk)?;
    // A province figure computed here is rounded to two decimals; a published one is sent as BPS wrote it.
    let seri: Vec<(NaiveDate, f64)> = match utama.agregat {
        Some(_) => utama.seri.iter().map(|(p, v)| (*p, bulat2(*v))).collect(),
        None => utama.seri.clone(),
    };
    let (periode, nilai) = *seri.last()?;
    let sebelumnya = seri.len().checked_sub(2).and_then(|i| seri.get(i)).map(|(_, v)| *v);
    let pembanding = (utama.wilayah_kode != KODE_NASIONAL)
        .then(|| titik.iter().find(|t| t.wilayah_kode == KODE_NASIONAL && t.periode == periode))
        .flatten()
        .map(|t| json!({ "wilayah_kode": KODE_NASIONAL, "nama": k.nama(KODE_NASIONAL), "periode": t.periode, "nilai": t.nilai }));
    let tren: Vec<Value> = seri
        .iter()
        .skip(seri.len().saturating_sub(MAKS_TREN))
        .map(|(p, v)| json!({ "periode": p, "nilai": v }))
        .collect();
    let per_wilayah: Vec<Value> = per_kabkota(titik)
        .iter()
        .map(|t| {
            json!({
                "wilayah_kode": t.wilayah_kode,
                "wilayah_nama": k.nama(&t.wilayah_kode),
                "periode": t.periode,
                "nilai": t.nilai,
            })
        })
        .collect();
    let catatan = match utama.agregat {
        Some(Agregat::JumlahKabkota) => Some(format!(
            "PDRB provinsi = jumlah {} kab/kota (BPS tidak menerbitkan baris provinsi di tabel ini).",
            utama.jumlah_kabkota
        )),
        Some(Agregat::DihitungDariAdhk) if utama.jumlah_kabkota > 0 => Some(format!(
            "Pertumbuhan ekonomi provinsi dihitung dari jumlah PDRB ADHK {} kab/kota (y-on-y).",
            utama.jumlah_kabkota
        )),
        Some(Agregat::DihitungDariAdhk) => {
            Some("Pertumbuhan ekonomi provinsi dihitung dari PDRB ADHK provinsi (y-on-y).".to_string())
        }
        None => None,
    };
    let dasar = json!({
        "id": id_indikator(b),
        "nama": b.nama,
        "satuan": b.satuan,
        "frekuensi": kode_frekuensi(&b.frekuensi),
        "wilayah_kode": utama.wilayah_kode,
        "periode": periode,
    });
    let akhir = json!({
        "agregat": utama.agregat,
        "pembanding": pembanding,
        "tren": tren,
        "per_wilayah": per_wilayah,
        "jadwal": k.jadwal(b),
    });
    Some((gabung(gabung(dasar, nilai_dan_perubahan(&b.satuan, nilai, sebelumnya)), akhir), catatan))
}

/// `GET /v1/dashboard/eksekutif/makro`: BPS WebAPI indicators with data, grouped by category.
async fn eksekutif_makro(deps: Deps, principal: Pemanggil) -> Response {
    if let Some(r) = tanpa_pemanggil(&principal) {
        return r;
    }
    let ops = match siapkan(&deps) {
        Ok(o) => o,
        Err(r) => return *r,
    };
    let (baris, konteks) = match tokio::try_join!(ops.daftar(Some("BPS"), None), Konteks::muat(&ops)) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let baris: Vec<IndikatorBaris> = baris
        .into_iter()
        .filter(|b| b.jumlah_observasi > 0 && tampil_di_eksekutif(&b.kunci))
        .collect();
    let kunci: Vec<String> = baris.iter().map(|b| b.kunci.clone()).collect();
    let observasi = match ops.observasi("BPS", &kunci, MAKS_TITIK_MAKRO).await {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let mut per_kunci: BTreeMap<&str, Vec<&ObservasiBaris>> = BTreeMap::new();
    for o in &observasi {
        per_kunci.entry(o.kunci.as_str()).or_default().push(o);
    }
    let adhk = titik_dari(per_kunci.get("pdrb_adhk").map(Vec::as_slice).unwrap_or(&[]));

    let mut urut: Vec<&IndikatorBaris> = baris.iter().collect();
    urut.sort_by(|a, b| {
        urutan_kategori(&a.kategori)
            .cmp(&urutan_kategori(&b.kategori))
            .then(urutan_kunci_bps(&a.kunci).cmp(&urutan_kunci_bps(&b.kunci)))
            .then_with(|| a.nama.cmp(&b.nama))
    });
    let mut kelompok: Vec<(String, Vec<Value>)> = Vec::new();
    let mut catatan: Vec<String> = Vec::new();
    for b in urut {
        let titik = titik_dari(per_kunci.get(b.kunci.as_str()).map(Vec::as_slice).unwrap_or(&[]));
        let Some((item, note)) = indikator_eksekutif(b, &titik, &adhk, &konteks) else {
            continue;
        };
        if let Some(n) = note
            && !catatan.contains(&n)
        {
            catatan.push(n);
        }
        match kelompok.last_mut() {
            Some((k, isi)) if *k == b.kategori => isi.push(item),
            _ => kelompok.push((b.kategori.clone(), vec![item])),
        }
    }
    let kelompok: Vec<Value> = kelompok
        .into_iter()
        .map(|(kategori, indikator)| {
            let judul = KATEGORI.iter().find(|(k, _)| *k == kategori).map_or("Lainnya", |(_, j)| *j);
            json!({ "kategori": kategori, "judul": judul, "indikator": indikator })
        })
        .collect();
    ok(json!({ "dihitung_pada": Utc::now(), "kelompok": kelompok, "catatan": catatan }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indicator_ids_are_source_and_key() {
        assert_eq!(urai_id("BPS:ntp"), Some(("BPS".into(), "ntp".into())));
        assert_eq!(
            urai_id("BPS_TABLES:ihk_01_makanan:makanan_minuman_dan_tembakau"),
            Some(("BPS_TABLES".into(), "ihk_01_makanan:makanan_minuman_dan_tembakau".into()))
        );
        for salah in ["", "ntp", "bps:ntp", "BPS:", ":ntp", "BPS:../x", "BPS:n p", "BPS:n;p", "BPS:n\u{0}p"] {
            assert_eq!(urai_id(salah), None, "{salah:?}");
        }
        assert_eq!(urai_id(&format!("BPS:{}", "a".repeat(161))), None);
    }

    #[test]
    fn list_filters_are_validated() {
        let saring = saring_daftar(DaftarQuery {
            sumber: Some(" bps ".into()),
            kategori: Some("pertanian".into()),
            status: Some("jatuh_tempo".into()),
            q: Some(" NTP ".into()),
        })
        .unwrap();
        assert_eq!(
            saring,
            SaringDaftar {
                sumber: Some("BPS".into()),
                kategori: Some("PERTANIAN".into()),
                status: Some(StatusJadwal::JatuhTempo),
                q: Some("ntp".into()),
            }
        );
        assert_eq!(saring_daftar(DaftarQuery::default()).unwrap(), SaringDaftar::default());
        for salah in [
            DaftarQuery { status: Some("SEGAR".into()), ..Default::default() },
            DaftarQuery { kategori: Some("CUACA".into()), ..Default::default() },
            DaftarQuery { sumber: Some("BPS;DROP".into()), ..Default::default() },
            DaftarQuery { q: Some("<script>".into()), ..Default::default() },
            DaftarQuery { q: Some("x".repeat(101)), ..Default::default() },
        ] {
            assert!(matches!(saring_daftar(salah), Err(KernelError::Validation(_))));
        }
    }

    #[test]
    fn a_bps_table_is_named_by_its_slug_until_it_is_published() {
        assert_eq!(nama_dataset("BPS_TABLES", "bps_tbl_37_konsumsi_ikan", &[]), "Tabel BPS: Konsumsi ikan");
        assert_eq!(nama_dataset("BPS_TABLES", "bps_tbl_01_ihk_01_makanan", &[]), "Tabel BPS: Ihk 01 makanan");
        assert_eq!(nama_dataset("BPS", "bps_inflasi", &[]), "Inflasi & IHK (BPS WebAPI)");
        assert_eq!(nama_dataset("UJI", "ds_x", &[]), "ds_x");
    }

    #[test]
    fn a_change_is_sent_with_its_kind() {
        assert_eq!(
            nilai_dan_perubahan("indeks", 128.92, Some(128.9)),
            json!({ "nilai": 128.92, "nilai_sebelumnya": 128.9, "perubahan": 0.02, "jenis_perubahan": "PERSEN" })
        );
        assert_eq!(
            nilai_dan_perubahan("persen", 0.31, None),
            json!({ "nilai": 0.31, "nilai_sebelumnya": null, "perubahan": null, "jenis_perubahan": null })
        );
        assert_eq!(urutan_wilayah("11") < urutan_wilayah("0000"), urutan_wilayah("0000") < urutan_wilayah("1101"));
    }
}
