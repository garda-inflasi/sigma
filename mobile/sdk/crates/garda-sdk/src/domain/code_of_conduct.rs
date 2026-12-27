use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeOfConductPoint {
    pub title: Option<String>,
    pub text: String,
}

/// The code of conduct that is in force. Prices are refused until this version is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeOfConduct {
    pub version: String,
    pub title: String,
    pub points: Vec<CodeOfConductPoint>,
    /// Also set when it was accepted on this phone and the server does not know yet.
    pub accepted_at: Option<DateTime<Utc>>,
}
