//! Photo evidence of a price: the original as it was sent, and a small copy of it.

use kernel::CakupanPeran;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foto {
    pub id: i64,
    /// Name of the original in the photo storage.
    pub kunci: String,
    pub mime: String,
    /// SHA-256 of the original, in hex.
    pub checksum: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ukuran {
    Asli,
    Thumb,
}

impl Foto {
    /// Changes when the photo is replaced, and differs between the sizes.
    pub fn tag(&self, ukuran: Ukuran) -> String {
        let pendek = self.checksum.get(..16).unwrap_or(&self.checksum);
        match ukuran {
            Ukuran::Asli => pendek.into(),
            Ukuran::Thumb => format!("{pendek}-t"),
        }
    }
}

/// Name of the small copy, made from the name of the original.
pub fn kunci_thumb(kunci: &str) -> String {
    let dasar = kunci.rsplit_once('.').map_or(kunci, |(d, _)| d);
    format!("{dasar}.thumb.jpg")
}

/// An entry as far as its photo is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntriFoto {
    /// Status as the `harga` context names it.
    pub status: String,
    pub terakhir: Option<Foto>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Putusan {
    Terima,
    /// This photo is already the latest one.
    Ulangan(Foto),
    Terkunci,
}

impl EntriFoto {
    /// A validated price keeps the evidence it was validated with, but a first photo may still arrive late.
    pub fn putuskan(self, checksum: &str) -> Putusan {
        let is_final = matches!(self.status.as_str(), "DIVALIDASI" | "DIPUBLIKASI");
        match self.terakhir {
            Some(f) if f.checksum == checksum => Putusan::Ulangan(f),
            Some(_) if is_final => Putusan::Terkunci,
            _ => Putusan::Terima,
        }
    }
}

/// Whose photos a caller may open. Their own are always among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AksesFoto {
    pub pemilik_id: Uuid,
    pub semua: bool,
    pub kabupaten_kode: Option<String>,
}

impl AksesFoto {
    pub fn milik(pemilik_id: Uuid) -> Self {
        Self {
            pemilik_id,
            semua: false,
            kabupaten_kode: None,
        }
    }

    pub fn dalam(pemilik_id: Uuid, cakupan: CakupanPeran) -> Self {
        let milik = Self::milik(pemilik_id);
        match cakupan {
            CakupanPeran::All => Self { semua: true, ..milik },
            CakupanPeran::Kabupaten(kode) => Self {
                kabupaten_kode: Some(kode),
                ..milik
            },
            CakupanPeran::OwnOnly(_) => milik,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_validated_price_takes_a_late_photo_but_no_other_one() {
        let foto = Foto {
            id: 1,
            kunci: "a.b.png".into(),
            mime: "image/png".into(),
            checksum: "0123456789abcdef0".into(),
        };
        let entri = |status: &str, terakhir: Option<&Foto>| EntriFoto {
            status: status.into(),
            terakhir: terakhir.cloned(),
        };
        for status in [
            "DRAF",
            "DIAJUKAN",
            "KONFLIK",
            "DITOLAK",
            "DIVALIDASI",
            "DIPUBLIKASI",
        ] {
            assert_eq!(entri(status, None).putuskan("x"), Putusan::Terima);
            let sama = entri(status, Some(&foto)).putuskan(&foto.checksum);
            assert_eq!(sama, Putusan::Ulangan(foto.clone()));
        }
        assert_eq!(entri("DITOLAK", Some(&foto)).putuskan("x"), Putusan::Terima);
        for status in ["DIVALIDASI", "DIPUBLIKASI"] {
            assert_eq!(entri(status, Some(&foto)).putuskan("x"), Putusan::Terkunci);
        }
        assert_eq!(kunci_thumb(&foto.kunci), "a.b.thumb.jpg");
        assert_eq!(
            [foto.tag(Ukuran::Asli), foto.tag(Ukuran::Thumb)],
            ["0123456789abcdef", "0123456789abcdef-t"]
        );
    }
}
