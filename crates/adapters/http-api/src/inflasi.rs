//! `/v1/inflasi`: monthly and annual inflation of the province, the five BPS inflation cities of Aceh and the nation
//! since 2019, with the forecast of the months BPS has not published yet.

use std::collections::HashMap;
use std::time::Duration;

use axum::Router;
use axum::extract::Extension;
use axum::response::Response;
use axum::routing::get;
use chrono::Utc;
use http::Method;
use http_core::{ProblemCode, RoutePolicy, RouteTable};
use ingestion::inflasi_kota::{SeriInflasi, susun};
use ingestion::jadwal_rilis::{Frekuensi, hari_ini_wib, tanggal_rilis_bps};
use kernel::Principal;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::umum::{galat, ok, tidak_siap};

const RUTE: &str = "/v1/inflasi";

pub const INFLASI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[(
    Method::GET,
    RUTE,
    "dashboard.eksekutif",
    64 * 1024,
    15,
    "Inflasi bulanan dan tahunan kota inflasi Aceh sejak 2019, dengan prediksi bulan yang belum dirilis BPS",
)];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in INFLASI_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

pub fn routes() -> Router {
    Router::new().route(RUTE, get(inflasi))
}

/// Newest month of the city table, the month after it, and when BPS should publish that one.
fn rilis(seri: &[SeriInflasi]) -> Value {
    let akhir = seri
        .iter()
        .filter(|s| s.kode.len() == 4 && s.kode.starts_with("11"))
        .filter_map(|s| s.bulanan.last().map(|t| t.periode))
        .min();
    let berikut = akhir.and_then(|p| p.checked_add_months(chrono::Months::new(1)));
    let perkiraan = berikut.and_then(|p| tanggal_rilis_bps("inflasi_mtm_kota", Frekuensi::Bulanan, p));
    json!({ "periode_terakhir": akhir, "periode_berikutnya": berikut, "perkiraan_rilis": perkiraan })
}

async fn inflasi(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    if principal.is_none() {
        return galat(ProblemCode::Unauthorized, "tidak terautentikasi");
    }
    let Some(ops) = deps
        .as_ref()
        .and_then(|Extension(live)| live.ops_05_10.as_ref().map(|o| o.inflasi_ops()))
    else {
        return tidak_siap("inflasi");
    };
    let (observasi, prediksi, riwayat, konteks) = match tokio::try_join!(
        ops.observasi(),
        ops.prediksi(),
        ops.riwayat_prediksi(),
        ops.konteks()
    ) {
        Ok(data) => data,
        Err(e) => return http_core::internal_error("inflasi", e),
    };
    let seri = susun(&observasi);
    let nama: HashMap<&str, &str> = konteks
        .komoditas
        .iter()
        .map(|(k, n)| (k.as_str(), n.as_str()))
        .collect();
    let prediksi: Vec<Value> = prediksi
        .iter()
        .map(|p| {
            let mut v = json!(p);
            for f in v["faktor"].as_array_mut().into_iter().flatten() {
                let kode = f["komoditas_kode"].as_str().unwrap_or_default().to_string();
                f["nama"] = json!(nama.get(kode.as_str()).copied().unwrap_or(&kode));
            }
            v
        })
        .collect();
    let mut rilis = rilis(&seri);
    rilis["ditarik_pada"] = json!(konteks.ditarik_pada);
    ok(json!({
        "hari_ini": hari_ini_wib(Utc::now()),
        "rilis": rilis,
        "sasaran": konteks.sasaran.iter().map(|(tahun, bawah, atas)| json!({
            "tahun": tahun, "bawah": bawah, "atas": atas,
        })).collect::<Vec<_>>(),
        "wilayah": seri,
        "prediksi": prediksi,
        "riwayat_prediksi": riwayat,
    }))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn the_next_release_follows_the_city_that_is_furthest_behind() {
        let o = |w: &str, m: u32| {
            (
                "inflasi_mtm_kota".to_string(),
                w.to_string(),
                NaiveDate::from_ymd_opt(2026, m, 1).unwrap(),
                0.1,
            )
        };
        let r = rilis(&susun(&[
            o("1171", 10),
            o("1171", 11),
            o("1174", 10),
            o("1174", 11),
            o("0000", 12),
        ]));
        assert_eq!(
            r,
            json!({ "periode_terakhir": "2026-11-01", "periode_berikutnya": "2026-12-01", "perkiraan_rilis": "2027-01-05" })
        );
        let r = rilis(&susun(&[o("1171", 11), o("1174", 10)]));
        assert_eq!(r["periode_terakhir"], "2026-10-01");
        assert_eq!(rilis(&[])["periode_terakhir"], Value::Null);
    }
}
