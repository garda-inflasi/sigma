use serde::{Deserialize, Serialize};

use crate::domain::error::SdkError;

/// Highest price the server accepts, in rupiah.
pub const HIGHEST_PRICE: i64 = 100_000_000;

/// A price in rupiah that the server accepts.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct PriceAmount(i64);

impl std::fmt::Debug for PriceAmount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PriceAmount")
    }
}

impl PriceAmount {
    pub fn new(rupiah: i64) -> Result<Self, SdkError> {
        if rupiah < 1 {
            return Err(SdkError::invalid_input("Masukkan harga dulu"));
        }
        if rupiah > HIGHEST_PRICE {
            return Err(SdkError::invalid_input("Harga paling tinggi Rp 100.000.000"));
        }
        Ok(Self(rupiah))
    }

    pub fn rupiah(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for PriceAmount {
    type Error = SdkError;
    fn try_from(rupiah: i64) -> Result<Self, SdkError> {
        Self::new(rupiah)
    }
}

impl From<PriceAmount> for i64 {
    fn from(amount: PriceAmount) -> Self {
        amount.0
    }
}

/// Wholesale prices exist in the contract, but the server does not accept them yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PriceType {
    /// Paid by the buyer.
    Retail,
    /// Received by the producer.
    Producer,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_prices_the_server_accepts_exist() {
        for (rupiah, is_accepted) in [
            (i64::MIN, false),
            (-1, false),
            (0, false),
            (1, true),
            (HIGHEST_PRICE, true),
            (HIGHEST_PRICE + 1, false),
            (i64::MAX, false),
        ] {
            let amount = PriceAmount::new(rupiah);
            assert_eq!(amount.is_ok(), is_accepted, "{rupiah}");
            assert_eq!(
                serde_json::from_str::<PriceAmount>(&rupiah.to_string()).is_ok(),
                is_accepted
            );
        }
    }
}
