use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, ValidationError};

use crate::application::LapanganError;
use crate::application::ports::inbound::{HasilSelesai, SelesaikanTugas, SelesaikanTugasCommand};
use crate::application::ports::outbound::{TugasTerkunci, TugasUow};
use crate::domain::tugas::{AlasanLewat, TugasId, periksa_selesai};

const MAKS_TUGAS: usize = 500;

pub(super) struct SelesaikanTugasService {
    pub(super) uow: Arc<dyn TugasUow>,
    pub(super) clock: Arc<dyn Clock>,
}

fn pilah(teks: Vec<String>, terkunci: &[TugasTerkunci]) -> HasilSelesai {
    let mut hasil = HasilSelesai::default();
    for teks in teks {
        let ada = TugasId::parse(&teks).and_then(|id| terkunci.iter().find(|t| t.id == id));
        match ada.map(|t| (t.id, periksa_selesai(t.is_selesai, t.jumlah_selesai, t.target))) {
            Some((id, None)) => hasil.diperbarui.push(id),
            Some((_, Some(alasan))) => hasil.dilewati.push((teks, alasan)),
            None => hasil.dilewati.push((teks, AlasanLewat::TidakDitemukan)),
        }
    }
    hasil
}

#[async_trait]
impl SelesaikanTugas for SelesaikanTugasService {
    #[tracing::instrument(name = "selesaikan_tugas", skip_all, fields(jumlah = cmd.tugas_ids.len()))]
    async fn jalankan(&self, cmd: SelesaikanTugasCommand) -> Result<HasilSelesai, LapanganError> {
        if cmd.tugas_ids.is_empty() || cmd.tugas_ids.len() > MAKS_TUGAS {
            let pesan = format!("jumlah tugas harus 1 hingga {MAKS_TUGAS}");
            return Err(ValidationError::new("tugas_ids", pesan).into());
        }
        let mut teks: Vec<String> = Vec::with_capacity(cmd.tugas_ids.len());
        for id in cmd.tugas_ids {
            if !teks.contains(&id) {
                teks.push(id);
            }
        }
        let ids: Vec<TugasId> = teks.iter().filter_map(|t| TugasId::parse(t)).collect();

        let mut tx = self.uow.mulai().await?;
        let terkunci = tx.kunci(&ids, &cmd.cakupan).await?;
        let hasil = pilah(teks, &terkunci);
        if hasil.diperbarui.is_empty() {
            return Ok(hasil);
        }
        tx.selesaikan(&hasil.diperbarui, self.clock.now()).await?;
        tx.audit(&cmd.pelaku, cmd.aktor_id, &hasil.diperbarui, hasil.dilewati.len())
            .await?;
        tx.commit().await?;
        Ok(hasil)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use kernel::{FixedClock, Principal};
    use uuid::Uuid;

    use super::*;
    use crate::domain::tugas::Cakupan;
    use crate::testing::{LapanganMemori, TugasMemori};

    const A: Uuid = Uuid::from_u128(1);

    fn cmd(ids: &[&str]) -> SelesaikanTugasCommand {
        let pelaku = Principal {
            user_id: A.to_string(),
            role: "OPS_MAHASISWA".into(),
            permissions: vec![],
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: DateTime::<Utc>::UNIX_EPOCH,
        };
        let tugas_ids = ids.iter().map(|s| (*s).to_owned()).collect();
        SelesaikanTugasCommand {
            aktor_id: A,
            pelaku,
            cakupan: Cakupan::milik(A),
            tugas_ids,
        }
    }

    #[tokio::test]
    async fn filled_tasks_close_and_the_others_say_why_not() {
        let m = LapanganMemori::new(vec![
            TugasMemori::baru(1, A, 2, 2),
            TugasMemori::baru(2, A, 1, 2),
            TugasMemori::baru(3, Uuid::from_u128(2), 2, 2),
        ]);
        let clock = Arc::new(FixedClock(DateTime::UNIX_EPOCH));
        let uc = SelesaikanTugasService {
            uow: Arc::new(m.clone()),
            clock,
        };
        let hasil = uc.jalankan(cmd(&["1", "2", "3", "01", "1"])).await.unwrap();
        let lewat = |id: &str, a| (id.to_owned(), a);
        assert_eq!(hasil.diperbarui, [TugasId::new(1).unwrap()]);
        let (kurang, tiada) = (AlasanLewat::BelumLengkap, AlasanLewat::TidakDitemukan);
        assert_eq!(
            hasil.dilewati,
            [lewat("2", kurang), lewat("3", tiada), lewat("01", tiada)]
        );

        let lagi = uc.jalankan(cmd(&["1"])).await.unwrap();
        assert_eq!(lagi.dilewati, [lewat("1", AlasanLewat::SudahSelesai)]);
        assert_eq!(m.isi().audit, 1);
        assert!(matches!(
            uc.jalankan(cmd(&[])).await,
            Err(LapanganError::Validasi(_))
        ));
        assert!(matches!(
            uc.jalankan(cmd(&["1"; 501])).await,
            Err(LapanganError::Validasi(_))
        ));
    }
}
