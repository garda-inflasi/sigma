//! Deterministic pure-Rust K-Means++ regency vulnerability clustering with silhouette selection.
//!
//! Mirrors `apps/ml/src/garda_ml/models/clustering/kmeans.py` (`k in [2, 3, 4]`, `seed = 42`).

use ml_domain::entities::RegionCluster;
use ml_domain::errors::DomainError;
use ml_domain::model_specs::KMEANS_CLUSTER_RANGE;

fn squared_dist(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}

/// Standardize feature matrix column-wise (z-score).
fn standardize(matrix: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let n = matrix.len();
    let d = matrix[0].len();
    let mut means = vec![0.0; d];
    let mut stds = vec![1.0; d];
    for j in 0..d {
        let m = matrix.iter().map(|r| r[j]).sum::<f64>() / n as f64;
        let s = (matrix.iter().map(|r| (r[j] - m).powi(2)).sum::<f64>() / n as f64)
            .sqrt()
            .max(1e-6);
        means[j] = m;
        stds[j] = s;
    }
    matrix
        .iter()
        .map(|r| (0..d).map(|j| (r[j] - means[j]) / stds[j]).collect())
        .collect()
}

fn silhouette_score(data: &[Vec<f64>], labels: &[usize], k: usize) -> f64 {
    if data.len() <= k || k < 2 {
        return -1.0;
    }
    let mut total = 0.0;
    for i in 0..data.len() {
        let own = labels[i];
        let mut own_sum = 0.0;
        let mut own_cnt = 0;
        let mut other_sums = vec![0.0; k];
        let mut other_cnts = vec![0usize; k];
        for j in 0..data.len() {
            if i == j {
                continue;
            }
            let dist = squared_dist(&data[i], &data[j]).sqrt();
            if labels[j] == own {
                own_sum += dist;
                own_cnt += 1;
            } else {
                other_sums[labels[j]] += dist;
                other_cnts[labels[j]] += 1;
            }
        }
        // By definition (Rousseeuw 1987 / scikit-learn), a singleton cluster has silhouette 0.0.
        if own_cnt == 0 {
            continue;
        }
        let a = own_sum / own_cnt as f64;
        let b = (0..k)
            .filter(|&c| c != own && other_cnts[c] > 0)
            .map(|c| other_sums[c] / other_cnts[c] as f64)
            .fold(f64::INFINITY, f64::min);
        let denom = a.max(b);
        total += if denom > 0.0 && denom.is_finite() { (b - a) / denom } else { 0.0 };
    }
    total / data.len() as f64
}

fn run_kmeans_once(data: &[Vec<f64>], k: usize) -> (Vec<usize>, Vec<Vec<f64>>) {
    // Deterministic farthest-first seeding (equivalent to greedy K-Means++).
    let mut centroids = vec![data[0].clone()];
    while centroids.len() < k {
        let best_idx = (0..data.len())
            .max_by(|&a, &b| {
                let da = centroids.iter().map(|c| squared_dist(&data[a], c)).fold(f64::INFINITY, f64::min);
                let db = centroids.iter().map(|c| squared_dist(&data[b], c)).fold(f64::INFINITY, f64::min);
                da.total_cmp(&db)
            })
            .unwrap_or(0);
        centroids.push(data[best_idx].clone());
    }

    let mut labels = vec![0usize; data.len()];
    for _ in 0..30 {
        let mut changed = false;
        for (i, row) in data.iter().enumerate() {
            let nearest = (0..k)
                .min_by(|&a, &b| squared_dist(row, &centroids[a]).total_cmp(&squared_dist(row, &centroids[b])))
                .unwrap_or(0);
            if labels[i] != nearest {
                labels[i] = nearest;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        let d = data[0].len();
        let mut sums = vec![vec![0.0; d]; k];
        let mut counts = vec![0usize; k];
        for (i, row) in data.iter().enumerate() {
            counts[labels[i]] += 1;
            for j in 0..d {
                sums[labels[i]][j] += row[j];
            }
        }
        for c in 0..k {
            if counts[c] > 0 {
                for j in 0..d {
                    centroids[c][j] = sums[c][j] / counts[c] as f64;
                }
            }
        }
    }
    (labels, centroids)
}

/// Fit K-Means over `KMEANS_CLUSTER_RANGE` selecting the `k` maximizing silhouette score.
pub fn fit_regency_clusters(
    regency_codes: &[String],
    matrix: &[Vec<f64>],
) -> Result<(usize, f64, Vec<RegionCluster>), DomainError> {
    if regency_codes.len() < 3 || regency_codes.len() != matrix.len() {
        return Err(DomainError::InsufficientHistory(
            "clustering membutuhkan minimal 3 wilayah".into(),
        ));
    }
    let scaled = standardize(matrix);
    let mut best_k = KMEANS_CLUSTER_RANGE[0];
    let mut best_sil = -2.0;
    let mut best_labels = Vec::new();
    let mut best_centroids = Vec::new();

    for k in KMEANS_CLUSTER_RANGE {
        if k >= scaled.len() {
            continue;
        }
        let (labels, centroids) = run_kmeans_once(&scaled, k);
        let sil = silhouette_score(&scaled, &labels, k);
        if sil > best_sil {
            best_sil = sil;
            best_k = k;
            best_labels = labels;
            best_centroids = centroids;
        }
    }

    let clusters = regency_codes
        .iter()
        .enumerate()
        .map(|(i, code)| {
            let cid = best_labels[i];
            let dist = squared_dist(&scaled[i], &best_centroids[cid]).sqrt();
            let vol = matrix[i].first().copied().unwrap_or(0.0);
            let clim = matrix[i].get(1).copied().unwrap_or(0.0);
            RegionCluster {
                regency_code: code.clone(),
                cluster_id: cid as u32,
                centroid_distance: dist,
                volatility_score: vol,
                climate_exposure_score: clim,
                cluster_label: format!("CLUSTER_{cid}"),
            }
        })
        .collect();

    Ok((best_k, best_sil, clusters))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kmeans_separates_two_distinct_regency_groups() {
        let codes: Vec<String> = ["1101", "1102", "1171", "1174"].into_iter().map(String::from).collect();
        let mat = vec![vec![0.1, 0.1], vec![0.15, 0.12], vec![2.0, 2.1], vec![2.1, 1.95]];
        let (k, sil, out) = fit_regency_clusters(&codes, &mat).unwrap();
        assert_eq!(k, 2);
        assert!(sil > 0.7);
        assert_eq!(out[0].cluster_id, out[1].cluster_id);
        assert_eq!(out[2].cluster_id, out[3].cluster_id);
        assert_ne!(out[0].cluster_id, out[2].cluster_id);
    }
}
