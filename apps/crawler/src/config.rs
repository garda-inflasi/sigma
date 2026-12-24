//! Typed environment configuration for `crawler` with `SecretString` protection.
//! Uses canonical `S3_*` object-storage settings aligned with `apps/ml` (`raw/` prefix).

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::PathBuf;

use chrono::NaiveDate;
use crawler_core::domain::CrawlerError;
use kernel::{S3Env, SecretString};

pub const DEFAULT_USER_AGENT: &str = "garda-crawler/2.0 (Garda Inflasi Aceh; kontak admin)";
pub const DEFAULT_BAPANAS_URL: &str = "https://panelharga.badanpangan.go.id/api/front";
pub const DEFAULT_DJPK_URL: &str = "https://djpk.kemenkeu.go.id/portal/csv_apbd";
/// Workbook and view behind the public page Statistik > Tabulasi of SP2KP.
pub const DEFAULT_SP2KP_TABLEAU_VIEW: &str = "TabulasiHargaSP2KP_17708080966730/TabulasiHarga";
/// Read-only report API behind the public pages of sp2kp.kemendag.go.id.
pub const DEFAULT_SP2KP_URL: &str = "https://api-sp2kp.kemendag.go.id";
pub const DEFAULT_ML_PIPELINE_URL: &str = "http://ml-worker:8092";
/// REST API hosts whose `robots.txt` (`Disallow: /`) keeps search engines out, not API clients.
pub const DEFAULT_API_SKIP_ROBOTS_HOSTS: &str = "archive-api.open-meteo.com";
pub const DEFAULT_CONTROL_ADDR: &str = "0.0.0.0:8091";
/// Most hosts crawled at the same moment.
pub const MAX_WORKERS: usize = 10;
pub const DEFAULT_OPS_ADDR: &str = "0.0.0.0:9094";

/// Immutable runtime configuration with redacted `Debug` output.
#[derive(Clone)]
pub struct CrawlerConfig {
    pub user_agent: String,
    pub request_delay_ms: u64,
    pub api_skip_robots_hosts: BTreeSet<String>,
    pub bps_api_key: Option<SecretString>,
    pub bps_variables: BTreeMap<String, String>,
    pub bapanas_api_key: Option<SecretString>,
    pub bapanas_base_url: String,
    pub sp2kp_api_key: Option<SecretString>,
    /// Public report API, or the address Kemendag gives with `SP2KP_API_KEY`.
    pub sp2kp_base_url: String,
    /// `SP2KP_TIPE_KOMODITAS`: commodity type of the statistics datasets (1 = Barang Kebutuhan Pokok).
    pub sp2kp_commodity_type: u32,
    /// `SP2KP_STATISTIK_SEJAK`: earliest day a backfill of the statistics asks for.
    pub sp2kp_statistics_since: NaiveDate,
    /// `SP2KP_TABLEAU_VIEW`: `<workbook>/<view>` of the public price tabulation.
    pub sp2kp_tableau_view: String,
    pub djpk_base_url: String,
    /// `false` limits DJPK to Aceh (`DJPK_CAKUPAN=aceh`).
    pub djpk_nationwide: bool,
    pub database_url: Option<SecretString>,
    pub db_max_connections: u32,
    /// Hosts crawled at the same moment (`CRAWLER_MAX_WORKERS`, 1 to [`MAX_WORKERS`]).
    pub max_workers: usize,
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
            .field("api_skip_robots_hosts", &self.api_skip_robots_hosts)
            .field("bps_api_key", &self.bps_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("bapanas_api_key", &self.bapanas_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("sp2kp_api_key", &self.sp2kp_api_key.as_ref().map(|_| "[REDACTED]"))
            .field("sp2kp_commodity_type", &self.sp2kp_commodity_type)
            .field("sp2kp_statistics_since", &self.sp2kp_statistics_since)
            .field("sp2kp_tableau_view", &self.sp2kp_tableau_view)
            .field("max_workers", &self.max_workers)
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
    parse_bps_variables_json(&raw)
}

/// Value of a `BPS_VARIABEL_JSON` key for an indicator BPS does not publish in a usable form: the
/// indicator is left out on purpose, so it is not counted as a failed request.
pub const BPS_VARIABEL_DILEWATI: &str = "-";

/// One `BPS_VARIABEL_JSON` value: `"<var>"`, `"<domain>:<var>"` or `"<domain>:<var>:<turvar>"`.
///
/// The domain picks the BPS table set (`1100` Aceh, `0000` national) and the turvar the column to
/// read when a table has no `Jumlah`/`Total` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BpsVariableRef<'a> {
    pub domain: Option<&'a str>,
    pub var_id: &'a str,
    pub turvar: Option<&'a str>,
}

/// Parse one variable reference; digits only, the domain exactly four of them.
pub fn parse_bps_variable_ref(raw: &str) -> Option<BpsVariableRef<'_>> {
    let id = |s: &str| (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let domain = |s: &str| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit());
    match raw.trim().split(':').collect::<Vec<_>>().as_slice() {
        [v] if id(v) => Some(BpsVariableRef {
            domain: None,
            var_id: v,
            turvar: None,
        }),
        [d, v] if domain(d) && id(v) => Some(BpsVariableRef {
            domain: Some(d),
            var_id: v,
            turvar: None,
        }),
        [d, v, t] if domain(d) && id(v) && id(t) => Some(BpsVariableRef {
            domain: Some(d),
            var_id: v,
            turvar: Some(t),
        }),
        _ => None,
    }
}

/// Parse and check `BPS_VARIABEL_JSON`; a value in an unknown format stops the start-up.
pub fn parse_bps_variables_json(raw: &str) -> Result<BTreeMap<String, String>, CrawlerError> {
    let parsed: BTreeMap<String, serde_json::Value> = serde_json::from_str(raw)
        .map_err(|e| CrawlerError::Config(format!("BPS_VARIABEL_JSON tidak valid: {e}")))?;
    let mut out = BTreeMap::new();
    for (key, value) in parsed {
        let text = match value {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        if text != BPS_VARIABEL_DILEWATI && parse_bps_variable_ref(&text).is_none() {
            return Err(CrawlerError::Config(format!(
                "BPS_VARIABEL_JSON.{key} harus \"<var>\", \"<domain>:<var>\", \"<domain>:<var>:<turvar>\" atau \"-\""
            )));
        }
        out.insert(key, text);
    }
    Ok(out)
}

/// Parse `CRAWLER_API_SKIP_ROBOTS_HOSTS`: exact host names only, `none` disables the allowlist.
pub fn parse_api_skip_robots_hosts(raw: &str) -> Result<BTreeSet<String>, CrawlerError> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("none") {
        return Ok(BTreeSet::new());
    }
    raw.split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .map(|h| {
            let valid = h.contains('.')
                && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
            if valid {
                Ok(h)
            } else {
                Err(CrawlerError::Config(format!(
                    "CRAWLER_API_SKIP_ROBOTS_HOSTS hanya menerima nama host lengkap, bukan '{h}'"
                )))
            }
        })
        .collect()
}

/// `DJPK_CAKUPAN`: `aceh` (default) or `nasional`. The application and the model only read the budgets of Aceh.
fn parse_djpk_scope(raw: Option<&str>) -> Result<bool, CrawlerError> {
    match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("aceh") => Ok(false),
        Some("nasional") => Ok(true),
        Some(other) => Err(CrawlerError::Config(format!("DJPK_CAKUPAN harus 'nasional' atau 'aceh', bukan '{other}'"))),
    }
}

pub fn parse_commodity_type(raw: Option<&str>) -> Result<u32, CrawlerError> {
    raw.map_or(Ok(1), |v| v.trim().parse().map_err(|_| ())).ok().filter(|n| *n > 0).ok_or_else(|| {
        CrawlerError::Config(format!("SP2KP_TIPE_KOMODITAS harus satu id angka, bukan '{}'", raw.unwrap_or_default()))
    })
}

fn parse_statistics_since(raw: Option<&str>) -> Result<NaiveDate, CrawlerError> {
    let raw = raw.unwrap_or("2020-01-01");
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| CrawlerError::Config(format!("SP2KP_STATISTIK_SEJAK harus YYYY-MM-DD, bukan '{raw}'")))
}

/// Only names: the view can move to another workbook, never to another host or path.
pub fn parse_tableau_view(raw: Option<&str>) -> Result<String, CrawlerError> {
    let view = raw.unwrap_or(DEFAULT_SP2KP_TABLEAU_VIEW).trim();
    let is_name =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    match view.split_once('/') {
        Some((workbook, sheet)) if is_name(workbook) && is_name(sheet) => Ok(view.to_string()),
        _ => Err(CrawlerError::Config(format!("SP2KP_TABLEAU_VIEW harus <workbook>/<view>, bukan '{view}'"))),
    }
}

/// `CRAWLER_MAX_WORKERS`: a number from 1 to [`MAX_WORKERS`], which is also the default.
pub fn parse_max_workers(raw: Option<&str>) -> Result<usize, CrawlerError> {
    let Some(raw) = raw else {
        return Ok(MAX_WORKERS);
    };
    raw.trim().parse::<usize>().ok().filter(|n| (1..=MAX_WORKERS).contains(n)).ok_or_else(|| {
        CrawlerError::Config(format!("CRAWLER_MAX_WORKERS harus angka 1 sampai {MAX_WORKERS}, bukan '{raw}'"))
    })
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
            api_skip_robots_hosts: parse_api_skip_robots_hosts(
                &env_nonempty(&["CRAWLER_API_SKIP_ROBOTS_HOSTS"])
                    .unwrap_or_else(|| DEFAULT_API_SKIP_ROBOTS_HOSTS.into()),
            )?,
            bps_api_key: env_nonempty(&["BPS_API_KEY"]).map(SecretString::new),
            bps_variables: parse_bps_variables()?,
            bapanas_api_key: env_nonempty(&["BAPANAS_API_KEY"]).map(SecretString::new),
            bapanas_base_url: env_nonempty(&["BAPANAS_BASE_URL"])
                .unwrap_or_else(|| DEFAULT_BAPANAS_URL.into()),
            sp2kp_api_key: env_nonempty(&["SP2KP_API_KEY"]).map(SecretString::new),
            sp2kp_base_url: env_nonempty(&["SP2KP_API_BASE_URL"])
                .unwrap_or_else(|| DEFAULT_SP2KP_URL.into()),
            sp2kp_commodity_type: parse_commodity_type(env_nonempty(&["SP2KP_TIPE_KOMODITAS"]).as_deref())?,
            sp2kp_statistics_since: parse_statistics_since(env_nonempty(&["SP2KP_STATISTIK_SEJAK"]).as_deref())?,
            sp2kp_tableau_view: parse_tableau_view(env_nonempty(&["SP2KP_TABLEAU_VIEW"]).as_deref())?,
            djpk_base_url: env_nonempty(&["DJPK_BASE_URL"])
                .unwrap_or_else(|| DEFAULT_DJPK_URL.into()),
            djpk_nationwide: parse_djpk_scope(env_nonempty(&["DJPK_CAKUPAN"]).as_deref())?,
            database_url,
            db_max_connections,
            max_workers: parse_max_workers(env_nonempty(&["CRAWLER_MAX_WORKERS"]).as_deref())?,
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

    /// The SP2KP key goes only to an address the operator set together with it, never to the public default.
    pub fn bearer_tokens(&self) -> BTreeMap<String, SecretString> {
        let host = url::Url::parse(&self.sp2kp_base_url).ok().and_then(|u| u.host_str().map(str::to_string));
        match (&self.sp2kp_api_key, host) {
            (Some(key), Some(host)) if self.sp2kp_base_url != DEFAULT_SP2KP_URL => {
                BTreeMap::from([(host, key.clone())])
            }
            _ => BTreeMap::new(),
        }
    }

    pub fn has_s3(&self) -> bool {
        self.s3_endpoint.is_some()
            && self.s3_access_key_id.is_some()
            && self.s3_secret_access_key.is_some()
            && !self.s3_bucket.is_empty()
    }
}
