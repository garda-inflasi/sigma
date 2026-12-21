//! Active output ports for `intervensi` & `policy_brief` (#14, #15).

use async_trait::async_trait;
use kernel::KernelError;
use uuid::Uuid;

use super::domain::{BriefDraft, BriefFacts, KartuIntervensi};

#[async_trait]
pub trait IntervensiRepository: Send + Sync {
    async fn get_by_id(&self, id: Uuid) -> Result<Option<KartuIntervensi>, KernelError>;
    async fn find_by_ews_alert(&self, alert_id: Uuid) -> Result<Option<Uuid>, KernelError>;
    async fn save(&self, card: &KartuIntervensi) -> Result<(), KernelError>;
}

#[async_trait]
pub trait PolicyBriefRepository: Send + Sync {
    async fn save_draft(&self, facts: &BriefFacts, draft: &BriefDraft) -> Result<Uuid, KernelError>;
}

/// Outbound LLM generator port — ALWAYS invoked outside open DB transactions.
#[async_trait]
pub trait BriefGenerator: Send + Sync {
    async fn generate(&self, facts: &BriefFacts) -> Result<BriefDraft, KernelError>;
}
