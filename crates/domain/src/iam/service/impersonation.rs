//! Concrete `ImpersonationService` delegating strictly to a fail-closed `ImpersonationGuard`.

use std::sync::Arc;

use kernel::KernelError;
use uuid::Uuid;

use super::super::domain::impersonation::{ImpersonationDecision, ImpersonationGuard};

pub struct ImpersonationService {
    guard: Arc<dyn ImpersonationGuard>,
}

impl std::fmt::Debug for ImpersonationService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImpersonationService").finish()
    }
}

impl ImpersonationService {
    pub fn new(guard: Arc<dyn ImpersonationGuard>) -> Self {
        Self { guard }
    }

    #[tracing::instrument(skip(self))]
    pub async fn authorize(
        &self,
        actor_id: Uuid,
        target_id: Uuid,
        impersonation_id: Option<Uuid>,
    ) -> Result<(), KernelError> {
        match self.guard.check(actor_id, target_id, impersonation_id).await? {
            ImpersonationDecision::Allow => Ok(()),
            ImpersonationDecision::Deny(reason) => Err(KernelError::Forbidden(reason)),
        }
    }
}
