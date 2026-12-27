use std::sync::Arc;

use async_trait::async_trait;
use kernel::RepoError;
use sha2::{Digest, Sha256};

use crate::application::LapanganError;
use crate::application::ports::inbound::{FotoTercatat, UnggahFoto, UnggahFotoCommand};
use crate::application::ports::outbound::{FotoBaru, FotoQueries, FotoUow, PengolahGambar, PenyimpananFoto};
use crate::domain::foto::{Foto, Putusan, kunci_thumb};
use crate::{MAX_PHOTO_BYTES, new_safe_photo_key, sniff_image_magic_bytes};

pub(super) struct UnggahFotoService {
    pub(super) queries: Arc<dyn FotoQueries>,
    pub(super) uow: Arc<dyn FotoUow>,
    pub(super) penyimpanan: Arc<dyn PenyimpananFoto>,
    pub(super) gambar: Arc<dyn PengolahGambar>,
}

impl UnggahFotoService {
    /// `None` when the photo has to be stored.
    fn putusan(&self, putusan: Putusan) -> Result<Option<FotoTercatat>, LapanganError> {
        match putusan {
            Putusan::Terima => Ok(None),
            Putusan::Ulangan(foto) => Ok(Some(self.tercatat(foto, false))),
            Putusan::Terkunci => Err(LapanganError::EntriTerkunci),
        }
    }

    fn tercatat(&self, foto: Foto, is_baru: bool) -> FotoTercatat {
        FotoTercatat {
            foto,
            penyimpanan: self.penyimpanan.nama(),
            is_baru,
        }
    }

    async fn simpan(&self, kunci: &str, foto: Arc<[u8]>, thumb: Option<Vec<u8>>) -> Result<(), RepoError> {
        if let Some(t) = thumb {
            self.penyimpanan.simpan(&kunci_thumb(kunci), t.into()).await?;
        }
        self.penyimpanan.simpan(kunci, foto).await
    }

    /// Best effort; the storage logs a failure.
    async fn hapus(&self, kunci: &str) {
        let _ = self.penyimpanan.hapus(kunci).await;
        let _ = self.penyimpanan.hapus(&kunci_thumb(kunci)).await;
    }

    async fn catat(&self, cmd: &UnggahFotoCommand, baru: &FotoBaru) -> Result<FotoTercatat, LapanganError> {
        let mut tx = self.uow.mulai().await?;
        let entri = tx.kunci_entri(cmd.entri_id, cmd.petugas_id).await?;
        let entri = entri.ok_or(LapanganError::EntriTidakDitemukan)?;
        if let Some(ada) = self.putusan(entri.putuskan(&baru.checksum))? {
            return Ok(ada);
        }
        let id = tx.tambah(cmd.entri_id, baru).await?;
        tx.audit(&cmd.pelaku, cmd.petugas_id, cmd.entri_id, id, baru)
            .await?;
        tx.commit().await?;
        let foto = Foto {
            id,
            kunci: baru.kunci.clone(),
            mime: baru.mime.into(),
            checksum: baru.checksum.clone(),
        };
        Ok(self.tercatat(foto, true))
    }

    /// Objects of a photo that was not recorded are removed. After a lost connection the commit may have succeeded all
    /// the same; then the row decides, and without an answer the objects stay: a leftover is better than lost evidence.
    async fn bereskan(
        &self,
        cmd: &UnggahFotoCommand,
        baru: &FotoBaru,
        galat: LapanganError,
    ) -> Result<FotoTercatat, LapanganError> {
        if matches!(galat, LapanganError::Repo(_)) {
            match self.queries.entri(cmd.entri_id, cmd.petugas_id).await {
                Ok(entri) => {
                    let terakhir = entri.and_then(|e| e.terakhir);
                    if let Some(foto) = terakhir.filter(|f| f.kunci == baru.kunci) {
                        return Ok(self.tercatat(foto, true));
                    }
                }
                Err(_) => {
                    tracing::warn!(kunci = %baru.kunci, "nasib foto tidak diketahui; objeknya dibiarkan");
                    return Err(galat);
                }
            }
        }
        self.hapus(&baru.kunci).await;
        Err(galat)
    }
}

#[async_trait]
impl UnggahFoto for UnggahFotoService {
    #[tracing::instrument(name = "unggah_foto", skip_all, fields(entri_id = cmd.entri_id))]
    async fn jalankan(&self, cmd: UnggahFotoCommand) -> Result<FotoTercatat, LapanganError> {
        if cmd.isi.len() > MAX_PHOTO_BYTES {
            return Err(LapanganError::FotoTerlaluBesar);
        }
        let format = sniff_image_magic_bytes(&cmd.isi).map_err(LapanganError::FotoFormat)?;
        let checksum = format!("{:x}", Sha256::digest(&cmd.isi));
        let entri = self.queries.entri(cmd.entri_id, cmd.petugas_id).await?;
        let entri = entri.ok_or(LapanganError::EntriTidakDitemukan)?;
        if let Some(ada) = self.putusan(entri.putuskan(&checksum))? {
            return Ok(ada);
        }
        let thumb = if cmd.wajib_terbaca {
            let t = self.gambar.thumbnail(cmd.isi.clone()).await?;
            Some(t.ok_or(LapanganError::FotoRusak)?)
        } else {
            None
        };

        let baru = FotoBaru {
            kunci: new_safe_photo_key(format),
            mime: format.mime(),
            ukuran: cmd.isi.len(),
            checksum,
        };
        if let Err(e) = self.simpan(&baru.kunci, cmd.isi.clone(), thumb).await {
            self.hapus(&baru.kunci).await;
            return Err(e.into());
        }
        match self.catat(&cmd, &baru).await {
            Ok(tercatat) => {
                if !tercatat.is_baru {
                    self.hapus(&baru.kunci).await;
                }
                Ok(tercatat)
            }
            Err(e) => self.bereskan(&cmd, &baru, e).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use kernel::Principal;
    use uuid::Uuid;

    use super::*;
    use crate::testing::{Gagal, LapanganMemori};

    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 1];
    const PETUGAS: Uuid = Uuid::from_u128(1);

    fn cmd(entri_id: i64, petugas_id: Uuid, isi: &[u8]) -> UnggahFotoCommand {
        UnggahFotoCommand {
            entri_id,
            petugas_id,
            pelaku: Principal {
                user_id: petugas_id.to_string(),
                role: "OPS_MAHASISWA".into(),
                permissions: vec![],
                session_id: None,
                password_change_required: false,
                mfa_setup_required: false,
                impersonation: None,
                authenticated_at: DateTime::UNIX_EPOCH,
            },
            isi: isi.into(),
            wajib_terbaca: true,
        }
    }

    fn rakit() -> (LapanganMemori, UnggahFotoService) {
        let m = LapanganMemori::default();
        m.isi().entri_foto.insert(7, (PETUGAS, "DIAJUKAN".into(), vec![]));
        let a = Arc::new(m.clone());
        let uc = UnggahFotoService {
            queries: a.clone(),
            uow: a.clone(),
            penyimpanan: a.clone(),
            gambar: a,
        };
        (m, uc)
    }

    fn jumlah(m: &LapanganMemori) -> (usize, usize, usize) {
        let isi = m.isi();
        (isi.entri_foto[&7].2.len(), isi.objek.len(), isi.audit)
    }

    #[tokio::test]
    async fn a_photo_is_stored_once_and_nothing_is_stored_for_a_refused_one() {
        let (m, uc) = rakit();
        let besar = vec![0xFF; MAX_PHOTO_BYTES + 1];
        for (cmd, galat) in [
            (cmd(7, PETUGAS, &besar), LapanganError::FotoTerlaluBesar),
            (
                cmd(7, Uuid::from_u128(2), JPEG),
                LapanganError::EntriTidakDitemukan,
            ),
            (cmd(8, PETUGAS, JPEG), LapanganError::EntriTidakDitemukan),
            (cmd(7, PETUGAS, &[0xFF, 0xD8, 0xFF, 0]), LapanganError::FotoRusak),
        ] {
            assert_eq!(uc.jalankan(cmd).await, Err(galat));
        }
        let svg = uc.jalankan(cmd(7, PETUGAS, b"<svg/>")).await;
        assert!(matches!(svg, Err(LapanganError::FotoFormat(_))));
        assert_eq!(jumlah(&m), (0, 0, 0));

        let pertama = uc.jalankan(cmd(7, PETUGAS, JPEG)).await.unwrap();
        let lagi = uc.jalankan(cmd(7, PETUGAS, JPEG)).await.unwrap();
        assert_eq!((pertama.is_baru, lagi.is_baru), (true, false));
        assert_eq!(lagi.foto, pertama.foto);
        assert_eq!(jumlah(&m), (1, 2, 1));

        m.isi().entri_foto.get_mut(&7).unwrap().1 = "DIVALIDASI".into();
        let ganti = uc.jalankan(cmd(7, PETUGAS, &[0xFF, 0xD8, 0xFF, 2])).await;
        assert_eq!(ganti, Err(LapanganError::EntriTerkunci));
        assert_eq!(jumlah(&m), (1, 2, 1));
    }

    #[tokio::test]
    async fn objects_follow_what_the_database_recorded() {
        for (gagal, hasil, jejak) in [
            (Gagal::Simpan, false, (0, 0, 0)),
            (Gagal::Catat, false, (0, 0, 0)),
            // The answer to the commit was lost, but the row is there.
            (Gagal::JawabanCommit, true, (1, 2, 1)),
            // Nobody can tell: the objects stay.
            (Gagal::CatatLaluMati, false, (0, 2, 0)),
        ] {
            let (m, uc) = rakit();
            m.isi().gagal = Some(gagal);
            let b = uc.jalankan(cmd(7, PETUGAS, JPEG)).await;
            assert_eq!(b.is_ok(), hasil, "{gagal:?}");
            assert_eq!(jumlah(&m), jejak, "{gagal:?}");
            m.isi().gagal = None;
            assert!(uc.jalankan(cmd(7, PETUGAS, JPEG)).await.is_ok(), "{gagal:?}");
        }
    }
}
