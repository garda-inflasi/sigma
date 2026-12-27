use std::sync::Arc;

use flutter_rust_bridge::{DartFnFuture, frb};
use serde_json::json;

use crate::brankas_dart::BrankasDart;
use crate::inti::Inti;

/// Pegangan milik satu isolate; intinya satu per proses.
#[frb(opaque)]
pub struct Sdk {
    #[frb(ignore)]
    inti: Arc<Inti>,
    #[frb(ignore)]
    brankas: BrankasDart,
}

/// Bukti untuk B4: `alamat` sama dan `pid` sama berarti satu SDK.
pub struct Jejak {
    pub pid: u32,
    pub alamat: String,
    pub jumlah_refresh: u32,
}

#[frb(init)]
pub fn init_app() {}

impl Sdk {
    #[frb(sync)]
    pub fn buka(
        basis: String,
        folder: String,
        platform: String,
        device_id: String,
        baca: impl Fn(String) -> DartFnFuture<Option<String>> + Send + Sync + 'static,
        tulis: impl Fn(String, String) -> DartFnFuture<bool> + Send + Sync + 'static,
    ) -> Result<Sdk, String> {
        let inti = Inti::bersama(basis, folder, platform, device_id)?;
        let brankas = BrankasDart::baru(baca, tulis);
        Ok(Sdk { inti, brankas })
    }

    #[frb(sync)]
    pub fn jejak(&self) -> Jejak {
        Jejak {
            pid: std::process::id(),
            alamat: self.inti.alamat(),
            jumlah_refresh: self.inti.jumlah_refresh(),
        }
    }

    pub async fn cek_jaringan(&self) -> Result<u16, String> {
        self.inti.cek_jaringan().await
    }

    pub async fn versi_cipher(&self) -> Result<String, String> {
        self.inti.versi_cipher(&self.brankas).await
    }

    pub async fn masuk(&self, email: String, sandi: String) -> Result<(), String> {
        self.inti.masuk(&self.brankas, &email, &sandi).await
    }

    pub async fn simpan_harga(&self, pasar_id: String, komoditas_id: String, harga: i64) -> Result<String, String> {
        let isi = json!({
            "local_id": uuid::Uuid::new_v4(), "pasar_id": pasar_id, "komoditas_id": komoditas_id,
            "tipe": "ECERAN", "harga": harga, "dicatat_pada": chrono::Utc::now(), "ada_foto": false,
        });
        self.inti.simpan_harga(&self.brankas, isi).await
    }

    pub async fn jumlah_menunggu(&self) -> Result<u32, String> {
        self.inti.jumlah_menunggu(&self.brankas).await
    }

    pub async fn sinkronkan(&self, paksa_refresh: bool) -> Result<Vec<String>, String> {
        if paksa_refresh {
            self.inti.paksa_refresh(&self.brankas).await?;
        }
        self.inti.sinkronkan(&self.brankas).await
    }

    pub async fn uji_serentak(&self, n: u32) -> Result<u32, String> {
        self.inti.uji_serentak(&self.brankas, n).await
    }
}
