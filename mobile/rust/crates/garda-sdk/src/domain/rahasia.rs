use std::fmt;

use zeroize::Zeroizing;

/// Token, sandi, atau kunci. Tidak tercetak, dan dikosongkan dari memori saat dibuang.
#[derive(Clone, PartialEq, Eq)]
pub struct Rahasia(Zeroizing<String>);

impl Rahasia {
    pub fn baru(isi: impl Into<String>) -> Self {
        Self(Zeroizing::new(isi.into()))
    }

    pub fn buka(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Rahasia {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Rahasia(…)")
    }
}
