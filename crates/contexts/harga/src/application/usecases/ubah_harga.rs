use std::sync::Arc;

use async_trait::async_trait;
use kernel::Clock;

use super::periksa::{periksa, rincian_konflik};
use crate::application::HargaError;
use crate::application::ports::inbound::{EntriDiubah, UbahHarga, UbahHargaCommand};
use crate::application::ports::outbound::{HargaBaru, HargaUow, JejakPerubahan};
use crate::domain::bentrok::cari_bentrok;
use crate::domain::kiriman::HargaRupiah;
use crate::domain::penyelesaian::{Alasan, Langkah, PermintaanUbah};
use crate::domain::status::StatusEntri;

pub(super) struct UbahHargaService {
    pub(super) uow: Arc<dyn HargaUow>,
    pub(super) clock: Arc<dyn Clock>,
}

#[async_trait]
impl UbahHarga for UbahHargaService {
    #[tracing::instrument(name = "ubah_harga", skip_all, fields(entri_id = %cmd.id))]
    async fn jalankan(&self, cmd: UbahHargaCommand) -> Result<EntriDiubah, HargaError> {
        let (petugas, id) = (cmd.petugas_id, cmd.id);
        let alasan = Alasan::parse(&cmd.alasan)?;
        let harga = HargaRupiah::parse(cmd.harga)?;

        let mut tx = self.uow.mulai().await?;
        // The row first: a validator who is deciding right now is waited for, and then seen.
        let entri = tx.kunci_entri(petugas, id).await?;
        let mut entri = entri.ok_or(HargaError::EntriTidakDitemukan)?;
        let lama = tx.perubahan_terakhir(petugas, id).await?;
        let (dari, harga_lama) = (entri.entri.status, entri.kiriman.isi.harga);
        let minta = PermintaanUbah {
            versi: cmd.versi,
            harga,
            alasan: &alasan,
        };
        let langkah = minta.putuskan(dari, entri.entri.versi, harga_lama.nilai(), lama.as_ref());
        if langkah.map_err(HargaError::Ditolak)? == Langkah::SudahBegitu {
            return Ok(entri.into());
        }

        entri.kiriman.isi.harga = harga;
        let (isi, kiriman) = (&entri.kiriman.isi, &entri.kiriman);
        tx.kunci_bentrok(isi).await?;
        let acuan = tx.acuan(&isi.pasar_id, &isi.komoditas_kode).await?;
        let acuan = acuan.ok_or(HargaError::AcuanTidakAktif)?;
        let kabupaten = &acuan.kabupaten_kode;
        let data = tx.data_periksa(kiriman, kabupaten, Some(id)).await?;
        let mut cek = periksa(isi, kiriman.foto_menyusul, &acuan, data);
        let kandidat = tx.pembanding(isi, petugas).await?;
        // Marked for the validator, not sent back as a conflict: the officer has looked at it and decided.
        if let Some(p) = cari_bentrok(isi.harga.nilai(), isi.dicatat_pada, kandidat) {
            cek.flag.bentrok = true;
            let rincian = rincian_konflik(tx.as_mut(), isi, kabupaten, &p, self.clock.now()).await?;
            cek.flag.konflik = Some(rincian);
        }

        let baru = HargaBaru {
            dari,
            harga,
            alasan: &alasan,
            cek: &cek,
        };
        entri.entri.versi = tx.ubah_harga(petugas, id, &baru).await?;
        entri.entri.status = StatusEntri::Diajukan;
        let jejak = JejakPerubahan::Harga {
            status: dari,
            dari: harga_lama,
            ke: harga,
            alasan: &alasan,
        };
        tx.audit_perubahan(&cmd.pelaku, petugas, id, &jejak).await?;
        tx.commit().await?;
        Ok(entri.into())
    }
}
