//! Typed environment configuration for `crawler` with `SecretString` protection.
//! Uses canonical `S3_*` object-storage settings aligned with `apps/ml` (`raw/` prefix).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;

use crawler_core::domain::CrawlerError;
use kernel::{S3Env, SecretString};

pub const DEFAULT_USER_AGENT: &str = "garda-crawler/2.0 (Garda Inflasi Aceh; kontak admin)";
pub const DEFAULT_BAPANAS_URL: &str = "https://panelharga.badanpangan.go.id/api/front";
pub const DEFAULT_DJPK_URL: &str = "https://djpk.kemenkeu.go.id/portal/data/apbd";
pub const DEFAULT_ML_PIPELINE_URL: &str = "http://ml-worker:8092";
pub const DEFAULT_CONTROL_ADDR: &str = "0.0.0.0:8091";
pub const DEFAULT_OPS_ADDR: &str = "0.0.0.0:9094";

/// Immutable runtime configuration with redacted `Debug` output.
#[derive(Clone)]
pub struct CrawlerConfig {
    pub user_agent: String,
    pub request_delay_ms: u64,
    pub bps_api_key: Option<SecretString>,
    pub bps_variables: BTreeMap<String, String>,
    pub bapanas_api_key: Option<SecretString>,
    pub bapanas_base_url: String,
    pub sp2kp_api_key: Option<SecretString>,
    pub djpk_base_url: String,
    pub database_url: Option<SecretString>,
    pub db_max_connections: u32,
    /// `dev` | `staging` | `prod`, for logs.
    pub deploy_env: &'static str,
    pub s3_endpoint: Option<String>,
    pub s3_region: String,
    pub s3_bucket: String,
    pub s3_raw_prefix: String,
    pub s3_access_key_id: Option<SecretString>,
    pub s3_secret_access_key: Option<SecretString>,
    pub local_raw_dir: Option<PathBuf>,
    pub write_raw_json: bool,
    pub ml_pipeline_url: String,
    pub control_addr: SocketAddr,
    pub ops_addr: SocketAddr,
}

impl std::fmt::Debug for CrawlerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawlerConfig")
            .field("user_agent", &self.user_agent)
            .field("request_delay_ms", &self.request_delay_ms)
            .field("bps_api_key", &self.bps_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("bapanas_api_key", &self.bapanas_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("sp2kp_api_key", &self.sp2kp_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("database_url", &self.database_url.as_ref().map(|_| "[REDACTED]"))
            .field("s3_endpoint", &self.s3_endpoint)
            .field("s3_region", &self.s3_region)
            .field("s3_bucket", &self.s3_bucket)
            .field("s3_raw_prefix", &self.s3_raw_prefix)
            .field("s3_access_key_id", &self.s3_access_key_id.as_ref().map(|_| "[REDACTED]"))
            .field("s3_secret_access_key", &self.s3_secret_access_key.as_ref().map(|_| "[REDACTED]"))
            .field("local_raw_dir", &self.local_raw_dir)
            .field("write_raw_json", &self.write_raw_json)
            .field("control_addr", &self.control_addr)
            .field("ops_addr", &self.ops_addr)
            .finish()
    }
}

fn env_nonempty(keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Ok(v) = std::env::var(k) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn build_postgres_url_from_parts() -> Option<String> {
    let host = env_nonempty(&["DB_HOST"])?;
    let name = env_nonempty(&["DB_NAME", "POSTGRES_DB"])?;
    let user = env_nonempty(&["DB_USER", "POSTGRES_USER"])?;
    let port = env_nonempty(&["DB_PORT"]).unwrap_or_else(|| "5432".into());
    let password = env_nonempty(&["DB_PASSWORD", "POSTGRES_PASSWORD"]).unwrap_or_default();
    let sslmode = env_nonempty(&["DB_SSLMODE"]).unwrap_or_else(|| "disable".into());
    if password.is_empty() {
        Some(format!("postgres://{user}@{host}:{port}/{name}?sslmode={sslmode}"))
    } else {
        Some(format!(
            "postgres://{user}:{password}@{host}:{port}/{name}?sslmode={sslmode}"
        ))
    }
}

fn parse_bps_variables() -> Result<BTreeMap<String, String>, CrawlerError> {
    let Some(raw) = env_nonempty(&["BPS_VARIABEL_JSON"]) else {
        return Ok(BTreeMap::new());
    };
    let parsed: BTreeMap<String, serde_json::Value> = serde_json::from_str(&raw)
        .map_err(|e| CrawlerError::Config(format!("BPS_VARIABEL_JSON tidak valid: {e}")))?;
    Ok(parsed
        .into_iter()
        .filter_map(|(k, v)| {
            let s = match v {
                serde_json::Value::String(s) => s,
                serde_json::Value::Number(n) => n.to_string(),
                _ => return None,
            };
            let t = s.trim();
            (!t.is_empty()).then(|| (k, t.to_string()))
        })
        .collect())
}

fn parse_addr(val: Option<String>, default: &str, name: &str) -> Result<SocketAddr, CrawlerError> {
    let raw = val.unwrap_or_else(|| default.to_string());
    raw.parse::<SocketAddr>()
        .map_err(|e| CrawlerError::Config(format!("{name} tidak valid ({raw}): {e}")))
}

fn env_bool(key: &str, default: bool) -> bool {
    match std::env::var(key) {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}

impl CrawlerConfig {
    pub fn from_env() -> Result<Self, CrawlerError> {
        let control_addr = if let Some(port) = env_nonempty(&["CRAWLER_CONTROL_PORT"]) {
            parse_addr(Some(format!("0.0.0.0:{port}")), DEFAULT_CONTROL_ADDR, "CRAWLER_CONTROL_PORT")?
        } else {
            parse_addr(env_nonempty(&["CRAWLER_CONTROL_ADDR"]), DEFAULT_CONTROL_ADDR, "CRAWLER_CONTROL_ADDR")?
        };
        let ops_addr = parse_addr(env_nonempty(&["CRAWLER_OPS_ADDR"]), DEFAULT_OPS_ADDR, "CRAWLER_OPS_ADDR")?;

        let database_url = env_nonempty(&["CRAWLER_DATABASE_URL", "DATABASE_URL"])
            .or_else(build_postgres_url_from_parts)
            .map(SecretString::new);

        let db_max_connections = env_nonempty(&["CRAWLER_DB_MAX_CONNS", "DB_MAX_CONNECTIONS"])
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(6);

        let request_delay_ms = env_nonempty(&["INGEST_JEDA_MS"])
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(800);

        let s3 = S3Env::from_process_env().map_err(|e| CrawlerError::Config(e.to_string()))?;
        let deploy_env = s3.env_label();
        let s3_endpoint = Some(s3.endpoint).filter(|v| !v.is_empty());
        let s3_region = s3.region;
        let s3_bucket = if s3.bucket.is_empty() { "data-raw".into() } else { s3.bucket };
        let s3_raw_prefix = env_nonempty(&["S3_RAW_PREFIX"]).unwrap_or_else(|| "raw".into());
        let s3_access_key_id = Some(s3.access_key_id).filter(|v| !v.is_empty());
        let s3_secret_access_key = Some(s3.secret_access_key).filter(|v| !v.is_empty());

        Ok(Self {
            user_agent: env_nonempty(&["INGEST_USER_AGENT"])
                .unwrap_or_else(|| DEFAULT_USER_AGENT.into()),
            request_delay_ms,
            bps_api_key: env_nonempty(&["BPS_API_KEY"]).map(SecretString::new),
            bps_variables: parse_bps_variables()?,
            bapanas_api_key: env_nonempty(&["BAPANAS_API_KEY"]).map(SecretString::new),
            bapanas_base_url: env_nonempty(&["BAPANAS_BASE_URL"])
                .unwrap_or_else(|| DEFAULT_BAPANAS_URL.into()),
            sp2kp_api_key: env_nonempty(&["SP2KP_API_KEY"]).map(SecretString::new),
            djpk_base_url: env_nonempty(&["DJPK_BASE_URL"])
                .unwrap_or_else(|| DEFAULT_DJPK_URL.into()),
            database_url,
            db_max_connections,
            deploy_env,
            s3_endpoint,
            s3_region,
            s3_bucket,
            s3_raw_prefix,
            s3_access_key_id,
            s3_secret_access_key,
            local_raw_dir: env_nonempty(&["DATA_RAW_DIR", "CRAWLER_BRONZE_DIR"]).map(PathBuf::from),
            write_raw_json: env_bool("CRAWLER_WRITE_RAW_JSON_GZ", false),
            ml_pipeline_url: env_nonempty(&["ML_PIPELINE_SERVICE_URL", "ML_CONTROL_URL"])
                .unwrap_or_else(|| DEFAULT_ML_PIPELINE_URL.into()),
            control_addr,
            ops_addr,
        })
    }

    /// Collect all non-empty secret strings for mandatory log/error redaction.
    pub fn secrets(&self) -> Vec<String> {
        let mut out = Vec::new();
        for opt in [
            &self.bps_api_key,
            &self.bapanas_api_key,
            &self.sp2kp_api_key,
            &self.database_url,
            &self.s3_access_key_id,
            &self.s3_secret_access_key,
        ]
        .into_iter()
        .flatten()
        {
            let val = opt.expose();
            if !val.is_empty() && !out.iter().any(|s| s == val) {
                out.push(val.to_string());
            }
        }
        out
    }

    pub fn has_s3(&self) -> bool {
        self.s3_endpoint.is_some()
            && self.s3_access_key_id.is_some()
            && self.s3_secret_access_key.is_some()
            && !self.s3_bucket.is_empty()
    }
}
