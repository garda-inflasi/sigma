//! Domain entities & state transitions for authentication, lockout, and sessions.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::policy::{LOCKOUT_DURATION_SECS, MAX_LOGIN_FAILURES};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserAccount {
    pub id: Uuid,
    pub email: String,
    pub full_name: String,
    pub role: String,
    pub password_hash: String,
    pub is_active: bool,
    pub mfa_enabled: bool,
    pub mfa_secret_sealed: Option<String>,
    pub mfa_last_step: Option<i64>,
    pub password_change_required: bool,
    pub mfa_setup_required: bool,
    pub org: Option<String>,
    pub kab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub geo_label: Option<String>,
    pub metode_login: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl SessionRecord {
    pub fn is_active(&self, now: DateTime<Utc>) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshTokenRecord {
    pub id: Uuid,
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub token_hash: String,
    pub used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
}

/// Per-email failed-login lockout tracker matching Go `kunci_login`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginLockoutState {
    pub failed_attempts: u32,
    pub locked_until: Option<DateTime<Utc>>,
}

impl LoginLockoutState {
    pub fn is_locked(&self, now: DateTime<Utc>) -> bool {
        self.locked_until.is_some_and(|until| until > now)
    }

    pub fn remaining_lock_secs(&self, now: DateTime<Utc>) -> i64 {
        self.locked_until
            .map(|until| (until - now).num_seconds().max(0))
            .unwrap_or(0)
    }

    pub fn record_failure(&mut self, now: DateTime<Utc>) {
        if self.locked_until.is_some_and(|until| until <= now) {
            self.failed_attempts = 0;
            self.locked_until = None;
        }
        self.failed_attempts = self.failed_attempts.saturating_add(1);
        if self.failed_attempts >= MAX_LOGIN_FAILURES {
            self.locked_until = Some(now + Duration::seconds(LOCKOUT_DURATION_SECS));
        }
    }

    pub fn record_success(&mut self) {
        self.failed_attempts = 0;
        self.locked_until = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthOutcome {
    /// Login succeeded immediately (access + refresh tokens).
    Authenticated { user_id: Uuid, session_id: Uuid },
    /// Password verified; user must complete MFA challenge (`aud=garda-mfa`).
    MfaChallengeRequired { user_id: Uuid, challenge_ttl_secs: i64 },
}
