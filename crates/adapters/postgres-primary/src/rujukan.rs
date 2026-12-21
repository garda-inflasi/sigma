//! Reference to a row by its numeric id or by its display code (`EWS-0901`), as old links still use codes.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rujukan {
    pub id: Option<i64>,
    pub kode: Option<String>,
}

impl Rujukan {
    /// `None` when `raw` is neither a positive decimal id nor a plausible code.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Ok(id) = raw.parse::<i64>() {
            return (id > 0).then_some(Self { id: Some(id), kode: None });
        }
        let aman = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':');
        (!raw.is_empty() && raw.len() <= 64 && raw.chars().all(aman))
            .then(|| Self { id: None, kode: Some(raw.to_string()) })
    }
}

impl From<i64> for Rujukan {
    fn from(id: i64) -> Self {
        Self { id: Some(id), kode: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_ids_and_the_rest_are_codes() {
        assert_eq!(Rujukan::parse("12"), Some(Rujukan::from(12)));
        assert_eq!(Rujukan::parse("EWS-0901").and_then(|r| r.kode), Some("EWS-0901".into()));
        for buruk in ["", "0", "-3", "a b", "x'; DROP"] {
            assert_eq!(Rujukan::parse(buruk), None, "{buruk}");
        }
    }
}
