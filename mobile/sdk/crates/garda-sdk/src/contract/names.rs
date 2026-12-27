//! Names of the contract for values of the domain.

use crate::contract::types::TipeDto;
use crate::domain::location::LocationSource;
use crate::domain::price::PriceType;
use crate::domain::queued_entry::ServerStatus;

impl PriceType {
    pub(crate) fn contract_name(self) -> &'static str {
        match self {
            Self::Retail => "ECERAN",
            Self::Producer => "PRODUSEN",
        }
    }
}

impl From<&TipeDto> for PriceType {
    fn from(name: &TipeDto) -> Self {
        if name.0 == "PRODUSEN" {
            Self::Producer
        } else {
            Self::Retail
        }
    }
}

impl LocationSource {
    pub(crate) fn from_contract(name: &str) -> Option<Self> {
        match name {
            "gps" => Some(Self::Gps),
            "jaringan" => Some(Self::Network),
            "simulasi" => Some(Self::Simulated),
            _ => None,
        }
    }

    pub(crate) fn contract_name(self) -> &'static str {
        match self {
            Self::Gps => "gps",
            Self::Network => "jaringan",
            Self::Simulated => "simulasi",
        }
    }
}

impl ServerStatus {
    /// A status this version does not know counts as submitted: it is on the server, and that is all we can say.
    pub(crate) fn from_contract(name: &str) -> Self {
        match name {
            "DRAF" => Self::Draft,
            "DIVALIDASI" => Self::Validated,
            "DIPUBLIKASI" => Self::Published,
            "DITOLAK" => Self::Rejected,
            "KONFLIK" => Self::Conflict,
            _ => Self::Submitted,
        }
    }
}
