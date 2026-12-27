//! Removal of old photo evidence. Off unless `FOTO_RETENSI_HARI` says after how many days.

use std::sync::Arc;

use chrono::{Duration, Utc};
use kernel::KernelError;
use lapangan::application::hapus_foto_lama;
use lapangan::application::ports::outbound::PenyimpananFoto;
use object_store_adapter::S3ArchiveReader;
use object_store_adapter::foto::FotoS3;
use pg_app::repos::lapangan::PgLapangan;
use serde_json::{Value, json};
use sqlx::PgPool;

/// A photo cannot be brought back, so a slip such as `3` for `365` is refused.
const MIN_HARI: i64 = 30;

/// Days a photo is kept; `None` keeps it for good.
pub fn retensi(nilai: Option<&str>) -> Result<Option<i64>, String> {
    let teks = nilai.map(str::trim).filter(|v| !v.is_empty() && *v != "0");
    let Some(teks) = teks else { return Ok(None) };
    let hari = teks.parse().ok().filter(|h| (MIN_HARI..=36_500).contains(h));
    hari.map(Some).ok_or_else(|| format!("FOTO_RETENSI_HARI harus kosong, 0, atau minimal {MIN_HARI}: {teks}"))
}

pub fn retensi_env() -> Result<Option<i64>, String> {
    retensi(std::env::var("FOTO_RETENSI_HARI").ok().as_deref())
}

fn penyimpanan() -> Result<S3ArchiveReader, KernelError> {
    S3ArchiveReader::from_env()?
        .ok_or_else(|| KernelError::Internal("FOTO_RETENSI_HARI butuh penyimpanan S3".into()))
}

/// What the owner of a production bucket should know when photos are never removed.
fn peringatan(hari: Option<i64>, app_env: &str) -> Option<&'static str> {
    (hari.is_none() && matches!(app_env, "prod" | "production")).then_some(
        "FOTO_RETENSI_HARI kosong: foto bukti tidak pernah dihapus dan bucket S3/R2 terus membesar",
    )
}

/// At the start: a wrong setting stops it, and a bucket that only grows is said once.
pub fn periksa_awal() -> Result<(), KernelError> {
    let hari = retensi_env().map_err(KernelError::Internal)?;
    if let Some(hari) = hari {
        let folder = penyimpanan()?.folder_foto().to_string();
        tracing::info!(hari, folder, "foto bukti yang lebih lama dari ini dihapus sekali sehari");
    }
    if let Some(pesan) = peringatan(hari, &std::env::var("APP_ENV").unwrap_or_default()) {
        tracing::warn!("{pesan}");
    }
    Ok(())
}

pub async fn putaran(pool: &PgPool) -> Result<Value, KernelError> {
    let Some(hari) = retensi_env().map_err(KernelError::Internal)? else {
        return Ok(json!({ "retensi": "mati" }));
    };
    hapus(pool, Arc::new(FotoS3::new(&penyimpanan()?)), hari).await
}

pub async fn hapus(pool: &PgPool, penyimpanan: Arc<dyn PenyimpananFoto>, hari: i64) -> Result<Value, KernelError> {
    let catatan = PgLapangan::new(pool.clone());
    let h = hapus_foto_lama(&catatan, &penyimpanan, Utc::now() - Duration::days(hari))
        .await
        .map_err(|e| KernelError::Internal(format!("retensi foto gagal: {e}")))?;
    Ok(json!({ "dihapus": h.dihapus, "gagal": h.gagal }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_kept_unless_a_sensible_number_of_days_is_given() {
        for mati in [None, Some(""), Some(" "), Some("0")] {
            assert_eq!(retensi(mati), Ok(None));
        }
        assert_eq!(retensi(Some("365")), Ok(Some(365)));
        for salah in ["29", "-1", "setahun", "99999999999"] {
            assert!(retensi(Some(salah)).is_err(), "{salah}");
        }
    }

    #[test]
    fn a_production_bucket_that_only_grows_is_pointed_out() {
        assert!(peringatan(None, "production").is_some() && peringatan(None, "prod").is_some());
        assert_eq!(peringatan(Some(365), "production"), None);
        assert_eq!(peringatan(None, "development"), None);
        assert_eq!(peringatan(None, ""), None);
    }
}
