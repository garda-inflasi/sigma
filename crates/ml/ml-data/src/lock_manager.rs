//! Distributed worker lease lock backed by PostgreSQL (`ml_worker_locks` + fencing token).
//!
//! Replaces MongoDB `ml_worker_locks` so coordination lives solely inside PostgreSQL.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use ml_domain::errors::DomainError;
use sqlx::{PgPool, Row};

/// Default lock name guarding the hourly ML cycle worker.
pub const DEFAULT_CYCLE_LOCK_NAME: &str = "ml_cycle_worker";

/// Active lease receipt carrying a monotonically increasing fencing token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockLease {
    pub lock_name: String,
    pub owner_id: String,
    pub fencing_token: i64,
    pub expires_at: DateTime<Utc>,
}

/// Async distributed lock manager trait.
#[async_trait]
pub trait AsyncLockManager: Send + Sync {
    async fn try_acquire(
        &self,
        lock_name: &str,
        owner_id: &str,
        ttl_secs: u64,
    ) -> Result<Option<LockLease>, DomainError>;

    async fn renew(&self, lease: &LockLease, ttl_secs: u64) -> Result<LockLease, DomainError>;

    async fn assert_held(&self, lease: &LockLease) -> Result<(), DomainError>;

    async fn release(&self, lease: &LockLease) -> Result<(), DomainError>;
}

/// PostgreSQL implementation using `ml_worker_locks` with atomic upsert & fencing tokens.
#[derive(Debug, Clone)]
pub struct PostgresLockManager {
    pool: PgPool,
}

impl PostgresLockManager {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl AsyncLockManager for PostgresLockManager {
    async fn try_acquire(
        &self,
        lock_name: &str,
        owner_id: &str,
        ttl_secs: u64,
    ) -> Result<Option<LockLease>, DomainError> {
        let now = Utc::now();
        let expires_at = now + TimeDelta::seconds(ttl_secs as i64);

        let row = sqlx::query(
            r#"
            INSERT INTO ml_worker_locks (lock_name, owner_id, fencing_token, acquired_at, kedaluwarsa)
            VALUES ($1, $2, 1, $3, $4)
            ON CONFLICT (lock_name) DO UPDATE
            SET owner_id = EXCLUDED.owner_id,
                fencing_token = ml_worker_locks.fencing_token + 1,
                acquired_at = EXCLUDED.acquired_at,
                kedaluwarsa = EXCLUDED.kedaluwarsa
            WHERE ml_worker_locks.kedaluwarsa < $3
               OR ml_worker_locks.owner_id = EXCLUDED.owner_id
            RETURNING fencing_token, kedaluwarsa
            "#,
        )
        .bind(lock_name)
        .bind(owner_id)
        .bind(now)
        .bind(expires_at)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::CycleLock(format!("gagal acquire lock '{lock_name}': {e}")))?;

        Ok(row.map(|r| LockLease {
            lock_name: lock_name.into(),
            owner_id: owner_id.into(),
            fencing_token: r.get("fencing_token"),
            expires_at: r.get("kedaluwarsa"),
        }))
    }

    async fn renew(&self, lease: &LockLease, ttl_secs: u64) -> Result<LockLease, DomainError> {
        let now = Utc::now();
        let next_expiry = now + TimeDelta::seconds(ttl_secs as i64);
        let updated = sqlx::query(
            r#"
            UPDATE ml_worker_locks
            SET kedaluwarsa = $4
            WHERE lock_name = $1 AND owner_id = $2 AND fencing_token = $3 AND kedaluwarsa >= $5
            RETURNING kedaluwarsa
            "#,
        )
        .bind(&lease.lock_name)
        .bind(&lease.owner_id)
        .bind(lease.fencing_token)
        .bind(next_expiry)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::CycleLock(format!("gagal renew lock '{}': {e}", lease.lock_name)))?;

        match updated {
            Some(r) => Ok(LockLease {
                expires_at: r.get("kedaluwarsa"),
                ..lease.clone()
            }),
            None => Err(DomainError::CycleLock(format!(
                "lease lock '{}' sudah diambil alih worker lain",
                lease.lock_name
            ))),
        }
    }

    async fn assert_held(&self, lease: &LockLease) -> Result<(), DomainError> {
        let now = Utc::now();
        let held: Option<i64> = sqlx::query_scalar(
            r#"
            SELECT fencing_token FROM ml_worker_locks
            WHERE lock_name = $1 AND owner_id = $2 AND fencing_token = $3 AND kedaluwarsa >= $4
            "#,
        )
        .bind(&lease.lock_name)
        .bind(&lease.owner_id)
        .bind(lease.fencing_token)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| DomainError::CycleLock(format!("gagal cek lock '{}': {e}", lease.lock_name)))?;

        if held.is_some() {
            Ok(())
        } else {
            Err(DomainError::CycleLock(format!(
                "fencing token {} tidak lagi memegang '{}'",
                lease.fencing_token, lease.lock_name
            )))
        }
    }

    async fn release(&self, lease: &LockLease) -> Result<(), DomainError> {
        // Expire the row instead of deleting so `fencing_token` stays strictly monotonic across releases.
        sqlx::query(
            r#"
            UPDATE ml_worker_locks
            SET kedaluwarsa = now() - interval '1 second'
            WHERE lock_name = $1 AND owner_id = $2 AND fencing_token = $3
            "#,
        )
        .bind(&lease.lock_name)
        .bind(&lease.owner_id)
        .bind(lease.fencing_token)
        .execute(&self.pool)
        .await
        .map_err(|e| DomainError::CycleLock(format!("gagal release lock '{}': {e}", lease.lock_name)))?;
        Ok(())
    }
}

/// Deterministic in-memory lock manager for unit tests.
#[derive(Debug, Default, Clone)]
pub struct InMemoryLockManager {
    state: Arc<tokio::sync::Mutex<BTreeMap<String, (LockLease, u64)>>>,
}

#[async_trait]
impl AsyncLockManager for InMemoryLockManager {
    async fn try_acquire(
        &self,
        lock_name: &str,
        owner_id: &str,
        ttl_secs: u64,
    ) -> Result<Option<LockLease>, DomainError> {
        let mut map = self.state.lock().await;
        let now = Utc::now();
        let next_expiry = now + TimeDelta::seconds(ttl_secs as i64);

        if let Some((current, seq)) = map.get_mut(lock_name) {
            if current.expires_at >= now && current.owner_id != owner_id {
                return Ok(None);
            }
            *seq += 1;
            let lease = LockLease {
                lock_name: lock_name.into(),
                owner_id: owner_id.into(),
                fencing_token: *seq as i64,
                expires_at: next_expiry,
            };
            *current = lease.clone();
            return Ok(Some(lease));
        }

        let lease = LockLease {
            lock_name: lock_name.into(),
            owner_id: owner_id.into(),
            fencing_token: 1,
            expires_at: next_expiry,
        };
        map.insert(lock_name.into(), (lease.clone(), 1));
        Ok(Some(lease))
    }

    async fn renew(&self, lease: &LockLease, ttl_secs: u64) -> Result<LockLease, DomainError> {
        let mut map = self.state.lock().await;
        let now = Utc::now();
        let Some((current, _)) = map.get_mut(&lease.lock_name) else {
            return Err(DomainError::CycleLock("lock tidak ada".into()));
        };
        if current.owner_id != lease.owner_id || current.fencing_token != lease.fencing_token || current.expires_at < now {
            return Err(DomainError::CycleLock("lease hilang".into()));
        }
        current.expires_at = now + TimeDelta::seconds(ttl_secs as i64);
        Ok(current.clone())
    }

    async fn assert_held(&self, lease: &LockLease) -> Result<(), DomainError> {
        let map = self.state.lock().await;
        let now = Utc::now();
        match map.get(&lease.lock_name) {
            Some((current, _))
                if current.owner_id == lease.owner_id
                    && current.fencing_token == lease.fencing_token
                    && current.expires_at >= now =>
            {
                Ok(())
            }
            _ => Err(DomainError::CycleLock("lease tidak lagi aktif".into())),
        }
    }

    async fn release(&self, lease: &LockLease) -> Result<(), DomainError> {
        let mut map = self.state.lock().await;
        if let Some((current, _)) = map.get_mut(&lease.lock_name)
            && current.owner_id == lease.owner_id
            && current.fencing_token == lease.fencing_token
        {
            current.expires_at = Utc::now() - TimeDelta::seconds(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lock_prevents_overlap_and_fences_stale_owner() {
        let mgr = InMemoryLockManager::default();
        let a = mgr
            .try_acquire(DEFAULT_CYCLE_LOCK_NAME, "worker-a", 60)
            .await
            .unwrap()
            .expect("worker-a acquires");
        // Worker B cannot steal active lease.
        assert!(
            mgr.try_acquire(DEFAULT_CYCLE_LOCK_NAME, "worker-b", 60)
                .await
                .unwrap()
                .is_none()
        );
        mgr.assert_held(&a).await.unwrap();
        mgr.release(&a).await.unwrap();

        // After release, worker B acquires with higher fencing token.
        let b = mgr
            .try_acquire(DEFAULT_CYCLE_LOCK_NAME, "worker-b", 60)
            .await
            .unwrap()
            .expect("worker-b acquires");
        assert!(b.fencing_token > a.fencing_token);
        assert!(mgr.assert_held(&a).await.is_err());
        mgr.assert_held(&b).await.unwrap();
    }
}
