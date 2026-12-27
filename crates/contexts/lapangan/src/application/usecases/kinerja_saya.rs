use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, ValidationError};

use crate::application::LapanganError;
use crate::application::ports::inbound::{KinerjaSaya, KinerjaSayaQuery, KinerjaTerbaca};
use crate::application::ports::outbound::KinerjaQueries;
use crate::domain::kinerja::Periode;

pub(super) struct KinerjaSayaService {
    pub(super) queries: Arc<dyn KinerjaQueries>,
    pub(super) clock: Arc<dyn Clock>,
}

fn periode(teks: Option<&str>, kini: Periode) -> Result<Periode, ValidationError> {
    let Some(teks) = teks.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(kini);
    };
    let salah = |sebab: &str| ValidationError::new("periode", sebab);
    let diminta = Periode::parse(teks).ok_or_else(|| salah("periode harus berformat YYYY-MM"))?;
    if diminta > kini {
        return Err(salah("periode belum berjalan"));
    }
    Ok(diminta)
}

#[async_trait]
impl KinerjaSaya for KinerjaSayaService {
    #[tracing::instrument(name = "kinerja_saya", skip_all)]
    async fn jalankan(&self, q: KinerjaSayaQuery) -> Result<KinerjaTerbaca, LapanganError> {
        let sekarang = self.clock.now();
        let periode = periode(q.periode.as_deref(), Periode::dari(sekarang))?;
        let (dari, sebelum) = periode.rentang();
        let hitungan = self.queries.hitung(q.petugas_id, dari, sebelum).await?;
        Ok(KinerjaTerbaca {
            periode,
            kinerja: hitungan.into(),
            dihitung_pada: sekarang,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_that_has_not_begun_is_refused() {
        let kini = Periode::parse("2026-12").unwrap();
        let baca = |t| periode(t, kini).map(|p| p.to_string());
        assert_eq!(baca(None).unwrap(), "2026-12");
        assert_eq!(baca(Some("2025-01")).unwrap(), "2025-01");
        for salah in ["2027-01", "Desember"] {
            assert_eq!(baca(Some(salah)).unwrap_err().field, "periode");
        }
    }
}
