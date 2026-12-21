//! Pure policy-brief bounded context: deterministic template fallback generator
//! (used automatically when `ANTHROPIC_API_KEY` is absent or Claude API fails)
//! and permission guards (`brief.susun` vs `brief.setujui`).

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusBrief {
    Draf,
    Disetujui,
    Diterbitkan,
    Diarsipkan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BriefFacts {
    pub periode: String,
    pub wilayah: String,
    pub komoditas_utama: String,
    pub inflasi_mtm_pct: f64,
    pub jumlah_alert_kritis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyBrief {
    pub id: Uuid,
    pub judul: String,
    pub isi_markdown: String,
    pub sumber_generator: String,
    pub status: StatusBrief,
    pub created_at: DateTime<Utc>,
}

/// Deterministic template fallback ensuring policy-brief generation never fails hard
/// when Claude API is disabled or unreachable.
pub fn generate_template_fallback(facts: &BriefFacts, now: DateTime<Utc>) -> PolicyBrief {
    let md = format!(
        "# Policy Brief Stabilisasi Inflasi — {}\n\n\
         **Wilayah:** {}\n\
         **Periode:** {}\n\n\
         ## Ringkasan Kondisi\n\
         - Inflasi MTM tercatat **{:.2}%** dengan komoditas tekanan utama **{}**.\n\
         - Jumlah sinyal EWS kritis aktif: **{}**.\n\n\
         ## Rekomendasi Prioritas\n\
         1. Percepat validasi lapangan & pemantauan stok pada wilayah terdampak.\n\
         2. Koordinasikan distribusi antar-daerah bila deviasi melampaui ambang siaga.\n\n\
         *Catatan: Dibuat otomatis oleh generator template deterministik (fallback non-LLM).*",
        facts.wilayah,
        facts.wilayah,
        facts.periode,
        facts.inflasi_mtm_pct,
        facts.komoditas_utama,
        facts.jumlah_alert_kritis
    );
    PolicyBrief {
        id: Uuid::new_v4(),
        judul: format!("Policy Brief Inflasi {} ({})", facts.wilayah, facts.periode),
        isi_markdown: md,
        sumber_generator: "template_fallback".into(),
        status: StatusBrief::Draf,
        created_at: now,
    }
}

pub trait BriefGenerator: Send + Sync {
    /// MUST be called OUTSIDE any database transaction.
    fn generate(&self, facts: &BriefFacts, deadline_ms: u64) -> Result<PolicyBrief, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_fallback_produces_structured_markdown_draft() {
        let brief = generate_template_fallback(
            &BriefFacts {
                periode: "2026-12".into(),
                wilayah: "Provinsi Aceh".into(),
                komoditas_utama: "Cabai Merah".into(),
                inflasi_mtm_pct: 0.42,
                jumlah_alert_kritis: 2,
            },
            Utc::now(),
        );
        assert_eq!(brief.sumber_generator, "template_fallback");
        assert_eq!(brief.status, StatusBrief::Draf);
        assert!(brief.isi_markdown.contains("Cabai Merah"));
        assert!(brief.isi_markdown.contains("0.42%"));
    }
}
