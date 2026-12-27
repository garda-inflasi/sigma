use garda_sdk::application::usecases::cached_fetch::Timestamped;
use garda_sdk::domain::{performance, profile};

use super::error::SdkException;
use super::sdk::Sdk;

pub struct Profile {
    pub name: String,
    pub email: String,
    /// With country code, `+62…`.
    pub phone: Option<String>,
    pub role: String,
    pub regency_code: Option<String>,
    pub regency_name: Option<String>,
    pub may_record: bool,
    pub is_two_factor_on: bool,
    /// The account may not turn it off.
    pub is_two_factor_required: bool,
    pub backup_codes_left: Option<i64>,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Profile")
    }
}

impl From<profile::Profile> for Profile {
    fn from(profile: profile::Profile) -> Self {
        Self {
            may_record: profile.may_record(),
            name: profile.name,
            email: profile.email,
            phone: profile.phone,
            role: profile.role,
            regency_code: profile.regency_code,
            regency_name: profile.regency_name,
            is_two_factor_on: profile.is_two_factor_on,
            is_two_factor_required: profile.is_two_factor_required,
            backup_codes_left: profile.backup_codes_left,
        }
    }
}

/// Own numbers of one month. A percentage is `None` while there is nothing to count.
#[derive(Debug)]
pub struct Performance {
    /// `2026-12`.
    pub month: String,
    pub sent_entries: i64,
    pub completed_tasks_percent: Option<f64>,
    pub on_time_percent: Option<f64>,
    pub accepted_entries_percent: Option<f64>,
    /// Milliseconds since 1970.
    pub updated_at: i64,
    pub is_from_cache: bool,
}

impl From<Timestamped<performance::Performance>> for Performance {
    fn from(answer: Timestamped<performance::Performance>) -> Self {
        let performance = answer.value;
        Self {
            month: performance.month,
            sent_entries: performance.sent_entries,
            completed_tasks_percent: performance.completed_tasks_percent,
            on_time_percent: performance.on_time_percent,
            accepted_entries_percent: performance.accepted_entries_percent,
            updated_at: performance.updated_at.timestamp_millis(),
            is_from_cache: answer.is_from_cache,
        }
    }
}

impl Sdk {
    pub async fn cached_profile(&self) -> Result<Option<Profile>, SdkException> {
        let profile = self.composition.load_profile.cached(&self.vault).await?;
        Ok(profile.map(|profile| profile.value.into()))
    }

    pub async fn load_profile(&self) -> Result<Profile, SdkException> {
        let profile = self.composition.load_profile.execute(&self.vault).await?;
        Ok(profile.value.into())
    }

    /// `phone` are the digits after `+62`; empty removes the number.
    pub async fn update_profile(&self, name: String, phone: String) -> Result<Profile, SdkException> {
        let use_case = &self.composition.update_profile;
        Ok(use_case.execute(&self.vault, &name, &phone).await?.into())
    }

    pub async fn cached_performance(&self) -> Result<Option<Performance>, SdkException> {
        let performance = self.composition.load_performance.cached(&self.vault).await?;
        Ok(performance.map(Into::into))
    }

    pub async fn load_performance(&self) -> Result<Performance, SdkException> {
        Ok(self
            .composition
            .load_performance
            .execute(&self.vault)
            .await?
            .into())
    }
}
