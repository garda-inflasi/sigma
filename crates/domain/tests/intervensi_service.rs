//! Pure unit tests for `domain::intervensi::IntervensiService` (kanban SoD & LLM fallback).
#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use domain::intervensi::{
    BriefDraft, BriefFacts, BriefGenerator, IntervensiRepository, IntervensiService,
    KartuIntervensi, PolicyBriefRepository, ensure_approval_sod,
};
use kernel::KernelError;
use uuid::Uuid;

struct FakeCardRepo(Mutex<Option<KartuIntervensi>>);

#[async_trait]
impl IntervensiRepository for FakeCardRepo {
    async fn get_by_id(&self, _id: Uuid) -> Result<Option<KartuIntervensi>, KernelError> {
        Ok(self.0.lock().ok().and_then(|g| g.clone()))
    }
    async fn find_by_ews_alert(&self, _alert_id: Uuid) -> Result<Option<Uuid>, KernelError> {
        Ok(None)
    }
    async fn save(&self, card: &KartuIntervensi) -> Result<(), KernelError> {
        if let Ok(mut g) = self.0.lock() {
            *g = Some(card.clone());
        }
        Ok(())
    }
}

struct FakeBriefRepo(Mutex<Vec<BriefDraft>>);

#[async_trait]
impl PolicyBriefRepository for FakeBriefRepo {
    async fn save_draft(&self, _facts: &BriefFacts, draft: &BriefDraft) -> Result<Uuid, KernelError> {
        if let Ok(mut g) = self.0.lock() {
            g.push(draft.clone());
        }
        Ok(Uuid::new_v4())
    }
}

struct FailingLlm;

#[async_trait]
impl BriefGenerator for FailingLlm {
    async fn generate(&self, _facts: &BriefFacts) -> Result<BriefDraft, KernelError> {
        Err(KernelError::Internal("anthropic timeout".into()))
    }
}

#[tokio::test]
async fn enforces_kanban_sod_and_falls_back_to_template_when_llm_fails() {
    let cid = Uuid::new_v4();
    let repo = Arc::new(FakeCardRepo(Mutex::new(Some(KartuIntervensi {
        id: cid,
        siklus: "tekanan".into(),
        tahap_kode: "t-logistik".into(),
        wilayah_kode: "1171".into(),
        versi: 2,
        ews_alert_id: None,
        created_at: Utc::now(),
    }))));
    let brief_repo = Arc::new(FakeBriefRepo(Mutex::new(Vec::new())));
    let svc = IntervensiService::new(repo, brief_repo.clone(), Some(Arc::new(FailingLlm)));

    // Fiscal stage requires `intervensi.setujui_fiskal`
    assert!(matches!(
        svc.move_stage(cid, 2, "t-fiskal", &["intervensi.kelola".into()]).await,
        Err(KernelError::Forbidden(_))
    ));
    let moved = svc
        .move_stage(cid, 2, "t-fiskal", &["intervensi.setujui_fiskal".into()])
        .await
        .expect("allowed");
    assert_eq!(moved.versi, 3);
    assert_eq!(moved.tahap_kode, "t-fiskal");

    // Approval SoD
    let a = Uuid::new_v4();
    assert!(ensure_approval_sod(a, a).is_err());

    // Failing LLM falls back to deterministic template
    let (_bid, draft) = svc
        .generate_and_save_brief(&BriefFacts {
            periode: "2026-12".into(),
            wilayah: "Banda Aceh".into(),
            komoditas_utama: "Cabai Merah".into(),
            inflasi_mtm_pct: 0.9,
            jumlah_alert_kritis: 2,
        })
        .await
        .expect("fallback succeeds");
    assert_eq!(draft.sumber_narasi, "TEMPLAT");
    assert_eq!(brief_repo.0.lock().expect("ok").len(), 1);
}
