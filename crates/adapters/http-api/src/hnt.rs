//! `/v1/harga/hnt`: the weighted national price (HNT) of the last month next to every other price the platform holds
//! for the same commodity, with the inflation and budget figures of the region.
//!
//! Every price series has one shape, so a chart or a feature builder can treat them alike and pick by `jenis`.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, Query};
use axum::response::Response;
use axum::routing::get;
use chrono::{NaiveDate, TimeDelta, Utc};
use http::Method;
use http_core::{ProblemCode, RoutePolicy, RouteTable};
use ingestion::indikator_makro::{KODE_NASIONAL, bulat2};
use ingestion::jadwal_rilis::hari_ini_wib;
use kernel::{KernelError, Principal, validate_komoditas_kode};
use postgres_primary::{HarianBaris, ProyeksiBaris, RataBaris, SaringHnt};
use prediksi::komoditas::{kode_siklus, kode_tampilan};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::umum::{galat, ok, tidak_siap};

const RUTE: &str = "/v1/harga/hnt";

pub const HNT_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[(
    Method::GET,
    RUTE,
    "harga.lihat",
    64 * 1024,
    15,
    "Perkembangan Harga Nasional Tertimbang sebulan terakhir: HNT, provinsi, survei, lapangan, proyeksi, inflasi, fiskal",
)];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in HNT_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

pub fn routes() -> Router {
    Router::new().route(RUTE, get(perkembangan))
}

const HARI_BAWAAN: i64 = 30;
const MAKS_HARI: i64 = 366;
const PROVINSI_BAWAAN: &str = "11";

#[derive(Debug, Default, Deserialize)]
struct Saringan {
    komoditas: Option<String>,
    /// Province (2 digits) or regency (4 digits).
    wilayah: Option<String>,
    hari: Option<i64>,
    sampai: Option<NaiveDate>,
}

/// Checked request; `Err` is the message for the caller.
fn periksa(q: Saringan, hari_ini: NaiveDate) -> Result<SaringHnt, String> {
    let isi = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let komoditas = isi(q.komoditas);
    if let Some(kode) = &komoditas {
        validate_komoditas_kode(kode).map_err(|_| "komoditas tidak valid".to_string())?;
    }
    let wilayah = isi(q.wilayah).unwrap_or_else(|| PROVINSI_BAWAAN.into());
    if !matches!(wilayah.len(), 2 | 4) || !wilayah.bytes().all(|b| b.is_ascii_digit()) || wilayah == KODE_NASIONAL {
        return Err("wilayah harus kode provinsi (2 digit) atau kabupaten/kota (4 digit)".into());
    }
    let hari = q.hari.unwrap_or(HARI_BAWAAN);
    if !(1..=MAKS_HARI).contains(&hari) {
        return Err(format!("hari harus 1 sampai {MAKS_HARI}"));
    }
    let sampai = q.sampai.unwrap_or(hari_ini).min(hari_ini);
    let dari = sampai.checked_sub_signed(TimeDelta::days(hari)).ok_or("tanggal di luar rentang")?;
    Ok(SaringHnt {
        provinsi: wilayah[..2].to_string(),
        kabupaten: (wilayah.len() == 4).then_some(wilayah),
        komoditas,
        dari,
        sampai,
    })
}

/// One price series of a commodity.
#[derive(Debug, Clone, PartialEq)]
struct Seri {
    jenis: &'static str,
    sumber: String,
    wilayah_kode: String,
    kode_produk: Option<String>,
    nama_produk: Option<String>,
    titik: Vec<(NaiveDate, f64, Value)>,
}

impl Seri {
    /// Change (%) from the first to the last point; none for a single day.
    fn perubahan_pct(&self) -> Option<f64> {
        let ((d0, awal, _), (d1, akhir, _)) = (self.titik.first()?, self.titik.last()?);
        (d1 > d0 && *awal > 0.0).then(|| bulat2((akhir / awal - 1.0) * 100.0))
    }

    fn json(&self) -> Value {
        let titik: Vec<Value> = self
            .titik
            .iter()
            .map(|(tanggal, harga, tambahan)| {
                let mut t = json!({ "tanggal": tanggal, "harga": bulat2(*harga) });
                if let (Some(t), Value::Object(isi)) = (t.as_object_mut(), tambahan) {
                    t.extend(isi.clone());
                }
                t
            })
            .collect();
        json!({
            "jenis": self.jenis,
            "sumber": self.sumber,
            "wilayah_kode": self.wilayah_kode,
            "kode_produk": self.kode_produk,
            "nama_produk": self.nama_produk,
            "perubahan_pct": self.perubahan_pct(),
            "titik": titik,
        })
    }
}

/// Commodities by `(master code, product code)`; the product code is only set for products outside the master.
type Kelompok = BTreeMap<(Option<String>, Option<String>), Vec<Seri>>;

fn susun(rata: Vec<RataBaris>, harian: Vec<HarianBaris>, proyeksi: Vec<ProyeksiBaris>, wilayah: &str) -> Kelompok {
    let mut out = Kelompok::new();
    let mut tambah = |kunci: (Option<String>, Option<String>), dasar: Seri, titik: (NaiveDate, f64, Value)| {
        let daftar = out.entry(kunci).or_default();
        let sama = |s: &Seri| {
            s.jenis == dasar.jenis
                && s.sumber == dasar.sumber
                && s.wilayah_kode == dasar.wilayah_kode
                && s.kode_produk == dasar.kode_produk
        };
        match daftar.iter_mut().find(|s| sama(s)) {
            Some(s) => s.titik.push(titik),
            None => daftar.push(Seri { titik: vec![titik], ..dasar }),
        }
    };
    for r in rata {
        let luar_master = r.komoditas_kode.is_none().then(|| r.kode_produk.clone());
        let jenis = if r.wilayah_kode == KODE_NASIONAL { "HNT" } else { "RATA_PROVINSI" };
        let dasar = Seri {
            jenis,
            sumber: r.sumber,
            wilayah_kode: r.wilayah_kode,
            kode_produk: Some(r.kode_produk),
            nama_produk: Some(r.nama_produk),
            titik: Vec::new(),
        };
        tambah((r.komoditas_kode, luar_master), dasar, (r.tanggal, r.harga, json!({})));
    }
    let lokal = |jenis: &'static str, sumber: String| Seri {
        jenis,
        sumber,
        wilayah_kode: wilayah.to_string(),
        kode_produk: None,
        nama_produk: None,
        titik: Vec::new(),
    };
    for h in harian {
        let jenis = if h.sumber == "LAPANGAN" { "LAPANGAN" } else { "SURVEI" };
        tambah((Some(h.komoditas_kode), None), lokal(jenis, h.sumber), (h.tanggal, h.harga, json!({ "n": h.n })));
    }
    for p in proyeksi {
        let rentang = json!({ "bawah": p.bawah.map(bulat2), "atas": p.atas.map(bulat2), "n": p.n });
        let kode = kode_tampilan(&p.komoditas_kode).to_string();
        tambah((Some(kode), None), lokal("PROYEKSI", p.cycle_id), (p.tanggal, p.harga, rentang));
    }
    out
}

/// Unweighted mean change over the commodities that have a series of `jenis`: a price signal, not official inflation.
fn rata_perubahan(kelompok: &Kelompok, jenis: &str) -> Value {
    let per_komoditas: Vec<f64> = kelompok
        .values()
        .filter_map(|seri| {
            let ubah: Vec<f64> = seri.iter().filter(|s| s.jenis == jenis).filter_map(Seri::perubahan_pct).collect();
            (!ubah.is_empty()).then(|| ubah.iter().sum::<f64>() / ubah.len() as f64)
        })
        .collect();
    let n = per_komoditas.len();
    let rata = (n > 0).then(|| bulat2(per_komoditas.iter().sum::<f64>() / n as f64));
    json!({ "perubahan_pct": rata, "jumlah_komoditas": n })
}

async fn perkembangan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<Saringan>,
) -> Response {
    if principal.is_none() {
        return galat(ProblemCode::Unauthorized, "tidak terautentikasi");
    }
    let s = match periksa(q, hari_ini_wib(Utc::now())) {
        Ok(s) => s,
        Err(m) => return galat(ProblemCode::ValidationFailed, m),
    };
    let Some(ops) = deps.as_ref().and_then(|Extension(live)| live.ops_05_10.as_ref().map(|o| o.hnt())) else {
        return tidak_siap("harga nasional tertimbang");
    };
    let muat = async {
        // A user-facing code without a published cycle has no forecast; asking for all of them would be wrong.
        let proyeksi = async {
            match s.komoditas.as_deref().map(kode_siklus) {
                Some(None) => Ok(Vec::new()),
                kode => ops.proyeksi(&s, kode.flatten()).await,
            }
        };
        tokio::try_join!(
            ops.rata_wilayah(&s),
            ops.harga_harian(&s),
            proyeksi,
            ops.inflasi(&s),
            ops.fiskal(&s),
            ops.komoditas()
        )
    };
    let (rata, harian, proyeksi, inflasi, fiskal, master) = match muat.await {
        Ok(data) => data,
        Err(e @ KernelError::Internal(_)) => return http_core::internal_error("hnt", e),
        Err(e) => return galat(ProblemCode::ValidationFailed, e.to_string()),
    };
    let wilayah = s.kabupaten.as_deref().unwrap_or(&s.provinsi);
    let hnt_terakhir = rata.iter().filter(|r| r.wilayah_kode == KODE_NASIONAL).map(|r| r.tanggal).max();
    let satuan_produk: BTreeMap<String, String> =
        rata.iter().map(|r| (r.kode_produk.clone(), r.satuan.clone())).collect();
    let kelompok = susun(rata, harian, proyeksi, wilayah);
    let komoditas: Vec<Value> = kelompok
        .iter()
        .map(|((kode, produk), seri)| {
            let induk = kode.as_ref().and_then(|k| master.iter().find(|(m, ..)| m == k));
            let nama = induk
                .map(|(_, nama, _)| nama.clone())
                .or_else(|| seri.iter().find_map(|x| x.nama_produk.clone()))
                .or_else(|| kode.clone());
            let satuan = induk
                .map(|(.., satuan)| satuan.clone())
                .or_else(|| produk.as_ref().and_then(|p| satuan_produk.get(p).cloned()));
            json!({
                "komoditas_kode": kode,
                "nama": nama,
                "satuan": satuan,
                "seri": seri.iter().map(Seri::json).collect::<Vec<_>>(),
            })
        })
        .collect();
    ok(json!({
        "dari": s.dari,
        "sampai": s.sampai,
        "wilayah_kode": wilayah,
        "provinsi_kode": s.provinsi,
        "hnt_terakhir": hnt_terakhir,
        "komoditas": komoditas,
        "inflasi": {
            "bps": inflasi.iter().map(|i| json!({
                "wilayah_kode": i.wilayah_kode, "periode": i.periode, "mtm_pct": i.inflasi_mtm,
                "yoy_pct": i.inflasi_yoy, "sumber": i.sumber,
            })).collect::<Vec<_>>(),
            "sinyal_harga": {
                "hnt": rata_perubahan(&kelompok, "HNT"),
                "provinsi": rata_perubahan(&kelompok, "RATA_PROVINSI"),
                "survei": rata_perubahan(&kelompok, "SURVEI"),
                "lapangan": rata_perubahan(&kelompok, "LAPANGAN"),
                "proyeksi": rata_perubahan(&kelompok, "PROYEKSI"),
                "metode": "Rata-rata sederhana perubahan harga antar komoditas pada rentang ini, bukan inflasi resmi",
            },
        },
        "fiskal": fiskal.iter().map(|f| json!({
            "kunci": f.kunci, "nama": f.nama, "wilayah_kode": f.wilayah_kode, "periode": f.periode,
            "nilai": bulat2(f.nilai), "satuan": f.satuan, "sumber": "DJPK",
        })).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }

    #[test]
    fn requests_default_to_the_last_month_of_aceh_and_bad_ones_are_refused() {
        let s = periksa(Saringan::default(), d(31)).unwrap();
        assert_eq!((s.dari, s.sampai, s.provinsi.as_str(), s.kabupaten), (d(1), d(31), "11", None));
        let q = |wilayah: &str, hari: i64| {
            periksa(Saringan { wilayah: Some(wilayah.into()), hari: Some(hari), ..Default::default() }, d(31))
        };
        let kota = q("1171", 7).unwrap();
        assert_eq!((kota.provinsi.as_str(), kota.kabupaten.as_deref()), ("11", Some("1171")));
        for (wilayah, hari) in [("0000", 30), ("1", 30), ("11é", 30), ("éé", 30), ("11", 0), ("11", 367)] {
            assert!(q(wilayah, hari).is_err(), "{wilayah} {hari}");
        }
        let kode = Saringan { komoditas: Some("a'; drop".into()), ..Default::default() };
        assert!(periksa(kode, d(31)).is_err());
    }

    #[test]
    fn series_are_grouped_per_commodity_and_source() {
        let rata = |kode: Option<&str>, produk: &str, wilayah: &str, day: u32, harga: f64| RataBaris {
            sumber: "SP2KP".into(),
            kode_produk: produk.into(),
            nama_produk: format!("Produk {produk}"),
            komoditas_kode: kode.map(Into::into),
            wilayah_kode: wilayah.into(),
            tanggal: d(day),
            harga,
            satuan: "kg".into(),
        };
        let harian = |sumber: &str, harga: f64| HarianBaris {
            sumber: sumber.into(),
            komoditas_kode: "BWM".into(),
            tanggal: d(2),
            harga,
            n: 3,
        };
        let kelompok = susun(
            vec![
                rata(Some("BWM"), "9", "0000", 1, 40_000.0),
                rata(Some("BWM"), "9", "0000", 2, 42_000.0),
                rata(Some("BWM"), "9", "11", 2, 41_000.0),
                rata(None, "77", "0000", 2, 10_000.0),
            ],
            vec![harian("SRC-BI", 43_000.0), harian("LAPANGAN", 44_000.0)],
            Vec::new(),
            "11",
        );
        assert_eq!(kelompok.len(), 2, "a product outside the master stands on its own");
        let bawang = &kelompok[&(Some("BWM".into()), None)];
        let jenis: Vec<&str> = bawang.iter().map(|s| s.jenis).collect();
        assert_eq!(jenis, ["HNT", "RATA_PROVINSI", "SURVEI", "LAPANGAN"]);
        assert_eq!(bawang[0].perubahan_pct(), Some(5.0));
        assert_eq!(bawang[1].perubahan_pct(), None, "one day is no change");
        assert_eq!(rata_perubahan(&kelompok, "HNT"), json!({ "perubahan_pct": 5.0, "jumlah_komoditas": 1 }));
        assert_eq!(rata_perubahan(&kelompok, "PROYEKSI")["perubahan_pct"], Value::Null);
        assert_eq!(bawang[2].json()["titik"][0], json!({ "tanggal": "2026-12-02", "harga": 43_000.0, "n": 3 }));
    }
}
