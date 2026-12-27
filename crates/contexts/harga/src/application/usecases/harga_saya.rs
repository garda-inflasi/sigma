use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Days, NaiveDate, NaiveTime, TimeDelta, Utc};
use kernel::{ValidationError, decode_cursor, encode_cursor};

use crate::application::HargaError;
use crate::application::ports::inbound::{HalamanSaya, HargaSaya, HargaSayaQuery};
use crate::application::ports::outbound::{HargaQueries, SaringanSaya};
use crate::domain::status::{EntriId, StatusEntri};

const LIMIT_BAWAAN: i64 = 20;
const LIMIT_MAKS: i64 = 100;
/// WIB has no daylight saving time.
const WIB_JAM: i64 = 7;

pub(super) struct HargaSayaService {
    pub(super) queries: Arc<dyn HargaQueries>,
}

fn isi(nilai: Option<&str>) -> Option<&str> {
    nilai.map(str::trim).filter(|v| !v.is_empty())
}

/// Start and end of one calendar day in Aceh.
fn hari_wib(teks: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let hari = NaiveDate::parse_from_str(teks, "%Y-%m-%d").ok()?;
    let awal = |h: NaiveDate| {
        h.and_time(NaiveTime::MIN)
            .and_utc()
            .checked_sub_signed(TimeDelta::hours(WIB_JAM))
    };
    Some((awal(hari)?, awal(hari.checked_add_days(Days::new(1))?)?))
}

fn saringan(q: &HargaSayaQuery) -> Result<SaringanSaya, ValidationError> {
    let limit = q.limit.unwrap_or(LIMIT_BAWAAN);
    if !(1..=LIMIT_MAKS).contains(&limit) {
        return Err(ValidationError::new(
            "limit",
            format!("limit harus 1 hingga {LIMIT_MAKS}"),
        ));
    }
    let status = isi(q.status.as_deref())
        .map(|s| {
            StatusEntri::parse(s).ok_or_else(|| {
                let nama = StatusEntri::SEMUA.map(StatusEntri::nama).join(", ");
                ValidationError::new("status", format!("status harus salah satu dari {nama}"))
            })
        })
        .transpose()?;
    let rentang = isi(q.tanggal.as_deref())
        .map(|t| {
            hari_wib(t).ok_or_else(|| ValidationError::new("tanggal", "tanggal harus berformat YYYY-MM-DD"))
        })
        .transpose()?;
    let tidak_sah = || ValidationError::new("cursor", "cursor tidak valid");
    let setelah = decode_cursor::<i64>(isi(q.cursor.as_deref()))
        .map_err(|_| tidak_sah())?
        .map(|(pada, id)| EntriId::new(id).map(|id| (pada, id)).ok_or_else(tidak_sah))
        .transpose()?;
    Ok(SaringanSaya {
        petugas_id: q.petugas_id,
        status,
        rentang,
        setelah,
        limit,
    })
}

#[async_trait]
impl HargaSaya for HargaSayaService {
    #[tracing::instrument(name = "harga_saya", skip_all)]
    async fn jalankan(&self, query: HargaSayaQuery) -> Result<HalamanSaya, HargaError> {
        let mut s = saringan(&query)?;
        let limit = usize::try_from(s.limit).unwrap_or(usize::MAX);
        // One row more than asked for tells whether there is a next page.
        s.limit += 1;
        let mut entri = self.queries.milik(&s).await?;
        let lanjut = entri.len() > limit;
        entri.truncate(limit);
        let next_cursor = entri
            .last()
            .filter(|_| lanjut)
            .map(|e| encode_cursor(e.dicatat_pada, &e.id.to_string()));
        Ok(HalamanSaya { entri, next_cursor })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_in_aceh_starts_at_five_in_the_evening_utc() {
        let (dari, sampai) = hari_wib("2026-12-26").unwrap();
        assert_eq!(dari.to_rfc3339(), "2026-12-25T17:00:00+00:00");
        assert_eq!(sampai - dari, TimeDelta::days(1));
        assert!(hari_wib("26-12-2026").is_none());
    }

    #[test]
    fn wrong_filters_name_their_field() {
        let q = HargaSayaQuery::default;
        for (q, field) in [
            (
                HargaSayaQuery {
                    limit: Some(101),
                    ..q()
                },
                "limit",
            ),
            (
                HargaSayaQuery {
                    limit: Some(0),
                    ..q()
                },
                "limit",
            ),
            (
                HargaSayaQuery {
                    status: Some("SELESAI".into()),
                    ..q()
                },
                "status",
            ),
            (
                HargaSayaQuery {
                    tanggal: Some("kemarin".into()),
                    ..q()
                },
                "tanggal",
            ),
            (
                HargaSayaQuery {
                    cursor: Some("1.0".into()),
                    ..q()
                },
                "cursor",
            ),
            (
                HargaSayaQuery {
                    cursor: Some("x".into()),
                    ..q()
                },
                "cursor",
            ),
        ] {
            assert_eq!(saringan(&q).unwrap_err().field, field);
        }
        let s = saringan(&HargaSayaQuery {
            status: Some(" ".into()),
            ..q()
        })
        .unwrap();
        assert_eq!((s.status, s.limit), (None, 20));
        let s = saringan(&HargaSayaQuery {
            status: Some("KONFLIK".into()),
            ..q()
        })
        .unwrap();
        assert_eq!(s.status, Some(StatusEntri::Konflik));
    }
}
