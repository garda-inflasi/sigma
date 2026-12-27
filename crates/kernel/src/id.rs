//! Typed ids, so the id of one kind of row cannot be passed for another.
//!
//! In JSON every id is a string: old tables use `BIGINT`, new ones UUID, and clients must not depend on which.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Kind of row an id belongs to, and how that table stores it.
pub trait JenisId {
    const NAMA: &'static str;
    type Nilai: NilaiId;
}

pub trait NilaiId: Copy + Eq + Ord + Hash + fmt::Display + FromStr {
    fn sah(self) -> bool;
}

impl NilaiId for i64 {
    fn sah(self) -> bool {
        self > 0
    }
}

impl NilaiId for Uuid {
    fn sah(self) -> bool {
        !self.is_nil()
    }
}

pub struct Id<J: JenisId>(J::Nilai);

impl<J: JenisId> Id<J> {
    pub fn new(nilai: J::Nilai) -> Option<Self> {
        nilai.sah().then_some(Self(nilai))
    }

    /// Only the exact text this API prints is an id: `"42"`, not `"042"`, `"+42"` or `" 42"`.
    pub fn parse(teks: &str) -> Option<Self> {
        teks.parse().ok().and_then(Self::new).filter(|id| id.to_string() == teks)
    }

    pub fn nilai(self) -> J::Nilai {
        self.0
    }
}

// Derives would also demand these traits from the marker `J`.
impl<J: JenisId> Clone for Id<J> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<J: JenisId> Copy for Id<J> {}
impl<J: JenisId> PartialEq for Id<J> {
    fn eq(&self, lain: &Self) -> bool {
        self.0 == lain.0
    }
}
impl<J: JenisId> Eq for Id<J> {}
impl<J: JenisId> PartialOrd for Id<J> {
    fn partial_cmp(&self, lain: &Self) -> Option<Ordering> {
        Some(self.cmp(lain))
    }
}
impl<J: JenisId> Ord for Id<J> {
    fn cmp(&self, lain: &Self) -> Ordering {
        self.0.cmp(&lain.0)
    }
}
impl<J: JenisId> Hash for Id<J> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.hash(h);
    }
}
impl<J: JenisId> fmt::Debug for Id<J> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", J::NAMA, self.0)
    }
}
impl<J: JenisId> fmt::Display for Id<J> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl<J: JenisId> Serialize for Id<J> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de, J: JenisId> Deserialize<'de> for Id<J> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let teks = String::deserialize(d)?;
        Self::parse(&teks).ok_or_else(|| serde::de::Error::custom(format!("id {} tidak valid", J::NAMA)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    enum Entri {}
    impl JenisId for Entri {
        const NAMA: &'static str = "entri";
        type Nilai = i64;
    }
    enum Akun {}
    impl JenisId for Akun {
        const NAMA: &'static str = "akun";
        type Nilai = Uuid;
    }

    #[test]
    fn numeric_ids_are_decimal_strings_in_json() {
        let id = Id::<Entri>::new(42).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"42\"");
        assert_eq!(serde_json::from_str::<Id<Entri>>("\"42\"").unwrap(), id);
        for buruk in ["\"0\"", "\"-1\"", "\"042\"", "\"+42\"", "\" 42\"", "\"a\"", "42"] {
            assert!(serde_json::from_str::<Id<Entri>>(buruk).is_err(), "{buruk}");
        }
    }

    #[test]
    fn uuid_ids_use_their_canonical_text() {
        let teks = "0190a5b2-7c1e-7000-8000-000000000001";
        assert_eq!(Id::<Akun>::parse(teks).unwrap().to_string(), teks);
        assert!(Id::<Akun>::parse(&teks.to_uppercase()).is_none());
        assert!(Id::<Akun>::new(Uuid::nil()).is_none());
    }
}
