//! Declarative dataset definitions & BPS indicator specs matching Python `source_specs.py`.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

use crate::config::bps_table_catalog::BPS_70_TABLES;
use crate::config::reference_catalog::{BPS_ACEH_PROVINCE_CODE, REGENCIES};
use crate::domain::entities::DatasetDefinition;

pub const PIHPS_DAILY_DATASET: (&str, &str, &str, u32, u32) =
    ("pihps_harga_pangan_harian", "raw_pangan_harian", "daily", 2, 30);
pub const BMKG_FORECAST_DATASET: (&str, &str, &str, u32, u32) =
    ("prakiraan_cuaca_adm4", "raw_iklim_bmkg", "daily", 1, 0);
pub const BMKG_WARNINGS_DATASET: (&str, &str, &str, u32, u32) =
    ("peringatan_dini_cuaca", "raw_iklim_bmkg", "daily", 1, 0);
pub const OPEN_METEO_ARCHIVE_DATASET: (&str, &str, &str, u32, u32) =
    ("arsip_iklim_harian", "raw_iklim_bmkg", "daily", 7, 0);
pub const BAPANAS_DATASET: (&str, &str, &str, u32, u32) =
    ("bapanas_panel_harga", "raw_pangan_harian", "daily", 2, 0);
/// Staple prices (tab "Barang Kebutuhan Pokok"): the 23 regencies of Aceh, the province and the nation.
pub const SP2KP_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_kemendag_harian", "raw_pangan_harian", "daily", 2, 0);
/// Provincial price map and the national weighted price (HNT) of every commodity.
pub const SP2KP_PROVINCE_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_peta_provinsi", "raw_pangan_harian", "daily", 2, 0);
/// Ceiling (HET) and reference (HA) prices of Aceh, and how far each regency is from them.
pub const SP2KP_HET_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_het_ha_aceh", "raw_pangan_harian", "daily", 2, 0);
/// Daily prices of every variant in every market of Aceh (Statistik > Wilayah).
pub const SP2KP_MARKET_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_harga_pasar_aceh", "raw_pangan_harian", "daily", 2, 0);
/// Daily prices of every variant per regency of Aceh (Statistik > Komoditas).
pub const SP2KP_VARIANT_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_harga_variant_aceh", "raw_pangan_harian", "daily", 2, 0);
/// Prices next to their HET/HA per regency of Aceh (Statistik > Tabulasi).
pub const SP2KP_TABULATION_DATASET: (&str, &str, &str, u32, u32) =
    ("sp2kp_tabulasi_harga_aceh", "raw_pangan_harian", "daily", 2, 0);
pub const FIELD_ENTRIES_DATASET: (&str, &str, &str, u32, u32) =
    ("entri_harga", "raw_pangan_harian", "hourly", 1, 0);
pub const DJPK_APBD_DATASET: (&str, &str, &str, u32, u32) =
    ("apbd_pemda", "raw_neraca_ekonomi", "daily", 90, 730);
/// First budget year of the DJPK portal.
pub const DJPK_FIRST_YEAR: i32 = 2011;
/// First year requested from SP2KP; its published prices start on 2024-02-01.
pub const SP2KP_FIRST_YEAR: i32 = 2024;

/// The SP2KP statistics repeat prices that `sp2kp_kemendag_harian` already carries. They are an archive only: not
/// published to the price tables and no reason to train. `ml_data::raw_discovery` leaves out the same datasets.
pub fn is_archive_only(dataset: &str) -> bool {
    [SP2KP_MARKET_DATASET.0, SP2KP_VARIANT_DATASET.0, SP2KP_TABULATION_DATASET.0].contains(&dataset)
}

/// Consumer prices per regency: the only data whose change is a reason to train again. The model also reads weather,
/// BPS and DJPK figures, but takes their newest values along with the next price.
pub fn feeds_training(dataset: &str) -> bool {
    [PIHPS_DAILY_DATASET.0, SP2KP_DATASET.0, BAPANAS_DATASET.0, FIELD_ENTRIES_DATASET.0].contains(&dataset)
}

pub fn to_dataset(spec: (&str, &str, &str, u32, u32)) -> DatasetDefinition {
    DatasetDefinition::new(spec.0, spec.1, spec.2, spec.3, spec.4)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BpsIndicatorSpec {
    pub key: &'static str,
    /// Name shown in the indicator catalogue and the executive summary.
    pub label: &'static str,
    /// Catalogue group: `INFLASI_HARGA`, `PERTANIAN`, `KETENAGAKERJAAN`, `EKONOMI_REGIONAL`, `KONSUMSI`,
    /// `SEKTOR_PRIMER` (or `LAINNYA`).
    pub kategori: &'static str,
    pub indicator: &'static str,
    pub unit: &'static str,
    pub frequency: &'static str,
    pub regions_kind: BpsRegionsKind,
    pub fallback_var_id: &'static str,
    pub domain_override: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BpsRegionsKind {
    Ihk,
    Ihk150,
    AllAceh,
    ProvinceOnly,
}

impl BpsIndicatorSpec {
    pub fn regions(&self) -> Vec<&'static str> {
        match self.regions_kind {
            BpsRegionsKind::Ihk => vec![BPS_ACEH_PROVINCE_CODE, "1171", "1174", "1107", "1106", "1114"],
            BpsRegionsKind::Ihk150 => vec!["0000", "1106", "1107", "1114", "1171", "1174"],
            BpsRegionsKind::AllAceh => {
                let mut v = Vec::with_capacity(1 + REGENCIES.len());
                v.push(BPS_ACEH_PROVINCE_CODE);
                v.extend(REGENCIES.iter().map(|r| r.code));
                v
            }
            BpsRegionsKind::ProvinceOnly => vec![BPS_ACEH_PROVINCE_CODE],
        }
    }
}

/// Monthly inflation of the Aceh inflation cities since 2019.
pub const BPS_CITY_INFLATION_DATASET: &str = "bps_inflasi_kota";
/// Datasets that carry a monthly inflation release; they are checked several times a day until the release is in.
pub const BPS_RELEASE_DATASETS: [&str; 3] = [BPS_CITY_INFLATION_DATASET, "bps_inflasi", "ihk_150_kabkota"];
/// Everything BPS releases monthly: inflation, the price indexes and the farmers' terms of trade (NTP).
pub const BPS_MONTHLY_DATASETS: [&str; 4] =
    [BPS_CITY_INFLATION_DATASET, "bps_inflasi", "ihk_150_kabkota", "bps_pertanian"];
/// Key of the farmers' terms of trade, released with the inflation of the same month.
pub const BPS_TERMS_OF_TRADE_KEY: &str = "ntp";
/// Annual BPS tables: dataset, key, and how many years its newest figure lies behind the calendar year in which it is
/// released. The table of capture fisheries comes a year later than the others.
pub const BPS_ANNUAL_KEYS: &[(&str, &str, i32)] = &[
    ("bps_neraca", "pdrb_adhb", 1),
    ("bps_neraca", "pdrb_adhk", 1),
    ("bps_neraca", "pertumbuhan_ekonomi", 1),
    ("bps_tenaga_kerja", "tpt", 1),
    ("bps_tenaga_kerja", "tpak", 1),
    ("bps_konsumsi_pendapatan", "pengeluaran_per_kapita", 1),
    ("bps_pertanian", "produksi_padi", 1),
    ("bps_kehutanan", "produksi_kayu", 1),
    ("bps_perikanan", "produksi_perikanan", 2),
];
/// Sources with figures of every day, and their datasets that are asked for again during the morning. The SP2KP
/// statistics are left out: they repeat the same prices and are read once a day.
pub const DAILY_RECHECK_SOURCES: [&str; 5] = ["PIHPS", "SP2KP", "BAPANAS", "BMKG", "OPEN_METEO"];
/// Datasets of SP2KP asked for in the afternoon, when it publishes the prices of the day.
pub const AFTERNOON_RECHECK_DATASETS: [&str; 3] = [SP2KP_DATASET.0, SP2KP_PROVINCE_DATASET.0, SP2KP_HET_DATASET.0];
pub const DAILY_RECHECK_DATASETS: [&str; 8] = [
    PIHPS_DAILY_DATASET.0,
    SP2KP_DATASET.0,
    SP2KP_PROVINCE_DATASET.0,
    SP2KP_HET_DATASET.0,
    BAPANAS_DATASET.0,
    BMKG_FORECAST_DATASET.0,
    BMKG_WARNINGS_DATASET.0,
    OPEN_METEO_ARCHIVE_DATASET.0,
];

/// Annual datasets whose figures of this release round are not stored yet; `newest` is the newest period per key.
pub fn annual_datasets_pending(newest: &BTreeMap<String, NaiveDate>, year: i32) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = BPS_ANNUAL_KEYS
        .iter()
        .filter(|(_, key, lag)| newest.get(*key).is_none_or(|p| p.year() < year - lag))
        .map(|(dataset, ..)| *dataset)
        .collect();
    out.dedup();
    out
}

/// Inflation cities of Aceh (2022=100): Aceh Tengah, Meulaboh, Aceh Tamiang, Banda Aceh, Lhokseumawe.
pub const BPS_ACEH_INFLATION_CITIES: [&str; 5] = ["1106", "1107", "1114", "1171", "1174"];
/// First year of the city table that is collected.
pub const BPS_CITY_INFLATION_FIRST_YEAR: i32 = 2019;
/// First year of the index on the base 2022=100.
pub const BPS_INDEX_FIRST_YEAR: i32 = 2024;

pub const BPS_DATASET_SPECS: &[(&str, &str, u32, u32, &[BpsIndicatorSpec])] = &[
    (
        "ihk_150_kabkota",
        "raw_bps_makro",
        35,
        1095,
        &[BpsIndicatorSpec {
            key: "ihk_150",
            label: "IHK 150 kab/kota (nasional)",
            kategori: "INFLASI_HARGA",
            indicator: "indeks_harga_konsumen_150_kabkota",
            unit: "indeks",
            frequency: "BULANAN",
            regions_kind: BpsRegionsKind::Ihk150,
            fallback_var_id: "2245",
            domain_override: "0000",
        }],
    ),
    // National table of the 150 inflation cities (bps.go.id statistics-table 1, "Inflasi Bulanan (M-to-M)"). Banda Aceh,
    // Lhokseumawe and Meulaboh go back to 2019; Aceh Tengah and Aceh Tamiang became inflation cities in 2024. BPS
    // stopped filling the column "Tahunan" after 2023; later years are derived from the index when they are read.
    (
        BPS_CITY_INFLATION_DATASET,
        "raw_bps_makro",
        35,
        0,
        &[
            BpsIndicatorSpec { key: "inflasi_mtm_kota", label: "Inflasi bulanan kota inflasi (m-to-m)", kategori: "INFLASI_HARGA", indicator: "inflasi_mtm_kota", unit: "persen", frequency: "BULANAN", regions_kind: BpsRegionsKind::Ihk150, fallback_var_id: "1", domain_override: "0000" },
            BpsIndicatorSpec { key: "inflasi_tahunan_kota", label: "Inflasi setahun kota inflasi (Januari–Desember)", kategori: "INFLASI_HARGA", indicator: "inflasi_tahunan_kota", unit: "persen", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::Ihk150, fallback_var_id: "1", domain_override: "0000" },
        ],
    ),
    (
        "bps_inflasi",
        "raw_bps_makro",
        35,
        0,
        &[
            BpsIndicatorSpec { key: "inflasi_yoy", label: "Inflasi tahunan (y-on-y)", kategori: "INFLASI_HARGA", indicator: "inflasi_year_on_year", unit: "persen", frequency: "BULANAN", regions_kind: BpsRegionsKind::Ihk, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "inflasi_mtm", label: "Inflasi bulanan (m-to-m)", kategori: "INFLASI_HARGA", indicator: "inflasi_month_to_month", unit: "persen", frequency: "BULANAN", regions_kind: BpsRegionsKind::Ihk, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "inflasi_ytd", label: "Inflasi tahun kalender (y-to-d)", kategori: "INFLASI_HARGA", indicator: "inflasi_year_to_date", unit: "persen", frequency: "BULANAN", regions_kind: BpsRegionsKind::Ihk, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "ihk", label: "Indeks Harga Konsumen (2022=100)", kategori: "INFLASI_HARGA", indicator: "indeks_harga_konsumen", unit: "indeks", frequency: "BULANAN", regions_kind: BpsRegionsKind::Ihk, fallback_var_id: "", domain_override: "" },
        ],
    ),
    (
        "bps_konsumsi_pendapatan",
        "raw_konsumsi_pendapatan",
        190,
        0,
        &[
            // Seri bulanan per kab/kota berhenti di 2023; yang masih terbit adalah pengeluaran per kapita
            // disesuaikan (komponen IPM), dalam ribu rupiah per orang per tahun.
            BpsIndicatorSpec { key: "pengeluaran_per_kapita", label: "Pengeluaran per kapita disesuaikan", kategori: "KONSUMSI", indicator: "pengeluaran_per_kapita_disesuaikan", unit: "ribu Rp/kapita/tahun", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "pengeluaran_makanan", label: "Persentase pengeluaran makanan", kategori: "KONSUMSI", indicator: "persentase_pengeluaran_makanan", unit: "persen", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
        ],
    ),
    (
        "bps_neraca",
        "raw_neraca_ekonomi",
        100,
        0,
        &[
            BpsIndicatorSpec { key: "pdrb_adhb", label: "PDRB atas dasar harga berlaku", kategori: "EKONOMI_REGIONAL", indicator: "pdrb_atas_dasar_harga_berlaku", unit: "miliar Rp", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "pdrb_adhk", label: "PDRB atas dasar harga konstan", kategori: "EKONOMI_REGIONAL", indicator: "pdrb_atas_dasar_harga_konstan", unit: "miliar Rp", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "pertumbuhan_ekonomi", label: "Laju pertumbuhan ekonomi (PDRB ADHK)", kategori: "EKONOMI_REGIONAL", indicator: "laju_pertumbuhan_pdrb", unit: "persen", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
        ],
    ),
    (
        "bps_tenaga_kerja",
        "raw_tenaga_kerja",
        190,
        0,
        &[
            BpsIndicatorSpec { key: "tpt", label: "Tingkat pengangguran terbuka (TPT)", kategori: "KETENAGAKERJAAN", indicator: "tingkat_pengangguran_terbuka", unit: "persen", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "tpak", label: "Tingkat partisipasi angkatan kerja (TPAK)", kategori: "KETENAGAKERJAAN", indicator: "tingkat_partisipasi_angkatan_kerja", unit: "persen", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
            // Sakernas mengukur upah pada Februari dan Agustus; BPS tidak menerbitkan rata-rata tahunannya.
            BpsIndicatorSpec { key: "upah_buruh", label: "Rata-rata upah/gaji bersih buruh", kategori: "KETENAGAKERJAAN", indicator: "rata_rata_upah_buruh", unit: "Rp/bulan", frequency: "BULANAN", regions_kind: BpsRegionsKind::ProvinceOnly, fallback_var_id: "", domain_override: "" },
        ],
    ),
    (
        "bps_pertanian",
        "raw_sektor_primer",
        35,
        0,
        &[
            BpsIndicatorSpec { key: "ntp", label: "Nilai Tukar Petani (NTP, 2018=100)", kategori: "PERTANIAN", indicator: "nilai_tukar_petani", unit: "indeks", frequency: "BULANAN", regions_kind: BpsRegionsKind::ProvinceOnly, fallback_var_id: "", domain_override: "" },
            BpsIndicatorSpec { key: "produksi_padi", label: "Produksi padi (ton)", kategori: "PERTANIAN", indicator: "produksi_padi", unit: "ton", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" },
        ],
    ),
    (
        "bps_kehutanan",
        "raw_sektor_primer",
        370,
        0,
        &[BpsIndicatorSpec { key: "produksi_kayu", label: "Produksi kayu bulat", kategori: "SEKTOR_PRIMER", indicator: "produksi_kayu_bulat", unit: "m3", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::ProvinceOnly, fallback_var_id: "", domain_override: "" }],
    ),
    (
        "bps_perikanan",
        "raw_sektor_primer",
        370,
        0,
        // Seri per provinsi yang masih terbit hanya perikanan tangkap laut; budidaya kosong sejak 2024.
        &[BpsIndicatorSpec { key: "produksi_perikanan", label: "Produksi perikanan tangkap laut", kategori: "SEKTOR_PRIMER", indicator: "produksi_perikanan_tangkap_laut", unit: "ton", frequency: "TAHUNAN", regions_kind: BpsRegionsKind::AllAceh, fallback_var_id: "", domain_override: "" }],
    ),
];

pub fn bps_datasets() -> Vec<DatasetDefinition> {
    BPS_DATASET_SPECS
        .iter()
        .map(|(name, col, sla, backfill, _)| DatasetDefinition::new(*name, *col, "daily", *sla, *backfill))
        .collect()
}

pub fn bps_indicator_specs(dataset_name: &str) -> &'static [BpsIndicatorSpec] {
    BPS_DATASET_SPECS
        .iter()
        .find(|(name, _, _, _, _)| *name == dataset_name)
        .map(|(_, _, _, _, specs)| *specs)
        .unwrap_or(&[])
}

pub const BPS_70_DATASETS: usize = 70;

pub fn bps_70_dataset_defs() -> Vec<DatasetDefinition> {
    BPS_70_TABLES
        .iter()
        .map(|spec| DatasetDefinition::new(spec.dataset_name(), spec.collection, "daily", 35, 0))
        .collect()
}
