//! Defensive parsers for PIHPS (`SRC-BI`), BMKG (`SRC-BMKG`), and BPS (`SRC-BPS`)
//! matching the exact live Go `testdata/*.json` fixtures.

use kernel::{KernelError, Rupiah};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PihpsPriceRecord {
    pub commodity_name: String,
    pub date_raw: String,
    pub price: Rupiah,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BmkgWeatherRecord {
    pub adm4: String,
    pub local_datetime: String,
    pub temp_c: f64,
    pub humidity_pct: f64,
    pub rain_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BpsInflationRecord {
    pub key: String,
    pub value: f64,
}

/// Parse PIHPS grid JSON, keeping only `level == "2"` leaf commodities and valid IDR prices.
/// Corrupted/empty/outlier cells (`""`, `"-"`, `"abc"`, `"999.999.999"`, `null`) are skipped safely.
pub fn parse_pihps_grid(raw: &[u8]) -> Result<(Vec<PihpsPriceRecord>, u64), KernelError> {
    let root: Value = serde_json::from_slice(raw)
        .map_err(|e| KernelError::Validation(format!("JSON PIHPS tidak valid: {e}")))?;
    let rows = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| KernelError::Validation("field 'data' PIHPS tidak ditemukan".into()))?;

    let mut records = Vec::new();
    let mut skipped: u64 = 0;

    for row in rows {
        let Some(obj) = row.as_object() else {
            skipped += 1;
            continue;
        };
        let is_leaf = match obj.get("level") {
            Some(Value::String(s)) => s.trim() == "2",
            Some(Value::Number(n)) => n.as_i64() == Some(2),
            _ => false,
        };
        if !is_leaf {
            continue;
        }
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        if name.is_empty() {
            skipped += 1;
            continue;
        }

        for (k, v) in obj {
            if matches!(k.as_str(), "no" | "name" | "level") {
                continue;
            }
            let parsed = match v {
                Value::String(s) => Rupiah::parse_idr_str(s),
                Value::Number(n) => n
                    .as_i64()
                    .ok_or_else(|| KernelError::Validation("angka non-integer".into()))
                    .and_then(Rupiah::new),
                _ => Err(KernelError::Validation("nilai kosong".into())),
            };
            match parsed {
                Ok(price) => records.push(PihpsPriceRecord {
                    commodity_name: name.clone(),
                    date_raw: k.clone(),
                    price,
                }),
                Err(_) => skipped += 1,
            }
        }
    }
    Ok((records, skipped))
}

/// Parse BMKG adm4 forecast JSON into flat weather observation rows.
pub fn parse_bmkg_forecast(raw: &[u8]) -> Result<Vec<BmkgWeatherRecord>, KernelError> {
    let root: Value = serde_json::from_slice(raw)
        .map_err(|e| KernelError::Validation(format!("JSON BMKG tidak valid: {e}")))?;
    let default_adm4 = root
        .pointer("/lokasi/adm4")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let data = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| KernelError::Validation("field 'data' BMKG tidak ditemukan".into()))?;

    let mut out = Vec::new();
    for entry in data {
        let adm4 = entry
            .pointer("/lokasi/adm4")
            .and_then(Value::as_str)
            .unwrap_or(&default_adm4)
            .to_string();
        let Some(days) = entry.get("cuaca").and_then(Value::as_array) else {
            continue;
        };
        for day in days {
            let Some(slots) = day.as_array() else {
                continue;
            };
            for slot in slots {
                if let (Some(dt), Some(t), Some(hu)) = (
                    slot.get("local_datetime").and_then(Value::as_str),
                    slot.get("t").and_then(Value::as_f64),
                    slot.get("hu").and_then(Value::as_f64),
                ) {
                    let tp = slot.get("tp").and_then(Value::as_f64).unwrap_or(0.0);
                    out.push(BmkgWeatherRecord {
                        adm4: adm4.clone(),
                        local_datetime: dt.to_string(),
                        temp_c: t,
                        humidity_pct: hu,
                        rain_mm: tp,
                    });
                }
            }
        }
    }
    Ok(out)
}

/// Parse BPS WebAPI `datacontent` map (only accepts finite numbers and status == "OK").
pub fn parse_bps_datacontent(raw: &[u8]) -> Result<Vec<BpsInflationRecord>, KernelError> {
    let root: Value = serde_json::from_slice(raw)
        .map_err(|e| KernelError::Validation(format!("JSON BPS tidak valid: {e}")))?;
    if root.get("status").and_then(Value::as_str) != Some("OK") {
        return Err(KernelError::Validation("status BPS bukan 'OK'".into()));
    }
    let dc = root
        .get("datacontent")
        .and_then(Value::as_object)
        .ok_or_else(|| KernelError::Validation("field 'datacontent' BPS tidak ditemukan".into()))?;

    let mut out = Vec::with_capacity(dc.len());
    for (k, v) in dc {
        if let Some(val) = v.as_f64()
            && val.is_finite()
        {
            out.push(BpsInflationRecord {
                key: k.clone(),
                value: val,
            });
        }
    }
    Ok(out)
}
