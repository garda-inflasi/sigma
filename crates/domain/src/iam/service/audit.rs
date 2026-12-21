//! Concrete `AuditService` wrapping chain verification (`garda-audit-v1`).

use std::sync::Arc;

use kernel::KernelError;
use serde_json::Value;

use super::super::ports::AuditQueryRepo;

pub struct AuditService {
    repo: Arc<dyn AuditQueryRepo>,
}

impl std::fmt::Debug for AuditService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditService").finish()
    }
}

impl AuditService {
    pub fn new(repo: Arc<dyn AuditQueryRepo>) -> Self {
        Self { repo }
    }

    #[tracing::instrument(skip(self))]
    pub async fn verify_chain(&self) -> Result<Value, KernelError> {
        self.repo.verify_chain().await
    }
}
