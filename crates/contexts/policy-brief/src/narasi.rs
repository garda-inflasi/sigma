//! A narrative with placeholders, and its check and replacement by the facts.

use serde::{Deserialize, Serialize};

use crate::{Fakta, Konteks, PENYUSUN_LLM};

const MAKS_BUTIR: usize = 8;
const MAKS_PANJANG_BUTIR: usize = 700;
const MAKS_PANJANG_RINGKASAN: usize = 1_500;
const KATA_PER_HALAMAN: usize = 300;

/// Text with `{{ID}}` in place of every number, name of a commodity or region, and period.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Narasi {
    pub ringkasan: String,
    pub temuan: Vec<String>,
    pub risiko: Vec<String>,
    pub rekomendasi_pemda: Vec<String>,
    pub rekomendasi_tpid: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bagian {
    pub kode: &'static str,
    pub judul: &'static str,
    pub butir: Vec<String>,
}

/// Finished brief: the sections with their numbers, and the facts they used with their sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Konten {
    pub label: &'static str,
    pub penyusun: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catatan: Option<String>,
    pub bagian: Vec<Bagian>,
    pub lampiran: Vec<Fakta>,
}

impl Konten {
    fn butir(&self, kode: &str) -> &[String] {
        self.bagian.iter().find(|b| b.kode == kode).map_or(&[], |b| &b.butir)
    }

    pub fn ringkasan(&self) -> String {
        self.butir("ringkasan").join(" ")
    }

    pub fn rekomendasi(&self) -> Vec<&String> {
        self.butir("rekomendasi_pemda").iter().chain(self.butir("rekomendasi_tpid")).collect()
    }

    /// Length in printed pages.
    pub fn halaman(&self) -> i32 {
        let kata: usize = self.bagian.iter().flat_map(|b| &b.butir).map(|b| b.split_whitespace().count()).sum();
        kata.div_ceil(KATA_PER_HALAMAN).max(1) as i32
    }
}

/// Label that says who wrote the draft: `LLM`, `DEMO`, or else the template.
pub fn label_penyusun(penyusun: &str) -> &'static str {
    match penyusun {
        PENYUSUN_LLM => "Draf AI — wajib ditelaah manusia",
        "DEMO" => "Data demo — bukan brief resmi",
        _ => "Draf otomatis dari templat — wajib ditelaah manusia",
    }
}

/// Fills in the facts, or says which rule the narrative breaks.
pub fn render(n: &Narasi, k: &Konteks, penyusun: &str, catatan: Option<String>) -> Result<Konten, String> {
    let ringkasan = std::slice::from_ref(&n.ringkasan);
    let mut lampiran: Vec<Fakta> = Vec::new();
    let mut bagian = Vec::with_capacity(5);
    for (kode, judul, teks, maks) in [
        ("ringkasan", "Ringkasan", ringkasan, MAKS_PANJANG_RINGKASAN),
        ("temuan", "Temuan utama", &n.temuan, MAKS_PANJANG_BUTIR),
        ("risiko", "Risiko", &n.risiko, MAKS_PANJANG_BUTIR),
        ("rekomendasi_pemda", "Rekomendasi untuk Pemerintah Daerah", &n.rekomendasi_pemda, MAKS_PANJANG_BUTIR),
        ("rekomendasi_tpid", "Rekomendasi untuk TPID", &n.rekomendasi_tpid, MAKS_PANJANG_BUTIR),
    ] {
        if teks.is_empty() || teks.len() > MAKS_BUTIR {
            return Err(format!("bagian {kode} harus berisi 1 sampai {MAKS_BUTIR} butir"));
        }
        let mut butir = Vec::with_capacity(teks.len());
        for t in teks {
            let isi = isi_teks(t.trim(), k, &mut lampiran).map_err(|e| format!("{kode}: {e}"))?;
            if isi.is_empty() || isi.chars().count() > maks {
                return Err(format!("{kode}: butir harus berisi 1 sampai {maks} karakter"));
            }
            butir.push(isi);
        }
        bagian.push(Bagian { kode, judul, butir });
    }
    Ok(Konten { label: label_penyusun(penyusun), penyusun: penyusun.into(), catatan, bagian, lampiran })
}

fn isi_teks(teks: &str, k: &Konteks, lampiran: &mut Vec<Fakta>) -> Result<String, String> {
    let mut out = String::with_capacity(teks.len());
    let mut sisa = teks;
    while let Some((polos, lanjut)) = sisa.split_once("{{") {
        let (id, sesudah) = lanjut.split_once("}}").ok_or("placeholder tidak ditutup")?;
        let fakta = k.cari(id.trim()).ok_or_else(|| format!("placeholder {{{{{id}}}}} tidak ada di daftar fakta"))?;
        out.push_str(periksa_polos(polos)?);
        out.push_str(&fakta.nilai);
        if !fakta.sumber.is_empty() && !lampiran.contains(fakta) {
            lampiran.push(fakta.clone());
        }
        sisa = sesudah;
    }
    out.push_str(periksa_polos(sisa)?);
    Ok(out)
}

fn periksa_polos(s: &str) -> Result<&str, String> {
    if s.chars().any(char::is_numeric) {
        return Err(format!("angka ditulis di luar placeholder ({:?})", s.chars().take(60).collect::<String>()));
    }
    if s.contains("}}") {
        return Err("placeholder rusak".into());
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn konteks() -> Konteks {
        let f = |id: &str, nilai: &str, sumber: &str| Fakta { id: id.into(), label: id.into(), nilai: nilai.into(), sumber: sumber.into() };
        Konteks { periode: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(), fakta: vec![f("PERIODE", "November 2026", ""), f("X", "9,5%", "uji")] }
    }

    fn narasi(temuan: &str) -> Narasi {
        let b = || vec!["Pantau pasar.".to_string()];
        Narasi { ringkasan: "Brief {{PERIODE}}.".into(), temuan: vec![temuan.into()], risiko: b(), rekomendasi_pemda: b(), rekomendasi_tpid: b() }
    }

    #[test]
    fn facts_replace_placeholders_and_are_cited_once() {
        let k = render(&narasi("Naik {{X}}, ya {{ X }}."), &konteks(), "TEMPLAT", None).unwrap();
        assert_eq!((k.ringkasan().as_str(), k.bagian[1].butir[0].as_str()), ("Brief November 2026.", "Naik 9,5%, ya 9,5%."));
        assert_eq!(k.lampiran.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["X"]);
        assert_eq!((k.rekomendasi().len(), k.halaman()), (2, 1));
    }

    #[test]
    fn numbers_and_placeholders_of_its_own_are_refused() {
        for t in ["Harga naik 12 persen.", "Naik {{TIDAK_ADA}}.", "Naik {{X.", "Naik X}}.", ""] {
            assert!(render(&narasi(t), &konteks(), "LLM", None).is_err(), "{t}");
        }
        let kosong = Narasi { temuan: vec![], ..narasi("x") };
        assert!(render(&kosong, &konteks(), "LLM", None).is_err());
    }
}
