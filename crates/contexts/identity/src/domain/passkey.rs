use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Devices one account may enrol.
pub const MAKS_PASSKEY: usize = 10;
const MAKS_NAMA: usize = 60;
const NAMA_BAWAAN: &str = "Perangkat tanpa nama";

/// A device whose owner may sign in with fingerprint, face or PIN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passkey {
    pub id: Uuid,
    pub nama: String,
    pub dibuat: DateTime<Utc>,
    pub terakhir_dipakai: Option<DateTime<Utc>>,
}

pub fn nama_perangkat(nama: Option<&str>) -> String {
    let nama: String = nama
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAKS_NAMA)
        .collect();
    if nama.is_empty() { NAMA_BAWAAN.into() } else { nama }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_always_has_a_short_clean_name() {
        assert_eq!(nama_perangkat(Some("  Chrome di\n macOS ")), "Chrome di macOS");
        assert_eq!(nama_perangkat(Some(" \t ")), NAMA_BAWAAN);
        assert_eq!(nama_perangkat(Some(&"é".repeat(90))).chars().count(), MAKS_NAMA);
    }
}
