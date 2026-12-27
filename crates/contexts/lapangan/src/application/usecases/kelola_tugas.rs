//! Tasks as their coordinator makes them.

use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, ValidationError};
use uuid::Uuid;

use crate::application::LapanganError;
use crate::application::ports::inbound::{
    BuatTugas, BuatTugasCommand, HasilBuat, PenerimaTugas, UbahTugas, UbahTugasCommand,
};
use crate::application::ports::outbound::{KelolaTugasTx, KelolaTugasUow, Penerima, PenerimaQueries};
use crate::domain::tugas::{Cakupan, RencanaTugas, TugasId};

const MAKS_PETUGAS: usize = 100;
const TANPA_WILAYAH: LapanganError =
    LapanganError::DiLuarCakupan("akun ini tidak mengelola tugas di wilayah mana pun");

pub(super) struct BuatTugasService {
    pub(super) uow: Arc<dyn KelolaTugasUow>,
    pub(super) clock: Arc<dyn Clock>,
}

pub(super) struct UbahTugasService {
    pub(super) uow: Arc<dyn KelolaTugasUow>,
    pub(super) clock: Arc<dyn Clock>,
}

pub(super) struct PenerimaTugasService {
    pub(super) queries: Arc<dyn PenerimaQueries>,
}

/// Regency the caller is limited to, `None` for the whole province.
fn wilayah(c: &Cakupan) -> Result<Option<&str>, LapanganError> {
    match (c.semua, c.kabupaten_kode.as_deref()) {
        (true, _) => Ok(None),
        (false, Some(kode)) => Ok(Some(kode)),
        (false, None) => Err(TANPA_WILAYAH),
    }
}

async fn periksa_pasar(
    tx: &mut dyn KelolaTugasTx,
    pasar_id: &str,
    wilayah: Option<&str>,
) -> Result<(), LapanganError> {
    let Some(kabupaten) = tx.kabupaten_pasar(pasar_id).await? else {
        return Err(ValidationError::new("pasar_id", "pasar tidak ditemukan atau tidak aktif").into());
    };
    if wilayah.is_some_and(|w| w != kabupaten) {
        return Err(LapanganError::DiLuarCakupan("pasar berada di luar wilayah Anda"));
    }
    Ok(())
}

async fn periksa_komoditas(tx: &mut dyn KelolaTugasTx, kode: &[String]) -> Result<(), LapanganError> {
    let aktif = tx.komoditas_aktif(kode).await?;
    match kode.iter().find(|k| !aktif.contains(k)) {
        Some(_) => {
            Err(ValidationError::new("komoditas", "ada komoditas yang tidak dikenal atau tidak aktif").into())
        }
        None => Ok(()),
    }
}

/// One answer for every reason, so that accounts elsewhere are not revealed.
async fn periksa_petugas(
    tx: &mut dyn KelolaTugasTx,
    ids: &[Uuid],
    wilayah: Option<&str>,
    field: &'static str,
) -> Result<(), LapanganError> {
    let sah = tx.penerima(ids, wilayah).await?;
    if ids.iter().all(|id| sah.contains(id)) {
        return Ok(());
    }
    let pesan = "ada petugas yang tidak aktif, tidak boleh mencatat harga, atau berada di luar wilayah Anda";
    Err(ValidationError::new(field, pesan).into())
}

#[async_trait]
impl BuatTugas for BuatTugasService {
    #[tracing::instrument(name = "buat_tugas", skip_all, fields(jumlah = cmd.petugas_ids.len()))]
    async fn jalankan(&self, cmd: BuatTugasCommand) -> Result<HasilBuat, LapanganError> {
        let wilayah = wilayah(&cmd.cakupan)?;
        let mut petugas = cmd.petugas_ids;
        petugas.sort_unstable();
        petugas.dedup();
        if petugas.is_empty() || petugas.len() > MAKS_PETUGAS {
            let pesan = format!("pilih 1 hingga {MAKS_PETUGAS} petugas");
            return Err(ValidationError::new("petugas_ids", pesan).into());
        }
        let rencana = cmd.rencana.periksa(self.clock.now(), None)?;

        let mut tx = self.uow.mulai().await?;
        periksa_pasar(tx.as_mut(), &rencana.pasar_id, wilayah).await?;
        periksa_komoditas(tx.as_mut(), &rencana.komoditas).await?;
        periksa_petugas(tx.as_mut(), &petugas, wilayah, "petugas_ids").await?;
        let dibuat = tx.buat(&rencana, &petugas, cmd.aktor_id).await?;
        petugas.retain(|id| dibuat.iter().all(|(_, p)| p != id));
        let hasil = HasilBuat {
            dibuat,
            sudah_ada: petugas,
        };
        if hasil.dibuat.is_empty() {
            return Ok(hasil);
        }
        for (id, petugas_id) in &hasil.dibuat {
            tx.umumkan(*petugas_id, *id).await?;
        }
        tx.audit_buat(&cmd.pelaku, cmd.aktor_id, &rencana, &hasil.dibuat)
            .await?;
        tx.commit().await?;
        Ok(hasil)
    }
}

#[async_trait]
impl UbahTugas for UbahTugasService {
    #[tracing::instrument(name = "ubah_tugas", skip_all, fields(tugas = %cmd.tugas_id))]
    async fn jalankan(&self, cmd: UbahTugasCommand) -> Result<TugasId, LapanganError> {
        let wilayah = wilayah(&cmd.cakupan)?;
        let id = TugasId::parse(&cmd.tugas_id).ok_or(LapanganError::TugasTidakDitemukan)?;
        let mut tx = self.uow.mulai().await?;
        let lama = tx
            .kunci(id, &cmd.cakupan)
            .await?
            .ok_or(LapanganError::TugasTidakDitemukan)?;
        if lama.is_selesai {
            return Err(LapanganError::TugasTerkunci(
                "tugas sudah selesai dan tidak bisa diubah",
            ));
        }
        let (u, asal) = (cmd.ubahan, lama.rencana.clone());
        let rencana = RencanaTugas {
            judul: u.judul.unwrap_or(asal.judul),
            pasar_id: u.pasar_id.unwrap_or(asal.pasar_id),
            komoditas: u.komoditas.unwrap_or(asal.komoditas),
            tipe: u.tipe.unwrap_or(asal.tipe),
            tenggat: u.tenggat.unwrap_or(asal.tenggat),
        }
        .periksa(self.clock.now(), Some(asal.tenggat))?;
        let petugas_id = u.petugas_id.unwrap_or(lama.petugas_id);
        let is_pindah = petugas_id != lama.petugas_id;
        let is_pasar_baru = rencana.pasar_id != lama.rencana.pasar_id;
        let is_isi_baru = rencana.komoditas != lama.rencana.komoditas || rencana.tipe != lama.rencana.tipe;
        if rencana == lama.rencana && !is_pindah {
            return Ok(id);
        }
        if lama.is_terisi && (is_pindah || is_pasar_baru || is_isi_baru) {
            return Err(LapanganError::TugasTerkunci(
                "sudah ada harga yang tercatat; hanya judul dan tenggat yang bisa diubah",
            ));
        }
        // Only what changes: the market or officer of an old task may have been closed since.
        if is_pasar_baru {
            periksa_pasar(tx.as_mut(), &rencana.pasar_id, wilayah).await?;
        }
        if is_isi_baru {
            periksa_komoditas(tx.as_mut(), &rencana.komoditas).await?;
        }
        if is_pindah {
            periksa_petugas(tx.as_mut(), &[petugas_id], wilayah, "petugas_id").await?;
        }
        tx.ubah(id, &rencana, petugas_id).await?;
        if is_pindah {
            tx.umumkan(petugas_id, id).await?;
        }
        tx.audit_ubah(&cmd.pelaku, cmd.aktor_id, &lama, &rencana, petugas_id)
            .await?;
        tx.commit().await?;
        Ok(id)
    }
}

#[async_trait]
impl PenerimaTugas for PenerimaTugasService {
    async fn jalankan(&self, cakupan: &Cakupan) -> Result<Vec<Penerima>, LapanganError> {
        Ok(self.queries.penerima(wilayah(cakupan)?).await?)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use kernel::{FixedClock, Principal};

    use super::*;
    use crate::application::ports::inbound::UbahanTugas;
    use crate::testing::{LapanganMemori, TugasMemori};

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);
    const JAUH: Uuid = Uuid::from_u128(3);

    fn pelaku() -> Principal {
        Principal {
            user_id: Uuid::from_u128(9).to_string(),
            role: "OPS_KOORDINATOR".into(),
            permissions: vec![],
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: DateTime::<Utc>::UNIX_EPOCH,
        }
    }

    fn banda_aceh() -> Cakupan {
        Cakupan {
            kabupaten_kode: Some("1171".into()),
            ..Cakupan::default()
        }
    }

    fn buat(petugas_ids: &[Uuid], ubah: impl FnOnce(&mut BuatTugasCommand)) -> BuatTugasCommand {
        let mut cmd = BuatTugasCommand {
            aktor_id: Uuid::from_u128(9),
            pelaku: pelaku(),
            cakupan: banda_aceh(),
            rencana: RencanaTugas {
                judul: "Survei pagi".into(),
                pasar_id: "PSR".into(),
                komoditas: vec!["BWM".into()],
                tipe: "KONSUMEN".into(),
                tenggat: DateTime::from_timestamp(3600, 0).unwrap_or_default(),
            },
            petugas_ids: petugas_ids.to_vec(),
        };
        ubah(&mut cmd);
        cmd
    }

    fn siapkan(tugas: Vec<TugasMemori>) -> (LapanganMemori, BuatTugasService, UbahTugasService) {
        let m = LapanganMemori::new(tugas);
        m.isi().penerima = [(A, "1171"), (B, "1171"), (JAUH, "1172")]
            .map(|(id, k)| Penerima {
                id,
                nama: "Uji".into(),
                kabupaten_kode: Some(k.into()),
            })
            .into();
        let clock: Arc<dyn Clock> = Arc::new(FixedClock(DateTime::UNIX_EPOCH));
        let uow: Arc<dyn KelolaTugasUow> = Arc::new(m.clone());
        let b = BuatTugasService {
            uow: uow.clone(),
            clock: clock.clone(),
        };
        (m, b, UbahTugasService { uow, clock })
    }

    fn field<T>(hasil: Result<T, LapanganError>) -> &'static str {
        match hasil {
            Err(LapanganError::Validasi(v)) => v.field,
            _ => "",
        }
    }

    #[tokio::test]
    async fn every_officer_gets_a_task_once_and_is_told() {
        let (m, uc, _) = siapkan(vec![]);
        let hasil = uc.jalankan(buat(&[A, B, A], |_| ())).await.unwrap();
        assert_eq!((hasil.dibuat.len(), hasil.sudah_ada.len()), (2, 0));
        let isi = m.isi().clone();
        assert_eq!((isi.diumumkan.len(), isi.audit), (2, 1));
        let lagi = uc.jalankan(buat(&[A, B], |_| ())).await.unwrap();
        assert_eq!((lagi.dibuat.len(), lagi.sudah_ada), (0, vec![A, B]));
        let isi = m.isi().clone();
        assert_eq!((isi.tugas.len(), isi.audit), (2, 1));
    }

    #[tokio::test]
    async fn one_wrong_officer_or_a_market_elsewhere_makes_no_task_at_all() {
        let (m, uc, _) = siapkan(vec![]);
        assert_eq!(field(uc.jalankan(buat(&[A, JAUH], |_| ())).await), "petugas_ids");
        assert_eq!(field(uc.jalankan(buat(&[], |_| ())).await), "petugas_ids");
        let banyak: Vec<Uuid> = (0..101).map(Uuid::from_u128).collect();
        assert_eq!(field(uc.jalankan(buat(&banyak, |_| ())).await), "petugas_ids");
        let mati = buat(&[A], |c| c.rencana.komoditas.push("MATI".into()));
        assert_eq!(field(uc.jalankan(mati).await), "komoditas");
        let entah = buat(&[A], |c| c.rencana.pasar_id = "ENTAH".into());
        assert_eq!(field(uc.jalankan(entah).await), "pasar_id");
        for cmd in [
            buat(&[A], |c| c.rencana.pasar_id = "JAUH".into()),
            buat(&[A], |c| c.cakupan = Cakupan::milik(A)),
        ] {
            let hasil = uc.jalankan(cmd).await;
            assert!(matches!(hasil, Err(LapanganError::DiLuarCakupan(_))), "{hasil:?}");
        }
        let isi = m.isi().clone();
        assert!(isi.tugas.is_empty() && isi.diumumkan.is_empty() && isi.audit == 0);
        let semua = buat(&[JAUH], |c| {
            c.cakupan.semua = true;
            c.rencana.pasar_id = "JAUH".into();
        });
        assert_eq!(uc.jalankan(semua).await.unwrap().dibuat.len(), 1);
    }

    #[tokio::test]
    async fn a_task_with_prices_keeps_its_officer_and_a_new_officer_is_told() {
        let (m, _, uc) = siapkan(vec![TugasMemori::baru(1, A, 0, 1), TugasMemori::baru(2, A, 1, 2)]);
        for t in &mut m.isi().tugas {
            t.tugas.komoditas = vec!["BWM".into()];
        }
        let ubah = |id: &str, ubahan| UbahTugasCommand {
            aktor_id: Uuid::from_u128(9),
            pelaku: pelaku(),
            cakupan: banda_aceh(),
            tugas_id: id.into(),
            ubahan,
        };
        let pindah = |ke| UbahanTugas {
            petugas_id: Some(ke),
            ..UbahanTugas::default()
        };
        uc.jalankan(ubah("1", pindah(B))).await.unwrap();
        assert_eq!(m.isi().tugas[0].petugas_id, B);
        assert_eq!(m.isi().diumumkan, [(B, TugasId::new(1).unwrap())]);
        uc.jalankan(ubah("1", pindah(B))).await.unwrap();
        assert_eq!(m.isi().audit, 1, "nothing changed");
        assert_eq!(field(uc.jalankan(ubah("1", pindah(JAUH))).await), "petugas_id");

        let hasil = uc.jalankan(ubah("2", pindah(B))).await;
        assert!(matches!(hasil, Err(LapanganError::TugasTerkunci(_))));
        let judul = UbahanTugas {
            judul: Some("Survei siang".into()),
            ..UbahanTugas::default()
        };
        uc.jalankan(ubah("2", judul.clone())).await.unwrap();
        assert_eq!(m.isi().tugas[1].tugas.judul, "Survei siang");
        assert_eq!(m.isi().diumumkan.len(), 1);

        m.isi().tugas[1].tugas.tersimpan = crate::domain::tugas::StatusTugas::Selesai;
        let hasil = uc.jalankan(ubah("2", judul.clone())).await;
        assert!(matches!(hasil, Err(LapanganError::TugasTerkunci(_))));
        m.isi().tugas[0].kabupaten_kode = "1172".into();
        for id in ["1", "99", "x"] {
            let hasil = uc.jalankan(ubah(id, judul.clone())).await;
            assert_eq!(hasil, Err(LapanganError::TugasTidakDitemukan), "{id}");
        }
    }
}
