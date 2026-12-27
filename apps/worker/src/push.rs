//! Notifications to the phones of officers (`notifikasi_perangkat`) through Firebase.

use std::sync::{Arc, OnceLock};

use ::notifikasi::application::pengirim;
use ::notifikasi::domain::push::JamTenang;
use fcm::FcmAdapter;
use kernel::{KernelError, SystemClock};
use pg_app::repos::notifikasi::PgNotifikasi;
use serde_json::{Value, json};
use sqlx::PgPool;

const JAM_TENANG: &str = "21:00-06:00";

/// Hours without notifications that can wait, from `PUSH_JAM_TENANG`; `mati` sends at any hour.
pub fn jam_tenang(nilai: Option<&str>) -> Result<Option<JamTenang>, String> {
    let teks = nilai.map(str::trim).filter(|v| !v.is_empty()).unwrap_or(JAM_TENANG);
    if teks.eq_ignore_ascii_case("mati") {
        return Ok(None);
    }
    let jam = JamTenang::parse(teks);
    jam.map(Some).ok_or_else(|| format!("PUSH_JAM_TENANG harus seperti {JAM_TENANG} atau `mati`: {teks}"))
}

pub fn jam_tenang_env() -> Result<Option<JamTenang>, String> {
    jam_tenang(std::env::var("PUSH_JAM_TENANG").ok().as_deref())
}

/// One round. The key comes from the environment, which does not change while the worker runs.
pub async fn putaran(pool: &PgPool) -> Result<Value, KernelError> {
    static FCM: OnceLock<Arc<FcmAdapter>> = OnceLock::new();
    let fcm = FCM.get_or_init(|| Arc::new(FcmAdapter::from_env()));
    let jam_tenang = jam_tenang_env().map_err(KernelError::Internal)?;
    let antrean = Arc::new(PgNotifikasi::new(pool.clone()));
    let kirim = pengirim(antrean, fcm.clone(), Arc::new(SystemClock), jam_tenang);
    let h = kirim.jalankan().await.map_err(|e| KernelError::Internal(format!("push perangkat gagal: {e}")))?;
    Ok(json!({
        "terkirim": h.terkirim, "dicatat": h.dicatat, "diulang": h.diulang, "gagal": h.gagal, "token_mati": h.token_mati,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_have_a_default_and_can_be_switched_off() {
        let bawaan = JamTenang::parse(JAM_TENANG);
        assert!(bawaan.is_some());
        assert_eq!(jam_tenang(None), Ok(bawaan));
        assert_eq!(jam_tenang(Some(" ")), Ok(bawaan));
        assert_eq!(jam_tenang(Some("Mati")), Ok(None));
        assert_eq!(jam_tenang(Some("22:00-05:00")), Ok(JamTenang::parse("22:00-05:00")));
        assert!(jam_tenang(Some("22")).is_err());
    }
}
