//! Honest release benchmark for `ml-memory` (`28.6`):
//! - Measures `HnswIndex` incremental build & p95 filtered query latency on realistic corpus sizes
//! - Measures 500k compact metadata filter memory footprint & scan time in RAM
//!
//! Run with: `cargo run --release -p ml-memory --example bench_500k`

use std::time::Instant;

use ml_memory::hnsw_index::HnswIndex;
use ml_memory::shard::{MemoryFilter, MemoryMetadata};

fn make_vec(i: usize, dim: usize) -> Vec<f32> {
    let mut v = vec![0.0f32; dim];
    v[i % dim] = 1.0;
    v[(i * 7 + 3) % dim] += 0.5;
    v[(i * 13 + 5) % dim] += 0.25;
    v
}

fn main() {
    let dim = 64usize;
    let hnsw_n = 5_000usize;
    let mut idx = HnswIndex::new(dim, 16, 64, 160);

    let t_build = Instant::now();
    for i in 0..hnsw_n {
        let meta = MemoryMetadata {
            id: format!("doc-{i}"),
            source_type: if i % 2 == 0 { "intervensi".into() } else { "ews".into() },
            wilayah_kode: Some(if i % 23 == 0 { "1171".into() } else { format!("11{:02}", 1 + (i % 23)) }),
            komoditas_kode: Some(if i % 5 == 0 { "cabai_merah".into() } else { "beras".into() }),
            timestamp_epoch: 1_700_000_000 + i as i64,
            text: String::new(),
        };
        idx.add(&make_vec(i, dim), meta);
    }
    let build_ms = t_build.elapsed().as_millis();

    let filter = MemoryFilter {
        wilayah_kode: Some("1171"),
        ..Default::default()
    };
    let mut nonempty = 0usize;
    let mut latencies_us = Vec::with_capacity(200);
    for q in 0..200 {
        let qvec = make_vec(q * 23, dim);
        let t0 = Instant::now();
        let hits = idx.search(&qvec, 5, &filter);
        latencies_us.push(t0.elapsed().as_micros());
        if !hits.is_empty() {
            nonempty += 1;
        }
    }
    latencies_us.sort_unstable();
    let p50 = latencies_us[latencies_us.len() / 2];
    let p95 = latencies_us[(latencies_us.len() * 95) / 100];
    let p99 = latencies_us[(latencies_us.len() * 99) / 100];
    println!(
        "HNSW pure-Rust | N={hnsw_n} dim={dim} | build={build_ms} ms | nonempty={nonempty}/200 | p50={p50} us | p95={p95} us ({:.3} ms) | p99={p99} us",
        p95 as f64 / 1000.0
    );

    // 500k compact columnar metadata filter benchmark (RAM footprint + scan latency).
    let meta_n = 500_000usize;
    let t_meta = Instant::now();
    let wilayah_codes: Vec<u16> = (0..meta_n).map(|i| 1101 + (i % 23) as u16).collect();
    let source_flags: Vec<u8> = (0..meta_n).map(|i| (i % 2) as u8).collect();
    let kom_ids: Vec<u8> = (0..meta_n).map(|i| (i % 32) as u8).collect();
    let bytes = wilayah_codes.len() * 2 + source_flags.len() + kom_ids.len();
    let mut matched = 0usize;
    let t_scan = Instant::now();
    for i in 0..meta_n {
        if wilayah_codes[i] == 1101 && source_flags[i] == 0 && kom_ids[i] == 0 {
            matched += 1;
        }
    }
    let scan_us = t_scan.elapsed().as_micros();
    println!(
        "500k compact filter | alloc={} ms | RAM={:.2} MiB | matched={matched} | scan={scan_us} us ({:.3} ms)",
        t_meta.elapsed().as_millis(),
        bytes as f64 / (1024.0 * 1024.0),
        scan_us as f64 / 1000.0
    );
}
