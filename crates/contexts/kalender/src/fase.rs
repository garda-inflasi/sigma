//! Phases of a disaster per regency. An extension is a new row, so what was known on any day stays readable.

use chrono::{NaiveDate, TimeDelta};
use kernel::KernelError;

pub const FASE: &[&str] = &[
    "SIAGA",
    "TANGGAP_DARURAT",
    "TRANSISI_PEMULIHAN",
    "REHAB_REKON",
    "SELESAI",
];

fn salah<T>(pesan: impl Into<String>) -> Result<T, KernelError> {
    Err(KernelError::Validation(pesan.into()))
}

/// Dates of a phase of a disaster that began on `bencana_mulai`.
pub fn periksa_fase(
    fase: &str,
    mulai: NaiveDate,
    selesai: Option<NaiveDate>,
    diketahui_pada: NaiveDate,
    bencana_mulai: NaiveDate,
    hari_ini: NaiveDate,
) -> Result<(), KernelError> {
    if selesai.is_some_and(|s| s < mulai) {
        return salah("selesai tidak boleh sebelum mulai");
    }
    if fase != "SIAGA" && mulai < bencana_mulai {
        return salah(format!(
            "fase {fase} tidak boleh mulai sebelum bencana ({bencana_mulai})"
        ));
    }
    if diketahui_pada > hari_ini {
        return salah("diketahui_pada tidak boleh di masa depan: isi tanggal keputusan diumumkan");
    }
    Ok(())
}

/// First day of the row that extends a phase ending on `selesai`.
pub fn mulai_perpanjangan(
    lama_selesai: Option<NaiveDate>,
    selesai_baru: NaiveDate,
) -> Result<NaiveDate, KernelError> {
    let Some(s) = lama_selesai else {
        return salah("fase ini belum punya tanggal selesai, jadi tidak perlu diperpanjang");
    };
    let mulai = s + TimeDelta::days(1);
    if selesai_baru < mulai {
        return salah(format!("selesai perpanjangan harus sesudah {s}"));
    }
    Ok(mulai)
}

/// Closing a phase may only end it earlier than planned; a later end is an extension.
pub fn periksa_tutup(mulai: NaiveDate, lama: Option<NaiveDate>, baru: NaiveDate) -> Result<(), KernelError> {
    if baru < mulai {
        return salah("selesai tidak boleh sebelum mulai");
    }
    if lama.is_some_and(|l| baru > l) {
        return salah("untuk memundurkan tanggal selesai, pakai perpanjang fase");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isian::tests::d;

    #[test]
    fn extension_starts_the_day_after_and_closing_never_extends() {
        assert_eq!(
            mulai_perpanjangan(Some(d("2025-12-11")), d("2025-12-25")),
            Ok(d("2025-12-12"))
        );
        assert!(mulai_perpanjangan(Some(d("2025-12-11")), d("2025-12-11")).is_err());
        assert!(mulai_perpanjangan(None, d("2025-12-25")).is_err());
        assert!(periksa_tutup(d("2026-01-30"), Some(d("2026-04-29")), d("2026-04-10")).is_ok());
        assert!(periksa_tutup(d("2026-01-30"), Some(d("2026-04-29")), d("2026-05-10")).is_err());
        assert!(periksa_tutup(d("2026-01-30"), None, d("2026-01-29")).is_err());
    }

    #[test]
    fn only_an_alert_may_precede_the_disaster() {
        let p = |f, m: &str| periksa_fase(f, d(m), None, d("2025-11-27"), d("2025-11-27"), d("2026-12-23"));
        assert!(p("SIAGA", "2025-11-25").is_ok());
        assert!(p("TANGGAP_DARURAT", "2025-11-25").is_err());
        assert!(
            periksa_fase(
                "SIAGA",
                d("2025-11-25"),
                None,
                d("2027-01-01"),
                d("2025-11-27"),
                d("2026-12-23")
            )
            .is_err()
        );
    }
}
