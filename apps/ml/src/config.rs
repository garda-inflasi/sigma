//! Typed runtime configuration for `apps/mlv2` with `SecretString` anti-leak protection.
//!
//! Stack: PostgreSQL + Redis/Valkey + S3/MinIO (Cloudflare R2 compatible; single-bucket prefixes).
//! No `pgvector` configuration.

use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;

use ml_domain::constants::{
    S3_PREFIX_GOLD_DELTA, S3_PREFIX_GOLD_SERVING, S3_PREFIX_GOLD_SNAPSHOTS, S3_PREFIX_MEMORY,
    S3_PREFIX_MODELS, S3_PREFIX_RAW, S3_PREFIX_SILVER,
};
use serde::Serialize;

use crate::backtest::{DisasterTreatment, ModelOptions};

/// Wrapper preventing secret values from leaking via `Debug`, `Display`, or JSON logs.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("\"[REDACTED]\"")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Serialize for SecretString {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("[REDACTED]")
    }
}

/// Complete S3 / Cloudflare R2 / MinIO storage configuration.
#[derive(Debug, Clone, Serialize)]
pub struct S3Config {
    pub endpoint: String,
    pub region: String,
    pub secure: bool,
    pub access_key_id: SecretString,
    pub secret_access_key: SecretString,
    /// `dev` | `staging` | `prod`, for logs.
    pub deploy_env: &'static str,
    pub bucket_raw: String,
    pub bucket_silver: String,
    pub bucket_gold: String,
    pub bucket_models: String,
    pub prefix_raw: String,
    pub prefix_silver: String,
    pub prefix_gold_delta: String,
    pub prefix_gold_snapshots: String,
    pub prefix_gold_serving: String,
    pub prefix_models: String,
    pub prefix_memory: String,
}

/// Typed `mlv2` configuration loaded from environment variables.
#[derive(Debug, Clone, Serialize)]
pub struct MlConfig {
    pub app_env: String,
    pub inference_addr: SocketAddr,
    pub control_addr: SocketAddr,
    pub ops_addr: SocketAddr,
    pub database_url: SecretString,
    pub redis_url: SecretString,
    pub s3: S3Config,
    pub mlflow_tracking_uri: Option<String>,
    pub mlflow_experiment: String,
    pub n_jobs: usize,
    pub max_train_rows: usize,
    /// How the pooled models are trained and which calendar components they use.
    pub model_options: ModelOptions,
    /// Days of prices, weather and regional context a cycle reads.
    pub history_days: u32,
    pub selection_interval_hours: u32,
    pub lease_seconds: u64,
    pub schedule_offset_minutes: u32,
    pub force_hgb_fallback: bool,
}

/// Training options. A component that did not improve the evaluation stays off here, not in the code.
fn parse_model_options(env: &HashMap<String, String>) -> Result<ModelOptions, String> {
    let bawaan = ModelOptions::terpilih();
    let get = |k: &str| env.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    let angka = |k: &str, bawaan: f64, sah: std::ops::RangeInclusive<f64>| match get(k) {
        None => Ok(bawaan),
        Some(v) => v
            .parse::<f64>()
            .ok()
            .filter(|x| sah.contains(x))
            .ok_or_else(|| format!("{k} harus angka {} sampai {}", sah.start(), sah.end())),
    };
    let half_life = angka("ML_PARUH_UMUR_HARI", bawaan.half_life_days.unwrap_or(0.0), 0.0..=3_650.0)?;
    let target_calendar = match get("ML_KALENDER_TARGET").map(str::to_ascii_lowercase).as_deref() {
        None => bawaan.target_calendar,
        Some("1" | "true" | "yes") => true,
        Some("0" | "false" | "no") => false,
        Some(_) => return Err("ML_KALENDER_TARGET harus true atau false".into()),
    };
    let disaster = match get("ML_BENCANA_PERLAKUAN") {
        None => bawaan.disaster,
        Some(v) => DisasterTreatment::parse(v)
            .ok_or("ML_BENCANA_PERLAKUAN harus ABAIKAN, FITUR, atau BOBOT_RENDAH")?,
    };
    Ok(ModelOptions {
        window_days: parse_usize(env, "ML_JENDELA_LATIH_HARI", bawaan.window_days, 60)?,
        max_rows: parse_usize(env, "ML_BARIS_LATIH_MAKS", bawaan.max_rows, 500)?,
        half_life_days: (half_life > 0.0).then_some(half_life),
        event_weight: angka("ML_BOBOT_PERISTIWA", bawaan.event_weight, 1.0..=20.0)?,
        target_calendar,
        disaster,
    })
}

impl MlConfig {
    /// Load configuration from process environment variables.
    pub fn from_process_env() -> Result<Self, String> {
        let env: HashMap<String, String> = std::env::vars().collect();
        Self::from_env_map(&env)
    }

    /// Load configuration from an explicit map (deterministic & testable without mutating process env).
    pub fn from_env_map(env: &HashMap<String, String>) -> Result<Self, String> {
        let get = |k: &str| env.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
        let get_opt = |k: &str| {
            let v = get(k);
            if v.is_empty() { None } else { Some(v) }
        };

        let app_env = get_opt("APP_ENV").unwrap_or_else(|| "development".into());

        let inference_addr = parse_addr(
            get_opt("ML_INFERENCE_ADDR").as_deref().unwrap_or("0.0.0.0:8000"),
            "ML_INFERENCE_ADDR",
        )?;
        let control_addr = parse_addr(
            get_opt("ML_CONTROL_ADDR").as_deref().unwrap_or("0.0.0.0:8092"),
            "ML_CONTROL_ADDR",
        )?;
        let ops_addr = parse_addr(
            get_opt("ML_OPS_ADDR").as_deref().unwrap_or("0.0.0.0:9093"),
            "ML_OPS_ADDR",
        )?;

        let database_url = get_opt("ML_DATABASE_URL")
            .or_else(|| get_opt("DATABASE_URL"))
            .unwrap_or_else(|| build_postgres_url(env));

        let redis_url = get_opt("REDIS_URL").unwrap_or_default();

        let s3 = kernel::S3Env::resolve(|key| env.get(key).cloned()).map_err(|e| e.to_string())?;
        let deploy_env = s3.env_label();
        let s3_endpoint = s3.endpoint;
        let s3_region = s3.region;
        let s3_secure = s3_endpoint.starts_with("https://");

        let access_key = s3.access_key_id.expose().to_string();
        let secret_key = s3.secret_access_key.expose().to_string();

        let default_bucket = Some(s3.bucket).filter(|b| !b.is_empty());
        let bucket_raw = default_bucket
            .clone()
            .unwrap_or_else(|| "data-raw".into());
        let bucket_silver = default_bucket
            .clone()
            .unwrap_or_else(|| "data-silver".into());
        let bucket_gold = default_bucket
            .clone()
            .unwrap_or_else(|| "data-gold".into());
        let bucket_models = default_bucket.unwrap_or_else(|| "ml-models".into());

        let n_jobs = parse_usize(env, "ML_N_JOBS", 4, 1)?;
        let max_train_rows = parse_usize(env, "ML_MAX_TRAIN_ROWS", 150_000, 100)?;
        let history_days = parse_u32(env, "ML_HISTORY_DAYS", 1_100, 30)?;
        let selection_interval_hours = parse_u32(env, "ML_INTERVAL_SELEKSI_JAM", 24, 1)?;
        let lease_seconds = parse_u64(env, "ML_LEASE_SECONDS", 300, 30)?;
        let schedule_offset_minutes = parse_u32(env, "ML_SCHEDULE_OFFSET_MINUTES", 5, 0)?;
        let force_hgb_fallback = matches!(
            get("ML_FORCE_HGB_FALLBACK").to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        );

        let mlflow_tracking_uri = get_opt("MLFLOW_TRACKING_URI");
        let mlflow_experiment = get_opt("MLFLOW_EXPERIMENT").unwrap_or_else(|| "garda-inflasi".into());

        let cfg = Self {
            app_env,
            inference_addr,
            control_addr,
            ops_addr,
            database_url: SecretString::new(database_url),
            redis_url: SecretString::new(redis_url),
            s3: S3Config {
                endpoint: s3_endpoint,
                region: s3_region,
                secure: s3_secure,
                access_key_id: SecretString::new(access_key),
                secret_access_key: SecretString::new(secret_key),
                deploy_env,
                bucket_raw,
                bucket_silver,
                bucket_gold,
                bucket_models,
                prefix_raw: get_opt("S3_RAW_PREFIX")
                    .map(|p| p.trim_matches('/').to_string())
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| S3_PREFIX_RAW.into()),
                prefix_silver: S3_PREFIX_SILVER.into(),
                prefix_gold_delta: S3_PREFIX_GOLD_DELTA.into(),
                prefix_gold_snapshots: S3_PREFIX_GOLD_SNAPSHOTS.into(),
                prefix_gold_serving: S3_PREFIX_GOLD_SERVING.into(),
                prefix_models: S3_PREFIX_MODELS.into(),
                prefix_memory: S3_PREFIX_MEMORY.into(),
            },
            mlflow_tracking_uri,
            mlflow_experiment,
            n_jobs,
            max_train_rows,
            model_options: parse_model_options(env)?,
            history_days,
            selection_interval_hours,
            lease_seconds,
            schedule_offset_minutes,
            force_hgb_fallback,
        };

        Ok(cfg)
    }

    /// Strict startup guard for production worker/control modes.
    pub fn validate_production(&self) -> Result<(), String> {
        if self.app_env != "production" {
            return Ok(());
        }
        if self.database_url.is_empty() {
            return Err("DATABASE_URL / ML_DATABASE_URL wajib diisi di production".into());
        }
        if self.s3.endpoint.is_empty()
            || self.s3.access_key_id.is_empty()
            || self.s3.secret_access_key.is_empty()
        {
            return Err("kredensial S3/R2/MinIO wajib lengkap di production".into());
        }
        Ok(())
    }
}

fn build_postgres_url(env: &HashMap<String, String>) -> String {
    let host = env.get("DB_HOST").map(|s| s.trim()).unwrap_or("");
    let name = env.get("DB_NAME").map(|s| s.trim()).unwrap_or("");
    let user = env.get("DB_USER").map(|s| s.trim()).unwrap_or("");
    if host.is_empty() || name.is_empty() || user.is_empty() {
        return String::new();
    }
    let port = env
        .get("DB_PORT")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("5432");
    let password = env.get("DB_PASSWORD").map(|s| s.as_str()).unwrap_or("");
    let sslmode = env
        .get("DB_SSLMODE")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("disable");
    if password.is_empty() {
        format!("postgresql://{user}@{host}:{port}/{name}?sslmode={sslmode}")
    } else {
        format!("postgresql://{user}:{password}@{host}:{port}/{name}?sslmode={sslmode}")
    }
}

fn parse_addr(raw: &str, name: &str) -> Result<SocketAddr, String> {
    raw.parse::<SocketAddr>()
        .map_err(|e| format!("{name} tidak valid ({raw}): {e}"))
}

fn parse_usize(env: &HashMap<String, String>, name: &str, default: usize, min: usize) -> Result<usize, String> {
    let Some(raw) = env.get(name).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(default);
    };
    let parsed: usize = raw.parse().map_err(|_| format!("{name} harus bilangan bulat: {raw}"))?;
    if parsed < min {
        return Err(format!("{name} minimal {min}, didapat {parsed}"));
    }
    Ok(parsed)
}

fn parse_u32(env: &HashMap<String, String>, name: &str, default: u32, min: u32) -> Result<u32, String> {
    let Some(raw) = env.get(name).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(default);
    };
    let parsed: u32 = raw.parse().map_err(|_| format!("{name} harus bilangan bulat: {raw}"))?;
    if parsed < min {
        return Err(format!("{name} minimal {min}, didapat {parsed}"));
    }
    Ok(parsed)
}

fn parse_u64(env: &HashMap<String, String>, name: &str, default: u64, min: u64) -> Result<u64, String> {
    let Some(raw) = env.get(name).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return Ok(default);
    };
    let parsed: u64 = raw.parse().map_err(|_| format!("{name} harus bilangan bulat: {raw}"))?;
    if parsed < min {
        return Err(format!("{name} minimal {min}, didapat {parsed}"));
    }
    Ok(parsed)
}
