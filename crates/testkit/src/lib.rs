//! Reusable integration-test harness (`00.8`) for `apiv2`:
//! - `FakeClock` (deterministic advanceable `kernel::Clock`)
//! - `TestJwtFixture` (Go-compatible HS256 JWT tokens with custom role/perms/`sid`/`imp`)
//! - `load_goose_migration_files` & `apply_goose_migrations` (using `db/migrations` single source of truth)
//! - `InfraConfig` & `wait_for_tcp` helpers for testcontainers / Compose Postgres, Redis, and MinIO/S3

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use kernel::{Clock, ImpersonationClaim, KernelError, TokenClaims};
use postgres_primary::{MigrationReport, connect_pool, run_goose_migrations};
use security::jwt::{DEFAULT_API_AUDIENCE, DEFAULT_ISSUER, JwtManager};
use tokio::net::TcpStream;

/// Deterministic clock for unit & integration tests (no wall-clock flakiness).
#[derive(Debug, Clone)]
pub struct FakeClock {
    now: Arc<Mutex<DateTime<Utc>>>,
}

impl FakeClock {
    pub fn at(ts: DateTime<Utc>) -> Self {
        Self {
            now: Arc::new(Mutex::new(ts)),
        }
    }

    pub fn fixed_default() -> Self {
        Self::at(DateTime::from_timestamp(1_766_275_200, 0).expect("valid ts"))
    }

    pub fn advance_secs(&self, secs: i64) {
        let mut g = self.now.lock().expect("fake clock lock");
        *g += chrono::TimeDelta::seconds(secs);
    }

    pub fn set(&self, ts: DateTime<Utc>) {
        *self.now.lock().expect("fake clock lock") = ts;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.now.lock().expect("fake clock lock")
    }
}

/// Go-compatible HS256 JWT test token builder.
#[derive(Debug, Clone)]
pub struct TestJwtFixture {
    mgr: JwtManager,
}

impl TestJwtFixture {
    pub fn new(secret: impl AsRef<[u8]>) -> Self {
        Self {
            mgr: JwtManager::new(secret),
        }
    }

    pub fn issue(
        &self,
        user_id: &str,
        role: &str,
        perms: &[&str],
        sid: Option<&str>,
        imp: Option<ImpersonationClaim>,
        ttl_secs: i64,
    ) -> Result<String, KernelError> {
        let now = Utc::now().timestamp();
        let claims = TokenClaims {
            user_id: user_id.to_string(),
            role: role.to_string(),
            permissions: perms.iter().map(|s| (*s).to_string()).collect(),
            wajib_ganti_password: false,
            wajib_setup_mfa: false,
            sid: sid.map(str::to_string),
            metode_login: Some("PASSWORD".to_string()),
            name: None,
            email: None,
            org: None,
            kab: None,
            imp,
            iss: DEFAULT_ISSUER.to_string(),
            aud: vec![DEFAULT_API_AUDIENCE.to_string()],
            exp: now + ttl_secs,
            iat: Some(now),
            jti: None,
        };
        self.mgr.sign(&claims)
    }
}

/// Environment-aware endpoints for Postgres / Redis / MinIO testcontainers or local Compose.
#[derive(Debug, Clone)]
pub struct InfraConfig {
    pub postgres_url: Option<String>,
    pub redis_url: Option<String>,
    pub minio_endpoint: Option<String>,
}

impl InfraConfig {
    pub fn from_env() -> Self {
        Self {
            postgres_url: std::env::var("TEST_DATABASE_URL")
                .or_else(|_| std::env::var("DATABASE_URL"))
                .ok()
                .filter(|s| !s.trim().is_empty()),
            redis_url: std::env::var("TEST_REDIS_URL")
                .or_else(|_| std::env::var("REDIS_URL"))
                .ok()
                .filter(|s| !s.trim().is_empty()),
            minio_endpoint: std::env::var("TEST_MINIO_ENDPOINT")
                .or_else(|_| std::env::var("S3_ENDPOINT"))
                .ok()
                .filter(|s| !s.trim().is_empty()),
        }
    }
}

/// Wait until a TCP endpoint accepts connections (useful right after starting a container).
pub async fn wait_for_tcp(addr: SocketAddr, timeout: Duration) -> Result<(), KernelError> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(KernelError::Internal(format!(
                "timeout menunggu TCP container di {addr}"
            )));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// List sorted goose migration SQL files from `db/migrations`.
pub fn load_goose_migration_files(dir: &Path) -> Result<Vec<(i64, PathBuf)>, KernelError> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|e| KernelError::Internal(format!("gagal baca dir {}: {e}", dir.display())))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("sql") {
            continue;
        }
        let Some(ver) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split('_').next())
            .and_then(|s| s.parse::<i64>().ok())
        else {
            continue;
        };
        out.push((ver, p));
    }
    out.sort_by_key(|(v, _)| *v);
    Ok(out)
}

/// Apply `db/migrations` against a Postgres test container via advisory lock.
pub async fn apply_goose_migrations(
    database_url: &str,
    dir: &Path,
    dry_run: bool,
) -> Result<MigrationReport, KernelError> {
    let pool = connect_pool(&postgres_primary::PgConfig::new(database_url)).await?;
    run_goose_migrations(&pool, dir, dry_run).await
}

/// Store a web session of 24 hours whose refresh token has `hash`, as if the account had signed in; returns its id.
pub async fn buat_sesi(
    pool: &sqlx::PgPool,
    pengguna_id: uuid::Uuid,
    hash: &str,
    user_agent: Option<&str>,
) -> Result<uuid::Uuid, sqlx::Error> {
    let (id, kini) = (uuid::Uuid::new_v4(), Utc::now());
    let token = pg_shared::sesi::BarisToken {
        user_id: pengguna_id,
        family_id: id,
        hash,
        sesi_mulai: kini,
        dibuat: kini,
        kedaluwarsa: kini + chrono::Duration::hours(24),
        klien: "WEB",
        user_agent,
        ..Default::default()
    };
    pg_shared::sesi::simpan_token(&mut *pool.acquire().await?, &token).await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_clock_jwt_fixture_and_migration_loader_work() {
        let clk = FakeClock::fixed_default();
        let t0 = clk.now();
        clk.advance_secs(120);
        assert_eq!((clk.now() - t0).num_seconds(), 120);

        let jwt = TestJwtFixture::new("test-secret-0123456789abcdef");
        let tok = jwt
            .issue(
                "00000000-0000-0000-0000-000000000001",
                "ADMIN_SISTEM",
                &["dashboard.eksekutif"],
                Some("sid-test-1"),
                None,
                300,
            )
            .unwrap();
        let claims = JwtManager::new("test-secret-0123456789abcdef")
            .verify(&tok)
            .unwrap();
        assert_eq!(claims.sid.as_deref(), Some("sid-test-1"));
        assert_eq!(claims.permissions, vec!["dashboard.eksekutif"]);

        let mig_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations");
        let files = load_goose_migration_files(&mig_dir).unwrap();
        assert!(!files.is_empty());
        assert!(files.windows(2).all(|w| w[0].0 <= w[1].0));
    }
}
