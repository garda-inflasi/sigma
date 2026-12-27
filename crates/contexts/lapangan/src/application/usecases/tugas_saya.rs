use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, ValidationError};

use crate::application::LapanganError;
use crate::application::ports::inbound::{TugasSaya, TugasSayaQuery, TugasTerbaca};
use crate::application::ports::outbound::TugasQueries;
use crate::domain::tugas::StatusTugas;

pub(super) struct TugasSayaService {
    pub(super) queries: Arc<dyn TugasQueries>,
    pub(super) clock: Arc<dyn Clock>,
}

fn saringan(teks: Option<&str>) -> Result<Vec<StatusTugas>, ValidationError> {
    let teks = teks.unwrap_or_default().trim();
    if teks.is_empty() {
        return Ok(StatusTugas::SEMUA.to_vec());
    }
    let satu = |s: &str| {
        StatusTugas::parse(s.trim()).ok_or_else(|| {
            let nama = StatusTugas::SEMUA.map(StatusTugas::nama).join(", ");
            ValidationError::new(
                "status",
                format!("status harus salah satu dari {nama}, dipisah koma"),
            )
        })
    };
    teks.split(',').map(satu).collect()
}

#[async_trait]
impl TugasSaya for TugasSayaService {
    #[tracing::instrument(name = "tugas_saya", skip_all)]
    async fn jalankan(&self, q: TugasSayaQuery) -> Result<Vec<TugasTerbaca>, LapanganError> {
        let dipilih = saringan(q.status.as_deref())?;
        let sekarang = self.clock.now();
        let semua = self.queries.daftar(&q.cakupan).await?;
        // Filtered here, not in the query: being late depends on the clock, not on the stored row.
        let terbaca = semua.into_iter().map(|tugas| TugasTerbaca {
            status: tugas.status(sekarang),
            tugas,
        });
        Ok(terbaca.filter(|t| dipilih.contains(&t.status)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_statuses_are_accepted_and_a_foreign_one_is_not() {
        assert_eq!(
            saringan(Some("BELUM, TERLAMBAT")).unwrap(),
            [StatusTugas::Belum, StatusTugas::Terlambat]
        );
        assert_eq!(saringan(Some(" ")).unwrap(), StatusTugas::SEMUA);
        for salah in ["BATAL", "BELUM,", "belum"] {
            assert_eq!(saringan(Some(salah)).unwrap_err().field, "status", "{salah}");
        }
    }
}
