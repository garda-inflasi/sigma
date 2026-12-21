//! Canonical source plugin registry mapping source codes to adapter instances.

use crawler_core::domain::{CrawlerError, DAILY_SOURCE_ORDER, SourceAdapter};
use pg_shared::paused_sources;
use sqlx::PgPool;

use crate::adapters::bapanas::BapanasPanelAdapter;
use crate::adapters::bmkg::BmkgForecastAdapter;
use crate::adapters::bps::BpsWebApiAdapter;
use crate::adapters::bps_tables::BpsStatTablesAdapter;
use crate::adapters::djpk::DjpkKemenkeuAdapter;
use crate::adapters::open_meteo::OpenMeteoArchiveAdapter;
use crate::adapters::pihps::PihpsBiAdapter;
use crate::adapters::sp2kp::Sp2kpKemendagAdapter;
use crate::config::CrawlerConfig;

pub const DEFAULT_ACTIVE_SOURCES: &[&str] = DAILY_SOURCE_ORDER;

/// Sources of a scheduled run or a run of "everything": all of them except those paused in the catalogue.
pub async fn active_sources(pool: Option<&PgPool>) -> Vec<String> {
    let paused = match pool {
        Some(pool) => paused_sources(pool).await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "sumber yang dijeda tidak terbaca; semua sumber dijalankan");
            Vec::new()
        }),
        None => Vec::new(),
    };
    DEFAULT_ACTIVE_SOURCES.iter().filter(|s| !paused.iter().any(|p| p == *s)).map(|s| (*s).to_string()).collect()
}

pub fn supports_backfill(source_code: &str) -> bool {
    matches!(
        source_code.trim().to_ascii_uppercase().as_str(),
        "PIHPS" | "OPEN_METEO" | "BPS" | "DJPK"
    )
}

pub fn create_adapter(
    source_code: &str,
    cfg: &CrawlerConfig,
    regions: Option<Vec<String>>,
) -> Result<Box<dyn SourceAdapter>, CrawlerError> {
    match source_code.trim().to_ascii_uppercase().as_str() {
        "PIHPS" => Ok(Box::new(PihpsBiAdapter::new(regions))),
        "BMKG" => Ok(Box::new(BmkgForecastAdapter::new(regions))),
        "OPEN_METEO" => Ok(Box::new(OpenMeteoArchiveAdapter::new(regions))),
        "BPS" => Ok(Box::new(BpsWebApiAdapter::new(
            cfg.bps_api_key.clone(),
            cfg.bps_variables.clone(),
            regions,
        ))),
        "BPS_TABLES" => Ok(Box::new(BpsStatTablesAdapter::new(regions))),
        "BAPANAS" => Ok(Box::new(BapanasPanelAdapter::new(
            cfg.bapanas_api_key.clone(),
            cfg.bapanas_base_url.clone(),
        ))),
        "SP2KP" => Ok(Box::new(Sp2kpKemendagAdapter::new(cfg.sp2kp_api_key.clone()))),
        "DJPK" => Ok(Box::new(DjpkKemenkeuAdapter::new(
            cfg.djpk_base_url.clone(),
            regions,
        ))),
        other => Err(CrawlerError::Config(format!(
            "sumber tidak dikenal: '{other}' (pilihan: PIHPS, BMKG, OPEN_METEO, BPS, BPS_TABLES, DJPK, BAPANAS, SP2KP)"
        ))),
    }
}
