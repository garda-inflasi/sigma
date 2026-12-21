//! Narrative of the policy brief from the Anthropic Messages API. The model gets named facts and answers with
//! placeholders only; `policy_brief::render` refuses any number of its own. Called outside database transactions.

use std::time::Duration;

use kernel::SecretString;
use policy_brief::{Konteks, Narasi};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Reruns a request that a safety classifier declines on a replacement model, within the same call.
const BETA_FALLBACK: &str = "server-side-fallback-2026-07-01";
const MODEL_DENGAN_FALLBACK: [&str; 5] =
    ["claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5", "claude-fable-5-1", "claude-fable-5-2"];
const VERSI_PROMPT: &str = "brief-v1";
const MAKS_TOKEN: u32 = 16_000;
/// Shorter than the route's own limit, so a slow answer still leaves time for the template.
const BATAS_WAKTU: Duration = Duration::from_secs(90);

const SISTEM: &str = "Kamu adalah analis kebijakan yang menulis draf policy brief pengendalian inflasi pangan untuk Pemerintah Daerah dan Tim Pengendalian Inflasi Daerah (TPID) di Aceh. Tulis dalam bahasa Indonesia baku, ringkas, dan netral.

Aturan ketat:
1. Semua angka, persentase, nilai rupiah, nama komoditas, nama wilayah, dan nama periode wajib ditulis memakai placeholder berbentuk {{ID}} yang diambil dari daftar fakta. Jangan menulis angka apa pun sendiri, baik berupa digit maupun hasil perhitunganmu, dan jangan menghitung, membulatkan, atau membandingkan angka.
2. Pakai hanya fakta yang diberikan. Jangan menambah fakta, penyebab, angka, atau sumber lain. Bila data untuk sebuah topik tidak ada dalam daftar fakta, katakan bahwa datanya belum tersedia, tanpa angka.
3. Jangan membahas dirimu atau proses penyusunan. Draf ini akan ditelaah manusia.
4. Keluarkan hanya JSON sesuai skema yang diminta.";

const PETUNJUK: &str = "Bagian yang diminta:
- ringkasan: dua sampai empat kalimat.
- temuan: tiga sampai enam butir, tiap butir satu atau dua kalimat.
- risiko: dua sampai lima butir.
- rekomendasi_pemda: tiga sampai lima butir tindakan konkret untuk Pemerintah Daerah.
- rekomendasi_tpid: dua sampai empat butir tindakan konkret untuk TPID.";

/// Narrative of the model, and what produced it.
#[derive(Debug, Clone)]
pub struct HasilLlm {
    pub narasi: Narasi,
    pub model: String,
    pub prompt_versi: &'static str,
    pub prompt_hash: String,
}

#[derive(Clone)]
pub struct ClaudeBriefAdapter {
    api_key: Option<SecretString>,
    pub model: String,
    pub base_url: String,
    http: reqwest::Client,
}

impl std::fmt::Debug for ClaudeBriefAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaudeBriefAdapter")
            .field("live_enabled", &self.api_key.is_some())
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl ClaudeBriefAdapter {
    /// `ANTHROPIC_API_KEY`, `LLM_MODEL` and `ANTHROPIC_BASE_URL`; without a key the brief comes from the template.
    pub fn from_env() -> Self {
        let isi = |nama: &str| std::env::var(nama).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Self::new(
            isi("ANTHROPIC_API_KEY").map(SecretString::new),
            isi("LLM_MODEL").unwrap_or_else(|| DEFAULT_MODEL.into()),
            isi("ANTHROPIC_BASE_URL").unwrap_or_else(|| DEFAULT_BASE_URL.into()),
        )
    }

    pub fn new(api_key: Option<SecretString>, model: String, base_url: String) -> Self {
        let http = reqwest::Client::builder().timeout(BATAS_WAKTU).build().expect("reqwest claude client");
        Self { api_key, model, base_url: base_url.trim_end_matches('/').into(), http }
    }

    pub fn is_live_enabled(&self) -> bool {
        self.api_key.is_some()
    }

    /// `None` when no key is configured. The error says why the call failed and never holds the key.
    pub async fn susun(&self, k: &Konteks) -> Option<Result<HasilLlm, String>> {
        let kunci = self.api_key.as_ref()?;
        Some(self.panggil(kunci, k).await)
    }

    async fn panggil(&self, kunci: &SecretString, k: &Konteks) -> Result<HasilLlm, String> {
        let pengguna = prompt(k);
        let daftar = json!({ "type": "array", "items": { "type": "string" } });
        let mut badan = json!({
            "model": self.model,
            "max_tokens": MAKS_TOKEN,
            "system": SISTEM,
            "messages": [{ "role": "user", "content": pengguna }],
            "output_config": {
                "effort": "low",
                "format": { "type": "json_schema", "schema": {
                    "type": "object",
                    "properties": {
                        "ringkasan": { "type": "string" }, "temuan": daftar, "risiko": daftar,
                        "rekomendasi_pemda": daftar, "rekomendasi_tpid": daftar,
                    },
                    "required": ["ringkasan", "temuan", "risiko", "rekomendasi_pemda", "rekomendasi_tpid"],
                    "additionalProperties": false,
                } },
            },
        });
        let mut req = self
            .http
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", kunci.expose())
            .header("anthropic-version", ANTHROPIC_VERSION);
        if MODEL_DENGAN_FALLBACK.contains(&self.model.as_str()) {
            badan["fallbacks"] = json!("default");
            req = req.header("anthropic-beta", BETA_FALLBACK);
        }
        let res = req.json(&badan).send().await.map_err(|e| format!("panggilan gagal: {}", e.without_url()))?;
        let status = res.status();
        let jawaban: Value = res.json().await.map_err(|e| format!("jawaban tidak terbaca: {}", e.without_url()))?;
        if !status.is_success() {
            let galat = &jawaban["error"];
            return Err(format!(
                "status {}: {}: {}",
                status.as_u16(),
                galat["type"].as_str().unwrap_or("galat tidak dikenal"),
                galat["message"].as_str().unwrap_or_default()
            ));
        }
        match jawaban["stop_reason"].as_str() {
            Some("refusal") => return Err("model menolak permintaan".into()),
            Some("max_tokens") => return Err("jawaban terpotong karena batas token".into()),
            _ => {}
        }
        let teks: String = jawaban["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        let hash = Sha256::digest(format!("{SISTEM}\n\n{pengguna}"));
        Ok(HasilLlm {
            narasi: serde_json::from_str(&teks).map_err(|e| format!("jawaban bukan narasi yang sah: {e}"))?,
            model: jawaban["model"].as_str().unwrap_or(&self.model).into(),
            prompt_versi: VERSI_PROMPT,
            prompt_hash: hash.iter().map(|b| format!("{b:02x}")).collect(),
        })
    }
}

fn prompt(k: &Konteks) -> String {
    let mut s = String::from(
        "Susun draf policy brief dari fakta berikut. Setiap baris fakta berbentuk: {{ID}} | label | nilai | sumber. \
         Sebut nilai hanya dengan menulis {{ID}}-nya; nilai di bawah ini hanya untuk membantumu memahami arah dan konteks.\n\nFAKTA:\n",
    );
    for f in &k.fakta {
        let sumber = if f.sumber.is_empty() { "-" } else { &f.sumber };
        s.push_str(&format!("{{{{{}}}}} | {} | {} | {sumber}\n", f.id, f.label, f.nilai));
    }
    s.push('\n');
    s.push_str(PETUNJUK);
    s
}

#[cfg(test)]
mod tests {
    use policy_brief::{DataPeriode, periode};

    use super::*;

    #[tokio::test]
    async fn the_key_is_never_shown_and_without_one_nothing_is_called() {
        let a = ClaudeBriefAdapter::new(Some(SecretString::new("sk-ant-RAHASIA")), DEFAULT_MODEL.into(), DEFAULT_BASE_URL.into());
        assert!(a.is_live_enabled() && !format!("{a:?}").contains("RAHASIA"));
        let k = Konteks::bangun(periode("2026-11").unwrap(), &DataPeriode::default());
        assert!(prompt(&k).contains("{{PERIODE}} | Periode brief | November 2026 | -\n"));
        let tanpa = ClaudeBriefAdapter::new(None, DEFAULT_MODEL.into(), "http://127.0.0.1:1".into());
        assert!(tanpa.susun(&k).await.is_none());
    }
}
