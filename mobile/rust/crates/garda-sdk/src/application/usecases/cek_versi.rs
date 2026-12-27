use std::sync::Arc;

use super::klien::Klien;
use crate::application::ports::{Metode, Permintaan};
use crate::domain::galat::Galat;
use crate::kontrak::tipe::DataVersiDto;

/// Versi yang masih didukung server. Tidak butuh sesi.
#[derive(Debug, Clone)]
pub struct CekVersi {
    pub klien: Arc<Klien>,
    /// `android` atau `ios`.
    pub platform: &'static str,
}

impl CekVersi {
    pub async fn jalankan(&self) -> Result<DataVersiDto, Galat> {
        let kueri = vec![("platform", self.platform.to_owned())];
        let p = Permintaan {
            kueri,
            ..Permintaan::baru(Metode::Get, "/v1/app/version")
        };
        self.klien.minta(&p).await?.baca()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::usecases::tiruan::{Lingkungan, balasan};

    #[tokio::test]
    async fn a_missing_store_link_is_not_an_error() {
        let isi = json!({"data": {"force_update": true, "min_version": "1.2.0", "store_url": null}});
        let l = Lingkungan::baru([Ok(balasan(200, &isi))]);
        let v = CekVersi {
            klien: l.klien.clone(),
            platform: "android",
        }
        .jalankan()
        .await
        .unwrap();
        assert!(v.force_update && v.store_url.is_none());
        assert_eq!(l.transport.terakhir().kueri, [("platform", "android".to_owned())]);
    }
}
