//! Cause cards (`kartu_kendala`) and the XAI row of one forecast.
//!
//! Contributions come from exact TreeSHAP of the pooled GBDT median at the forecast origin (horizon 14 days),
//! summed per evidence group: `kontribusi_pct` is the group's share of the predicted 14-day log change × 100
//! (percentage points of price), `kontribusi_rp` the same in rupiah at the last price. Every card also carries
//! the facts behind it, so a card stays useful when no GBDT could be fitted (contributions are then null).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::waktu::tanggal_id;
use ml_domain::calendar::{CalendarEvent, DisasterStage};
use ml_domain::context::{ColdStock, RegionBalance, RoadDisruption};
use ml_domain::entities::{FactorAttribution, FeatureContribution, XaiExplanation};
use ml_domain::enums::{ContributionUnit, FactorGroup};
use ml_features::calendar_index::DisasterState;
use ml_features::panel::{FEATURE_NAMES, N_FEATURES, feature_group, feature_index};
use ml_post::explainability::{factor_group_label, narrate_forecast};
use serde_json::{Value, json};

/// Card order when contributions tie or are unknown.
pub const GROUPS: [FactorGroup; 8] = [
    FactorGroup::Weather,
    FactorGroup::Balance,
    FactorGroup::Logistics,
    FactorGroup::Neighbours,
    FactorGroup::FieldEntries,
    FactorGroup::Trend,
    FactorGroup::Calendar,
    FactorGroup::Macro,
];
/// Production centres of horticulture in Aceh (Aceh Tengah, Bener Meriah, Pidie).
pub const HORTICULTURE_CENTRES: [&str; 3] = ["1106", "1117", "1109"];
/// Events kept per card; past ones drop out when the card is read later.
const CARD_EVENTS: usize = 8;
const NEUTRAL_PP: f64 = 0.05;
pub const XAI_HORIZON_DAYS: usize = 14;

pub fn is_horticulture(kode: &str) -> bool {
    ["BWM", "BWP", "BWG", "CBM", "CBR", "KTG", "TMT"]
        .iter()
        .any(|p| kode.starts_with(p))
}

/// A neighbour as the card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct NeighbourFact {
    pub kode: String,
    pub bobot: f64,
    pub perubahan_7h_pct: Option<f64>,
}

/// Facts of one series at its forecast origin.
#[derive(Debug, Clone)]
pub struct CardInput<'a> {
    pub komoditas: &'a str,
    pub kabupaten: &'a str,
    pub origin: NaiveDate,
    pub last_price: f64,
    pub features: &'a [f64; N_FEATURES],
    /// SHAP value per panel feature (log return at h=14); `None` when no GBDT was fitted.
    pub shap: Option<[f64; N_FEATURES]>,
    /// Neighbours' share of the spatial SAR prediction (log return at h=14).
    pub sar_neighbour: Option<f64>,
    pub rain_7: Option<f64>,
    pub rain_anomaly: Option<f64>,
    pub balance: Option<&'a RegionBalance>,
    pub cold_stock: Option<&'a ColdStock>,
    pub disruptions: Vec<&'a RoadDisruption>,
    pub neighbours: Vec<NeighbourFact>,
    pub field_entries: usize,
    pub field_excluded: bool,
    pub field_ratio: Option<f64>,
    /// Kalender Aceh events under way or starting within 30 days, known at the origin, nearest first.
    pub events: Vec<&'a CalendarEvent>,
    pub disaster: Option<DisasterState>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn feat(f: &[f64; N_FEATURES], name: &str) -> Option<f64> {
    feature_index(name).map(|i| f[i]).filter(|v| v.is_finite())
}

fn pct(log_change: Option<f64>) -> Option<f64> {
    log_change.map(|v| round2(v.exp_m1() * 100.0))
}

fn stage_name(fase: DisasterStage) -> &'static str {
    match fase {
        DisasterStage::Siaga => "siaga",
        DisasterStage::TanggapDarurat => "tanggap darurat",
        DisasterStage::TransisiPemulihan => "transisi ke pemulihan",
        DisasterStage::RehabRekon => "rehabilitasi dan rekonstruksi",
        DisasterStage::Selesai => "selesai",
    }
}

/// Evidence of one group, a one-line summary, and the data sources behind it.
fn evidence(group: FactorGroup, c: &CardInput<'_>) -> Option<(Value, String, Vec<String>)> {
    let f = c.features;
    match group {
        FactorGroup::Weather => {
            let sentra = feat(f, "cuaca_hujan_sentra").filter(|_| is_horticulture(c.komoditas));
            if c.rain_7.is_none() && sentra.is_none() {
                return None;
            }
            let ringkas = match c.rain_anomaly {
                Some(a) if a.abs() >= 1.0 => format!(
                    "Curah hujan 7 hari {} {:.1} mm/hari dari rerata 30 hari.",
                    if a > 0.0 { "di atas" } else { "di bawah" },
                    a.abs()
                ),
                _ => "Curah hujan sepekan mendekati rerata 30 hari.".into(),
            };
            let bukti = json!({
                "hujan_7h_mm": c.rain_7.map(round2),
                "anomali_hujan_mm_per_hari": c.rain_anomaly.map(round2),
                "anomali_hujan_sentra_mm_per_hari": sentra.map(round2),
                "sentra_produksi": if is_horticulture(c.komoditas) { json!(HORTICULTURE_CENTRES) } else { json!([]) },
            });
            Some((bukti, ringkas, vec!["OPEN_METEO".into()]))
        }
        FactorGroup::Balance => {
            if c.balance.is_none() && c.cold_stock.is_none() && feat(f, "tet_surplus").is_none() {
                return None;
            }
            let surplus = c.balance.map(|b| b.surplus_defisit_ton);
            let ringkas = match surplus {
                Some(t) if t < 0.0 => format!("Neraca wilayah defisit {:.0} ton.", -t),
                Some(t) => format!("Neraca wilayah surplus {t:.0} ton."),
                None => "Neraca wilayah sendiri belum tercatat; dipakai neraca tetangga.".into(),
            };
            let mut sumber = vec!["neraca_wilayah".to_string()];
            if let Some(b) = c.balance {
                sumber.push(format!("neraca_wilayah:{}", b.sumber));
            }
            if c.cold_stock.is_some() {
                sumber.push("stok_cold_storage".into());
            }
            let bukti = json!({
                "surplus_defisit_ton": surplus.map(round2),
                "periode_neraca": c.balance.map(|b| b.periode),
                "sumber_neraca": c.balance.map(|b| b.sumber.clone()),
                "stok_cold_storage_ton": c.cold_stock.map(|s| round2(s.volume_ton)),
                "jumlah_cold_storage": c.cold_stock.map(|s| s.jumlah_fasilitas),
                "surplus_tetangga_slog": feat(f, "tet_surplus").map(round2),
            });
            Some((bukti, ringkas, sumber))
        }
        FactorGroup::Logistics => {
            let items: Vec<Value> = c
                .disruptions
                .iter()
                .map(|d| json!({ "kode": d.kode, "judul": d.judul, "tingkat": d.tingkat.as_str(), "kabupaten_kode": d.kabupaten_kode }))
                .collect();
            let ringkas = if items.is_empty() {
                "Tidak ada gangguan jalan aktif di wilayah ini maupun jalur tetangganya.".into()
            } else {
                format!("{} gangguan jalan aktif di wilayah/jalur tetangga.", items.len())
            };
            let bukti = json!({
                "gangguan_aktif": items,
                "indeks_gangguan": feat(f, "log_gangguan").map(round2),
                "indeks_gangguan_tetangga": feat(f, "log_gangguan_tetangga").map(round2),
            });
            Some((
                bukti,
                ringkas,
                vec!["gangguan_jalan".into(), "v_ketetanggaan_wilayah".into()],
            ))
        }
        FactorGroup::Neighbours => {
            if c.neighbours.is_empty() {
                return None;
            }
            let change = pct(feat(f, "tet_r7"));
            let ringkas = match change {
                Some(p) => format!("Harga tertimbang di wilayah tetangga berubah {p:+.1}% dalam 7 hari."),
                None => "Harga wilayah tetangga belum cukup untuk dibandingkan.".into(),
            };
            let tetangga: Vec<Value> = c
                .neighbours
                .iter()
                .map(|n| json!({ "kabupaten_kode": n.kode, "bobot": round2(n.bobot), "perubahan_7h_pct": n.perubahan_7h_pct }))
                .collect();
            let bukti = json!({
                "perubahan_tertimbang_7h_pct": change,
                "selisih_harga_tetangga_pct": pct(feat(f, "tet_selisih")),
                "kontribusi_sar_pct": c.sar_neighbour.map(|v| round2(v * 100.0)),
                "tetangga": tetangga,
            });
            Some((
                bukti,
                ringkas,
                vec!["harga_tetangga".into(), "v_ketetanggaan_wilayah".into()],
            ))
        }
        FactorGroup::FieldEntries => {
            if c.field_entries == 0 && !c.field_excluded {
                return None;
            }
            let deviasi = pct(feat(f, "lap_selisih"));
            let ringkas = if c.field_excluded {
                format!(
                    "Harga lapangan berselisih sistematis {:.2}× harga resmi (kemungkinan beda satuan); tidak dipakai di seri.",
                    c.field_ratio.unwrap_or(0.0)
                )
            } else {
                match deviasi {
                    Some(d) => format!("Harga lapangan {d:+.1}% terhadap harga resmi pada hari yang sama."),
                    None => format!(
                        "{} entri lapangan tervalidasi ikut membentuk seri.",
                        c.field_entries
                    ),
                }
            };
            let bukti = json!({
                "deviasi_lapangan_vs_resmi_pct": deviasi,
                "porsi_lapangan": feat(f, "lap_porsi").map(round2),
                "jumlah_entri": c.field_entries,
                "dikecualikan": c.field_excluded,
                "rasio_level": c.field_ratio.map(|r| (r * 1000.0).round() / 1000.0),
            });
            Some((bukti, ringkas, vec!["LAPANGAN".into()]))
        }
        FactorGroup::Trend => {
            let r7 = pct(feat(f, "tren_r7"));
            let r30 = pct(feat(f, "tren_r30"));
            let ringkas = match r7 {
                Some(p) => format!("Harga bergerak {p:+.1}% dalam 7 hari terakhir."),
                None => "Riwayat harga sepekan belum lengkap.".into(),
            };
            let bukti = json!({
                "perubahan_7h_pct": r7,
                "perubahan_30h_pct": r30,
                "volatilitas_14h_pct": feat(f, "tren_vol14").map(|v| round2(v * 100.0)),
                "umur_data_hari": feat(f, "tren_umur"),
            });
            Some((bukti, ringkas, vec!["harga_harian".into()]))
        }
        FactorGroup::Calendar => {
            let mut kalimat: Vec<String> = c
                .events
                .iter()
                .take(2)
                .map(|e| format!("{} ({}).", e.nama, tanggal_id(e.mulai)))
                .collect();
            if let Some(d) = c.disaster {
                kalimat.push(format!("Wilayah ini dalam fase {} bencana.", stage_name(d.fase)));
            }
            if kalimat.is_empty() {
                kalimat.push("Tidak ada peristiwa Kalender Aceh dalam 30 hari ke depan.".into());
            }
            let ringkas = kalimat.join(" ");
            // Dates only: readers turn `acara` into "besok" or "hari ini" for their own day (`kernel::waktu`).
            let acara: Vec<Value> = c
                .events
                .iter()
                .take(CARD_EVENTS)
                .map(|e| json!({ "nama": e.nama, "mulai": e.mulai, "selesai": e.selesai }))
                .collect();
            let peristiwa: Vec<String> =
                c.events.iter().take(CARD_EVENTS).map(|e| format!("{} ({})", e.nama, e.mulai.format("%d-%m-%Y"))).collect();
            let bukti = json!({
                "acara": acara,
                "dihitung_per": c.origin,
                "peristiwa": peristiwa,
                "hari_ke_idulfitri": feat(f, "kal_hari_ke_idulfitri"),
                "ramadan": feat(f, "kal_is_ramadan").is_some_and(|v| v > 0.5),
                "hari_ke_natal": feat(f, "kal_hari_ke_natal"),
                "fase_bencana": c.disaster.map(|d| d.fase),
                "hari_sejak_bencana": c.disaster.map(|d| d.hari),
                "hari_ke_tahun_baru": feat(f, "kal_hari_ke_tahun_baru"),
            });
            Some((bukti, ringkas, vec!["kalender".into()]))
        }
        FactorGroup::Macro => {
            let ihk = feat(f, "makro_ihk_makanan_mtm");
            let mtm = feat(f, "makro_inflasi_mtm");
            let yoy = feat(f, "makro_inflasi_yoy");
            let tpt = feat(f, "makro_tpt");
            let growth = feat(f, "makro_pertumbuhan_ekonomi");
            let serapan = feat(f, "makro_serapan_belanja");
            let ruang = feat(f, "makro_ruang_fiskal");
            let bansos = feat(f, "makro_porsi_subsidi_bansos");
            // The most direct price signal leads the summary; values are those released by the origin.
            let ringkas = match (ihk, mtm.map(|m| (m, yoy)), yoy) {
                (Some(m), ..) => format!("IHK makanan BPS terakhir berubah {m:+.2}% (bulan ke bulan)."),
                (None, Some((m, y)), _) => {
                    let tahunan = y.map_or(String::new(), |y| format!("; tahunan yang terakhir terbit {y:.2}%"));
                    format!("Inflasi bulanan BPS terakhir {m:+.2}%{tahunan}.")
                }
                (None, None, Some(y)) => format!("Inflasi tahunan BPS terakhir {y:.2}% (y-on-y)."),
                (None, None, None) => match (tpt, growth) {
                    (Some(u), _) => format!("Tingkat pengangguran terbuka BPS terakhir {u:.2}%."),
                    (None, Some(g)) => format!("Pertumbuhan ekonomi BPS terakhir {g:.2}% per tahun."),
                    (None, None) => match (serapan, ruang, bansos) {
                        (Some(s), _, _) => format!("Serapan belanja daerah terakhir {s:.2}% dari anggaran (DJPK)."),
                        (None, Some(r), _) => format!("Ruang fiskal daerah {r:.2}% dari pendapatan (DJPK)."),
                        (None, None, Some(b)) => {
                            format!("Subsidi dan bantuan sosial {b:.2}% dari anggaran belanja daerah (DJPK).")
                        }
                        (None, None, None) => return None,
                    },
                },
            };
            let bukti = json!({
                "ihk_makanan_mtm_pct": ihk.map(round2),
                "inflasi_mtm_pct": mtm.map(round2),
                "inflasi_yoy_pct": yoy.map(round2),
                "tpt_pct": tpt.map(round2),
                "pertumbuhan_ekonomi_pct": growth.map(round2),
                "serapan_belanja_pct": serapan.map(round2),
                "ruang_fiskal_pct": ruang.map(round2),
                "porsi_subsidi_bansos_pct": bansos.map(round2),
            });
            let mut sumber = Vec::new();
            if ihk.is_some() {
                sumber.push("BPS_TABLES".to_string());
            }
            if mtm.or(yoy).or(tpt).or(growth).is_some() {
                sumber.push("BPS".to_string());
            }
            if serapan.or(ruang).or(bansos).is_some() {
                sumber.push("DJPK".to_string());
            }
            Some((bukti, ringkas, sumber))
        }
        _ => None,
    }
}

/// Cards sorted by |contribution| (unknown last) and the matching XAI row.
pub fn build_cards(c: &CardInput<'_>) -> (Value, XaiExplanation) {
    let mut per_group: BTreeMap<FactorGroup, (f64, Vec<FeatureContribution>)> = BTreeMap::new();
    if let Some(phi) = &c.shap {
        for (i, name) in FEATURE_NAMES.iter().enumerate() {
            if phi[i].abs() < 1e-12 {
                continue;
            }
            let e = per_group.entry(feature_group(name)).or_default();
            e.0 += phi[i];
            e.1.push(FeatureContribution {
                nama: (*name).into(),
                kontribusi: phi[i] * 100.0,
            });
        }
    }
    let total_abs: f64 = per_group.values().map(|(v, _)| v.abs()).sum();
    let mut cards: Vec<(Option<f64>, usize, Value)> = Vec::new();
    for (rank, group) in GROUPS.iter().enumerate() {
        let Some((bukti, ringkasan, sumber_bukti)) = evidence(*group, c) else {
            continue;
        };
        let contribution = c.shap.as_ref().map(|_| per_group.get(group).map_or(0.0, |v| v.0));
        let pp = contribution.map(|v| round2(v * 100.0));
        let arah = match pp {
            Some(p) if p > NEUTRAL_PP => "NAIK",
            Some(p) if p < -NEUTRAL_PP => "TURUN",
            _ => "NETRAL",
        };
        let skor = contribution.map_or(0.0, |v| {
            if total_abs > 0.0 {
                round2(v.abs() / total_abs)
            } else {
                0.0
            }
        });
        let card = json!({
            "kelompok": group.as_str(),
            "judul": factor_group_label(*group),
            "arah": arah,
            "kontribusi_pct": pp,
            "kontribusi_rp": contribution.map(|v| (c.last_price * v.exp_m1()).round()),
            "skor": skor,
            "sumber_bukti": sumber_bukti,
            "ringkasan": ringkasan,
            "bukti": bukti,
        });
        cards.push((pp.map(f64::abs), rank, card));
    }
    cards.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => y.total_cmp(&x).then(a.1.cmp(&b.1)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });
    let kartu = Value::Array(cards.into_iter().map(|c| c.2).collect());

    let mut factors: Vec<FactorAttribution> = per_group
        .into_iter()
        .map(|(group, (v, mut fitur))| {
            fitur.sort_by(|a, b| b.kontribusi.abs().total_cmp(&a.kontribusi.abs()));
            fitur.truncate(3);
            FactorAttribution {
                kelompok: group,
                label: factor_group_label(group).into(),
                kontribusi: v * 100.0,
                arah: if v >= 0.0 { "NAIK" } else { "TURUN" }.into(),
                fitur,
            }
        })
        .collect();
    let method = if c.shap.is_some() { "shap" } else { "dekomposisi" };
    if c.shap.is_none()
        && let Some(v) = c.sar_neighbour.filter(|v| v.abs() > 1e-9)
    {
        // Without a GBDT the spatial model still says how much of the move comes from the neighbours.
        factors.push(FactorAttribution {
            kelompok: FactorGroup::Neighbours,
            label: factor_group_label(FactorGroup::Neighbours).into(),
            kontribusi: v * 100.0,
            arah: if v >= 0.0 { "NAIK" } else { "TURUN" }.into(),
            fitur: vec![FeatureContribution {
                nama: "sar_tetangga".into(),
                kontribusi: v * 100.0,
            }],
        });
    }
    factors.sort_by(|a, b| b.kontribusi.abs().total_cmp(&a.kontribusi.abs()));
    let narrative = narrate_forecast(c.komoditas, c.kabupaten, factors.first());
    let xai = XaiExplanation {
        target: "forecast".into(),
        commodity_code: Some(c.komoditas.into()),
        regency_code: c.kabupaten.into(),
        method: method.into(),
        contribution_unit: ContributionUnit::PricePercentagePoints,
        factors,
        narrative,
        probability: None,
        baseline_probability: None,
    };
    (kartu, xai)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_domain::context::DisruptionLevel;

    fn features() -> [f64; N_FEATURES] {
        let mut f = [f64::NAN; N_FEATURES];
        for (name, v) in [
            ("tren_r7", 0.05),
            ("tet_r7", 0.02),
            ("lap_selisih", 0.1),
            ("kal_hari_ke_natal", 3.0),
        ] {
            if let Some(i) = feature_index(name) {
                f[i] = v;
            }
        }
        f
    }

    fn natal() -> CalendarEvent {
        let hari = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        CalendarEvent {
            seri: "NATAL".into(),
            nama: "Hari Raya Natal".into(),
            kategori: "LIBUR_NASIONAL".into(),
            hari_libur: true,
            mulai: hari,
            selesai: hari,
            diketahui: NaiveDate::from_ymd_opt(2025, 9, 19).unwrap(),
            kabupaten: vec![],
            komoditas: vec![],
        }
    }

    #[test]
    fn shap_contributions_sum_per_group_and_sort_cards() {
        let natal = natal();
        let f = features();
        let mut phi = [0.0; N_FEATURES];
        phi[feature_index("tren_r7").unwrap()] = 0.03;
        phi[feature_index("tren_r1").unwrap()] = 0.01;
        phi[feature_index("tet_r7").unwrap()] = -0.02;
        let disruption = RoadDisruption {
            kode: "GJ-1".into(),
            judul: "Longsor".into(),
            jenis: "LONGSOR".into(),
            tingkat: DisruptionLevel::Closed,
            kabupaten_kode: "1106".into(),
            mulai: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            selesai: None,
            aktif: true,
        };
        let input = CardInput {
            komoditas: "CBM-KRT",
            kabupaten: "1171",
            origin: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            last_price: 40_000.0,
            features: &f,
            shap: Some(phi),
            sar_neighbour: Some(0.004),
            rain_7: Some(80.0),
            rain_anomaly: Some(4.0),
            balance: None,
            cold_stock: None,
            disruptions: vec![&disruption],
            neighbours: vec![NeighbourFact {
                kode: "1106".into(),
                bobot: 1.0,
                perubahan_7h_pct: Some(2.0),
            }],
            field_entries: 12,
            field_excluded: false,
            field_ratio: Some(1.1),
            events: vec![&natal],
            disaster: None,
        };
        let (kartu, xai) = build_cards(&input);
        let cards = kartu.as_array().unwrap();
        assert_eq!(cards[0]["kelompok"], "TREN");
        assert!((cards[0]["kontribusi_pct"].as_f64().unwrap() - 4.0).abs() < 1e-9);
        assert_eq!(cards[0]["arah"], "NAIK");
        assert_eq!(cards[1]["kelompok"], "TETANGGA");
        assert_eq!(cards[1]["arah"], "TURUN");
        assert!(
            (cards[1]["kontribusi_rp"].as_f64().unwrap() - (40_000.0 * (-0.02f64).exp_m1()).round()).abs()
                < 1e-9
        );
        let logistik = cards.iter().find(|c| c["kelompok"] == "LOGISTIK").unwrap();
        assert_eq!(logistik["bukti"]["gangguan_aktif"][0]["tingkat"], "TUTUP_TOTAL");
        assert!(
            cards.iter().all(|c| c["kelompok"] != "MAKRO"),
            "no macro data, no macro card"
        );
        assert_eq!(xai.method, "shap");
        assert!((xai.factors.iter().map(|f| f.kontribusi).sum::<f64>() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn without_gbdt_cards_keep_facts_with_null_contributions() {
        let natal = natal();
        let f = features();
        let input = CardInput {
            komoditas: "BRS-MED",
            kabupaten: "1171",
            origin: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            last_price: 13_000.0,
            features: &f,
            shap: None,
            sar_neighbour: None,
            rain_7: None,
            rain_anomaly: None,
            balance: None,
            cold_stock: None,
            disruptions: vec![],
            neighbours: vec![],
            field_entries: 0,
            field_excluded: false,
            field_ratio: None,
            events: vec![&natal],
            disaster: None,
        };
        let (kartu, xai) = build_cards(&input);
        let cards = kartu.as_array().unwrap();
        assert!(
            cards
                .iter()
                .all(|c| c["kontribusi_pct"].is_null() && c["arah"] == "NETRAL")
        );
        assert!(
            cards
                .iter()
                .any(|c| c["kelompok"] == "KALENDER" && c["ringkasan"].as_str().unwrap().contains("Natal"))
        );
        assert_eq!(xai.method, "dekomposisi");
    }

    #[test]
    fn macro_card_reads_every_bps_indicator() {
        let natal = natal();
        let mut f = features();
        f[feature_index("makro_inflasi_yoy").unwrap()] = 3.456;
        f[feature_index("makro_tpt").unwrap()] = 5.5;
        let input = CardInput {
            komoditas: "BRS-MED",
            kabupaten: "1171",
            origin: NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            last_price: 13_000.0,
            features: &f,
            shap: None,
            sar_neighbour: None,
            rain_7: None,
            rain_anomaly: None,
            balance: None,
            cold_stock: None,
            disruptions: vec![],
            neighbours: vec![],
            field_entries: 0,
            field_excluded: false,
            field_ratio: None,
            events: vec![&natal],
            disaster: None,
        };
        let (kartu, _) = build_cards(&input);
        let makro = kartu
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kelompok"] == "MAKRO")
            .unwrap();
        assert_eq!(makro["bukti"]["inflasi_yoy_pct"], 3.46);
        assert_eq!(makro["bukti"]["tpt_pct"], 5.5);
        assert!(makro["bukti"]["ihk_makanan_mtm_pct"].is_null());
        assert_eq!(makro["sumber_bukti"], json!(["BPS"]));
        assert!(makro["ringkasan"].as_str().unwrap().contains("Inflasi tahunan"));
    }
}
