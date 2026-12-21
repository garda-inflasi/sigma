//! Refresh token atomic rotation & reuse detection state machine.

use chrono::{DateTime, Utc};

use crate::domain::RefreshTokenRecord;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshRotationOutcome {
    /// Token is valid and unused; caller must mark it used and issue a replacement token atomically.
    Rotate,
    /// Token expired normally; reject with 401.
    Expired,
    /// Token was already revoked; reject with 401.
    Revoked,
    /// Token was already consumed earlier! Caller MUST revoke the entire session immediately.
    ReuseDetected { session_id: uuid::Uuid, user_id: uuid::Uuid },
}

pub fn rotate_refresh_token(record: &RefreshTokenRecord, now: DateTime<Utc>) -> RefreshRotationOutcome {
    if record.used_at.is_some() {
        return RefreshRotationOutcome::ReuseDetected {
            session_id: record.session_id,
            user_id: record.user_id,
        };
    }
    if record.revoked_at.is_some() {
        return RefreshRotationOutcome::Revoked;
    }
    if record.expires_at <= now {
        return RefreshRotationOutcome::Expired;
    }
    RefreshRotationOutcome::Rotate
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use uuid::Uuid;

    use super::*;
    use crate::domain::LoginLockoutState;

    fn sample_refresh(now: DateTime<Utc>) -> RefreshTokenRecord {
        RefreshTokenRecord {
            id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            token_hash: "abc".into(),
            used_at: None,
            revoked_at: None,
            expires_at: now + Duration::hours(24),
        }
    }

    #[test]
    fn refresh_rotation_detects_reuse_expiry_and_revocation() {
        let now = Utc::now();
        let rec = sample_refresh(now);
        assert_eq!(rotate_refresh_token(&rec, now), RefreshRotationOutcome::Rotate);

        let mut used = rec.clone();
        used.used_at = Some(now - Duration::seconds(5));
        assert_eq!(
            rotate_refresh_token(&used, now),
            RefreshRotationOutcome::ReuseDetected {
                session_id: rec.session_id,
                user_id: rec.user_id
            }
        );

        let mut revoked = rec.clone();
        revoked.revoked_at = Some(now);
        assert_eq!(rotate_refresh_token(&revoked, now), RefreshRotationOutcome::Revoked);

        let mut expired = rec;
        expired.expires_at = now - Duration::seconds(1);
        assert_eq!(rotate_refresh_token(&expired, now), RefreshRotationOutcome::Expired);
    }

    #[test]
    fn lockout_triggers_after_five_failures_and_resets_on_success() {
        let now = Utc::now();
        let mut state = LoginLockoutState::default();
        for _ in 0..4 {
            state.record_failure(now);
            assert!(!state.is_locked(now));
        }
        state.record_failure(now);
        assert!(state.is_locked(now));
        assert_eq!(state.remaining_lock_secs(now), 900);

        state.record_success();
        assert!(!state.is_locked(now));
        assert_eq!(state.failed_attempts, 0);
    }
}
