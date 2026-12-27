use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::error::SdkError;
use crate::domain::price::PriceAmount;

/// The price of another officer that differs from mine. The server never says who sent it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub price: i64,
    pub recorded_at: DateTime<Utc>,
}

impl std::fmt::Debug for Comparison {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Comparison({})", self.recorded_at)
    }
}

/// Why the officer has to look at a stored price again.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// `None` when the other price is gone, or the entry changed for another reason.
    pub comparison: Option<Comparison>,
    pub median: Option<i64>,
    /// A note is only accepted while the server itself calls it a conflict.
    pub accepts_note: bool,
}

impl std::fmt::Debug for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Conflict(accepts note: {})", self.accepts_note)
    }
}

/// What the officer decided about a stored price. Only the last decision is sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictResolution {
    /// My price is right; the validator reads why.
    Note {
        text: String,
        idempotency_key: uuid::Uuid,
    },
    /// The price was wrong.
    ChangePrice { price: PriceAmount, reason: String },
}

impl std::fmt::Debug for ConflictResolution {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Note { .. } => "Note",
            Self::ChangePrice { .. } => "ChangePrice",
        })
    }
}

fn checked(text: &str, shortest: usize, message: &str) -> Result<String, SdkError> {
    let text = text.trim();
    if (shortest..=500).contains(&text.chars().count()) {
        Ok(text.to_owned())
    } else {
        Err(SdkError::invalid_input(message))
    }
}

impl ConflictResolution {
    pub fn note(text: &str, idempotency_key: uuid::Uuid) -> Result<Self, SdkError> {
        Ok(Self::Note {
            text: checked(text, 1, "Tulis catatan 1 sampai 500 karakter.")?,
            idempotency_key,
        })
    }

    pub fn change_price(price: PriceAmount, reason: &str) -> Result<Self, SdkError> {
        Ok(Self::ChangePrice {
            price,
            reason: checked(reason, 3, "Tulis alasan 3 sampai 500 karakter.")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_and_reasons_keep_to_the_limits_of_the_server() {
        let key = uuid::Uuid::from_u128(1);
        for (length, is_note, is_reason) in [
            (0, false, false),
            (1, true, false),
            (2, true, false),
            (3, true, true),
            (500, true, true),
            (501, false, false),
        ] {
            let text = "é".repeat(length);
            assert_eq!(ConflictResolution::note(&text, key).is_ok(), is_note, "{length}");
            let price = PriceAmount::new(1).unwrap();
            assert_eq!(
                ConflictResolution::change_price(price, &text).is_ok(),
                is_reason,
                "{length}"
            );
        }
        assert!(ConflictResolution::note(" \n ", key).is_err());
    }
}
