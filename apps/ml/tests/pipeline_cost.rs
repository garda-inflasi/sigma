//! Cost of the forecasting step on a realistic cycle: 14 commodities × 23 regencies (322 series), one year of
//! daily official prices, field entries on a third of the series, weather and a regional graph.
//! Run with `cargo test -p ml --test pipeline_cost -- --ignored --nocapture` (debug timings are an upper bound).

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::{NaiveDate, TimeDelta, Utc};
use ml::fusion::build_fused_series;
use ml::pipeline::{PipelineInput, run_pipeline};
use ml_data::schemas::SilverPriceRow;
use ml_domain::context::{RegionContext, RegionEdge};
use ml_features::panel::WeatherIndex;
use ml_features::weather_features::WeatherObs;

const REGENCIES: [&str; 23] = [
    "1101", "1102", "1103", "1104", "1105", "1106", "1107", "1108", "1109", "1110", "1111", "1112", "1113",
    "1114", "1115", "1116", "1117", "1118", "1171", "1172", "1173", "1174", "1175",
];
const COMMODITIES: [&str; 14] = [
    "BRS-MED", "BRS-PRE", "BWM", "BWP", "CBM-KRT", "CBR-MRH", "DGG-AYM", "DGG-SPI", "GLA", "IKN-TGK", "KTG",
    "MYK", "TLR-AYM", "TMT",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 - 0.5
    }
}

#[test]
#[ignore = "pengukuran biaya; jalankan manual"]
fn forecasting_step_cost_on_a_realistic_cycle() {
    let cycle = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    let mut rng = Rng(42);
    let mut rows = Vec::new();
    for (c, kode) in COMMODITIES.iter().enumerate() {
        let mut common = 0.0;
        let mut levels = vec![0.0; REGENCIES.len()];
        for d in 0..365 {
            common += rng.next() * 0.02;
            let day = cycle - TimeDelta::days(365 - d);
            for (k, kab) in REGENCIES.iter().enumerate() {
                levels[k] += rng.next() * 0.01 + 0.3 * (common - levels[k]) * 0.1;
                let price =
                    10_000.0 * (1.0 + c as f64) * (1.0 + 0.02 * k as f64) * (levels[k] + common).exp();
                // Official prices skip weekends; field entries on a third of the series every other day.
                let mut push = |sumber: &str, nilai: f64, weight: f64| {
                    rows.push(SilverPriceRow {
                        kunci_seri: format!("{sumber}:{kode}:{kab}:{d}"),
                        sumber: sumber.into(),
                        komoditas_kode: (*kode).into(),
                        kabupaten_kode: (*kab).into(),
                        periode: day,
                        nilai,
                        satuan: "Rp/kg".into(),
                        weight,
                        crawled_at: Utc::now(),
                    })
                };
                if d % 7 < 5 && d < 364 {
                    push("PIHPS", price, 1.0);
                }
                if k % 3 == 0 && d % 2 == 0 {
                    push("LAPANGAN", price * (1.03 + rng.next() * 0.04), 0.8);
                }
            }
        }
    }
    let weather_obs: Vec<WeatherObs> = REGENCIES
        .iter()
        .flat_map(|kab| {
            (0..365).map(move |d| WeatherObs {
                regency_code: (*kab).into(),
                date: cycle - TimeDelta::days(365 - d),
                rainfall_mm: ((d * 7 + 3) % 23) as f64,
                temp_c: 26.0 + (d % 5) as f64,
                is_forecast: false,
            })
        })
        .collect();
    let edges: Vec<RegionEdge> = REGENCIES
        .iter()
        .enumerate()
        .flat_map(|(i, a)| {
            [1, 2, 5].into_iter().map(move |step| RegionEdge {
                asal: (*a).into(),
                tujuan: REGENCIES[(i + step) % REGENCIES.len()].into(),
                jenis: "DARAT".into(),
                jarak_km: 40.0 * step as f64,
                jam_tempuh: 1.0 * step as f64,
            })
        })
        .collect();
    let context = RegionContext {
        edges,
        ..RegionContext::default()
    };

    let started = Instant::now();
    let fused = build_fused_series(&rows, cycle, 400);
    let fusion_ms = started.elapsed().as_millis();
    let weather = WeatherIndex::new(&weather_obs);
    let macro_points = BTreeMap::new();
    let started = Instant::now();
    let out = run_pipeline(&PipelineInput {
        fused: &fused.series,
        context: &context,
        weather: &weather,
        macro_points: &macro_points,
        calendar: &ml_features::calendar_index::CalendarIndex::default(),
        cycle_date: cycle,
        cycle_id: "C20261222T10Z",
        trained_at: Utc::now(),
        options: ml::backtest::ModelOptions::default(),
    });
    let pipeline_ms = started.elapsed().as_millis();
    eprintln!(
        "baris={} seri={} terbit={} ditolak={:?} pemenang={:?} fusi_ms={} pipeline_ms={} per_seri_ms={:.1}",
        rows.len(),
        fused.series.len(),
        out.published.len(),
        out.rejected,
        out.winners,
        fusion_ms,
        pipeline_ms,
        pipeline_ms as f64 / out.published.len().max(1) as f64
    );
    assert_eq!(fused.series.len(), 322);
    assert_eq!(out.published.len(), 322);
}
