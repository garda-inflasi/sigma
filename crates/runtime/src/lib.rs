//! Shared operational runtime utilities for `apps/apiv2` and `apps/worker`:
//! typed configuration, `prodcheck` secret enforcement, seed profile safety,
//! and readiness status aggregator (`ok` / `degraded` / `not_ready`).

use std::env;

use kernel::{KernelError, SecretString};
use security::keyring::DEV_KEY;
use serde::Serialize;

pub const DEV_JWT_SECRET: &str = "dev-jwt-secret-change-in-production";

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_env: String,
    pub app_addr: String,
    pub ops_addr: String,
    pub database_url: Option<SecretString>,
    pub redis_url: Option<SecretString>,
    pub jwt_secret: SecretString,
    pub aes_key: SecretString,
    pub admin_client_key: Option<SecretString>,
    pub auth_rate_limit_per_min: u64,
    pub strict_prod_check: bool,
}

impl AppConfig {
    pub fn is_production(&self) -> bool {
        matches!(
            self.app_env.to_ascii_lowercase().as_str(),
            "prod" | "production"
        )
    }

    pub fn from_env() -> Result<Self, KernelError> {
        let cfg = Self::from_env_without_admin()?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// For a binary that serves no admin routes, so it needs no `ADMIN_CLIENT_KEY`.
    pub fn from_env_without_admin() -> Result<Self, KernelError> {
        let app_env = env::var("APP_ENV").unwrap_or_else(|_| "development".into());
        let app_addr = env::var("APP_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
        let ops_addr = env::var("OPS_ADDR").unwrap_or_else(|_| "0.0.0.0:9090".into());
        let database_url = env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .map(SecretString::new);
        let redis_url = env::var("REDIS_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .map(SecretString::new);
        let jwt_secret = SecretString::new(env::var("JWT_SECRET").unwrap_or_default());
        let aes_key = SecretString::new(env::var("AES_KEY").unwrap_or_default());
        let admin_client_key = env::var("ADMIN_CLIENT_KEY")
            .ok()
            .filter(|s| !s.is_empty())
            .map(SecretString::new);
        let auth_rate_limit_per_min = env::var("AUTH_RATE_LIMIT_PER_MENIT")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(10);
        let strict_prod_check = env::var("STRICT_PROD_CHECK")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE"))
            .unwrap_or(false);

        let cfg = Self {
            app_env,
            app_addr,
            ops_addr,
            database_url,
            redis_url,
            jwt_secret,
            aes_key,
            admin_client_key,
            auth_rate_limit_per_min,
            strict_prod_check,
        };
        cfg.validate_secrets()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), KernelError> {
        self.validate_secrets()?;
        if self.is_production() && self.strict_prod_check {
            let key_len = self
                .admin_client_key
                .as_ref()
                .map(|s| s.expose().len())
                .unwrap_or(0);
            if key_len < 32 {
                return Err(KernelError::Validation(
                    "prodcheck: ADMIN_CLIENT_KEY wajib >= 32 byte saat STRICT_PROD_CHECK aktif di produksi".into(),
                ));
            }
        }
        Ok(())
    }

    fn validate_secrets(&self) -> Result<(), KernelError> {
        if self.is_production() {
            if self.jwt_secret.expose().len() < 32 || self.jwt_secret.expose() == DEV_JWT_SECRET {
                return Err(KernelError::Validation(
                    "prodcheck: JWT_SECRET wajib >= 32 byte dan bukan nilai dev di produksi".into(),
                ));
            }
            if self.aes_key.expose().len() != 32 || self.aes_key.expose() == DEV_KEY {
                return Err(KernelError::Validation(
                    "prodcheck: AES_KEY wajib 32 byte dan bukan DEV_KEY di produksi".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn validate_seed_profile(&self, profile: &str) -> Result<(), KernelError> {
        match profile {
            "system" | "bootstrap" => Ok(()),
            "demo" if self.is_production() => Err(KernelError::Forbidden(
                "seed profile 'demo' dilarang keras di lingkungan production".into(),
            )),
            "demo" => Ok(()),
            other => Err(KernelError::Validation(format!(
                "seed profile tidak dikenal: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessStatus {
    Ok,
    Degraded,
    NotReady,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadinessReport {
    pub status: ReadinessStatus,
    pub db: &'static str,
    pub schema_version: Option<i64>,
    pub redis: &'static str,
}

impl ReadinessReport {
    pub fn evaluate(db_ok: bool, schema_version: Option<i64>, redis_ok: bool) -> Self {
        let status = if !db_ok {
            ReadinessStatus::NotReady
        } else if redis_ok {
            ReadinessStatus::Ok
        } else {
            ReadinessStatus::Degraded
        };
        Self {
            status,
            db: if db_ok { "ok" } else { "down" },
            schema_version,
            redis: if redis_ok { "ok" } else { "degraded" },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prodcheck_and_readiness_evaluator() {
        let cfg = AppConfig {
            app_env: "production".into(),
            app_addr: "0.0.0.0:8080".into(),
            ops_addr: "0.0.0.0:9090".into(),
            database_url: None,
            redis_url: None,
            jwt_secret: SecretString::new(DEV_JWT_SECRET),
            aes_key: SecretString::new(DEV_KEY),
            admin_client_key: None,
            auth_rate_limit_per_min: 10,
            strict_prod_check: false,
        };
        assert!(cfg.validate().is_err());
        assert!(cfg.validate_seed_profile("demo").is_err());
        assert!(cfg.validate_seed_profile("system").is_ok());
        assert!(!format!("{cfg:?}").contains(DEV_JWT_SECRET));

        assert_eq!(ReadinessReport::evaluate(true, Some(135), true).status, ReadinessStatus::Ok);
        assert_eq!(ReadinessReport::evaluate(true, Some(135), false).status, ReadinessStatus::Degraded);
        assert_eq!(ReadinessReport::evaluate(false, None, true).status, ReadinessStatus::NotReady);
    }
}
