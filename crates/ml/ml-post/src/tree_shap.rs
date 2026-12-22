//! Exact path-dependent **TreeSHAP** (Lundberg et al. 2020, Algorithm 2) (`26.2`).
//! Pure-Rust implementation guaranteeing the Shapley efficiency axiom:
//! `expected_value + sum(phi) == f(x)` within floating-point precision (`< 1e-9`).

use ml_models::boosting::QuantileBooster;
use ml_models::trees::{RegressionTree, TreeNode};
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

/// One node of Algorithm 2. Every node works on its own copy of the path, as in the reference
/// implementation: unwinding a feature that repeats lower in the tree must not change the parent's path.
#[allow(clippy::too_many_arguments)]
fn recurse(
    nodes: &[ShapNode],
    idx: usize,
    x: &[f64],
    parent: &[PathElem],
    phi: &mut [f64],
    pz: f64,
    po: f64,
    pi: i64,
) {
    let mut path = parent.to_vec();
    extend_path(&mut path, pz, po, pi);
    match nodes[idx] {
        ShapNode::Leaf { value, .. } => {
            for i in 1..path.len() {
                let w = unwound_path_sum(&path, i);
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
                unwind_path(&mut path, pos);
            }
            let r_parent = cover.max(1e-12);
            let r_hot = node_cover(nodes, hot);
            let r_cold = node_cover(nodes, cold);
            recurse(
                nodes,
                hot,
                x,
                &path,
                phi,
                iz * r_hot / r_parent,
                io,
                feature as i64,
            );
            recurse(
                nodes,
                cold,
                x,
                &path,
                phi,
                iz * r_cold / r_parent,
                0.0,
                feature as i64,
            );
        }
    }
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
    if !nodes.is_empty() {
        recurse(nodes, 0, x, &[], &mut phi, 1.0, 1.0, -1);
    }
    ShapResult {
        base_value: tree_expected_value(nodes),
        prediction: if nodes.is_empty() {
            0.0
        } else {
            predict_tree(nodes, x)
        },
        phi,
    }
}

/// Same tree in the node form TreeSHAP walks.
pub fn shap_nodes(tree: &RegressionTree) -> Vec<ShapNode> {
    tree.nodes
        .iter()
        .map(|n| match *n {
            TreeNode::Leaf { value, cover } => ShapNode::Leaf { value, cover },
            TreeNode::Split {
                feature,
                threshold,
                left,
                right,
                cover,
            } => ShapNode::Split {
                feature,
                threshold,
                left,
                right,
                cover,
            },
        })
        .collect()
}

/// Exact TreeSHAP of a boosted model: `base_value + sum(phi) == model.predict_one(x)`.
pub fn booster_shap(model: &QuantileBooster, x: &[f64]) -> ShapResult {
    let mut phi = vec![0.0; model.n_features];
    let mut base = model.init_value;
    for tree in &model.trees {
        let r = exact_tree_shap(&shap_nodes(tree), model.n_features, x);
        base += model.learning_rate * r.base_value;
        for (p, v) in phi.iter_mut().zip(&r.phi) {
            *p += model.learning_rate * v;
        }
    }
    ShapResult {
        base_value: base,
        prediction: model.predict_one(x),
        phi,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_models::boosting::BoosterParams;

    #[test]
    fn booster_shap_values_add_up_to_the_prediction() {
        let x: Vec<Vec<f64>> = (0..300)
            .map(|i| vec![(i % 9) as f64, ((i * 7) % 13) as f64, (i % 2) as f64])
            .collect();
        let y: Vec<f64> = x
            .iter()
            .map(|r| 0.3 * r[0] - 0.1 * r[1] + if r[2] > 0.5 { 1.0 } else { 0.0 })
            .collect();
        let model = QuantileBooster::fit(&x, &y, 0.5, BoosterParams::default()).unwrap();
        for row in x.iter().step_by(37) {
            let r = booster_shap(&model, row);
            let total = r.base_value + r.phi.iter().sum::<f64>();
            assert!((total - r.prediction).abs() < 1e-9, "{total} vs {}", r.prediction);
            assert!((r.prediction - model.predict_one(row)).abs() < 1e-12);
        }
        // The binary feature matters most for a row where it is on.
        let r = booster_shap(&model, &[4.0, 6.0, 1.0]);
        assert!(r.phi[2] > 0.0 && r.phi[2].abs() > r.phi[1].abs(), "{:?}", r.phi);
    }

    #[test]
    fn repeated_feature_on_a_path_keeps_efficiency() {
        // if f0 <= 5 { if f0 <= 2 { 1 } else { if f1 <= 0 { 3 } else { 4 } } } else { 9 }
        let nodes = vec![
            ShapNode::Split {
                feature: 0,
                threshold: 5.0,
                left: 1,
                right: 6,
                cover: 100.0,
            },
            ShapNode::Split {
                feature: 0,
                threshold: 2.0,
                left: 2,
                right: 3,
                cover: 70.0,
            },
            ShapNode::Leaf {
                value: 1.0,
                cover: 30.0,
            },
            ShapNode::Split {
                feature: 1,
                threshold: 0.0,
                left: 4,
                right: 5,
                cover: 40.0,
            },
            ShapNode::Leaf {
                value: 3.0,
                cover: 25.0,
            },
            ShapNode::Leaf {
                value: 4.0,
                cover: 15.0,
            },
            ShapNode::Leaf {
                value: 9.0,
                cover: 30.0,
            },
        ];
        for sample in [
            &[1.0, 1.0][..],
            &[3.0, -1.0][..],
            &[3.0, 1.0][..],
            &[7.0, 0.0][..],
        ] {
            let res = exact_tree_shap(&nodes, 2, sample);
            let total = res.base_value + res.phi.iter().sum::<f64>();
            assert!(
                (total - res.prediction).abs() < 1e-9,
                "{sample:?}: {total} != {}",
                res.prediction
            );
        }
    }

    #[test]
    fn exact_tree_shap_satisfies_efficiency_axiom() {
        // Tree: if f0 <= 5.0 { if f1 <= 2.0 { 10 } else { 20 } } else { 50 }
        let nodes = vec![
            ShapNode::Split {
                feature: 0,
                threshold: 5.0,
                left: 1,
                right: 4,
                cover: 100.0,
            },
            ShapNode::Split {
                feature: 1,
                threshold: 2.0,
                left: 2,
                right: 3,
                cover: 60.0,
            },
            ShapNode::Leaf {
                value: 10.0,
                cover: 40.0,
            },
            ShapNode::Leaf {
                value: 20.0,
                cover: 20.0,
            },
            ShapNode::Leaf {
                value: 50.0,
                cover: 40.0,
            },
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
