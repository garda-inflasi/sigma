//! Active output ports for `ews` (#10).

use async_trait::async_trait;
use kernel::KernelError;

use super::domain::{AlertEws, AturanEws, EwsAlertTriggered};

#[async_trait]
pub trait EwsRepository: Send + Sync {
    async fn load_active_rules(&self) -> Result<Vec<AturanEws>, KernelError>;
    async fn record_alert(&self, alert: &AlertEws) -> Result<(), KernelError>;
}

#[async_trait]
pub trait AlertStreamBus: Send + Sync {
    async fn publish(&self, event: &EwsAlertTriggered) -> Result<(), KernelError>;
}

#[async_trait]
pub trait WebPushSender: Send + Sync {
    /// Returns `Ok(true)` if delivered, `Ok(false)` when subscription expired (`404`/`410 Gone`).
    async fn send_push(&self, endpoint: &str, payload: &[u8]) -> Result<bool, KernelError>;
}
