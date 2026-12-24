//! Rule engine: turns one measurement into an alert, or into nothing when no threshold is reached.
//!
//! Reading the measurements and storing the alerts belong to the database adapter.

use chrono::NaiveDate;
use kernel::waktu::tanggal_id;
use serde_json::{Value, json};

/// Shown as the author of alerts written by the engine.
pub const SUMBER_MESIN: &str = "Rule engine EWS";

/// Kinds of alert the engine can measure. `OVER_SUPPLY` exists in the database but has no measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Jenis {
    LonjakanHarga,
    KelangkaanStok,
    AnomaliCuaca,
    AnomaliData,
    DeviasiPrediksi,
    GangguanLogistik,
}

impl Jenis {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "LONJAKAN_HARGA" => Self::LonjakanHarga,
            "KELANGKAAN_STOK" => Self::KelangkaanStok,
            "ANOMALI_CUACA" => Self::AnomaliCuaca,
            "ANOMALI_DATA" => Self::AnomaliData,
            "DEVIASI_PREDIKSI" => Self::DeviasiPrediksi,
            "GANGGUAN_LOGISTIK" => Self::GangguanLogistik,
            _ => return None,
        })
    }

    pub fn kode(self) -> &'static str {
        match self {
            Self::LonjakanHarga => "LONJAKAN_HARGA",
            Self::KelangkaanStok => "KELANGKAAN_STOK",
            Self::AnomaliCuaca => "ANOMALI_CUACA",
            Self::AnomaliData => "ANOMALI_DATA",
            Self::DeviasiPrediksi => "DEVIASI_PREDIKSI",
            Self::GangguanLogistik => "GANGGUAN_LOGISTIK",
        }
    }

    pub fn satuan(self) -> &'static str {
        match self {
            Self::AnomaliCuaca => "mm",
            Self::GangguanLogistik => "poin",
            _ => "%",
        }
    }

    /// Size compared with the thresholds: a stock drop is negative, and a forecast can miss in both directions.
    fn besaran(self, nilai: f64) -> f64 {
        match self {
            Self::KelangkaanStok => -nilai,
            Self::DeviasiPrediksi => nilai.abs(),
            _ => nilai,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tingkat {
    Waspada,
    Siaga,
    Kritis,
}

impl Tingkat {
    pub fn kode(self) -> &'static str {
        match self {
            Self::Waspada => "WASPADA",
            Self::Siaga => "SIAGA",
            Self::Kritis => "KRITIS",
        }
    }

    /// `None` for `INFO`, which ranks below every engine level.
    pub fn parse(raw: &str) -> Option<Self> {
        [Self::Waspada, Self::Siaga, Self::Kritis].into_iter().find(|t| t.kode() == raw)
    }

    /// After an alert is closed the same condition stays silent for the cooldown, except when it is critical.
    pub fn bisa_diredam(self) -> bool {
        self != Self::Kritis
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ambang {
    pub waspada: f64,
    pub siaga: f64,
    pub kritis: f64,
}

impl Ambang {
    /// Reached level together with its threshold.
    fn tingkat(&self, besaran: f64) -> Option<(Tingkat, f64)> {
        [(Tingkat::Kritis, self.kritis), (Tingkat::Siaga, self.siaga), (Tingkat::Waspada, self.waspada)]
            .into_iter()
            .find(|(_, batas)| besaran >= *batas)
    }

    /// Reason why these thresholds cannot be used.
    pub fn galat(&self) -> Option<&'static str> {
        let semua = [self.waspada, self.siaga, self.kritis];
        if semua.iter().any(|v| !v.is_finite() || *v > 1_000_000.0) || self.waspada <= 0.0 {
            return Some("ambang harus berupa angka positif");
        }
        if !(self.waspada < self.siaga && self.siaga < self.kritis) {
            return Some("ambang wajib memenuhi waspada < siaga < kritis");
        }
        None
    }
}

/// One measured condition of a regency, optionally for one commodity.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pengukuran {
    pub komoditas_kode: Option<String>,
    pub komoditas_nama: Option<String>,
    pub satuan_komoditas: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub kabupaten_nama: Option<String>,
    pub nilai: f64,
    /// Latest value in its own unit: Rupiah, tons, or a count.
    pub terbaru: f64,
    /// `ews_alert.sumber_data`.
    pub sumber_data: String,
    /// Details kept with the alert; some also appear in its message.
    pub rincian: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlertBaru {
    pub jenis: Jenis,
    pub tingkat: Tingkat,
    pub judul: String,
    pub pesan: String,
    pub komoditas_kode: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub nilai: f64,
    pub nilai_ambang: f64,
    pub satuan_nilai: &'static str,
    pub skor_dampak: i32,
    pub sumber_data: String,
    pub dedup_key: String,
    pub meta: Value,
}

/// Identity of a condition: at most one open alert exists per key.
pub fn dedup_key(jenis: Jenis, p: &Pengukuran) -> String {
    let kode = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    format!("{}|{}|{}", jenis.kode(), kode(&p.komoditas_kode), kode(&p.kabupaten_kode))
}

pub fn susun(jenis: Jenis, ambang: &Ambang, jendela_hari: i32, p: &Pengukuran) -> Option<AlertBaru> {
    let besaran = jenis.besaran(p.nilai);
    if !besaran.is_finite() {
        return None;
    }
    let (tingkat, nilai_ambang) = ambang.tingkat(besaran)?;
    let wilayah = p.kabupaten_nama.as_deref().map_or_else(|| "Provinsi Aceh".into(), judul_kapital);
    let nama = p.komoditas_nama.as_deref().unwrap_or("komoditas").to_lowercase();
    let teks = |kunci: &str| p.rincian[kunci].as_str().unwrap_or_default().to_string();
    let (judul, pesan) = match jenis {
        Jenis::LonjakanHarga => {
            let satuan = p.satuan_komoditas.as_deref().unwrap_or("kg");
            let mut pesan = format!(
                "Harga konsumen naik {}% di atas rata-rata {jendela_hari} hari di {wilayah}. Harga rata-rata terbaru Rp{}/{satuan}.",
                angka(besaran, 1),
                angka(p.terbaru, 0),
            );
            if p.rincian["asal"] == "RESMI" {
                pesan += &format!(" Dihitung dari harga resmi {} tanggal {}.", teks("sumber"), teks("tanggal"));
            }
            // Context only: a rise before meugang is reported at the same level as any other.
            if let Some(kalender) = p.rincian["kalender"].as_str() {
                pesan += &format!(" Konteks: {kalender}.");
            }
            (format!("Lonjakan harga {nama}"), pesan)
        }
        Jenis::KelangkaanStok => (
            format!("Stok {nama} menipis"),
            format!(
                "Stok layak simpan turun {}% dalam {jendela_hari} hari di {wilayah}; tersisa {} ton.",
                angka(besaran, 1),
                angka(p.terbaru, 1),
            ),
        ),
        Jenis::AnomaliCuaca => {
            let mut pesan =
                format!("Curah hujan kumulatif {} mm dalam {jendela_hari} hari di {wilayah}.", angka(besaran, 0));
            // Thresholds differ per commodity, so one region can raise several alerts: the title tells them apart.
            if p.komoditas_nama.is_some() {
                pesan += &format!(" Risiko gangguan pasokan {nama} meningkat.");
                (format!("Curah hujan tinggi, pasokan {nama} berisiko"), pesan)
            } else {
                (format!("Curah hujan tinggi di {wilayah}"), pesan)
            }
        }
        Jenis::AnomaliData => (
            format!("Entri harga janggal di {wilayah}"),
            format!(
                "{}% dari {} entri harga dalam {jendela_hari} hari di {wilayah} mencurigakan atau ditolak. Periksa pencatatan di lapangan.",
                angka(besaran, 0),
                angka(p.terbaru, 0),
            ),
        ),
        Jenis::DeviasiPrediksi => (
            format!("Harga {nama} menyimpang dari proyeksi"),
            format!(
                "Harga {nama} di {wilayah} tanggal {} Rp{}, {}% di {} proyeksi Rp{}.",
                teks("tanggal"),
                angka(p.terbaru, 0),
                angka(besaran, 1),
                if p.nilai < 0.0 { "bawah" } else { "atas" },
                angka(p.rincian["proyeksi"].as_f64().unwrap_or_default(), 0),
            ),
        ),
        Jenis::GangguanLogistik => {
            let tutup = p.rincian["tertutup"].as_i64().unwrap_or(0);
            let hambat = p.rincian["terhambat"].as_i64().unwrap_or(0);
            let bagian: Vec<String> = [(tutup, "ruas tertutup total"), (hambat, "ruas terhambat")]
                .into_iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, label)| format!("{n} {label}"))
                .collect();
            (
                format!("Gangguan jalan di {wilayah}"),
                format!("{} di {wilayah}: {}. Periksa jalur distribusi pangan.", bagian.join(" dan "), teks("ruas")),
            )
        }
    };
    let dasar = match tingkat {
        Tingkat::Waspada => 40,
        Tingkat::Siaga => 60,
        Tingkat::Kritis => 80,
    };
    let mut meta = if p.rincian.is_object() { p.rincian.clone() } else { json!({}) };
    meta["jendela_hari"] = json!(jendela_hari);
    meta["terbaru"] = json!(p.terbaru);
    Some(AlertBaru {
        jenis,
        tingkat,
        judul,
        pesan,
        komoditas_kode: p.komoditas_kode.clone(),
        kabupaten_kode: p.kabupaten_kode.clone(),
        nilai: p.nilai,
        nilai_ambang,
        satuan_nilai: jenis.satuan(),
        skor_dampak: dasar + (besaran / ambang.kritis * 10.0).min(19.0) as i32,
        sumber_data: p.sumber_data.clone(),
        dedup_key: dedup_key(jenis, p),
        meta,
    })
}

/// Follow-up a user can apply to alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiAlert {
    Akui,
    Eskalasi,
    Selesai,
    /// Close without follow-up, for example a wrong measurement; a reason is required.
    Abaikan,
}

impl AksiAlert {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "akui" => Self::Akui,
            "eskalasi" => Self::Eskalasi,
            "selesai" => Self::Selesai,
            "abaikan" => Self::Abaikan,
            _ => return None,
        })
    }

    pub fn izin(self) -> &'static str {
        match self {
            Self::Eskalasi => "ews.eskalasi",
            _ => "ews.akui",
        }
    }

    pub fn dari(self) -> &'static [&'static str] {
        match self {
            Self::Akui => &["BARU"],
            Self::Eskalasi => &["BARU", "DIAKUI"],
            Self::Selesai | Self::Abaikan => &["BARU", "DIAKUI", "DIESKALASI"],
        }
    }

    pub fn ke(self) -> &'static str {
        match self {
            Self::Akui => "DIAKUI",
            Self::Eskalasi => "DIESKALASI",
            Self::Selesai | Self::Abaikan => "SELESAI",
        }
    }

    /// `ews_alert.penutupan` for actions that close the alert.
    pub fn penutupan(self) -> Option<&'static str> {
        match self {
            Self::Selesai => Some("SELESAI"),
            Self::Abaikan => Some("DIABAIKAN"),
            _ => None,
        }
    }
}

/// How an alert names an event of Kalender Aceh. The text is stored and sent, so it carries the date, not a countdown.
pub fn konteks_kalender(nama: &str, mulai: NaiveDate, hari_ini: NaiveDate) -> String {
    let kata = if mulai <= hari_ini { "bertepatan dengan" } else { "menjelang" };
    format!("{kata} {nama} ({})", tanggal_id(mulai))
}

/// Number in Indonesian notation, without its sign.
fn angka(v: f64, desimal: usize) -> String {
    let s = format!("{:.*}", desimal, v.abs());
    let (bulat, pecahan) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in bulat.chars().enumerate() {
        if i > 0 && (bulat.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    if !pecahan.is_empty() {
        out.push(',');
        out.push_str(pecahan);
    }
    out
}

/// `KOTA BANDA ACEH` → `Kota Banda Aceh`.
fn judul_kapital(s: &str) -> String {
    let kata = |w: &str| {
        let mut c = w.chars();
        c.next().map(|p| p.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect::<String>())
    };
    s.split_whitespace().filter_map(kata).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMBANG: Ambang = Ambang { waspada: 8.0, siaga: 12.0, kritis: 18.0 };

    fn cabai(nilai: f64) -> Pengukuran {
        Pengukuran {
            komoditas_kode: Some("CBM-KRT".into()),
            komoditas_nama: Some("Cabai Merah Keriting".into()),
            satuan_komoditas: Some("kg".into()),
            kabupaten_kode: Some("1171".into()),
            kabupaten_nama: Some("KOTA BANDA ACEH".into()),
            nilai,
            terbaru: 52500.0,
            sumber_data: "HARGA".into(),
            rincian: json!({}),
        }
    }

    #[test]
    fn price_rule_sets_level_text_and_score() {
        assert_eq!(susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(7.99)), None);
        assert_eq!(susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(f64::NAN)), None);
        let tingkat = |n| susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(n)).unwrap().tingkat;
        assert_eq!([tingkat(8.0), tingkat(12.0), tingkat(18.0)], [Tingkat::Waspada, Tingkat::Siaga, Tingkat::Kritis]);

        let a = susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(12.34)).unwrap();
        assert_eq!(a.judul, "Lonjakan harga cabai merah keriting");
        assert_eq!(
            a.pesan,
            "Harga konsumen naik 12,3% di atas rata-rata 7 hari di Kota Banda Aceh. Harga rata-rata terbaru Rp52.500/kg."
        );
        assert_eq!((a.nilai_ambang, a.skor_dampak, a.dedup_key.as_str()), (12.0, 66, "LONJAKAN_HARGA|CBM-KRT|1171"));
        assert_eq!(susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(900.0)).unwrap().skor_dampak, 99);

        let mut resmi = cabai(12.0);
        resmi.rincian = json!({ "asal": "RESMI", "sumber": "PIHPS", "tanggal": "2026-12-20" });
        let pesan = susun(Jenis::LonjakanHarga, &AMBANG, 7, &resmi).unwrap().pesan;
        assert!(pesan.ends_with("Dihitung dari harga resmi PIHPS tanggal 2026-12-20."), "{pesan}");
    }

    #[test]
    fn rain_alerts_of_one_region_are_told_apart_by_commodity() {
        let hujan = |nama: Option<&str>| {
            let p = Pengukuran { komoditas_nama: nama.map(Into::into), ..cabai(148.0) };
            susun(Jenis::AnomaliCuaca, &Ambang { waspada: 100.0, siaga: 140.0, kritis: 200.0 }, 10, &p).unwrap().judul
        };
        assert_eq!(hujan(Some("Cabai Merah Keriting")), "Curah hujan tinggi, pasokan cabai merah keriting berisiko");
        assert_eq!(hujan(Some("Bawang Merah")), "Curah hujan tinggi, pasokan bawang merah berisiko");
        assert!(hujan(None).starts_with("Curah hujan tinggi di "));
    }

    #[test]
    fn calendar_context_never_changes_the_level() {
        let d = |h| NaiveDate::from_ymd_opt(2026, 2, h).unwrap();
        let biasa = susun(Jenis::LonjakanHarga, &AMBANG, 7, &cabai(30.0)).unwrap();
        let mut p = cabai(30.0);
        p.rincian["kalender"] = json!(konteks_kalender("Meugang Ramadan", d(16), d(11)));
        let meugang = susun(Jenis::LonjakanHarga, &AMBANG, 7, &p).unwrap();
        assert!(meugang.pesan.ends_with(" Konteks: menjelang Meugang Ramadan (16 Feb 2026)."), "{}", meugang.pesan);
        assert_eq!((biasa.tingkat, biasa.skor_dampak), (meugang.tingkat, meugang.skor_dampak));
        assert_eq!(konteks_kalender("Meugang Ramadan", d(16), d(17)), "bertepatan dengan Meugang Ramadan (16 Feb 2026)");
    }

    #[test]
    fn stock_rule_reacts_to_a_drop_only() {
        assert_eq!(susun(Jenis::KelangkaanStok, &AMBANG, 5, &cabai(40.0)), None, "stock grew");
        let a = susun(Jenis::KelangkaanStok, &AMBANG, 5, &cabai(-40.0)).unwrap();
        assert_eq!((a.tingkat, a.nilai), (Tingkat::Kritis, -40.0));
    }

    #[test]
    fn forecast_rule_reacts_in_both_directions() {
        let mut p = cabai(-15.0);
        p.rincian = json!({ "tanggal": "2026-12-20", "proyeksi": 61764.0 });
        let a = susun(Jenis::DeviasiPrediksi, &AMBANG, 7, &p).unwrap();
        assert_eq!(a.tingkat, Tingkat::Siaga);
        assert!(a.pesan.contains("15,0% di bawah proyeksi Rp61.764"), "{}", a.pesan);
    }

    #[test]
    fn road_rule_lists_the_roads_and_works_without_a_regency() {
        let ambang = Ambang { waspada: 1.0, siaga: 2.0, kritis: 4.0 };
        let p = Pengukuran {
            nilai: 3.0,
            sumber_data: "GANGGUAN_JALAN".into(),
            rincian: json!({ "tertutup": 1, "terhambat": 1, "ruas": "Gunung Kurik, Geurutee" }),
            ..Pengukuran::default()
        };
        let a = susun(Jenis::GangguanLogistik, &ambang, 1, &p).unwrap();
        assert_eq!((a.tingkat, a.satuan_nilai, a.dedup_key.as_str()), (Tingkat::Siaga, "poin", "GANGGUAN_LOGISTIK|-|-"));
        assert_eq!(
            a.pesan,
            "1 ruas tertutup total dan 1 ruas terhambat di Provinsi Aceh: Gunung Kurik, Geurutee. Periksa jalur distribusi pangan."
        );
    }

    #[test]
    fn thresholds_must_be_positive_and_rising() {
        assert_eq!(AMBANG.galat(), None);
        assert!(Ambang { waspada: 0.0, ..AMBANG }.galat().is_some());
        assert!(Ambang { siaga: 18.0, ..AMBANG }.galat().is_some());
        assert!(Ambang { kritis: f64::NAN, ..AMBANG }.galat().is_some());
    }

    #[test]
    fn follow_ups_know_their_source_target_and_permission() {
        assert_eq!(AksiAlert::parse("AKUI"), Some(AksiAlert::Akui));
        assert_eq!(AksiAlert::parse("hapus"), None);
        assert_eq!(AksiAlert::Eskalasi.izin(), "ews.eskalasi");
        assert!(!AksiAlert::Akui.dari().contains(&"DIAKUI"));
        assert_eq!((AksiAlert::Abaikan.ke(), AksiAlert::Abaikan.penutupan()), ("SELESAI", Some("DIABAIKAN")));
        assert!(Tingkat::Siaga.bisa_diredam() && !Tingkat::Kritis.bisa_diredam());
    }
}
