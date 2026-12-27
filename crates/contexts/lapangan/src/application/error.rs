use kernel::{KernelError, RepoError, ValidationError};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LapanganError {
    #[error("{}", .0.violation)]
    Validasi(#[from] ValidationError),
    #[error("tugas tidak ditemukan")]
    TugasTidakDitemukan,
    /// Outside the regency the caller manages, or the caller manages none.
    #[error("{0}")]
    DiLuarCakupan(&'static str),
    /// Prices were recorded for it, or it is finished.
    #[error("{0}")]
    TugasTerkunci(&'static str),
    #[error("kode etik belum tersedia")]
    KodeEtikTidakAda,
    /// The version is not the one in force; `None` when there is none.
    #[error("versi kode etik tidak ditemukan atau tidak aktif")]
    KodeEtikVersiLama { versi_aktif: Option<String> },
    #[error("entri harga tidak ditemukan")]
    EntriTidakDitemukan,
    #[error("entri sudah divalidasi atau dipublikasi, jadi fotonya tidak bisa diganti")]
    EntriTerkunci,
    #[error("ukuran foto melebihi batas 5 MB")]
    FotoTerlaluBesar,
    /// Not one of the accepted formats, judged by the content.
    #[error("{0}")]
    FotoFormat(KernelError),
    #[error("foto tidak bisa dibaca atau dimensinya terlalu besar")]
    FotoRusak,
    #[error("foto bukti tidak ditemukan")]
    FotoTidakAda,
    /// The photo is recorded but its file is gone.
    #[error("berkas foto tidak ditemukan di penyimpanan")]
    BerkasFotoTidakAda,
    #[error(transparent)]
    Repo(#[from] RepoError),
}
