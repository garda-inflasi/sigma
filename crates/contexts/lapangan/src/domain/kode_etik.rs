//! The code of ethics an officer agrees to before the first price.

use chrono::{DateTime, Utc};

/// Version in force, with the agreement of one officer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KodeEtik {
    pub versi: String,
    pub judul: String,
    /// One point per line, as `1. Judul: penjelasan`.
    pub isi: String,
    pub disetujui_pada: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poin {
    pub judul: Option<String>,
    pub isi: String,
}

/// Text after `12. `, if the line is numbered.
fn tanpa_nomor(baris: &str) -> Option<&str> {
    let (nomor, sisa) = baris.split_once('.')?;
    let is_nomor = !nomor.is_empty() && nomor.bytes().all(|b| b.is_ascii_digit());
    (is_nomor && sisa.starts_with(char::is_whitespace)).then(|| sisa.trim())
}

/// Every line that says something becomes a point. A line in another form keeps its full text, without a title.
pub fn pecah_poin(isi: &str) -> Vec<Poin> {
    let baris = isi.lines().map(str::trim).filter(|b| !b.is_empty());
    baris
        .map(|b| {
            let berjudul = tanpa_nomor(b)
                .and_then(|t| t.split_once(':'))
                .map(|(judul, isi)| (judul.trim(), isi.trim()))
                .filter(|(judul, isi)| !judul.is_empty() && !isi.is_empty());
            match berjudul {
                Some((judul, isi)) => Poin {
                    judul: Some(judul.into()),
                    isi: isi.into(),
                },
                None => Poin {
                    judul: None,
                    isi: b.into(),
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_lines_get_a_title_and_nothing_is_lost() {
        let isi = "Pembukaan: baca dulu.\n\n 1. Kejujuran: catat pukul 07:30.\r\n12. Tanpa penjelasan\n3. Kosong:\n1.5 kg";
        let poin = |judul: Option<&str>, isi: &str| Poin {
            judul: judul.map(Into::into),
            isi: isi.into(),
        };
        assert_eq!(
            pecah_poin(isi),
            [
                poin(None, "Pembukaan: baca dulu."),
                poin(Some("Kejujuran"), "catat pukul 07:30."),
                poin(None, "12. Tanpa penjelasan"),
                poin(None, "3. Kosong:"),
                poin(None, "1.5 kg"),
            ]
        );
        assert!(pecah_poin(" \n").is_empty());
    }
}
