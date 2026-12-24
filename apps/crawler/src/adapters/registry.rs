//! Canonical source plugin registry mapping source codes to adapter instances.

use chrono::NaiveDate;
use crawler_core::config::source_specs::{DJPK_FIRST_YEAR, SP2KP_FIRST_YEAR};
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
use crate::adapters::sp2kp::{Sp2kpKemendagAdapter, StatisticsSettings};
use crate::config::CrawlerConfig;

/// BI serves daily prices of Aceh for (at least) December 2023; the training window reaches back three years.
const PIHPS_FIRST_YEAR: i32 = 2023;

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
        "PIHPS" | "OPEN_METEO" | "BPS" | "DJPK" | "SP2KP"
    )
}

/// First day a full backfill of `source_code` asks for when the operator names none; `None` = 30 days back.
pub fn first_published_day(source_code: &str) -> Option<NaiveDate> {
    let year = match source_code {
        "DJPK" => DJPK_FIRST_YEAR,
        "SP2KP" => SP2KP_FIRST_YEAR,
        "PIHPS" => PIHPS_FIRST_YEAR,
        _ => return None,
    };
    NaiveDate::from_ymd_opt(year, 1, 1)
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
        "SP2KP" => Ok(Box::new(Sp2kpKemendagAdapter::new(&cfg.sp2kp_base_url, regions).with_statistics(
            StatisticsSettings {
                commodity_type: cfg.sp2kp_commodity_type,
                since: cfg.sp2kp_statistics_since,
                tableau_view: cfg.sp2kp_tableau_view.clone(),
            },
        ))),
        "DJPK" => Ok(Box::new(DjpkKemenkeuAdapter::new(
            &cfg.djpk_base_url,
            cfg.djpk_nationwide,
            regions,
        ))),
        other => Err(CrawlerError::Config(format!(
            "sumber tidak dikenal: '{other}' (pilihan: PIHPS, BMKG, OPEN_METEO, BPS, BPS_TABLES, DJPK, BAPANAS, SP2KP)"
        ))),
    }
}
