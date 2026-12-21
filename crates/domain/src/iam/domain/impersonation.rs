//! Impersonation guard contract (fail-closed `DenyImpersonationGuard` default).

use async_trait::async_trait;
use kernel::KernelError;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImpersonationDecision {
    Allow,
    Deny(String),
}

#[async_trait]
pub trait ImpersonationGuard: Send + Sync {
    async fn check(
        &self,
        actor_id: Uuid,
        target_id: Uuid,
        impersonation_id: Option<Uuid>,
    ) -> Result<ImpersonationDecision, KernelError>;
}

/// Fail-closed default guard denying impersonation whenever live verification is unavailable.
#[derive(Debug, Default, Clone, Copy)]
pub struct DenyImpersonationGuard;

#[async_trait]
impl ImpersonationGuard for DenyImpersonationGuard {
    async fn check(
        &self,
        _actor_id: Uuid,
        _target_id: Uuid,
        _impersonation_id: Option<Uuid>,
    ) -> Result<ImpersonationDecision, KernelError> {
        Ok(ImpersonationDecision::Deny(
            "impersonasi ditolak secara default (fail-closed)".into(),
        ))
    }
}
