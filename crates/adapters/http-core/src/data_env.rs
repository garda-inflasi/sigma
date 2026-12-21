//! `X-Garda-Data-Env` / `?data_env=` context header (`staging` | `prod`).

use http::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};

pub const DATA_ENV_HEADER: &str = "x-garda-data-env";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataEnv {
    #[default]
    Prod,
    Staging,
}

impl DataEnv {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prod => "prod",
            Self::Staging => "staging",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "prod" | "production" => Some(Self::Prod),
            "staging" => Some(Self::Staging),
            _ => None,
        }
    }

    pub fn from_headers(headers: &HeaderMap) -> Self {
        headers
            .get(DATA_ENV_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(Self::from_raw)
            .unwrap_or(Self::Prod)
    }

    pub fn apply_header(self, headers: &mut HeaderMap) {
        headers.insert(DATA_ENV_HEADER, HeaderValue::from_static(self.as_str()));
    }
}
