//! Router of `api-mobile`, exposed for `main.rs` and the integration tests.
#![allow(deprecated)]

pub mod config;

use std::sync::Arc;

use axum::Router;
use http_api::G1LiveDeps;
use http_mobile::UseCases;
use http_mobile::sinkron::Sinkron;
use http_mobile::versi::KebijakanVersi;
use http_wiring::use_cases::lengkapi;
use http_wiring::{Kontrak, Opsi, beban_akun, tumpuk};

pub fn susun(deps: G1LiveDeps, opsi: Opsi, versi: KebijakanVersi) -> Result<Router, String> {
    let versi = Arc::new(versi);
    let deps = lengkapi(deps);
    let uc = UseCases {
        harga: deps.harga.clone(),
        lapangan: deps.lapangan.clone(),
        identitas: deps.identitas.clone(),
        notifikasi: deps.notifikasi.clone(),
        sinkron: Sinkron {
            beban: beban_akun(&deps, opsi.batas, opsi.batas_web),
            metrics: opsi.metrics.clone(),
        },
    };
    let rute = http_mobile::rute_mobile(Arc::clone(&versi), uc);
    let opsi = Opsi {
        kontrak: Kontrak {
            periksa_awal: Some(http_mobile::periksa_awal(
                http_mobile::tabel(&rute)?,
                versi,
                opsi.metrics.clone(),
            )),
            tulis_galat: Some(http_mobile::tulis_galat()),
        },
        ..opsi
    };
    let table = http_mobile::tabel(&rute)?;
    Ok(tumpuk(http_mobile::router(rute)?, table, deps, opsi))
}

/// Contents of `openapi/mobile.json`.
pub fn openapi() -> Result<String, serde_json::Error> {
    let rute = http_mobile::rute_mobile(Arc::default(), UseCases::default());
    Ok(serde_json::to_string_pretty(&http_mobile::openapi::dokumen(&rute)?)? + "\n")
}
