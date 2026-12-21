//! Walk-forward holdout comparison (`28.6`): O(1) incremental `.safetensors` update
//! vs full batch retrain on a 420-day seasonal+trend price series.

use std::time::Instant;

use ml_domain::constants::INFERENCE_SEASON_PERIOD;
use ml_incremental::state::IncrementalSmoothingState;

fn make_series(len: usize) -> Vec<f64> {
    (0..len)
        .map(|i| {
            let t = i as f64;
            15_000.0 + t * 8.5 + (t * 2.0 * std::f64::consts::PI / 7.0).sin() * 240.0
        })
        .collect()
}

fn fresh_state(initial_level: f64) -> IncrementalSmoothingState {
    IncrementalSmoothingState {
        alpha: 0.35,
        beta: 0.08,
        gamma: 0.25,
        phi: 0.96,
        level: initial_level,
        trend: 8.0,
        season: [0.0; INFERENCE_SEASON_PERIOD],
        step_index: 0,
    }
}

fn mape(actual: &[f64], pred: &[f64]) -> f64 {
    actual
        .iter()
        .zip(pred.iter())
        .map(|(a, p)| ((a - p) / a.max(1.0)).abs() * 100.0)
        .sum::<f64>()
        / actual.len() as f64
}

#[test]
fn incremental_state_matches_full_retrain_accuracy_and_roundtrips_safetensors() {
    let series = make_series(420);
    let split_base = 350;
    let split_holdout = 390;
    let holdout = &series[split_holdout..];

    // Full batch pass from scratch over all 390 observations.
    let t_full = Instant::now();
    let mut full_state = fresh_state(series[0]);
    for &y in &series[1..split_holdout] {
        full_state.update_one(y).expect("full update");
    }
    let full_pred: Vec<f64> = (1..=holdout.len()).map(|h| full_state.forecast(h)).collect();
    let full_ns = t_full.elapsed().as_nanos();

    // Base state saved to `.safetensors` at `split_base`, then updated ONLY on the 40 delta rows.
    let mut base_state = fresh_state(series[0]);
    for &y in &series[1..split_base] {
        base_state.update_one(y).expect("base update");
    }
    let blob = base_state.to_safetensors_bytes().expect("encode safetensors");

    let t_inc = Instant::now();
    let mut reloaded =
        IncrementalSmoothingState::from_safetensors_bytes(&blob).expect("decode safetensors");
    for &y in &series[split_base..split_holdout] {
        reloaded.update_one(y).expect("delta update");
    }
    let inc_pred: Vec<f64> = (1..=holdout.len()).map(|h| reloaded.forecast(h)).collect();
    let inc_ns = t_inc.elapsed().as_nanos();

    let mape_full = mape(holdout, &full_pred);
    let mape_inc = mape(holdout, &inc_pred);
    eprintln!(
        "PARITY 28.6 | mape_full={mape_full:.4}% ({full_ns} ns) | mape_inc={mape_inc:.4}% ({inc_ns} ns) | blob={}B",
        blob.len()
    );
    assert!(
        (mape_full - mape_inc).abs() < 1e-9,
        "incremental update must match full pass verbatim: full={mape_full:.6} vs inc={mape_inc:.6}"
    );
    assert!(mape_inc < 5.0);
}
