//! A phone that wants notifications.

use std::fmt;

use kernel::ValidationError;

use super::push::JenisPush;

const TOKEN_MAKS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Android,
    Ios,
}

impl Platform {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }

    pub fn parse(teks: &str) -> Result<Self, ValidationError> {
        match teks {
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            _ => Err(ValidationError::new(
                "platform",
                "platform harus android atau ios",
            )),
        }
    }
}

/// Address of an installed application at the push service. Whoever has it can send to the phone, so it is never shown.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenPush(String);

impl TokenPush {
    pub fn parse(teks: &str) -> Result<Self, ValidationError> {
        let teks = teks.trim();
        if teks.is_empty() || teks.len() > TOKEN_MAKS || !teks.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ValidationError::new("token", "token push tidak valid"));
        }
        Ok(Self(teks.into()))
    }

    pub fn buka(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TokenPush {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenPush([REDACTED])")
    }
}

/// Kinds the phone asks for, each once; none means all.
pub fn parse_topik(topik: &[String]) -> Result<Vec<JenisPush>, ValidationError> {
    let mut hasil = Vec::new();
    for t in topik {
        let jenis = JenisPush::parse(t).ok_or_else(|| {
            let nama = JenisPush::SEMUA.map(JenisPush::nama).join(", ");
            ValidationError::new("topik", format!("topik harus dari {nama}"))
        })?;
        if !hasil.contains(&jenis) {
            hasil.push(jenis);
        }
    }
    Ok(hasil)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_one_word_and_never_printed() {
        let t = TokenPush::parse(" abc:DEF-1_2 ").unwrap();
        assert_eq!(t.buka(), "abc:DEF-1_2");
        assert!(!format!("{t:?}").contains("abc"));
        for salah in ["", "  ", "a b", "a\nb", &"x".repeat(TOKEN_MAKS + 1)] {
            assert_eq!(TokenPush::parse(salah).unwrap_err().field, "token");
        }
    }

    #[test]
    fn topics_are_known_kinds_and_listed_once() {
        let baca = |t: &[&str]| parse_topik(&t.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>());
        assert_eq!(baca(&[]).unwrap(), []);
        let dua = baca(&["HARGA_DITOLAK", "TUGAS_BARU", "HARGA_DITOLAK"]).unwrap();
        assert_eq!(dua, [JenisPush::HargaDitolak, JenisPush::TugasBaru]);
        assert_eq!(baca(&["PROMO"]).unwrap_err().field, "topik");
    }
}
