//! `/v1/jadwal-data` judges staleness with its own copy of the crawler's SLAs (`ingestion::jadwal_rilis`, which
//! cannot depend on the crawler); this keeps the two the same for every dataset the crawler defines.

use crawler_core::config::source_specs::{
    BAPANAS_DATASET, BMKG_FORECAST_DATASET, BMKG_WARNINGS_DATASET, DJPK_APBD_DATASET, FIELD_ENTRIES_DATASET,
    OPEN_METEO_ARCHIVE_DATASET, PIHPS_DAILY_DATASET, SP2KP_DATASET, SP2KP_HET_DATASET,
    SP2KP_MARKET_DATASET, SP2KP_PROVINCE_DATASET, SP2KP_TABULATION_DATASET, SP2KP_VARIANT_DATASET, bps_70_dataset_defs, bps_datasets, to_dataset,
};
use crawler_core::domain::entities::DatasetDefinition;
use ingestion::jadwal_rilis::info_dataset;

#[test]
fn schedule_slas_match_the_crawler_dataset_definitions() {
    let mut datasets: Vec<(&str, DatasetDefinition)> = vec![
        ("PIHPS", to_dataset(PIHPS_DAILY_DATASET)),
        ("BAPANAS", to_dataset(BAPANAS_DATASET)),
        ("SP2KP", to_dataset(SP2KP_DATASET)),
        ("SP2KP", to_dataset(SP2KP_HET_DATASET)),
        ("SP2KP", to_dataset(SP2KP_PROVINCE_DATASET)),
        ("SP2KP", to_dataset(SP2KP_MARKET_DATASET)),
        ("SP2KP", to_dataset(SP2KP_VARIANT_DATASET)),
        ("SP2KP", to_dataset(SP2KP_TABULATION_DATASET)),
        ("BMKG", to_dataset(BMKG_FORECAST_DATASET)),
        ("BMKG", to_dataset(BMKG_WARNINGS_DATASET)),
        ("OPEN_METEO", to_dataset(OPEN_METEO_ARCHIVE_DATASET)),
        ("DJPK", to_dataset(DJPK_APBD_DATASET)),
        ("LAPANGAN", to_dataset(FIELD_ENTRIES_DATASET)),
    ];
    datasets.extend(bps_datasets().into_iter().map(|d| ("BPS", d)));
    datasets.extend(bps_70_dataset_defs().into_iter().map(|d| ("BPS_TABLES", d)));
    assert!(datasets.len() > 80, "{}", datasets.len());
    for (sumber, def) in &datasets {
        let info = info_dataset(sumber, &def.name);
        assert_eq!(info.sla_hari, i64::from(def.stale_sla_days), "{sumber}/{}", def.name);
        assert!(!info.nama.is_empty(), "{sumber}/{} has no name in the schedule", def.name);
    }
}
