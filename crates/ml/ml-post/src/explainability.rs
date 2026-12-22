//! Unified XAI factor attribution, efficiency-preserving probability scaling, and Indonesian narratives.
//!
//! Mirrors `apps/ml/src/garda_ml/postprocessing/explainability.py`.

use std::collections::BTreeMap;

use ml_domain::entities::{FactorAttribution, FeatureContribution};
use ml_domain::enums::FactorGroup;

const IDENTITY_FEATURES: [&str; 2] = ["komoditas_id", "cluster_id"];

/// Map a technical feature name to one of the 7 contract policy groups, or `None` for ID columns.
pub fn map_feature_group(feature_name: &str) -> Option<FactorGroup> {
    if IDENTITY_FEATURES.contains(&feature_name) {
        return None;
    }
    if feature_name.starts_with("cuaca_") {
        return Some(FactorGroup::Weather);
    }
    if feature_name.starts_with("kal_") {
        return Some(FactorGroup::Calendar);
    }
    if feature_name == "tekanan_pasokan"
        || feature_name.starts_with("makro_PERTANIAN")
        || feature_name.starts_with("makro_PERIKANAN")
        || feature_name.starts_with("makro_KEHUTANAN")
    {
        return Some(FactorGroup::Supply);
    }
    if feature_name == "tekanan_neraca" || feature_name.starts_with("makro_NERACA_EKONOMI") {
        return Some(FactorGroup::EconomicBalance);
    }
    if feature_name == "biaya_tenaga_kerja" || feature_name.starts_with("makro_TENAGA_KERJA") {
        return Some(FactorGroup::Labor);
    }
    if feature_name.starts_with("makro_KONSUMSI_PENDAPATAN") {
        return Some(FactorGroup::ConsumptionIncome);
    }
    Some(FactorGroup::FieldPriceTrend)
}

fn group_label(group: FactorGroup) -> &'static str {
    match group {
        FactorGroup::Weather => "Cuaca & iklim",
        FactorGroup::Supply => "Pasokan & produksi",
        FactorGroup::ConsumptionIncome => "Konsumsi & pendapatan",
        FactorGroup::Labor => "Biaya tenaga kerja",
        FactorGroup::EconomicBalance => "Neraca ekonomi",
        FactorGroup::FieldPriceTrend => "Tren harga lapangan",
        FactorGroup::Calendar => "Kalender & hari besar",
        FactorGroup::Balance => "Neraca pangan & stok",
        FactorGroup::Logistics => "Logistik & gangguan jalan",
        FactorGroup::Neighbours => "Rambatan wilayah tetangga",
        FactorGroup::FieldEntries => "Harga lapangan",
        FactorGroup::Trend => "Tren harga",
        FactorGroup::Macro => "Makro BPS",
    }
}

/// Indonesian label of a factor group.
pub fn factor_group_label(group: FactorGroup) -> &'static str {
    group_label(group)
}

/// Aggregate signed feature contributions into ordered policy factor groups.
pub fn aggregate_factor_groups(
    feature_names: &[String],
    values: &[f64],
    scale: f64,
    max_features: usize,
) -> Vec<FactorAttribution> {
    let mut grouped: BTreeMap<String, (FactorGroup, Vec<FeatureContribution>)> = BTreeMap::new();
    for (name, &val) in feature_names.iter().zip(values.iter()) {
        let Some(group) = map_feature_group(name) else {
            continue;
        };
        let key = format!("{group:?}");
        grouped
            .entry(key)
            .or_insert_with(|| (group, Vec::new()))
            .1
            .push(FeatureContribution {
                nama: name.clone(),
                kontribusi: val * scale,
            });
    }

    let mut out: Vec<FactorAttribution> = grouped
        .into_values()
        .map(|(group, mut fitur)| {
            let total: f64 = fitur.iter().map(|f| f.kontribusi).sum();
            fitur.sort_by(|a, b| b.kontribusi.abs().total_cmp(&a.kontribusi.abs()));
            fitur.truncate(max_features);
            FactorAttribution {
                kelompok: group,
                label: group_label(group).into(),
                kontribusi: total,
                arah: if total >= 0.0 { "NAIK" } else { "TURUN" }.into(),
                fitur,
            }
        })
        .collect();
    out.sort_by(|a, b| b.kontribusi.abs().total_cmp(&a.kontribusi.abs()));
    out
}

/// Scale raw log-odds attributions onto calibrated probability space so that:
/// `sum(result) == probability - baseline_probability` (efficiency property).
pub fn scale_to_probability_delta(raw: &[f64], probability: f64, baseline_probability: f64) -> Vec<f64> {
    let target_delta = probability - baseline_probability;
    let raw_sum: f64 = raw.iter().sum();
    if raw_sum.abs() <= 1e-12 {
        return vec![0.0; raw.len()];
    }
    let factor = target_delta / raw_sum;
    raw.iter().map(|v| v * factor).collect()
}

/// Build concise Indonesian narrative for a forecast explanation.
pub fn narrate_forecast(commodity: &str, regency: &str, top_factor: Option<&FactorAttribution>) -> String {
    match top_factor {
        Some(f) => format!(
            "Proyeksi {commodity} di wilayah {regency} paling dipengaruhi faktor {} ({:+.2} pp).",
            f.label.to_lowercase(),
            f.kontribusi
        ),
        None => format!("Proyeksi {commodity} di wilayah {regency} mengikuti pola historis."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efficiency_scaling_preserves_exact_probability_delta() {
        let raw = vec![0.4, -0.1, 0.2];
        let scaled = scale_to_probability_delta(&raw, 0.72, 0.42);
        let sum: f64 = scaled.iter().sum();
        assert!((sum - (0.72 - 0.42)).abs() < 1e-12);

        assert_eq!(map_feature_group("cuaca_hujan_7"), Some(FactorGroup::Weather));
        assert_eq!(map_feature_group("kal_is_ramadan"), Some(FactorGroup::Calendar));
        assert_eq!(map_feature_group("komoditas_id"), None);
    }
}
