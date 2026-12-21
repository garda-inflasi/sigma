//! Pure schema validation guard rejecting invalid prices or empty identifiers.

use crate::domain::dataset::RawPriceRecord;
use crate::domain::model::MlCoreError;

pub fn validate_raw_price(rec: &RawPriceRecord) -> Result<(), MlCoreError> {
    if rec.komoditas_kode.trim().is_empty() || rec.kabupaten_kode.trim().is_empty() {
        return Err(MlCoreError::Validation(
            "komoditas_kode dan kabupaten_kode wajib diisi".into(),
        ));
    }
    if !rec.harga.is_finite() || rec.harga <= 0.0 {
        return Err(MlCoreError::Validation("harga harus > 0 dan finite".into()));
    }
    Ok(())
}
