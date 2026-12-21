//! Concrete `IntervensiService` orchestrating kanban SoD, EWS idempotency,
//! and LLM brief generation strictly outside DB transactions.

use std::sync::Arc;

use kernel::KernelError;
use uuid::Uuid;

use super::domain::{BriefDraft, BriefFacts, KartuIntervensi, generate_template_fallback};
use super::ports::{BriefGenerator, IntervensiRepository, PolicyBriefRepository};

pub struct IntervensiService {
    repo: Arc<dyn IntervensiRepository>,
    brief_repo: Arc<dyn PolicyBriefRepository>,
    llm: Option<Arc<dyn BriefGenerator>>,
}

impl std::fmt::Debug for IntervensiService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntervensiService")
            .field("llm_configured", &self.llm.is_some())
            .finish()
    }
}

impl IntervensiService {
    pub fn new(
        repo: Arc<dyn IntervensiRepository>,
        brief_repo: Arc<dyn PolicyBriefRepository>,
        llm: Option<Arc<dyn BriefGenerator>>,
    ) -> Self {
        Self {
            repo,
            brief_repo,
            llm,
        }
    }

    #[tracing::instrument(skip(self, caller_perms))]
    pub async fn move_stage(
        &self,
        card_id: Uuid,
        expected_version: i32,
        target_kode: &str,
        caller_perms: &[String],
    ) -> Result<KartuIntervensi, KernelError> {
        let mut card = self
            .repo
            .get_by_id(card_id)
            .await?
            .ok_or_else(|| KernelError::NotFound("kartu intervensi tidak ditemukan".into()))?;
        let _def = card.ensure_can_move(expected_version, target_kode, caller_perms)?;
        card.tahap_kode = target_kode.to_string();
        card.versi += 1;
        self.repo.save(&card).await?;
        Ok(card)
    }

    /// Generate brief narrative strictly OUTSIDE any DB transaction (falls back to deterministic
    /// template when LLM is absent or returns an error), then persists the draft.
    #[tracing::instrument(skip(self))]
    pub async fn generate_and_save_brief(
        &self,
        facts: &BriefFacts,
    ) -> Result<(Uuid, BriefDraft), KernelError> {
        let draft = match &self.llm {
            Some(generator) => match generator.generate(facts).await {
                Ok(d) => d,
                Err(err) => {
                    tracing::warn!(error = %err, "LLM policy brief gagal; fallback ke template deterministik");
                    generate_template_fallback(facts)
                }
            },
            None => generate_template_fallback(facts),
        };
        let id = self.brief_repo.save_draft(facts, &draft).await?;
        Ok((id, draft))
    }
}
