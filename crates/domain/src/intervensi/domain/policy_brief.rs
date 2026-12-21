//! Policy brief pure structures & deterministic fallback template generator.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BriefFacts {
    pub periode: String,
    pub wilayah: String,
    pub komoditas_utama: String,
    pub inflasi_mtm_pct: f64,
    pub jumlah_alert_kritis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefDraft {
    pub judul: String,
    pub isi_markdown: String,
    pub sumber_narasi: String,
}

pub fn generate_template_fallback(facts: &BriefFacts) -> BriefDraft {
    let judul = format!("Policy Brief Inflasi {} ({})", facts.wilayah, facts.periode);
    let isi_markdown = format!(
        "# Policy Brief Stabilisasi Inflasi — {}\n\n**Wilayah:** {}\n**Periode:** {}\n\n## Ringkasan Kondisi\n- Inflasi MTM tercatat **{:.2}%** dengan komoditas tekanan utama **{}**.\n- Jumlah sinyal EWS kritis aktif: **{}**.\n\n## Rekomendasi Prioritas\n1. Percepat validasi lapangan & pemantauan stok pada wilayah terdampak.\n2. Koordinasikan distribusi antar-daerah bila deviasi melampaui ambang siaga.\n",
        facts.wilayah,
        facts.wilayah,
        facts.periode,
        facts.inflasi_mtm_pct,
        facts.komoditas_utama,
        facts.jumlah_alert_kritis
    );
    BriefDraft {
        judul,
        isi_markdown,
        sumber_narasi: "TEMPLAT".into(),
    }
}
