//! Exact path-dependent **TreeSHAP** (Lundberg et al. 2020, Algorithm 2) (`26.2`).
//! Pure-Rust implementation guaranteeing the Shapley efficiency axiom:
//! `expected_value + sum(phi) == f(x)` within floating-point precision (`< 1e-9`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ShapNode {
    Leaf {
        value: f64,
        cover: f64,
    },
    Split {
        feature: usize,
        threshold: f64,
        left: usize,
        right: usize,
        cover: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapResult {
    pub base_value: f64,
    pub prediction: f64,
    pub phi: Vec<f64>,
}

#[derive(Debug, Clone, Copy)]
struct PathElem {
    feature: i64,
    zero_frac: f64,
    one_frac: f64,
    weight: f64,
}

fn extend_path(path: &mut Vec<PathElem>, zero_frac: f64, one_frac: f64, feature: i64) {
    let depth = path.len();
    path.push(PathElem {
        feature,
        zero_frac,
        one_frac,
        weight: if depth == 0 { 1.0 } else { 0.0 },
    });
    for i in (0..depth).rev() {
        path[i + 1].weight += one_frac * path[i].weight * ((i + 1) as f64 / (depth + 1) as f64);
        path[i].weight = zero_frac * path[i].weight * ((depth - i) as f64 / (depth + 1) as f64);
    }
}

fn unwind_path(path: &mut Vec<PathElem>, idx: usize) {
    let depth = path.len() - 1;
    let one = path[idx].one_frac;
    let zero = path[idx].zero_frac;
    let mut next_one = path[depth].weight;
    if one != 0.0 {
        for j in (0..depth).rev() {
            let tmp = path[j].weight;
            path[j].weight = next_one * ((depth + 1) as f64) / ((j + 1) as f64 * one);
            next_one = tmp - path[j].weight * zero * ((depth - j) as f64) / (depth + 1) as f64;
        }
    } else {
        for j in (0..depth).rev() {
            path[j].weight = (path[j].weight * (depth + 1) as f64) / (zero * (depth - j) as f64);
        }
    }
    for j in idx..depth {
        path[j].feature = path[j + 1].feature;
        path[j].zero_frac = path[j + 1].zero_frac;
        path[j].one_frac = path[j + 1].one_frac;
    }
    path.pop();
}

fn unwound_path_sum(path: &[PathElem], idx: usize) -> f64 {
    let one = path[idx].one_frac;
    let zero = path[idx].zero_frac;
    let depth = path.len() - 1;
    let mut next_one = path[depth].weight;
    let mut total = 0.0;
    if one != 0.0 {
        for j in (0..depth).rev() {
            let tmp = next_one / ((j + 1) as f64 * one) * (depth + 1) as f64;
            total += tmp;
            next_one = path[j].weight - tmp * zero * ((depth - j) as f64) / (depth + 1) as f64;
        }
    } else {
        for j in (0..depth).rev() {
            total += (path[j].weight * (depth + 1) as f64) / (zero * (depth - j) as f64);
        }
    }
    total
}

fn node_cover(nodes: &[ShapNode], idx: usize) -> f64 {
    match nodes[idx] {
        ShapNode::Leaf { cover, .. } | ShapNode::Split { cover, .. } => cover,
    }
}

#[allow(clippy::too_many_arguments)]
fn recurse(
    nodes: &[ShapNode],
    idx: usize,
    x: &[f64],
    path: &mut Vec<PathElem>,
    phi: &mut [f64],
    pz: f64,
    po: f64,
    pi: i64,
) {
    extend_path(path, pz, po, pi);
    match nodes[idx] {
        ShapNode::Leaf { value, .. } => {
            for i in 1..path.len() {
                let w = unwound_path_sum(path, i);
                let f = path[i].feature as usize;
                phi[f] += w * (path[i].one_frac - path[i].zero_frac) * value;
            }
        }
        ShapNode::Split {
            feature,
            threshold,
            left,
            right,
            cover,
        } => {
            let val = x.get(feature).copied().unwrap_or(0.0);
            let (hot, cold) = if val <= threshold {
                (left, right)
            } else {
                (right, left)
            };
            let mut iz = 1.0;
            let mut io = 1.0;
            if let Some(pos) = path.iter().position(|e| e.feature == feature as i64) {
                iz = path[pos].zero_frac;
                io = path[pos].one_frac;
                unwind_path(path, pos);
            }
            let r_parent = cover.max(1e-12);
            let r_hot = node_cover(nodes, hot);
            let r_cold = node_cover(nodes, cold);
            recurse(nodes, hot, x, path, phi, iz * r_hot / r_parent, io, feature as i64);
            recurse(nodes, cold, x, path, phi, iz * r_cold / r_parent, 0.0, feature as i64);
        }
    }
    let last = path.len() - 1;
    unwind_path(path, last);
}

fn tree_expected_value(nodes: &[ShapNode]) -> f64 {
    let root_c = nodes.first().map_or(0.0, |_| node_cover(nodes, 0));
    if root_c <= 0.0 {
        return 0.0;
    }
    let weighted: f64 = nodes
        .iter()
        .filter_map(|n| match *n {
            ShapNode::Leaf { value, cover } => Some(value * cover),
            ShapNode::Split { .. } => None,
        })
        .sum();
    weighted / root_c
}

fn predict_tree(nodes: &[ShapNode], x: &[f64]) -> f64 {
    let mut idx = 0;
    loop {
        match nodes[idx] {
            ShapNode::Leaf { value, .. } => return value,
            ShapNode::Split {
                feature,
                threshold,
                left,
                right,
                ..
            } => {
                let v = x.get(feature).copied().unwrap_or(0.0);
                idx = if v <= threshold { left } else { right };
            }
        }
    }
}

/// Compute exact path-dependent TreeSHAP values for a single tree and sample `x`.
pub fn exact_tree_shap(nodes: &[ShapNode], n_features: usize, x: &[f64]) -> ShapResult {
    let mut phi = vec![0.0; n_features];
    let mut path = Vec::with_capacity(nodes.len() + 1);
    if !nodes.is_empty() {
        recurse(nodes, 0, x, &mut path, &mut phi, 1.0, 1.0, -1);
    }
    ShapResult {
        base_value: tree_expected_value(nodes),
        prediction: if nodes.is_empty() { 0.0 } else { predict_tree(nodes, x) },
        phi,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_tree_shap_satisfies_efficiency_axiom() {
        // Tree: if f0 <= 5.0 { if f1 <= 2.0 { 10 } else { 20 } } else { 50 }
        let nodes = vec![
            ShapNode::Split { feature: 0, threshold: 5.0, left: 1, right: 4, cover: 100.0 },
            ShapNode::Split { feature: 1, threshold: 2.0, left: 2, right: 3, cover: 60.0 },
            ShapNode::Leaf { value: 10.0, cover: 40.0 },
            ShapNode::Leaf { value: 20.0, cover: 20.0 },
            ShapNode::Leaf { value: 50.0, cover: 40.0 },
        ];
        for sample in [&[2.0, 1.0][..], &[3.0, 4.0][..], &[8.0, 1.0][..], &[9.0, 9.0][..]] {
            let res = exact_tree_shap(&nodes, 2, sample);
            let reconstructed = res.base_value + res.phi.iter().sum::<f64>();
            assert!(
                (reconstructed - res.prediction).abs() < 1e-9,
                "efficiency violated for {sample:?}: base={} + sum(phi)={} != pred={}",
                res.base_value,
                res.phi.iter().sum::<f64>(),
                res.prediction
            );
        }
    }
}
