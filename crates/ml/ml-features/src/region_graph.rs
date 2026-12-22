//! Regency graph from `v_ketetanggaan_wilayah` with day-dependent edge weights.
//!
//! `w_ij ∝ 1 / jam_tempuh` (land and sea edges merged, shortest time kept), multiplied by 0.5 when either end
//! has an active `TUTUP_TOTAL` disruption (0.75 for `TERHAMBAT`), then normalized per row. A regency without a
//! direct neighbour among the candidates falls back to its nearest candidates by shortest travel time.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use ml_domain::context::{RegionEdge, RoadDisruption};

use crate::graph_builder::{ACEH_REGENCY_COORDS, haversine_km};

/// Travel time beyond which a regency is not used as a stand-in neighbour.
pub const FALLBACK_MAX_HOURS: f64 = 12.0;
/// Stand-in neighbours taken when no direct neighbour qualifies.
pub const FALLBACK_NEIGHBOURS: usize = 2;
/// Road distance per straight-line km and speed of the centroid fallback (same as migration 000146).
const ROAD_FACTOR: f64 = 1.35;
const ROAD_SPEED_KMH: f64 = 45.0;
const CENTROID_NEIGHBOUR_KM: f64 = 75.0;

#[derive(Debug, Clone, Default)]
pub struct RegionGraph {
    /// Direct neighbours with the shortest travel time in hours.
    direct: BTreeMap<String, BTreeMap<String, f64>>,
    /// All-pairs shortest travel time in hours.
    shortest: BTreeMap<(String, String), f64>,
    /// Other regencies by increasing shortest travel time, per regency.
    nearest: BTreeMap<String, Vec<(String, f64)>>,
    disruptions: Vec<RoadDisruption>,
    /// Edges came from regency centroids because the database view was missing or empty.
    pub from_centroids: bool,
}

impl RegionGraph {
    pub fn new(edges: &[RegionEdge], disruptions: &[RoadDisruption]) -> Self {
        let mut from_centroids = false;
        let owned;
        let edges = if edges.iter().any(|e| e.jam_tempuh > 0.0) {
            edges
        } else {
            from_centroids = true;
            owned = centroid_edges();
            owned.as_slice()
        };
        let mut direct: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
        for e in edges
            .iter()
            .filter(|e| e.jam_tempuh > 0.0 && e.jam_tempuh.is_finite() && e.asal != e.tujuan)
        {
            let slot = direct
                .entry(e.asal.clone())
                .or_default()
                .entry(e.tujuan.clone())
                .or_insert(f64::INFINITY);
            *slot = slot.min(e.jam_tempuh);
        }
        let shortest = all_pairs(&direct);
        let mut nearest: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
        for ((a, b), h) in &shortest {
            if a != b {
                nearest.entry(a.clone()).or_default().push((b.clone(), *h));
            }
        }
        for list in nearest.values_mut() {
            list.sort_by(|x, y| x.1.total_cmp(&y.1).then_with(|| x.0.cmp(&y.0)));
        }
        Self {
            direct,
            shortest,
            nearest,
            disruptions: disruptions.to_vec(),
            from_centroids,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.direct.is_empty()
    }

    /// Direct neighbours and their travel time in hours.
    pub fn neighbours(&self, kab: &str) -> Vec<(&str, f64)> {
        self.direct
            .get(kab)
            .map(|m| m.iter().map(|(k, h)| (k.as_str(), *h)).collect())
            .unwrap_or_default()
    }

    pub fn travel_hours(&self, from: &str, to: &str) -> Option<f64> {
        self.shortest.get(&(from.to_string(), to.to_string())).copied()
    }

    pub fn active_disruptions(&self, kab: &str, day: NaiveDate) -> Vec<&RoadDisruption> {
        self.disruptions
            .iter()
            .filter(|d| d.kabupaten_kode == kab && d.active_on(day))
            .collect()
    }

    /// Severity-weighted number of disruptions in force (closed = 1, hindered = 0.5).
    pub fn disruption_index(&self, kab: &str, day: NaiveDate) -> f64 {
        self.active_disruptions(kab, day)
            .iter()
            .map(|d| d.tingkat.severity())
            .sum()
    }

    /// Edge multiplier of the worst disruption in force in a regency.
    pub fn disruption_factor(&self, kab: &str, day: NaiveDate) -> f64 {
        self.active_disruptions(kab, day)
            .iter()
            .map(|d| d.tingkat.edge_factor())
            .fold(1.0, f64::min)
    }

    /// Row-normalized weights of the neighbours of `kab` that `candidate` accepts, on `day`.
    pub fn weights(&self, kab: &str, day: NaiveDate, candidate: impl Fn(&str) -> bool) -> Vec<(String, f64)> {
        let own = self.disruption_factor(kab, day);
        let weight = |other: &str, hours: f64| own.min(self.disruption_factor(other, day)) / hours.max(0.1);
        let mut out: Vec<(String, f64)> = self
            .neighbours(kab)
            .into_iter()
            .filter(|(k, _)| candidate(k))
            .map(|(k, h)| (k.to_string(), weight(k, h)))
            .collect();
        if out.is_empty() {
            out = self
                .nearest
                .get(kab)
                .into_iter()
                .flatten()
                .take_while(|(_, h)| *h <= FALLBACK_MAX_HOURS)
                .filter(|(k, _)| candidate(k))
                .take(FALLBACK_NEIGHBOURS)
                .map(|(k, h)| (k.clone(), weight(k, *h)))
                .collect();
        }
        let total: f64 = out.iter().map(|(_, w)| w).sum();
        if total > 0.0 {
            for (_, w) in &mut out {
                *w /= total;
            }
        }
        out
    }

    /// Row-normalized direct-neighbour matrix over `codes` (for Moran's I); rows without a neighbour stay zero.
    pub fn weight_matrix(&self, codes: &[String], day: NaiveDate) -> Vec<Vec<f64>> {
        let index: BTreeMap<&str, usize> = codes.iter().enumerate().map(|(i, c)| (c.as_str(), i)).collect();
        codes
            .iter()
            .map(|kab| {
                let mut row = vec![0.0; codes.len()];
                let own = self.disruption_factor(kab, day);
                let mut total = 0.0;
                for (k, h) in self.neighbours(kab) {
                    if let Some(&j) = index.get(k) {
                        let w = own.min(self.disruption_factor(k, day)) / h.max(0.1);
                        row[j] = w;
                        total += w;
                    }
                }
                if total > 0.0 {
                    row.iter_mut().for_each(|v| *v /= total);
                }
                row
            })
            .collect()
    }
}

fn all_pairs(direct: &BTreeMap<String, BTreeMap<String, f64>>) -> BTreeMap<(String, String), f64> {
    let nodes: Vec<&String> = direct
        .iter()
        .flat_map(|(a, m)| std::iter::once(a).chain(m.keys()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let n = nodes.len();
    let pos: BTreeMap<&String, usize> = nodes.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let mut d = vec![vec![f64::INFINITY; n]; n];
    for (i, row) in d.iter_mut().enumerate() {
        row[i] = 0.0;
    }
    for (a, m) in direct {
        for (b, h) in m {
            if let (Some(&i), Some(&j)) = (pos.get(a), pos.get(b)) {
                d[i][j] = d[i][j].min(*h);
            }
        }
    }
    for k in 0..n {
        for i in 0..n {
            for j in 0..n {
                let via = d[i][k] + d[k][j];
                if via < d[i][j] {
                    d[i][j] = via;
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    for i in 0..n {
        for j in 0..n {
            if d[i][j].is_finite() {
                out.insert((nodes[i].clone(), nodes[j].clone()), d[i][j]);
            }
        }
    }
    out
}

/// Land edges between regency centroids closer than 75 km, used only without the database graph.
fn centroid_edges() -> Vec<RegionEdge> {
    let mut out = Vec::new();
    for (a, ca) in ACEH_REGENCY_COORDS {
        for (b, cb) in ACEH_REGENCY_COORDS {
            let km = haversine_km(ca, cb);
            if a != b && km <= CENTROID_NEIGHBOUR_KM {
                out.push(RegionEdge {
                    asal: a.into(),
                    tujuan: b.into(),
                    jenis: "DARAT".into(),
                    jarak_km: km * ROAD_FACTOR,
                    jam_tempuh: km * ROAD_FACTOR / ROAD_SPEED_KMH,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_domain::context::DisruptionLevel;

    fn edge(a: &str, b: &str, h: f64) -> [RegionEdge; 2] {
        let e = |x: &str, y: &str| RegionEdge {
            asal: x.into(),
            tujuan: y.into(),
            jenis: "DARAT".into(),
            jarak_km: h * 45.0,
            jam_tempuh: h,
        };
        [e(a, b), e(b, a)]
    }

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    #[test]
    fn weights_follow_travel_time_disruptions_and_fallback() {
        let edges: Vec<RegionEdge> = [edge("A", "B", 1.0), edge("A", "C", 2.0), edge("C", "D", 3.0)]
            .into_iter()
            .flatten()
            .collect();
        let closed = RoadDisruption {
            kode: "G".into(),
            judul: "Longsor".into(),
            jenis: "LONGSOR".into(),
            tingkat: DisruptionLevel::Closed,
            kabupaten_kode: "B".into(),
            mulai: day(10),
            selesai: Some(day(12)),
            aktif: false,
        };
        let g = RegionGraph::new(&edges, &[closed]);
        let w = g.weights("A", day(1), |_| true);
        assert_eq!(
            w,
            vec![("B".to_string(), 2.0 / 3.0), ("C".to_string(), 1.0 / 3.0)]
        );
        // B is closed: its weight halves before normalizing (0.5 vs 0.5).
        let w = g.weights("A", day(11), |_| true);
        assert!((w[0].1 - 0.5).abs() < 1e-12 && (w[1].1 - 0.5).abs() < 1e-12);
        assert_eq!(g.disruption_index("B", day(11)), 1.0);
        assert_eq!(g.disruption_index("B", day(13)), 0.0);
        // D has no direct neighbour with data except through C: falls back to the nearest by time.
        let w = g.weights("D", day(1), |k| k == "A");
        assert_eq!(w, vec![("A".to_string(), 1.0)]);
        assert_eq!(g.travel_hours("B", "D"), Some(6.0));
        let m = g.weight_matrix(&["A".into(), "B".into(), "D".into()], day(1));
        assert_eq!(m[0], vec![0.0, 1.0, 0.0]);
        assert_eq!(m[2], vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn centroid_fallback_links_banda_aceh_and_aceh_besar() {
        let g = RegionGraph::new(&[], &[]);
        assert!(g.from_centroids);
        assert!(g.neighbours("1171").iter().any(|(k, _)| *k == "1108"));
    }
}
