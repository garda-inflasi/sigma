//! Narrative from fixed sentences, used when no language model is configured or its answer is refused.

use crate::{Konteks, Narasi};

pub fn susun_templat(k: &Konteks) -> Narasi {
    let ada = |id: &str| k.cari(id).is_some();
    // Numbers of the items a group has, starting at 1.
    let urut = |kelompok: &'static str| (1..).take_while(move |n| ada(&format!("{kelompok}_{n}_KOMODITAS")));
    let naik = |kelompok: &str, n: i32| k.cari(&format!("{kelompok}_{n}_ARAH")).is_some_and(|f| f.nilai == "naik");
    let mut n = Narasi::default();

    let mut ringkasan = vec!["Policy brief {{PERIODE}} untuk {{WILAYAH}} disusun otomatis dari data yang tersedia di sistem.".to_string()];
    if ada("INFLASI_YOY") {
        let sasaran = if ada("STATUS_SASARAN") { ", {{STATUS_SASARAN}}" } else { "" };
        ringkasan.push(format!("Inflasi tahunan {{{{INFLASI_PERIODE}}}} tercatat {{{{INFLASI_YOY}}}} (bulanan {{{{INFLASI_MTM}}}}){sasaran}."));
        let kisaran = if ada("TARGET_BAWAH") { ", dengan sasaran inflasi {{TARGET_BAWAH}} sampai {{TARGET_ATAS}}" } else { "" };
        n.temuan.push(format!("Inflasi tahunan {{{{INFLASI_PERIODE}}}} sebesar {{{{INFLASI_YOY}}}} dan inflasi sejak awal tahun {{{{INFLASI_YTD}}}}{kisaran}."));
    } else {
        ringkasan.push("Data inflasi resmi belum tersedia untuk periode ini.".into());
    }
    if ada("HARGA_1_KOMODITAS") {
        ringkasan.push("Perubahan harga terbesar bulan ini terjadi pada {{HARGA_1_KOMODITAS}} ({{HARGA_1_PERUBAHAN}} dibanding bulan sebelumnya).".into());
    }
    if ada("EWS_TOTAL") {
        ringkasan.push("Sistem peringatan dini mencatat {{EWS_TOTAL}} peringatan pada periode ini.".into());
    }
    if ada("CATATAN_DATA") {
        ringkasan.push("Catatan: {{CATATAN_DATA}}.".into());
    }
    n.ringkasan = ringkasan.join(" ");

    n.temuan.extend(urut("ANDIL").map(|i| format!("{{{{ANDIL_{i}_KOMODITAS}}}} memberi andil {{{{ANDIL_{i}_NILAI}}}} terhadap inflasi.")));
    n.temuan.extend(urut("HARGA").map(|i| {
        format!("Harga rata-rata {{{{HARGA_{i}_KOMODITAS}}}} {{{{HARGA_{i}_ARAH}}}} ({{{{HARGA_{i}_PERUBAHAN}}}}) dibanding bulan sebelumnya, menjadi {{{{HARGA_{i}_RATA}}}}.")
    }));
    if ada("EWS_TOTAL") {
        n.temuan.push("Dari {{EWS_TOTAL}} peringatan dini pada periode ini, {{EWS_KRITIS}} berstatus kritis, {{EWS_SIAGA}} siaga, dan {{EWS_WASPADA}} waspada.".into());
    }
    if n.temuan.is_empty() {
        n.temuan.push("Data pada periode ini belum cukup untuk menyusun temuan; lengkapi data inflasi dan harga terlebih dahulu.".into());
    }

    if k.cari("STATUS_SASARAN").is_some_and(|f| !f.nilai.contains("dalam koridor")) {
        n.risiko.push("Inflasi tahunan {{STATUS_SASARAN}}, sehingga tekanan harga pangan perlu dikendalikan.".into());
    }
    n.risiko.extend(urut("PROYEKSI").map(|i| {
        format!("Harga {{{{PROYEKSI_{i}_KOMODITAS}}}} diproyeksikan {{{{PROYEKSI_{i}_ARAH}}}} ({{{{PROYEKSI_{i}_PERUBAHAN}}}}) dalam {{{{PROYEKSI_HORIZON}}}}, menurut {{{{PROYEKSI_{i}_MODEL}}}}.")
    }));
    n.risiko.extend(urut("EWS").map(|i| {
        format!("Peringatan tingkat {{{{EWS_{i}_LEVEL}}}} untuk {{{{EWS_{i}_KOMODITAS}}}} di {{{{EWS_{i}_WILAYAH}}}}.")
    }));
    if n.risiko.is_empty() {
        n.risiko.push("Belum ada proyeksi perubahan harga atau peringatan dini yang tercatat, sehingga risiko belum dapat dinilai.".into());
    }

    for i in urut("PROYEKSI").filter(|i| naik("PROYEKSI", *i)) {
        n.rekomendasi_pemda.push(format!("Siapkan operasi pasar dan pasokan alternatif untuk {{{{PROYEKSI_{i}_KOMODITAS}}}}."));
        n.rekomendasi_tpid.push(format!("Bahas langkah pengendalian harga {{{{PROYEKSI_{i}_KOMODITAS}}}} dalam rapat koordinasi TPID."));
    }
    for i in urut("HARGA").filter(|i| naik("HARGA", *i)) {
        n.rekomendasi_pemda.push(format!("Perkuat pemantauan harga {{{{HARGA_{i}_KOMODITAS}}}} di pasar sentinel."));
    }
    n.rekomendasi_pemda.push("Tinjau draf ini bersama data resmi terbaru sebelum menetapkan kebijakan.".into());
    n.rekomendasi_tpid.push("Verifikasi angka pada lampiran dengan rilis resmi BPS dan Bank Indonesia sebelum draf diajukan.".into());
    n
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::{Alert, Andil, DataPeriode, HargaBulanan, Inflasi, JumlahAlert, PENYUSUN_TEMPLAT, Proyeksi, Sasaran, render};

    fn periode() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
    }

    #[test]
    fn without_data_the_brief_says_so_and_names_no_number() {
        let k = Konteks::bangun(periode(), &DataPeriode::default());
        let konten = render(&susun_templat(&k), &k, PENYUSUN_TEMPLAT, None).unwrap();
        assert!(konten.ringkasan().contains("Data inflasi resmi belum tersedia"));
        assert!(!konten.ringkasan().replace("2026", "").contains(char::is_numeric), "{}", konten.ringkasan());
        assert!(konten.lampiran.is_empty());
    }

    #[test]
    fn a_full_month_passes_the_checks_and_cites_its_sources() {
        let k = Konteks::bangun(periode(), &DataPeriode {
            inflasi: Some(Inflasi { periode: periode(), mtm: 0.41, yoy: 4.1, ytd: 2.13, sumber: "BPS".into() }),
            sasaran: Some(Sasaran { bawah: 1.5, atas: 3.5 }),
            andil: vec![Andil { komoditas: "Beras".into(), andil: 0.18, sumber: "BPS".into() }],
            harga: vec![HargaBulanan { komoditas: "Cabai".into(), rata_ini: 60_000.0, rata_lalu: 50_000.0, sumber: "entri_harga".into() }],
            jumlah_alert: JumlahAlert { kritis: 1, siaga: 2, waspada: 0 },
            alert: vec![Alert { komoditas: None, wilayah: "Sabang".into(), tingkat: "KRITIS".into() }],
            proyeksi: vec![Proyeksi { komoditas: "Cabai".into(), horizon_hari: 14, perubahan_pct: 3.2, model: "Ridge".into(), sumber: "SIKLUS_ML".into() }],
        });
        let konten = render(&susun_templat(&k), &k, PENYUSUN_TEMPLAT, None).unwrap();
        let semua = konten.bagian.iter().flat_map(|b| b.butir.clone()).collect::<Vec<_>>().join("\n");
        for bagian in [
            "Inflasi tahunan November 2026 tercatat 4,1% (bulanan 0,41%), berada di atas batas atas sasaran inflasi.",
            "Harga rata-rata Cabai naik (+20%) dibanding bulan sebelumnya, menjadi Rp60.000.",
            "Peringatan tingkat kritis untuk komoditas umum di Sabang.",
            "Harga Cabai diproyeksikan naik (+3,2%) dalam 14 hari, menurut model Ridge.",
            "Siapkan operasi pasar dan pasokan alternatif untuk Cabai.",
        ] {
            assert!(semua.contains(bagian), "{bagian}\n---\n{semua}");
        }
        assert!(konten.lampiran.iter().any(|f| f.id == "ANDIL_1_NILAI" && f.sumber == "andil_inflasi (BPS)"));
    }
}
