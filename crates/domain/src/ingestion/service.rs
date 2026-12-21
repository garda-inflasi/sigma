//! Concrete `IngestionService` orchestrating anti-double-run guard, connector fetch,
//! validation, deduplication, bronze persistence, and audit logging.

use std::sync::Arc;

use kernel::{AuditAppender, AuditEvent, KernelError};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::domain::{
    EksekusiStatus, RawPayloadItem, deduplicate_by_key, ensure_no_active_run,
    validate_ingestion_batch,
};
use super::ports::{ConnectorPort, IngestionRepository};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestionRunResult {
    pub run_id: i64,
    pub sumber_kode: String,
    pub diterima: usize,
    pub duplikat: usize,
    pub status: EksekusiStatus,
}

pub struct IngestionService {
    repo: Arc<dyn IngestionRepository>,
    audit: Arc<dyn AuditAppender>,
}

impl std::fmt::Debug for IngestionService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngestionService").finish()
    }
}

impl IngestionService {
    pub fn new(repo: Arc<dyn IngestionRepository>, audit: Arc<dyn AuditAppender>) -> Self {
        Self { repo, audit }
    }

    /// Execute one idempotent ingestion run for a source using the unified `ConnectorPort`.
    #[tracing::instrument(skip(self, connector, items))]
    pub async fn ingest_batch(
        &self,
        sumber_id: &str,
        sumber_kode: &str,
        pemicu: &str,
        connector: &dyn ConnectorPort,
        items: Vec<RawPayloadItem>,
    ) -> Result<IngestionRunResult, KernelError> {
        let active = self.repo.has_active_run(sumber_id).await?;
        ensure_no_active_run(sumber_id, active)?;

        let run_id = self.repo.begin_run(sumber_id, pemicu).await?;
        if let Err(err) = validate_ingestion_batch(&items) {
            let _ = self
                .repo
                .finish_run(
                    run_id,
                    EksekusiStatus::Gagal,
                    json!({ "error": err.to_string(), "connector": connector.source_code() }),
                )
                .await;
            return Err(err);
        }

        let (unique, duplikat) = deduplicate_by_key(sumber_kode, items);
        match self.repo.store_bronze_batch(sumber_kode, &unique).await {
            Ok(diterima) => {
                let status = EksekusiStatus::Berhasil;
                self.repo
                    .finish_run(
                        run_id,
                        status,
                        json!({
                            "connector": connector.source_code(),
                            "diterima": diterima,
                            "duplikat": duplikat,
                        }),
                    )
                    .await?;
                let ev = AuditEvent::new("INGESTION_RUN", "eksekusi_sumber", "BERHASIL")
                    .with_entity_id(run_id.to_string());
                self.audit.append(&ev).await?;
                Ok(IngestionRunResult {
                    run_id,
                    sumber_kode: sumber_kode.to_string(),
                    diterima,
                    duplikat,
                    status,
                })
            }
            Err(err) => {
                let _ = self
                    .repo
                    .finish_run(
                        run_id,
                        EksekusiStatus::Gagal,
                        json!({ "error": err.to_string(), "connector": connector.source_code() }),
                    )
                    .await;
                Err(err)
            }
        }
    }
}
