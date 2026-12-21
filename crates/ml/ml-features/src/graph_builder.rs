//! Spatial graph construction over all 23 Aceh regencies for spillover/GNN modeling.
//!
//! Mirrors `apps/ml/src/garda_ml/features/graph_builder.py` verbatim.

use std::collections::BTreeSet;

use ml_domain::model_specs::SPATIAL_GRAPH_BANDWIDTH_KM;

/// Canonical regency centroids across all 23 Aceh kabupaten/kota.
pub const ACEH_REGENCY_COORDS: [(&str, (f64, f64)); 23] = [
    ("1101", (2.48, 96.36)), ("1102", (2.28, 97.79)), ("1103", (3.25, 97.18)),
    ("1104", (3.49, 97.81)), ("1105", (4.96, 97.76)), ("1106", (4.63, 96.84)),
    ("1107", (4.14, 96.13)), ("1108", (5.38, 95.52)), ("1109", (5.38, 95.96)),
    ("1110", (5.20, 96.70)), ("1111", (5.14, 97.27)), ("1112", (3.74, 96.84)),
    ("1113", (3.98, 97.35)), ("1114", (4.29, 98.06)), ("1115", (4.18, 96.38)),
    ("1116", (4.65, 95.59)), ("1117", (4.73, 96.87)), ("1118", (5.22, 96.25)),
    ("1171", (5.55, 95.32)), ("1172", (5.89, 95.32)), ("1173", (4.47, 97.96)),
    ("1174", (5.18, 97.15)), ("1175", (2.64, 98.00)),
];

/// Row-normalized weighted adjacency graph for regency message passing.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialGraph {
    pub nodes: Vec<String>,
    pub adjacency: Vec<Vec<f64>>,
}

pub fn regency_coords(code: &str) -> Option<(f64, f64)> {
    ACEH_REGENCY_COORDS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, c)| *c)
}

/// Great-circle Haversine distance in kilometers.
pub fn haversine_km(c1: (f64, f64), c2: (f64, f64)) -> f64 {
    let (lat1, lon1) = (c1.0.to_radians(), c1.1.to_radians());
    let (lat2, lon2) = (c2.0.to_radians(), c2.1.to_radians());
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().min(1.0).asin()
}

/// Build inverse-distance Gaussian-kernel adjacency matrix with self-loops (row-stochastic).
pub fn build_regency_graph(regency_codes: &[&str], bandwidth_km: Option<f64>) -> SpatialGraph {
    let bw = bandwidth_km.unwrap_or(SPATIAL_GRAPH_BANDWIDTH_KM);
    let nodes: Vec<String> = regency_codes
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(String::from)
        .collect();
    let n = nodes.len();
    if n == 0 {
        return SpatialGraph {
            nodes,
            adjacency: Vec::new(),
        };
    }

    let mut adjacency = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        adjacency[i][i] = 1.0;
        let Some(c1) = regency_coords(&nodes[i]) else {
            continue;
        };
        for j in 0..n {
            if i == j {
                continue;
            }
            if let Some(c2) = regency_coords(&nodes[j]) {
                let dist = haversine_km(c1, c2);
                adjacency[i][j] = (-(dist / bw).powi(2)).exp();
            }
        }
        let row_sum: f64 = adjacency[i].iter().sum();
        if row_sum > 0.0 {
            for val in &mut adjacency[i] {
                *val /= row_sum;
            }
        }
    }

    SpatialGraph { nodes, adjacency }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spatial_graph_is_row_stochastic_and_symmetric_in_distance() {
        let codes = ["1171", "1108", "1174"];
        let g = build_regency_graph(&codes, None);
        assert_eq!(g.nodes, vec!["1108", "1171", "1174"]);
        for row in &g.adjacency {
            let sum: f64 = row.iter().sum();
            assert!((sum - 1.0).abs() < 1e-12);
        }
        // Banda Aceh (1171) is much closer to Aceh Besar (1108) than Lhokseumawe (1174).
        let d_near = haversine_km(regency_coords("1171").unwrap(), regency_coords("1108").unwrap());
        let d_far = haversine_km(regency_coords("1171").unwrap(), regency_coords("1174").unwrap());
        assert!(d_near < d_far);
        assert!(g.adjacency[1][0] > g.adjacency[1][2]);
    }
}
