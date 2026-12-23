//! What the calendar of one year still misses.

use chrono::NaiveDate;

/// Series every year should have, with the name shown when one is missing.
pub const SERI_WAJIB: &[(&str, &str)] = &[
    ("TAHUN_BARU", "Tahun Baru Masehi"),
    ("ISRA_MIKRAJ", "Isra Mikraj"),
    ("IMLEK", "Tahun Baru Imlek"),
    ("NYEPI", "Hari Suci Nyepi"),
    ("WAFAT_YESUS", "Wafat Yesus Kristus"),
    ("PASKAH", "Paskah"),
    ("HARI_BURUH", "Hari Buruh"),
    ("KENAIKAN_YESUS", "Kenaikan Yesus Kristus"),
    ("WAISAK", "Waisak"),
    ("HARI_PANCASILA", "Hari Lahir Pancasila"),
    ("KEMERDEKAAN", "Hari Kemerdekaan"),
    ("NATAL", "Natal"),
    ("MUHARAM", "Tahun Baru Islam"),
    ("MAULID", "Maulid Nabi"),
    ("RAMADAN", "Ramadan"),
    ("NUZULUL_QURAN", "Nuzulul Quran"),
    ("IDULFITRI", "Idulfitri"),
    ("IDULADHA", "Iduladha"),
    ("MEUGANG_RAMADAN", "Meugang Ramadan"),
    ("MEUGANG_IDULFITRI", "Meugang Idulfitri"),
    ("MEUGANG_IDULADHA", "Meugang Iduladha"),
    ("KENDURI_MAULID", "Musim kenduri Maulid"),
    ("HARI_DAMAI_ACEH", "Hari Damai Aceh"),
    ("PERINGATAN_TSUNAMI", "Peringatan tsunami"),
    ("TAHUN_AJARAN_BARU", "Tahun ajaran baru"),
];

/// Series of `SERI_WAJIB` that are not in `ada`.
pub fn belum_ada<'a>(ada: impl IntoIterator<Item = &'a str>) -> Vec<(&'static str, &'static str)> {
    let ada: std::collections::BTreeSet<&str> = ada.into_iter().collect();
    SERI_WAJIB
        .iter()
        .copied()
        .filter(|(k, _)| !ada.contains(k))
        .collect()
}

/// From October of the year before, an incomplete year deserves a warning.
pub fn sudah_waktunya(tahun: i32, hari_ini: NaiveDate) -> bool {
    NaiveDate::from_ymd_opt(tahun - 1, 10, 1).is_some_and(|okt| hari_ini >= okt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isian::tests::d;

    #[test]
    fn the_warning_starts_in_october() {
        assert!(!sudah_waktunya(2028, d("2027-09-30")));
        assert!(sudah_waktunya(2028, d("2027-10-01")) && sudah_waktunya(2027, d("2027-03-01")));
        let kurang = belum_ada(SERI_WAJIB.iter().map(|s| s.0).filter(|s| *s != "NYEPI"));
        assert_eq!(kurang, [("NYEPI", "Hari Suci Nyepi")]);
    }
}
