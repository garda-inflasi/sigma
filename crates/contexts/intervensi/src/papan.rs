//! Board rules: which stage changes the caller may make, and which card an alert opens.

/// Permission of an ordinary stage; every other one marks a stage that needs approval.
pub const IZIN_BAWAAN: &str = "intervensi.kelola";
/// Days until the deadline of an automatic card when its first stage has no limit of its own.
pub const HARI_TENGGAT_CADANGAN: i32 = 3;

/// One stage of the cycle a card is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tahap {
    pub kode: String,
    pub label: String,
    pub urutan: i32,
    pub izin: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Halangan {
    /// The stage is not part of the cycle of the card.
    TahapTidakValid,
    /// `tahap` is the label of the skipped stage that needs the permission; none when it is the target itself.
    Izin { izin: String, tahap: Option<String> },
    /// Administrators hold every permission, so they go through the approval flow to keep two people involved.
    WajibAlur { dilintasi: String },
}

/// Checks a direct move within `tahap`, the stages of one cycle. Returns whether the target is the final stage.
pub fn periksa_pindah(
    tahap: &[Tahap],
    asal: &str,
    tujuan: &str,
    berizin: impl Fn(&str) -> bool,
    admin_sistem: bool,
) -> Result<bool, Halangan> {
    let target = tahap.iter().find(|t| t.kode == tujuan).ok_or(Halangan::TahapTidakValid)?;
    if !berizin(&target.izin) {
        return Err(Halangan::Izin { izin: target.izin.clone(), tahap: None });
    }
    let dari = tahap.iter().find(|t| t.kode == asal).map_or(0, |t| t.urutan);
    let mut khusus: Vec<&Tahap> = tahap
        .iter()
        .filter(|t| t.urutan > dari && t.urutan <= target.urutan && t.izin != IZIN_BAWAAN)
        .collect();
    khusus.sort_by_key(|t| t.urutan);
    if let Some(t) = khusus.iter().find(|t| !berizin(&t.izin)) {
        return Err(Halangan::Izin { izin: t.izin.clone(), tahap: Some(t.label.clone()) });
    }
    match khusus.first() {
        Some(t) if admin_sistem => Err(Halangan::WajibAlur { dilintasi: t.kode.clone() }),
        _ => Ok(tahap.iter().all(|t| t.urutan <= target.urutan)),
    }
}

/// Cycle of the card for an alert, or none when that kind has no intervention (bad data, blocked roads without a
/// commodity, a price below its forecast).
pub fn siklus_untuk(jenis: &str, nilai: f64) -> Option<&'static str> {
    match jenis {
        "LONJAKAN_HARGA" | "KELANGKAAN_STOK" | "ANOMALI_CUACA" | "GANGGUAN_LOGISTIK" => Some("TEKANAN"),
        "DEVIASI_PREDIKSI" if nilai > 0.0 => Some("TEKANAN"),
        "OVER_SUPPLY" => Some("SURPLUS"),
        _ => None,
    }
}

/// Priority of the card for an alert; a mere `WASPADA` opens none.
pub fn prioritas_untuk(severity: &str) -> Option<&'static str> {
    match severity {
        "KRITIS" => Some("TINGGI"),
        "SIAGA" => Some("SEDANG"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tekanan() -> Vec<Tahap> {
        let t = |kode: &str, urutan, izin: &str| Tahap { kode: kode.into(), label: kode.to_uppercase(), urutan, izin: izin.into() };
        vec![
            t("t-ews", 1, IZIN_BAWAAN),
            t("t-verifikasi", 2, IZIN_BAWAAN),
            t("t-petakan", 3, "intervensi.setujui"),
            t("t-logistik", 4, IZIN_BAWAAN),
            t("t-fiskal", 5, "intervensi.setujui_fiskal"),
            t("t-selesai", 6, "intervensi.setujui"),
        ]
    }

    #[test]
    fn a_move_needs_the_permission_of_every_stage_it_passes() {
        let t = tekanan();
        let kelola = |i: &str| i == IZIN_BAWAAN;
        assert_eq!(periksa_pindah(&t, "t-ews", "t-verifikasi", kelola, false), Ok(false));
        assert_eq!(
            periksa_pindah(&t, "t-ews", "t-petakan", kelola, false),
            Err(Halangan::Izin { izin: "intervensi.setujui".into(), tahap: None })
        );
        // Jumping over an approval stage to an ordinary one is no way around it.
        assert_eq!(
            periksa_pindah(&t, "t-verifikasi", "t-logistik", kelola, false),
            Err(Halangan::Izin { izin: "intervensi.setujui".into(), tahap: Some("T-PETAKAN".into()) })
        );
        assert_eq!(periksa_pindah(&t, "t-logistik", "t-verifikasi", kelola, false), Ok(false), "going back is free");
        assert_eq!(periksa_pindah(&t, "t-ews", "n-pantau", |_| true, false), Err(Halangan::TahapTidakValid));
        assert_eq!(periksa_pindah(&t, "t-fiskal", "t-selesai", |_| true, false), Ok(true));
    }

    #[test]
    fn administrators_must_use_the_approval_flow() {
        let t = tekanan();
        assert_eq!(periksa_pindah(&t, "t-ews", "t-verifikasi", |_| true, true), Ok(false));
        assert_eq!(
            periksa_pindah(&t, "t-ews", "t-fiskal", |_| true, true),
            Err(Halangan::WajibAlur { dilintasi: "t-petakan".into() })
        );
    }

    #[test]
    fn alerts_open_cards_only_when_there_is_something_to_do() {
        assert_eq!(siklus_untuk("LONJAKAN_HARGA", 20.0), Some("TEKANAN"));
        assert_eq!(siklus_untuk("OVER_SUPPLY", 1.0), Some("SURPLUS"));
        assert_eq!((siklus_untuk("DEVIASI_PREDIKSI", 12.0), siklus_untuk("DEVIASI_PREDIKSI", -12.0)), (Some("TEKANAN"), None));
        assert_eq!(siklus_untuk("ANOMALI_DATA", 5.0), None);
        assert_eq!((prioritas_untuk("KRITIS"), prioritas_untuk("SIAGA"), prioritas_untuk("WASPADA")), (Some("TINGGI"), Some("SEDANG"), None));
    }
}
