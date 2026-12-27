//! Peta `x-kode-galat` ke tindakan.

use std::collections::BTreeSet;
use std::fmt::Write;

use serde_json::Value;

use crate::Hasil;

fn varian(layar: &str) -> String {
    let besar = |kata: &str| {
        let (awal, sisa) = kata.split_at(kata.len().min(1));
        awal.to_ascii_uppercase() + sisa
    };
    layar.split('-').map(besar).collect()
}

pub fn hasilkan(kontrak: &Value) -> Hasil<String> {
    let daftar = kontrak["components"]["x-kode-galat"]
        .as_array()
        .ok_or("x-kode-galat tidak ada")?;
    let mut layar = BTreeSet::new();
    let mut baris = String::new();
    let mut kode_ada = BTreeSet::new();
    for butir in daftar {
        let teks = |k: &str| {
            butir[k]
                .as_str()
                .ok_or_else(|| format!("{k} tidak ada di {butir}"))
        };
        let kode = teks("code")?;
        if !kode_ada.insert(kode) {
            return Err(format!("{kode} tercatat dua kali"));
        }
        let aksi = match teks("aksi")? {
            "TAMPILKAN" => "Aksi::Tampilkan".to_owned(),
            "ULANGI" => "Aksi::Ulangi".to_owned(),
            "REFRESH" => "Aksi::Refresh".to_owned(),
            "BUKA_LAYAR" => {
                let tujuan = teks("layar")?;
                layar.insert(tujuan);
                format!("Aksi::BukaLayar(Layar::{})", varian(tujuan))
            }
            lain => return Err(format!("aksi {lain} di {kode} belum dikenal SDK")),
        };
        let _ = writeln!(baris, "    ({kode:?}, {aksi}, {:?}),", teks("teks")?);
    }
    let mut hasil = String::from(
        "use crate::domain::galat::Aksi;\n\n/// Layar yang diminta kontrak saat sebuah galat terjadi.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq)]\npub enum Layar {\n",
    );
    for l in &layar {
        let _ = writeln!(hasil, "    {},", varian(l));
    }
    hasil.push_str("}\n\nimpl Layar {\n    pub fn nama(self) -> &'static str {\n        match self {\n");
    for l in &layar {
        let _ = writeln!(hasil, "            Self::{} => {l:?},", varian(l));
    }
    hasil.push_str("        }\n    }\n}\n\n/// Kode, tindakan, dan teks yang ditampilkan.\n");
    let _ = writeln!(
        hasil,
        "pub(crate) const KODE_GALAT: &[(&str, Aksi, &str)] = &[\n{baris}];"
    );
    Ok(hasil)
}
