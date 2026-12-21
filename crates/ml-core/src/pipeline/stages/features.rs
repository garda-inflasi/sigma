//! Stage 2 (`features`): builds the feature panel without discarding it.

use crate::domain::cycle::CycleContext;
use crate::domain::dataset::PriceSeries;
use crate::domain::model::MlCoreError;
use crate::features::panel::{BuiltFeaturePanel, build_panel};

pub fn run(
    ctx: &CycleContext,
    series: &[PriceSeries],
    weather_samples: &[f64],
) -> Result<BuiltFeaturePanel, MlCoreError> {
    let panel = build_panel(&ctx.cycle_id, series, weather_samples);
    Ok(panel)
}
