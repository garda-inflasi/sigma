//! Who did what to an entry, as far as the reader may know.

use super::status::StatusEntri;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pelaku {
    /// Written by the system, or by an account that is gone.
    Sistem,
    Pemilik,
    Lain {
        nama: String,
    },
}

impl Pelaku {
    /// `ke` is the status the actor gave. The name is only for readers who see the prices of others anyway.
    pub fn label(&self, ke: StatusEntri, boleh_nama: bool) -> String {
        let label = match self {
            Self::Sistem => "Sistem",
            Self::Pemilik => "Petugas",
            Self::Lain { nama } if boleh_nama => nama,
            Self::Lain { .. } => match ke {
                StatusEntri::Divalidasi | StatusEntri::Ditolak | StatusEntri::Draf => "Validator",
                StatusEntri::Dipublikasi => "Penerbit",
                StatusEntri::Diajukan | StatusEntri::Konflik => "Pengelola",
            },
        };
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_only_told_to_who_may_know_it() {
        let lain = Pelaku::Lain {
            nama: "Cut Rahasia".into(),
        };
        for ke in StatusEntri::SEMUA {
            assert!(!lain.label(ke, false).contains("Rahasia"), "{ke:?}");
            assert_eq!(lain.label(ke, true), "Cut Rahasia");
            assert_eq!(Pelaku::Pemilik.label(ke, false), "Petugas");
        }
        assert_eq!(lain.label(StatusEntri::Ditolak, false), "Validator");
        assert_eq!(lain.label(StatusEntri::Dipublikasi, false), "Penerbit");
        assert_eq!(Pelaku::Sistem.label(StatusEntri::Diajukan, true), "Sistem");
    }
}
