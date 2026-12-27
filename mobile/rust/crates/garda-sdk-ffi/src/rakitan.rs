use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use garda_sdk::application::usecases::cek_versi::CekVersi;
use garda_sdk::application::usecases::klien::Klien;
use garda_sdk::domain::galat::Galat;
use garda_sdk_adapters::jam::{IdAcak, JamSistem};
use garda_sdk_adapters::simpanan::id_pemasangan;
use garda_sdk_adapters::transport::{HttpTransport, KonfigurasiHttp};

const PLATFORM: &str = if cfg!(target_os = "ios") { "ios" } else { "android" };

/// Use case dengan adapter sungguhannya.
pub struct Rakitan {
    pub cek_versi: CekVersi,
}

static BERSAMA: Mutex<Option<Arc<Rakitan>>> = Mutex::new(None);

impl Rakitan {
    pub fn bersama(basis: String, folder: String, versi_aplikasi: String) -> Result<Arc<Self>, Galat> {
        let mut ada = BERSAMA.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = &*ada {
            return Ok(r.clone());
        }
        let id_perangkat = id_pemasangan(Path::new(&folder))?;
        let http = HttpTransport::baru(&KonfigurasiHttp {
            basis,
            versi_aplikasi,
            platform: PLATFORM,
            id_perangkat,
        })?;
        let klien = Arc::new(Klien::baru(Arc::new(http), Arc::new(JamSistem), Arc::new(IdAcak)));
        let r = Arc::new(Self {
            cek_versi: CekVersi {
                klien,
                platform: PLATFORM,
            },
        });
        *ada = Some(r.clone());
        Ok(r)
    }
}
