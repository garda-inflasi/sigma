use kernel::{RepoError, ValidationError};
use thiserror::Error;

use crate::domain::kiriman::GalatKiriman;
use crate::domain::penyelesaian::Penolakan;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HargaError {
    #[error(transparent)]
    Kiriman(#[from] GalatKiriman),
    #[error("komoditas atau pasar tidak dikenal atau tidak aktif")]
    AcuanTidakAktif,
    #[error("kode etik belum disetujui")]
    KodeEtikBelum,
    /// Also for a task of somebody else, so that its existence is not revealed.
    #[error("tugas tidak ditemukan, sudah selesai, atau bukan untuk pasar, tipe, dan komoditas ini")]
    TugasTidakCocok,
    #[error("kunci idempotensi sudah dipakai untuk kiriman lain")]
    KunciDipakaiUlang,
    /// Also for an entry of somebody else.
    #[error("entri harga tidak ditemukan")]
    EntriTidakDitemukan,
    #[error("entri ini tidak bisa diubah lagi seperti itu")]
    Ditolak(Penolakan),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

impl From<ValidationError> for HargaError {
    fn from(e: ValidationError) -> Self {
        Self::Kiriman(e.into())
    }
}
