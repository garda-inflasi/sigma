//! Status transitions of a price entry (bulk actions) and the reason codes the web shows for skipped rows.

pub const SEBAB_TIDAK_DITEMUKAN: &str = "tidak_ditemukan";
pub const SEBAB_STATUS: &str = "status_tidak_sesuai";
pub const SEBAB_PEMISAHAN_TUGAS: &str = "pemisahan_tugas";
pub const SEBAB_BUKAN_PEMILIK: &str = "bukan_pemilik";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiHarga {
    Ajukan,
    Validasi,
    Publikasi,
    Tolak,
    Kembalikan,
}

impl AksiHarga {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "ajukan" => Self::Ajukan,
            "validasi" => Self::Validasi,
            "publikasi" => Self::Publikasi,
            "tolak" => Self::Tolak,
            "kembalikan" => Self::Kembalikan,
            _ => return None,
        })
    }

    /// Upper-case name used in the audit trail (`HARGA_VALIDASI`, …).
    pub fn nama(self) -> &'static str {
        match self {
            Self::Ajukan => "AJUKAN",
            Self::Validasi => "VALIDASI",
            Self::Publikasi => "PUBLIKASI",
            Self::Tolak => "TOLAK",
            Self::Kembalikan => "KEMBALIKAN",
        }
    }

    pub fn izin(self) -> &'static str {
        match self {
            Self::Ajukan => "harga.input",
            Self::Publikasi => "harga.publikasi",
            Self::Validasi | Self::Tolak | Self::Kembalikan => "harga.validasi",
        }
    }

    pub fn tujuan(self) -> &'static str {
        match self {
            Self::Ajukan => "DIAJUKAN",
            Self::Validasi => "DIVALIDASI",
            Self::Publikasi => "DIPUBLIKASI",
            Self::Tolak => "DITOLAK",
            Self::Kembalikan => "DRAF",
        }
    }

    pub fn alasan_wajib(self) -> bool {
        self == Self::Tolak
    }

    fn dari(self) -> &'static [&'static str] {
        match self {
            Self::Ajukan => &["DRAF", "KONFLIK"],
            Self::Validasi | Self::Tolak => &["DIAJUKAN"],
            Self::Publikasi => &["DIVALIDASI"],
            Self::Kembalikan => &["DIAJUKAN", "DIVALIDASI"],
        }
    }

    /// `None` when the actor may apply this action to an entry in `status`, otherwise the reason code.
    ///
    /// Three-role separation: the recorder may not validate, reject or publish their own entry, and the
    /// validator may not publish what they validated. Only the superadmin may do both of the last two.
    pub fn periksa(
        self,
        status: &str,
        aktor_pencatat: bool,
        aktor_validator: bool,
        is_superadmin: bool,
    ) -> Option<&'static str> {
        if !self.dari().contains(&status) {
            return Some(SEBAB_STATUS);
        }
        match self {
            Self::Ajukan if !aktor_pencatat => Some(SEBAB_BUKAN_PEMILIK),
            Self::Validasi | Self::Tolak | Self::Publikasi if aktor_pencatat => Some(SEBAB_PEMISAHAN_TUGAS),
            Self::Publikasi if aktor_validator && !is_superadmin => Some(SEBAB_PEMISAHAN_TUGAS),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_order_is_enforced() {
        assert_eq!(
            AksiHarga::Publikasi.periksa("DIAJUKAN", false, false, false),
            Some(SEBAB_STATUS)
        );
        assert_eq!(AksiHarga::Publikasi.periksa("DIVALIDASI", false, false, false), None);
        assert_eq!(AksiHarga::Kembalikan.periksa("DIVALIDASI", false, true, false), None);
        assert_eq!(
            AksiHarga::Validasi.periksa("DITOLAK", false, false, false),
            Some(SEBAB_STATUS)
        );
    }

    #[test]
    fn three_roles_stay_separate() {
        for aksi in [AksiHarga::Validasi, AksiHarga::Tolak] {
            assert_eq!(aksi.periksa("DIAJUKAN", true, false, false), Some(SEBAB_PEMISAHAN_TUGAS));
        }
        assert_eq!(
            AksiHarga::Publikasi.periksa("DIVALIDASI", false, true, false),
            Some(SEBAB_PEMISAHAN_TUGAS)
        );
        assert_eq!(
            AksiHarga::Ajukan.periksa("DRAF", false, false, false),
            Some(SEBAB_BUKAN_PEMILIK)
        );
        assert_eq!(AksiHarga::Ajukan.periksa("DRAF", true, false, false), None);
    }

    #[test]
    fn the_superadmin_may_validate_and_publish_the_same_entry() {
        let periksa = |aksi: AksiHarga, status, pencatat, validator| aksi.periksa(status, pencatat, validator, true);
        assert_eq!(periksa(AksiHarga::Validasi, "DIAJUKAN", false, false), None);
        assert_eq!(periksa(AksiHarga::Publikasi, "DIVALIDASI", false, true), None);
        // The order of the steps stays, and nobody judges a price they recorded.
        assert_eq!(
            periksa(AksiHarga::Publikasi, "DIAJUKAN", false, false),
            Some(SEBAB_STATUS)
        );
        for (aksi, status) in [
            (AksiHarga::Validasi, "DIAJUKAN"),
            (AksiHarga::Tolak, "DIAJUKAN"),
            (AksiHarga::Publikasi, "DIVALIDASI"),
        ] {
            assert_eq!(periksa(aksi, status, true, true), Some(SEBAB_PEMISAHAN_TUGAS));
        }
    }

    #[test]
    fn a_conflict_is_settled_by_its_owner_only() {
        assert_eq!(AksiHarga::Ajukan.periksa("KONFLIK", true, false, false), None);
        assert_eq!(
            AksiHarga::Ajukan.periksa("KONFLIK", false, false, false),
            Some(SEBAB_BUKAN_PEMILIK)
        );
        for aksi in [
            AksiHarga::Validasi,
            AksiHarga::Tolak,
            AksiHarga::Publikasi,
            AksiHarga::Kembalikan,
        ] {
            assert_eq!(
                aksi.periksa("KONFLIK", false, false, false),
                Some(SEBAB_STATUS),
                "{aksi:?}"
            );
        }
    }

    #[test]
    fn web_action_names_are_accepted() {
        assert_eq!(AksiHarga::parse("validasi"), Some(AksiHarga::Validasi));
        assert_eq!(AksiHarga::parse(" TOLAK "), Some(AksiHarga::Tolak));
        assert_eq!(AksiHarga::parse("hapus"), None);
    }
}
