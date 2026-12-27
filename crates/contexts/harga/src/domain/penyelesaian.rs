//! What an officer may still change about a price that is stored.

use kernel::{KernelError, ValidationError, normalize_multiline};

use super::kiriman::HargaRupiah;
use super::status::StatusEntri;

fn teks(field: &'static str, nilai: &str, min: usize) -> Result<String, ValidationError> {
    normalize_multiline(field, nilai, min, 500, false).map_err(|e| match e {
        KernelError::Validation(pesan) => ValidationError::new(field, pesan),
        e => ValidationError::new(field, e.to_string()),
    })
}

/// Why a price was changed: 3 to 500 characters of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alasan(String);

impl Alasan {
    pub fn parse(nilai: &str) -> Result<Self, ValidationError> {
        teks("alasan", nilai, 3).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the officer tells the validator about a conflict: 1 to 500 characters of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catatan(String);

impl Catatan {
    pub fn parse(nilai: &str) -> Result<Self, ValidationError> {
        teks("catatan", nilai, 1).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Penolakan {
    /// Validated, published or rejected.
    Terkunci(StatusEntri),
    /// The officer decided on an older version than the current one.
    VersiBerubah {
        versi: i32,
        status: StatusEntri,
    },
    BukanKonflik(StatusEntri),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Langkah {
    /// Write it; the entry goes (back) to the validator.
    Tulis,
    /// The entry already is as asked.
    SudahBegitu,
}

/// Newest version that the officer made, with the reason given for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerubahanLama {
    pub versi: i32,
    pub harga: i32,
    pub alasan: Option<String>,
}

#[derive(Debug)]
pub struct PermintaanUbah<'a> {
    /// Version the officer saw.
    pub versi: i32,
    pub harga: HargaRupiah,
    pub alasan: &'a Alasan,
}

impl PermintaanUbah<'_> {
    /// Sent again, because the answer to the first time was lost.
    fn is_ulangan(&self, lama: Option<&PerubahanLama>) -> bool {
        lama.is_some_and(|l| {
            self.versi < l.versi
                && self.harga.nilai() == l.harga
                && l.alasan.as_deref() == Some(self.alasan.as_str())
        })
    }

    pub fn putuskan(
        &self,
        status: StatusEntri,
        versi: i32,
        harga: i32,
        lama: Option<&PerubahanLama>,
    ) -> Result<Langkah, Penolakan> {
        if self.is_ulangan(lama) {
            return Ok(Langkah::SudahBegitu);
        }
        match status {
            StatusEntri::Divalidasi | StatusEntri::Dipublikasi | StatusEntri::Ditolak => {
                Err(Penolakan::Terkunci(status))
            }
            StatusEntri::Draf | StatusEntri::Diajukan | StatusEntri::Konflik if versi != self.versi => {
                Err(Penolakan::VersiBerubah { versi, status })
            }
            StatusEntri::Diajukan if harga == self.harga.nilai() => Ok(Langkah::SudahBegitu),
            StatusEntri::Draf | StatusEntri::Diajukan | StatusEntri::Konflik => Ok(Langkah::Tulis),
        }
    }
}

/// `tersimpan` is the note the entry has now.
pub fn putuskan_catatan(
    status: StatusEntri,
    tersimpan: Option<&str>,
    catatan: &Catatan,
) -> Result<Langkah, Penolakan> {
    match status {
        StatusEntri::Konflik => Ok(Langkah::Tulis),
        _ if tersimpan == Some(catatan.as_str()) => Ok(Langkah::SudahBegitu),
        _ => Err(Penolakan::BukanKonflik(status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_can_be_changed_until_a_validator_decided() {
        let alasan = Alasan::parse("salah ketik").unwrap();
        let minta = |versi, harga| PermintaanUbah {
            versi,
            harga: HargaRupiah::parse(harga).unwrap(),
            alasan: &alasan,
        };
        for status in StatusEntri::SEMUA {
            let hasil = minta(2, 70).putuskan(status, 2, 60, None);
            let lama = minta(1, 70).putuskan(status, 2, 60, None);
            match status {
                StatusEntri::Draf | StatusEntri::Diajukan | StatusEntri::Konflik => {
                    assert_eq!(hasil, Ok(Langkah::Tulis));
                    assert_eq!(lama, Err(Penolakan::VersiBerubah { versi: 2, status }));
                }
                _ => assert_eq!((hasil, lama), (Err(Penolakan::Terkunci(status)), hasil)),
            }
        }
        // The same price settles a conflict and a returned entry, but adds nothing to a submitted one.
        let sama = |status| minta(2, 60).putuskan(status, 2, 60, None);
        assert_eq!(sama(StatusEntri::Konflik), Ok(Langkah::Tulis));
        assert_eq!(sama(StatusEntri::Draf), Ok(Langkah::Tulis));
        assert_eq!(sama(StatusEntri::Diajukan), Ok(Langkah::SudahBegitu));
    }

    #[test]
    fn a_change_sent_twice_is_recognized_whatever_happened_since() {
        let alasan = Alasan::parse("salah ketik").unwrap();
        let minta = PermintaanUbah {
            versi: 1,
            harga: HargaRupiah::parse(70).unwrap(),
            alasan: &alasan,
        };
        let lama = PerubahanLama {
            versi: 2,
            harga: 70,
            alasan: Some("salah ketik".into()),
        };
        for status in StatusEntri::SEMUA {
            assert_eq!(
                minta.putuskan(status, 3, 70, Some(&lama)),
                Ok(Langkah::SudahBegitu)
            );
        }
        let lain = PerubahanLama {
            alasan: Some("lain".into()),
            ..lama
        };
        let hasil = minta.putuskan(StatusEntri::Diajukan, 2, 70, Some(&lain));
        assert!(matches!(hasil, Err(Penolakan::VersiBerubah { versi: 2, .. })));
    }

    #[test]
    fn a_note_settles_a_conflict_once() {
        let catatan = Catatan::parse(" harga grosir ").unwrap();
        assert_eq!(
            putuskan_catatan(StatusEntri::Konflik, None, &catatan),
            Ok(Langkah::Tulis)
        );
        for status in StatusEntri::SEMUA
            .into_iter()
            .filter(|s| *s != StatusEntri::Konflik)
        {
            assert_eq!(
                putuskan_catatan(status, Some("harga grosir"), &catatan),
                Ok(Langkah::SudahBegitu)
            );
            for lain in [None, Some("lain")] {
                assert_eq!(
                    putuskan_catatan(status, lain, &catatan),
                    Err(Penolakan::BukanKonflik(status))
                );
            }
        }
    }

    #[test]
    fn texts_are_plain_and_bounded() {
        for (teks, sah) in [
            ("ab", false),
            ("abc", true),
            ("a\u{0}bc", false),
            ("<b>abc</b>", false),
        ] {
            assert_eq!(Alasan::parse(teks).is_ok(), sah, "{teks:?}");
        }
        assert!(Alasan::parse(&"é".repeat(500)).is_ok() && Alasan::parse(&"é".repeat(501)).is_err());
        assert!(Catatan::parse("a").is_ok());
        assert_eq!(Catatan::parse("  ").unwrap_err().field, "catatan");
    }
}
