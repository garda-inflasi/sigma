use crate::domain::error::SdkError;

/// Small settings of this install, shared by all accounts. Not encrypted: never put personal data here.
pub trait Preferences: Send + Sync {
    /// Unreadable content counts as missing.
    fn read(&self, key: &str) -> Option<String>;
    /// `None` removes the key.
    fn write(&self, key: &str, value: Option<&str>) -> Result<(), SdkError>;
}
