//! Medallion bronze/silver/gold dataset contracts.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPriceRecord {
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
    pub sumber: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceSeries {
    pub commodity_code: String,
    pub regency_code: String,
    pub dates: Vec<NaiveDate>,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedallionCounts {
    pub bronze_rows: u64,
    pub silver_rows: u64,
    pub gold_rows: u64,
}
