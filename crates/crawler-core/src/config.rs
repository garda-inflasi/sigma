//! Canonical reference catalogs, 70 BPS tables catalog, and dataset specifications.

pub mod bps_table_catalog;
pub mod reference_catalog;
pub mod source_specs;

pub use bps_table_catalog::{BPS_70_TABLES, BpsTableSourceSpec};
pub use reference_catalog::{
    BMKG_REGIONS, BPS_ACEH_PROVINCE_CODE, COMMODITIES, CommoditySpec,
    DJPK_TO_BPS_REGIONS, INDONESIAN_MONTHS, PIHPS_COMMODITIES, PIHPS_IGNORED_ROWS,
    PIHPS_REGENCIES_WITH_DATA, PIHPS_REGIONS, REGENCIES, RegencySpec, bapanas_commodity_code,
    bmkg_adm4_for_regency, bps_region_code, match_aceh_bps_region, normalize_alias,
    pihps_regency_id,
};
pub use source_specs::{
    BAPANAS_DATASET, BMKG_FORECAST_DATASET, BMKG_WARNINGS_DATASET, BPS_70_DATASETS,
    BPS_DATASET_SPECS, BpsIndicatorSpec, DJPK_APBD_DATASET, FIELD_ENTRIES_DATASET,
    OPEN_METEO_ARCHIVE_DATASET, PIHPS_DAILY_DATASET, SP2KP_DATASET, SP2KP_HET_DATASET, SP2KP_PROVINCE_DATASET, bps_70_dataset_defs,
    bps_datasets, bps_indicator_specs,
};
