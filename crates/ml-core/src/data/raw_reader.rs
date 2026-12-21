//! Bronze raw reader helper grouping validated rows into sorted `PriceSeries`.

use std::collections::BTreeMap;

use crate::domain::dataset::{PriceSeries, RawPriceRecord};
use crate::domain::model::MlCoreError;

use super::schema_guard::validate_raw_price;

pub fn group_raw_to_series(records: &[RawPriceRecord]) -> Result<Vec<PriceSeries>, MlCoreError> {
    let mut grouped: BTreeMap<(String, String), Vec<(chrono::NaiveDate, f64)>> = BTreeMap::new();
    for rec in records {
        validate_raw_price(rec)?;
        grouped
            .entry((rec.komoditas_kode.clone(), rec.kabupaten_kode.clone()))
            .or_default()
            .push((rec.tanggal, rec.harga));
    }
    Ok(grouped
        .into_iter()
        .map(|((commodity_code, regency_code), mut pts)| {
            pts.sort_by_key(|(d, _)| *d);
            let dates = pts.iter().map(|(d, _)| *d).collect();
            let values = pts.iter().map(|(_, v)| *v).collect();
            PriceSeries {
                commodity_code,
                regency_code,
                dates,
                values,
            }
        })
        .collect())
}
