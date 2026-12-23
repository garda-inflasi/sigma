//! Advisory locks per crawled host (`garda.job.crawler.host.<host>`).
//!
//! All host locks of one run live on a single connection of their own, so a run costs one connection however many
//! hosts it crawls. They are session locks: PostgreSQL drops them when that connection ends, also after a crash.

use kernel::{KernelError, canonical_job_lock_string};
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};
use tokio::sync::Mutex;

/// Host locks held by one run.
#[derive(Debug)]
pub struct HostLocks {
    conn: Mutex<PoolConnection<Postgres>>,
}

fn host_key(host: &str) -> String {
    canonical_job_lock_string(&format!("crawler.host.{host}"))
}

/// Held (shared) by runs that wait for a host, so a backfill knows it has to give way.
fn queue_key(host: &str) -> String {
    canonical_job_lock_string(&format!("crawler.antre.{host}"))
}

impl HostLocks {
    /// Take a connection out of `pool` for the locks. It is closed afterwards and never goes back to the pool, where
    /// it would keep its session locks.
    pub async fn open(pool: &PgPool) -> Result<Self, KernelError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|e| KernelError::Internal(format!("koneksi kunci host gagal: {e}")))?;
        conn.close_on_drop();
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    async fn call(&self, function: &str, key: String) -> Result<bool, KernelError> {
        let mut conn = self.conn.lock().await;
        sqlx::query_scalar::<_, bool>(&format!("SELECT {function}(hashtextextended($1, 0))"))
            .bind(key)
            .fetch_one(&mut **conn)
            .await
            .map_err(|e| KernelError::Internal(format!("kunci host crawler gagal: {e}")))
    }

    pub async fn try_lock(&self, host: &str) -> Result<bool, KernelError> {
        self.call("pg_try_advisory_lock", host_key(host)).await
    }

    pub async fn unlock(&self, host: &str) -> Result<(), KernelError> {
        self.call("pg_advisory_unlock", host_key(host)).await.map(|_| ())
    }

    /// Ask the holder of `host` to give way. `false` when the holder is just checking; ask again.
    pub async fn announce(&self, host: &str) -> Result<bool, KernelError> {
        self.call("pg_try_advisory_lock_shared", queue_key(host)).await
    }

    pub async fn withdraw(&self, host: &str) -> Result<(), KernelError> {
        self.call("pg_advisory_unlock_shared", queue_key(host))
            .await
            .map(|_| ())
    }

    /// Whether another run announced that it waits for `host`.
    pub async fn is_awaited(&self, host: &str) -> Result<bool, KernelError> {
        if self.call("pg_try_advisory_lock", queue_key(host)).await? {
            self.call("pg_advisory_unlock", queue_key(host)).await?;
            return Ok(false);
        }
        Ok(true)
    }

    /// The locks are gone when their connection is; an error means the run no longer owns any host.
    pub async fn check(&self) -> Result<(), KernelError> {
        let mut conn = self.conn.lock().await;
        sqlx::query("SELECT 1")
            .execute(&mut **conn)
            .await
            .map(|_| ())
            .map_err(|e| KernelError::Internal(format!("koneksi kunci host terputus: {e}")))
    }

    /// Release every lock now instead of when the connection is dropped.
    pub async fn close(self) {
        if let Err(e) = self.conn.into_inner().close().await {
            tracing::warn!(error = %e, "koneksi kunci host tidak ditutup dengan rapi");
        }
    }
}
