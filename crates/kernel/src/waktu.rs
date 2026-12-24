//! Words that depend on today ("besok", "3 hari lagi"). They are never stored: rows keep dates, and the sentence is
//! made for the WIB day on which it is read.

use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use serde_json::{Value, json};

/// Events named in one sentence.
const MAKS_ACARA: usize = 2;
const AWAL_FASE: &str = "Wilayah ini dalam fase ";

/// The calendar day in Aceh (UTC+7, no daylight saving).
pub fn hari_wib(saat: DateTime<Utc>) -> NaiveDate {
    (saat + TimeDelta::hours(7)).date_naive()
}

/// `2026-11-09` -> `9 Nov 2026`.
pub fn tanggal_id(d: NaiveDate) -> String {
    const BULAN: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
    let bulan = BULAN.get(d.month0() as usize).copied().unwrap_or("");
    format!("{} {bulan} {}", d.day(), d.year())
}

/// An event as seen from `hari_ini`; `None` once it is over.
pub fn kalimat_acara(nama: &str, mulai: NaiveDate, selesai: NaiveDate, hari_ini: NaiveDate) -> Option<String> {
    if selesai < hari_ini {
        return None;
    }
    let tanggal = tanggal_id(mulai);
    Some(match (mulai - hari_ini).num_days() {
        ..=0 if selesai > hari_ini => format!("{nama} sedang berlangsung, sampai {}.", tanggal_id(selesai)),
        ..=0 => format!("{nama} hari ini."),
        1 => format!("{nama} besok ({tanggal})."),
        2 => format!("{nama} lusa ({tanggal})."),
        n => format!("{nama} {n} hari lagi ({tanggal})."),
    })
}

/// Events of a calendar card: `acara` with both dates or, in cycles written before it, `peristiwa` as
/// `Nama (dd-mm-yyyy)`, which only knows the first day.
fn acara(bukti: &Value) -> Vec<(String, NaiveDate, NaiveDate)> {
    if let Some(a) = bukti["acara"].as_array() {
        let tanggal = |v: &Value| v.as_str().and_then(|s| s.parse::<NaiveDate>().ok());
        return a
            .iter()
            .filter_map(|e| Some((e["nama"].as_str()?.to_string(), tanggal(&e["mulai"])?, tanggal(&e["selesai"])?)))
            .collect();
    }
    bukti["peristiwa"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let (nama, tanggal) = e.as_str()?.strip_suffix(')')?.rsplit_once(" (")?;
            let mulai = NaiveDate::parse_from_str(tanggal, "%d-%m-%Y").ok()?;
            Some((nama.to_string(), mulai, mulai))
        })
        .collect()
}

/// Summary and evidence of a `KALENDER` card for `hari_ini`. The card was written at the last observed price, which
/// can be days ago. `None` when it names no event: the stored text then holds on any day.
pub fn kartu_kalender(ringkasan: &str, bukti: &Value, hari_ini: NaiveDate) -> Option<(String, Value)> {
    let semua = acara(bukti);
    if semua.is_empty() {
        return None;
    }
    let berlaku: Vec<_> = semua.into_iter().filter(|(_, _, selesai)| *selesai >= hari_ini).collect();
    let mut kalimat: Vec<String> =
        berlaku.iter().take(MAKS_ACARA).filter_map(|(n, m, s)| kalimat_acara(n, *m, *s, hari_ini)).collect();
    if let Some(i) = ringkasan.find(AWAL_FASE) {
        kalimat.push(ringkasan[i..].to_string());
    }
    if kalimat.is_empty() {
        kalimat.push("Tidak ada peristiwa Kalender Aceh yang dekat.".into());
    }

    let mut baru = bukti.clone();
    if let Some(m) = baru.as_object_mut() {
        m.remove("acara");
        let per = m.remove("dihitung_per").and_then(|v| v.as_str()?.parse::<NaiveDate>().ok());
        for (kunci, v) in m.iter_mut() {
            let arah = match kunci.as_str() {
                k if k.starts_with("hari_ke_") => -1.0,
                "hari_sejak_bencana" => 1.0,
                _ => continue,
            };
            let geser = per.map(|p| (hari_ini - p).num_days() as f64 * arah);
            *v = match (v.as_f64(), geser) {
                (Some(n), Some(g)) if n + g >= 0.0 => json!(n + g),
                _ => Value::Null,
            };
        }
        let peristiwa: Vec<String> =
            berlaku.iter().map(|(n, mulai, _)| format!("{n} ({})", mulai.format("%d-%m-%Y"))).collect();
        m.insert("peristiwa".into(), json!(peristiwa));
    }
    Some((kalimat.join(" "), baru))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(b: u32, h: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, b, h).unwrap()
    }

    #[test]
    fn the_day_changes_at_midnight_in_aceh() {
        let saat = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        assert_eq!(hari_wib(saat("2026-12-23T16:59:59Z")), d(12, 23));
        assert_eq!(hari_wib(saat("2026-12-23T17:00:00Z")), d(12, 24));
    }

    #[test]
    fn a_sentence_follows_the_day_it_is_read() {
        let natal = |h| kalimat_acara("Natal", d(12, 25), d(12, 25), d(12, h));
        assert_eq!(natal(20).unwrap(), "Natal 5 hari lagi (25 Des 2026).");
        assert_eq!(natal(23).unwrap(), "Natal lusa (25 Des 2026).");
        assert_eq!(natal(24).unwrap(), "Natal besok (25 Des 2026).");
        assert_eq!(natal(25).unwrap(), "Natal hari ini.");
        assert_eq!(natal(26), None);
        let ramadan = |h| kalimat_acara("Ramadan", d(2, 18), d(3, 19), d(3, h));
        assert_eq!(ramadan(1).unwrap(), "Ramadan sedang berlangsung, sampai 19 Mar 2026.");
        assert_eq!(ramadan(19).unwrap(), "Ramadan hari ini.");
    }

    #[test]
    fn an_old_card_is_retold_for_today() {
        let bukti = json!({ "peristiwa": ["Cuti bersama Natal 2026 (24-12-2026)", "Kelahiran Yesus Kristus (25-12-2026)",
                                          "Peringatan tsunami Aceh (26-12-2026)"], "hari_ke_natal": 2.0 });
        let lama = "Cuti bersama Natal 2026 besok. Kelahiran Yesus Kristus 2 hari lagi. Wilayah ini dalam fase siaga bencana.";
        let (teks, b) = kartu_kalender(lama, &bukti, d(12, 24)).unwrap();
        assert_eq!(
            teks,
            "Cuti bersama Natal 2026 hari ini. Kelahiran Yesus Kristus besok (25 Des 2026). \
             Wilayah ini dalam fase siaga bencana."
        );
        assert!(b["hari_ke_natal"].is_null(), "tanpa tanggal hitung, angkanya tidak dapat dipercaya");
        let (teks, b) = kartu_kalender("x besok.", &bukti, d(12, 26)).unwrap();
        assert_eq!((teks.as_str(), b["peristiwa"].as_array().unwrap().len()), ("Peringatan tsunami Aceh hari ini.", 1));
        let (teks, _) = kartu_kalender("x besok.", &bukti, d(12, 28)).unwrap();
        assert_eq!(teks, "Tidak ada peristiwa Kalender Aceh yang dekat.");
    }

    #[test]
    fn counts_of_a_new_card_move_with_the_day() {
        let bukti = json!({
            "acara": [{ "nama": "Ramadan", "mulai": "2026-02-18", "selesai": "2026-03-19" }],
            "dihitung_per": "2026-02-17", "hari_ke_idulfitri": 31.0, "hari_ke_natal": 1.0, "hari_sejak_bencana": 4,
            "ramadan": false,
        });
        let (teks, b) = kartu_kalender("", &bukti, d(2, 20)).unwrap();
        assert_eq!(teks, "Ramadan sedang berlangsung, sampai 19 Mar 2026.");
        assert_eq!(
            b,
            json!({ "peristiwa": ["Ramadan (18-02-2026)"], "hari_ke_idulfitri": 28.0, "hari_ke_natal": null,
                    "hari_sejak_bencana": 7.0, "ramadan": false })
        );
        assert_eq!(kartu_kalender("Tetap.", &json!({ "peristiwa": [] }), d(2, 20)), None);
    }
}
