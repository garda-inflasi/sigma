//! Stage 5 (`post`): builds explicit non-silent XAI summaries from the actual feature panel.

use crate::domain::explain::XaiSummary;
use crate::features::panel::BuiltFeaturePanel;
use crate::post::attribution::build_attribution_summary;

pub fn run(panel: &BuiltFeaturePanel) -> Vec<XaiSummary> {
    panel
        .rows
        .iter()
        .map(|r| {
            let eid = r.days_to_idulfitri.map(|d| d as f64);
            let features = [
                ("lag_7", r.lag_7_return),
                ("cuaca_hujan_7", r.rain_7d_sum),
                ("kal_hari_ke_idulfitri", eid),
            ];
            build_attribution_summary(&r.commodity_code, &r.regency_code, "treeshap", &features)
        })
        .collect()
}
