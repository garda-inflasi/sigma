//! Explainability & EWS signal contracts.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorAttribution {
    pub feature: String,
    pub contribution: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XaiSummary {
    pub commodity_code: String,
    pub regency_code: String,
    pub method: String,
    pub factors: Vec<FactorAttribution>,
    pub missing_features: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsSignal {
    pub commodity_code: String,
    pub regency_code: String,
    pub severity: String,
    pub reason: String,
}
