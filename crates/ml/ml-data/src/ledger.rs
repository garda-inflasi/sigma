//! Trained watermark ledger tracking which delta batches are already incorporated into the active model.
//!
//! Stored in Zone 3 (`models/trained_ledger.parquet` / JSON checkpoint) so `raw/` stays immutable
//! and separate from trained state.

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow_array::{Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use bytes::Bytes;
use chrono::{DateTime, NaiveDate, Utc};
use ml_domain::errors::DomainError;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use serde::{Deserialize, Serialize};

use crate::schemas::parse_iso_date;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub batch_id: String,
    pub cycle_id: String,
    pub max_periode: NaiveDate,
    pub trained_at: DateTime<Utc>,
    pub model_version: String,
}

#[derive(Debug, Clone, Default)]
pub struct TrainedLedger {
    entries: Vec<LedgerEntry>,
    seen_batches: BTreeSet<String>,
}

impl TrainedLedger {
    pub fn from_entries(entries: Vec<LedgerEntry>) -> Self {
        let seen_batches = entries.iter().map(|e| e.batch_id.clone()).collect();
        Self {
            entries,
            seen_batches,
        }
    }

    pub fn is_batch_trained(&self, batch_id: &str) -> bool {
        self.seen_batches.contains(batch_id)
    }

    pub fn last_trained_watermark(&self) -> Option<NaiveDate> {
        self.entries.iter().map(|e| e.max_periode).max()
    }

    pub fn record(&mut self, entry: LedgerEntry) {
        if self.seen_batches.insert(entry.batch_id.clone()) {
            self.entries.push(entry);
        }
    }

    pub fn entries(&self) -> &[LedgerEntry] {
        &self.entries
    }

    pub fn encode_parquet(&self) -> Result<Bytes, DomainError> {
        let schema = Arc::new(Schema::new(vec![
            Field::new("batch_id", DataType::Utf8, false),
            Field::new("cycle_id", DataType::Utf8, false),
            Field::new("max_periode", DataType::Utf8, false),
            Field::new("trained_at", DataType::Utf8, false),
            Field::new("model_version", DataType::Utf8, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(StringArray::from(
                    self.entries.iter().map(|e| e.batch_id.as_str()).collect::<Vec<_>>(),
                )),
                Arc::new(StringArray::from(
                    self.entries.iter().map(|e| e.cycle_id.as_str()).collect::<Vec<_>>(),
                )),
                Arc::new(StringArray::from(
                    self.entries
                        .iter()
                        .map(|e| e.max_periode.format("%Y-%m-%d").to_string())
                        .collect::<Vec<_>>(),
                )),
                Arc::new(StringArray::from(
                    self.entries.iter().map(|e| e.trained_at.to_rfc3339()).collect::<Vec<_>>(),
                )),
                Arc::new(StringArray::from(
                    self.entries.iter().map(|e| e.model_version.as_str()).collect::<Vec<_>>(),
                )),
            ],
        )
        .map_err(|e| DomainError::Storage(format!("gagal membangun Arrow ledger: {e}")))?;

        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, Some(props))
            .map_err(|e| DomainError::Storage(format!("gagal membuat Parquet ledger writer: {e}")))?;
        writer
            .write(&batch)
            .map_err(|e| DomainError::Storage(format!("gagal menulis ledger: {e}")))?;
        writer
            .close()
            .map_err(|e| DomainError::Storage(format!("gagal menutup ledger: {e}")))?;
        Ok(Bytes::from(buf))
    }

    pub fn decode_parquet(bytes: Bytes) -> Result<Self, DomainError> {
        let reader = ParquetRecordBatchReaderBuilder::try_new(bytes)
            .map_err(|e| DomainError::Storage(format!("gagal membaca ledger Parquet: {e}")))?
            .build()
            .map_err(|e| DomainError::Storage(format!("gagal membuat reader ledger: {e}")))?;

        let mut entries = Vec::new();
        for batch_res in reader {
            let batch = batch_res.map_err(|e| DomainError::Storage(format!("gagal baca batch ledger: {e}")))?;
            let col = |i: usize| -> Result<&StringArray, DomainError> {
                batch
                    .column(i)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or_else(|| DomainError::Storage(format!("kolom ledger {i} bukan Utf8")))
            };
            let (c0, c1, c2, c3, c4) = (col(0)?, col(1)?, col(2)?, col(3)?, col(4)?);
            for row in 0..batch.num_rows() {
                let trained_at = DateTime::parse_from_rfc3339(c3.value(row))
                    .map_err(|e| DomainError::InvalidPayload(format!("trained_at invalid: {e}")))?
                    .with_timezone(&Utc);
                entries.push(LedgerEntry {
                    batch_id: c0.value(row).into(),
                    cycle_id: c1.value(row).into(),
                    max_periode: parse_iso_date(c2.value(row))?,
                    trained_at,
                    model_version: c4.value(row).into(),
                });
            }
        }
        Ok(Self::from_entries(entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_tracks_watermark_and_roundtrips_parquet() {
        let mut ledger = TrainedLedger::default();
        assert_eq!(ledger.last_trained_watermark(), None);

        ledger.record(LedgerEntry {
            batch_id: "B1".into(),
            cycle_id: "C1".into(),
            max_periode: NaiveDate::from_ymd_opt(2026, 6, 10).unwrap(),
            trained_at: Utc::now(),
            model_version: "v1".into(),
        });
        ledger.record(LedgerEntry {
            batch_id: "B2".into(),
            cycle_id: "C2".into(),
            max_periode: NaiveDate::from_ymd_opt(2026, 6, 15).unwrap(),
            trained_at: Utc::now(),
            model_version: "v2".into(),
        });
        // Duplicate batch_id is idempotently ignored.
        ledger.record(LedgerEntry {
            batch_id: "B1".into(),
            cycle_id: "C1-dup".into(),
            max_periode: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            trained_at: Utc::now(),
            model_version: "v3".into(),
        });

        let bytes = ledger.encode_parquet().expect("encode");
        let restored = TrainedLedger::decode_parquet(bytes).expect("decode");
        assert_eq!(restored.entries().len(), 2);
        assert!(restored.is_batch_trained("B1"));
        assert_eq!(
            restored.last_trained_watermark(),
            Some(NaiveDate::from_ymd_opt(2026, 6, 15).unwrap())
        );
    }
}
