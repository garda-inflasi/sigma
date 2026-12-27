use garda_sdk::domain::galat::{Aksi, Galat, Jenis};

#[derive(Debug)]
pub enum AksiGalat {
    /// Sesi perlu diperbarui.
    Refresh,
    Ulangi,
    /// Nama layar dari kontrak, mis. `perbarui-aplikasi`.
    BukaLayar(String),
    Tampilkan,
}

/// Galat yang siap ditampilkan.
pub struct GalatSdk {
    pub aksi: AksiGalat,
    pub pesan: String,
    /// Kode dari server; `None` bila galatnya terjadi di ponsel.
    pub kode: Option<String>,
    pub request_id: Option<String>,
    pub coba_lagi_detik: Option<u32>,
}

impl std::fmt::Debug for GalatSdk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GalatSdk({:?}, {:?})", self.kode, self.request_id)
    }
}

impl From<Galat> for GalatSdk {
    fn from(g: Galat) -> Self {
        let aksi = match g.aksi {
            Aksi::Refresh => AksiGalat::Refresh,
            Aksi::Ulangi => AksiGalat::Ulangi,
            Aksi::BukaLayar(l) => AksiGalat::BukaLayar(l.nama().into()),
            Aksi::Tampilkan => AksiGalat::Tampilkan,
        };
        let kode = match g.jenis {
            Jenis::Server { kode, .. } => Some(kode),
            _ => None,
        };
        Self {
            aksi,
            pesan: g.pesan,
            kode,
            request_id: g.request_id,
            coba_lagi_detik: g.coba_lagi_detik,
        }
    }
}
