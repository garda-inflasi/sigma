//! Projection of one commodity as shown to users: percentages, chart points, narration and suggested actions.
//! Port of Go `prediksi/usecase/usecase.go`, extended with projections whose current price is unknown.

use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::kesegaran::{
    Asal, KonteksProyeksi, RingkasModel, model_terpilih_bawaan, rapikan_jalur, tanggal_id,
};

/// Projections produced by a published ML cycle, as opposed to a registry model (`MODEL`) or seed data (`DEMO`).
pub const SUMBER_SIKLUS: &str = "SIKLUS_ML";
pub const KABUPATEN_BAWAAN: &str = "1171";
pub const HORIZON_BAWAAN: i32 = 14;

const AMBANG_NAIK: f64 = 5.0;
const AMBANG_TURUN: f64 = -3.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Faktor {
    pub nama: String,
    #[serde(default)]
    pub kontribusi: f64,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HargaHarian {
    pub tanggal: NaiveDate,
    pub harga: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TitikProyeksi {
    pub horizon_hari: i32,
    pub tanggal: NaiveDate,
    pub nilai: f64,
    pub bawah: Option<f64>,
    pub atas: Option<f64>,
}

/// Everything known about one projection. The current price is optional: a cycle published before the last price was
/// stored has forecasts but no starting point.
#[derive(Debug, Clone, PartialEq)]
pub struct BahanProyeksi {
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub kabupaten_kode: String,
    pub kabupaten_nama: String,
    pub harga_dasar: Option<f64>,
    pub tanggal_dasar: Option<NaiveDate>,
    pub riwayat: Vec<HargaHarian>,
    /// Projected points up to and including the requested horizon, nearest first.
    pub jalur: Vec<TitikProyeksi>,
    pub faktor: Vec<Faktor>,
    pub model_nama: String,
    pub model_versi: String,
    pub mape: Option<f64>,
    pub dilatih: NaiveDate,
    pub sumber: String,
    /// Sentence appended to the narration, for example why the baseline was kept.
    pub catatan: Option<String>,
    /// Age, winning model, observed series, evidence cards and quality notes; see `lengkapi`.
    pub konteks: KonteksProyeksi,
}

/// Change against the base price in percent with one decimal; `None` without a usable base.
pub fn perubahan_pct(nilai: Option<f64>, dasar: Option<f64>) -> Option<f64> {
    match (nilai, dasar) {
        (Some(v), Some(d)) if d > 0.0 => Some(((v - d) / d * 1000.0).round() / 10.0),
        _ => None,
    }
}

/// `KABUPATEN ACEH BESAR` -> `Kabupaten Aceh Besar`.
pub fn label_wilayah(nama: &str) -> String {
    nama.split_whitespace()
        .map(|kata| {
            let kecil = kata.to_lowercase();
            let mut huruf = kecil.chars();
            huruf.next().map(|h| h.to_uppercase().chain(huruf).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn rupiah(v: f64) -> i64 {
    v.round() as i64
}

impl BahanProyeksi {
    fn tujuan(&self) -> Option<&TitikProyeksi> {
        self.jalur.last()
    }

    pub fn asal(&self) -> Asal {
        Asal::dari_sumber(&self.sumber)
    }

    /// Last real observation: the one the source named, else the base day of the projection.
    pub fn cutoff(&self) -> Option<NaiveDate> {
        self.konteks.cutoff_data.or(self.tanggal_dasar)
    }

    /// Make the projection safe to show on `hari_ini` (WIB): only valid points after the cutoff, and the age,
    /// cards and notes derived from it.
    pub fn lengkapi(&mut self, hari_ini: NaiveDate) {
        let cutoff = self.cutoff();
        self.konteks.cutoff_data = cutoff;
        let mut peringatan = rapikan_jalur(&mut self.jalur, cutoff);
        self.konteks.peringatan.append(&mut peringatan);
        let asal = self.asal();
        self.konteks.lengkapi(asal, hari_ini, &self.faktor, self.harga_dasar);
        if self.konteks.model_terpilih.is_none() {
            let ringkas = RingkasModel {
                nama: self.model_nama.clone(),
                versi: self.model_versi.clone(),
                mape: self.mape,
                horizon_hari: self.tujuan().map(|t| t.horizon_hari),
                dilatih_pada: Some(self.dilatih.to_string()),
                cutoff_data: cutoff,
                ..RingkasModel::default()
            };
            self.konteks.model_terpilih = Some(model_terpilih_bawaan(&ringkas, asal));
        }
    }

    /// One row of the commodity table; `None` when there is no projected point at all.
    pub fn ringkasan(&self) -> Option<Value> {
        let t = self.tujuan()?;
        Some(json!({
            "komoditas_kode": self.komoditas_kode,
            "komoditas_nama": self.komoditas_nama,
            "kabupaten_kode": self.kabupaten_kode,
            "horizon_hari": t.horizon_hari,
            "harga_kini": self.harga_dasar.map(rupiah),
            "tanggal_harga": self.tanggal_dasar,
            "proyeksi": rupiah(t.nilai),
            "perubahan_pct": perubahan_pct(Some(t.nilai), self.harga_dasar),
            "bawah_pct": perubahan_pct(t.bawah, self.harga_dasar),
            "atas_pct": perubahan_pct(t.atas, self.harga_dasar),
            "model_nama": self.model_nama,
            "model_versi": self.model_versi,
            "mape": self.mape,
            "sumber": self.sumber,
        }))
        .map(|mut v| {
            if let Some(m) = v.as_object_mut() {
                m.extend(self.konteks.json_ringkas());
            }
            v
        })
    }

    /// Detail with chart points, factors, narration and suggested actions.
    pub fn detail(&self) -> Option<Value> {
        let t = self.tujuan()?;
        let pct = perubahan_pct(Some(t.nilai), self.harga_dasar);
        Some(json!({
            "komoditas_kode": self.komoditas_kode,
            "komoditas_nama": self.komoditas_nama,
            "kabupaten_kode": self.kabupaten_kode,
            "kabupaten_nama": self.kabupaten_nama,
            "horizon_hari": t.horizon_hari,
            "harga_kini": self.harga_dasar.map(rupiah),
            "tanggal_harga": self.tanggal_dasar,
            "perubahan_pct": pct,
            "bawah_pct": perubahan_pct(t.bawah, self.harga_dasar),
            "atas_pct": perubahan_pct(t.atas, self.harga_dasar),
            "seri": self.seri(),
            "faktor": self.faktor,
            "narasi": self.narasi(t, pct),
            "model": {
                "nama": self.model_nama,
                "versi": self.model_versi,
                "mape": self.mape,
                "dilatih": self.dilatih,
            },
            "rekomendasi": self.rekomendasi(pct),
            "sumber": self.sumber,
        }))
        .map(|mut v| {
            if let Some(m) = v.as_object_mut() {
                m.extend(self.konteks.json_lengkap());
                m.insert("jalur_proyeksi".into(), self.jalur_json());
            }
            v
        })
    }

    /// Projected points only, nearest first.
    fn jalur_json(&self) -> Value {
        self.jalur
            .iter()
            .map(|t| {
                json!({
                    "horizon_hari": t.horizon_hari, "tanggal": t.tanggal, "nilai": rupiah(t.nilai),
                    "bawah": t.bawah.map(rupiah), "atas": t.atas.map(rupiah),
                })
            })
            .collect()
    }

    fn seri(&self) -> Vec<Value> {
        // Without a base date the first projected day is the only border between history and projection.
        let batas = self
            .tanggal_dasar
            .or_else(|| self.jalur.first().and_then(|t| t.tanggal.checked_sub_days(Days::new(1))));
        let mut seri: Vec<Value> = self
            .riwayat
            .iter()
            .filter(|r| batas.is_none_or(|b| r.tanggal < b))
            .map(|r| json!({ "tanggal": r.tanggal, "aktual": rupiah(r.harga) }))
            .collect();
        if let (Some(tanggal), Some(harga)) = (self.tanggal_dasar, self.harga_dasar) {
            let harga = rupiah(harga);
            seri.push(json!({
                "tanggal": tanggal, "aktual": harga, "proyeksi": harga, "bawah": harga, "atas": harga,
            }));
        }
        seri.extend(self.jalur.iter().map(|t| {
            let mut titik = json!({ "tanggal": t.tanggal, "proyeksi": rupiah(t.nilai) });
            if let (Some(bawah), Some(atas)) = (t.bawah, t.atas) {
                titik["bawah"] = json!(rupiah(bawah));
                titik["atas"] = json!(rupiah(atas));
            }
            titik
        }));
        seri
    }

    fn narasi(&self, t: &TitikProyeksi, pct: Option<f64>) -> String {
        let awal = format!("{} di {}", self.komoditas_nama, label_wilayah(&self.kabupaten_nama));
        let mut teks = match pct {
            Some(p) if p != 0.0 => format!(
                "{awal} diproyeksi {} {}% dalam {} hari.",
                if p < 0.0 { "turun" } else { "naik" },
                format!("{:.1}", p.abs()).replace('.', ","),
                t.horizon_hari
            ),
            Some(_) => format!("{awal} diproyeksi tetap dalam {} hari.", t.horizon_hari),
            None => format!(
                "{awal} diproyeksi Rp{} dalam {} hari; perubahan belum dapat dihitung karena harga terakhir belum tercatat.",
                ribuan(rupiah(t.nilai)),
                t.horizon_hari
            ),
        };
        let teratas = self
            .faktor
            .iter()
            .filter(|f| f.kontribusi != 0.0)
            .max_by(|a, b| a.kontribusi.abs().total_cmp(&b.kontribusi.abs()));
        if let Some(f) = teratas {
            teks.push_str(&format!(" Faktor paling berpengaruh: {}", f.nama.to_lowercase()));
            if !f.detail.is_empty() {
                teks.push_str(&format!(" ({})", f.detail.to_lowercase()));
            }
            teks.push('.');
        }
        if let Some(catatan) = &self.catatan {
            teks.push(' ');
            teks.push_str(catatan);
        }
        if let (Some(cutoff), Some(umur)) = (self.konteks.cutoff_data, self.konteks.umur_data_hari)
            && self.konteks.data_basi()
        {
            teks.push_str(&format!(" Perhatian: data terakhir {} ({umur} hari lalu).", tanggal_id(cutoff)));
        }
        teks
    }

    fn rekomendasi(&self, pct: Option<f64>) -> Vec<String> {
        let wilayah = label_wilayah(&self.kabupaten_nama);
        match pct {
            Some(p) if p > AMBANG_NAIK => vec![
                format!("Siapkan operasi pasar {} di {wilayah}", self.komoditas_nama.to_lowercase()),
                "Petakan pasokan alternatif dari sentra terdekat".into(),
                "Ajukan dukungan subsidi ongkos angkut ke Kanwil DJPb".into(),
            ],
            Some(p) if p < AMBANG_TURUN => vec![
                "Arahkan surplus ke cold storage terdekat".into(),
                "Hubungkan agregator dengan pembeli antardaerah".into(),
            ],
            _ => vec![
                "Lanjutkan pemantauan rutin".into(),
                "Verifikasi silang dengan rilis BPS mingguan".into(),
            ],
        }
    }
}

/// `51500` -> `51.500`.
fn ribuan(v: i64) -> String {
    let angka = v.abs().to_string();
    let mut hasil = String::new();
    for (i, d) in angka.chars().enumerate() {
        if i > 0 && (angka.len() - i).is_multiple_of(3) {
            hasil.push('.');
        }
        hasil.push(d);
    }
    if v < 0 { format!("-{hasil}") } else { hasil }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hari(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn bahan(harga_dasar: Option<f64>) -> BahanProyeksi {
        BahanProyeksi {
            komoditas_kode: "CBM-KRT".into(),
            komoditas_nama: "Cabai merah keriting".into(),
            kabupaten_kode: "1171".into(),
            kabupaten_nama: "KOTA BANDA ACEH".into(),
            harga_dasar,
            tanggal_dasar: harga_dasar.map(|_| hari(10)),
            riwayat: vec![
                HargaHarian { tanggal: hari(9), harga: 49_000.4 },
                HargaHarian { tanggal: hari(10), harga: 50_000.0 },
            ],
            jalur: vec![
                TitikProyeksi { horizon_hari: 7, tanggal: hari(17), nilai: 52_000.0, bawah: None, atas: None },
                TitikProyeksi {
                    horizon_hari: 14,
                    tanggal: hari(24),
                    nilai: 53_000.0,
                    bawah: Some(49_000.0),
                    atas: Some(57_000.0),
                },
            ],
            faktor: vec![Faktor { nama: "Tren harga".into(), kontribusi: 6.0, detail: "Kemiringan terkini".into() }],
            model_nama: "Holt".into(),
            model_versi: "v1".into(),
            mape: Some(4.2),
            dilatih: hari(10),
            sumber: "MODEL".into(),
            catatan: None,
            konteks: KonteksProyeksi::default(),
        }
    }

    #[test]
    fn detail_joins_history_base_and_path_without_repeating_the_base_day() {
        let d = bahan(Some(50_000.0)).detail().unwrap();
        assert_eq!((&d["perubahan_pct"], &d["bawah_pct"], &d["atas_pct"]), (&json!(6.0), &json!(-2.0), &json!(14.0)));
        assert_eq!(
            d["seri"],
            json!([
                { "tanggal": "2026-12-09", "aktual": 49_000 },
                { "tanggal": "2026-12-10", "aktual": 50_000, "proyeksi": 50_000, "bawah": 50_000, "atas": 50_000 },
                { "tanggal": "2026-12-17", "proyeksi": 52_000 },
                { "tanggal": "2026-12-24", "proyeksi": 53_000, "bawah": 49_000, "atas": 57_000 },
            ])
        );
        assert_eq!(
            d["narasi"],
            "Cabai merah keriting di Kota Banda Aceh diproyeksi naik 6,0% dalam 14 hari. \
             Faktor paling berpengaruh: tren harga (kemiringan terkini)."
        );
        assert_eq!(d["rekomendasi"].as_array().map(Vec::len), Some(3));
        assert_eq!(d["model"]["dilatih"], "2026-12-10");
    }

    #[test]
    fn unknown_price_stays_unknown() {
        let b = bahan(None);
        let r = b.ringkasan().unwrap();
        assert_eq!(r["proyeksi"], 53_000);
        for kunci in ["harga_kini", "perubahan_pct", "bawah_pct", "atas_pct"] {
            assert_eq!(r[kunci], Value::Null, "{kunci}");
        }
        let d = b.detail().unwrap();
        assert!(d["narasi"].as_str().unwrap().contains("diproyeksi Rp53.000 dalam 14 hari"));
        assert_eq!(d["seri"].as_array().map(Vec::len), Some(4));
        assert!(BahanProyeksi { jalur: vec![], ..b }.ringkasan().is_none());
    }

    #[test]
    fn a_completed_projection_carries_its_age_series_and_projected_points_only() {
        let mut b = bahan(Some(50_000.0));
        b.konteks.seri_lapangan =
            vec![crate::kesegaran::TitikLapangan { tanggal: hari(9), nilai: 49_500, n: 2 }];
        // A point on the cutoff day is not a projection.
        b.jalur.insert(
            0,
            TitikProyeksi { horizon_hari: 0, tanggal: hari(10), nilai: 50_000.0, bawah: None, atas: None },
        );
        b.lengkapi(hari(22));
        let d = b.detail().unwrap();
        assert_eq!(
            (&d["cutoff_data"], &d["umur_data_hari"], &d["data_basi"]),
            (&json!("2026-12-10"), &json!(12), &json!(true))
        );
        assert_eq!(d["peringatan"][0]["kode"], "DATA_BASI");
        assert_eq!(d["jalur_proyeksi"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            d["jalur_proyeksi"][0],
            json!({ "horizon_hari": 7, "tanggal": "2026-12-17", "nilai": 52_000, "bawah": null, "atas": null })
        );
        assert!(
            d["narasi"].as_str().unwrap().ends_with("Perhatian: data terakhir 10 Des 2026 (12 hari lalu).")
        );
        assert_eq!(
            (&d["kartu_kendala"][0]["kelompok"], &d["kartu_kendala"][0]["kontribusi_rp"]),
            (&json!("TREN"), &json!(3000.0))
        );
        assert_eq!((&d["seri_lapangan"][0]["n"], &d["seri_crawler"]), (&json!(2), &json!([])));
        assert_eq!(
            (&d["model_terpilih"]["nama"], &d["model_terpilih"]["sumber"]),
            (&json!("Holt"), &json!("MODEL"))
        );
        assert_eq!(d["model_terpilih"]["cutoff_data"], "2026-12-10");
        let r = b.ringkasan().unwrap();
        assert!(r.get("seri_crawler").is_none() && r.get("jalur_proyeksi").is_none());
        assert_eq!((&r["data_basi"], &r["kabupaten_tersedia"]), (&json!(true), &json!([])));

        let mut segar = bahan(Some(50_000.0));
        segar.lengkapi(hari(12));
        let d = segar.detail().unwrap();
        assert_eq!((&d["data_basi"], &d["peringatan"]), (&json!(false), &json!([])));
        assert!(d["narasi"].as_str().unwrap().ends_with("(kemiringan terkini)."));
    }

    #[test]
    fn unchanged_price_is_called_unchanged() {
        let mut b = bahan(Some(53_000.0));
        b.faktor.clear();
        b.catatan = Some("Harga terakhir dipertahankan.".into());
        assert_eq!(
            b.detail().unwrap()["narasi"],
            "Cabai merah keriting di Kota Banda Aceh diproyeksi tetap dalam 14 hari. Harga terakhir dipertahankan."
        );
    }
}
