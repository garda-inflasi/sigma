use std::sync::Arc;

use async_trait::async_trait;

use crate::application::LapanganError;
use crate::application::ports::inbound::{FotoTerbaca, Peminta, UnduhFoto, UnduhFotoQuery};
use crate::application::ports::outbound::{FotoQueries, PengolahGambar, PenyimpananFoto};
use crate::domain::foto::{AksesFoto, Foto, Ukuran, kunci_thumb};

pub(super) struct UnduhFotoService {
    pub(super) queries: Arc<dyn FotoQueries>,
    pub(super) penyimpanan: Arc<dyn PenyimpananFoto>,
    pub(super) gambar: Arc<dyn PengolahGambar>,
}

impl UnduhFotoService {
    async fn asli(&self, foto: &Foto) -> Result<Vec<u8>, LapanganError> {
        let isi = self.penyimpanan.ambil(&foto.kunci).await?;
        isi.ok_or(LapanganError::BerkasFotoTidakAda)
    }

    /// Photos from before there were thumbnails get theirs the first time it is asked for.
    async fn thumb(&self, foto: &Foto) -> Result<Vec<u8>, LapanganError> {
        let kunci = kunci_thumb(&foto.kunci);
        if let Some(ada) = self.penyimpanan.ambil(&kunci).await? {
            return Ok(ada);
        }
        let asli = self.asli(foto).await?;
        let thumb = self.gambar.thumbnail(asli.into()).await?;
        let thumb = thumb.ok_or(LapanganError::FotoRusak)?;
        if let Err(e) = self.penyimpanan.simpan(&kunci, thumb.as_slice().into()).await {
            tracing::warn!(galat = %e, "thumbnail tidak tersimpan; dibuat lagi saat diminta");
        }
        Ok(thumb)
    }
}

#[async_trait]
impl UnduhFoto for UnduhFotoService {
    #[tracing::instrument(name = "unduh_foto", skip_all, fields(entri_id = query.entri_id))]
    async fn jalankan(&self, query: UnduhFotoQuery) -> Result<FotoTerbaca, LapanganError> {
        let akses = match query.peminta {
            Peminta::Pemilik(id) => AksesFoto::milik(id),
            Peminta::Validator(id) => AksesFoto::dalam(id, self.queries.cakupan(id).await?),
            Peminta::Akses(a) => a,
        };
        let foto = self.queries.foto(query.entri_id, &akses).await?;
        let foto = foto.ok_or(LapanganError::FotoTidakAda)?;
        let tag = foto.tag(query.ukuran);
        let isi = if query.sudah_punya.iter().any(|t| *t == tag || t == "*") {
            None
        } else {
            Some(match query.ukuran {
                Ukuran::Asli => self.asli(&foto).await?,
                Ukuran::Thumb => self.thumb(&foto).await?,
            })
        };
        let mime = match query.ukuran {
            Ukuran::Asli => foto.mime,
            Ukuran::Thumb => "image/jpeg".into(),
        };
        Ok(FotoTerbaca { mime, tag, isi })
    }
}
