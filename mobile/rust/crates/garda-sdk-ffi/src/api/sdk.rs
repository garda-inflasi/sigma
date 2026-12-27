use std::sync::Arc;

use flutter_rust_bridge::frb;

use super::galat::GalatSdk;
use crate::rakitan::Rakitan;

/// Pegangan milik satu isolate. Isinya satu per proses, jadi layar dan tugas latar memakai SDK yang sama.
#[frb(opaque)]
pub struct Sdk {
    #[frb(ignore)]
    rakitan: Arc<Rakitan>,
}

impl std::fmt::Debug for Sdk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sdk")
    }
}

#[derive(Debug)]
pub struct VersiAplikasi {
    pub is_wajib_perbarui: bool,
    /// Tautan toko; `None` bila aplikasinya belum ada di toko.
    pub tautan_toko: Option<String>,
}

impl Sdk {
    /// `folder` adalah folder pribadi aplikasi. Panggilan berikutnya di proses yang sama memakai pengaturan yang pertama.
    #[frb(sync)]
    pub fn buka(basis: String, folder: String, versi_aplikasi: String) -> Result<Sdk, GalatSdk> {
        Ok(Sdk {
            rakitan: Rakitan::bersama(basis, folder, versi_aplikasi)?,
        })
    }

    pub async fn cek_versi(&self) -> Result<VersiAplikasi, GalatSdk> {
        let v = self.rakitan.cek_versi.jalankan().await?;
        Ok(VersiAplikasi {
            is_wajib_perbarui: v.force_update,
            tautan_toko: v.store_url,
        })
    }
}
