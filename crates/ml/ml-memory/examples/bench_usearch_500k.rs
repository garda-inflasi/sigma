//! Full **500,000-vector** release benchmark for native C++ `usearch` `.usearch` HNSW `mmap` (`28.6`).
//!
//! Run with:
//!   cargo run --release -p ml-memory --features usearch --example bench_usearch_500k
//! Optional env: `USEARCH_N` (default 500000), `USEARCH_DIM` (default 128), `USEARCH_QUANT` (`i8` or `f16`).

use std::time::Instant;

use ml_memory::usearch_index::{USearchIndex, USearchQuant};

fn fill_pseudo_vec(seed: u64, out: &mut [f32]) {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
    for v in out.iter_mut() {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        let r = ((x.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 40) as f32 / (1u32 << 24) as f32;
        *v = r * 2.0 - 1.0;
    }
}

fn main() {
    let n: usize = std::env::var("USEARCH_N")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(500_000);
    let dim: usize = std::env::var("USEARCH_DIM")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(128);
    let quant = match std::env::var("USEARCH_QUANT")
        .unwrap_or_else(|_| "i8".into())
        .to_ascii_lowercase()
        .as_str()
    {
        "f16" => USearchQuant::F16,
        _ => USearchQuant::I8,
    };

    let idx = USearchIndex::new(dim, quant, 16, 64, 64).expect("create usearch index");
    idx.reserve(n).expect("reserve");

    let mut vec_buf = vec![0.0f32; dim];
    let t_build = Instant::now();
    for i in 0..n {
        fill_pseudo_vec(i as u64, &mut vec_buf);
        idx.add(i as u64, &vec_buf).expect("add vector");
    }
    let build_s = t_build.elapsed().as_secs_f64();

    let path = std::env::temp_dir().join(format!("garda_bench_{n}_{dim}_{}.usearch", quant.label()));
    let t_save = Instant::now();
    idx.save(&path).expect("save .usearch");
    let save_ms = t_save.elapsed().as_millis();
    let file_bytes = std::fs::metadata(&path).expect("stat .usearch").len();
    drop(idx);

    let t_mmap = Instant::now();
    let viewed = USearchIndex::view_mmap(&path, dim, quant, 64).expect("view mmap");
    let mmap_ms = t_mmap.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(viewed.size(), n);

    // Compact RAM filter columns for 500k vectors (~4 bytes/row).
    let wilayah_codes: Vec<u16> = (0..n).map(|i| 1101 + (i % 23) as u16).collect();
    let filter_ram_mib = (wilayah_codes.len() * 2) as f64 / (1024.0 * 1024.0);

    // Unfiltered ANN search benchmark (500 queries).
    let queries = 500usize;
    let mut lats_us = Vec::with_capacity(queries);
    let mut nonempty = 0usize;
    for q in 0..queries {
        fill_pseudo_vec((q * 997 + 13) as u64, &mut vec_buf);
        let t0 = Instant::now();
        let hits = viewed.search(&vec_buf, 10).expect("search");
        lats_us.push(t0.elapsed().as_micros());
        if !hits.is_empty() {
            nonempty += 1;
        }
    }
    lats_us.sort_unstable();
    let p50 = lats_us[queries / 2] as f64 / 1000.0;
    let p95 = lats_us[(queries * 95) / 100] as f64 / 1000.0;
    let p99 = lats_us[(queries * 99) / 100] as f64 / 1000.0;

    // Pre-filtered ANN search benchmark (200 queries, ~4.3% selectivity: 1 of 23 kabupaten).
    let f_queries = 200usize;
    let mut f_lats_us = Vec::with_capacity(f_queries);
    let mut f_nonempty = 0usize;
    for q in 0..f_queries {
        fill_pseudo_vec((q * 7919 + 7) as u64, &mut vec_buf);
        let t0 = Instant::now();
        let hits = viewed
            .search_filtered(&vec_buf, 10, |key| wilayah_codes[key as usize] == 1105)
            .expect("filtered search");
        f_lats_us.push(t0.elapsed().as_micros());
        if !hits.is_empty() {
            f_nonempty += 1;
        }
    }
    f_lats_us.sort_unstable();
    let fp50 = f_lats_us[f_queries / 2] as f64 / 1000.0;
    let fp95 = f_lats_us[(f_queries * 95) / 100] as f64 / 1000.0;
    let fp99 = f_lats_us[(f_queries * 99) / 100] as f64 / 1000.0;

    println!(
        "USEARCH MMAP | N={n} dim={dim} quant={} | build={build_s:.2}s | save={save_ms}ms | file={:.2} MiB | mmap_load={mmap_ms:.2} ms | filter_RAM={filter_ram_mib:.2} MiB",
        quant.label(),
        file_bytes as f64 / (1024.0 * 1024.0)
    );
    println!(
        "  UNFILTERED (k=10, {nonempty}/{queries} hits): p50={p50:.3} ms | p95={p95:.3} ms | p99={p99:.3} ms"
    );
    println!(
        "  FILTERED   (k=10, ~4.3% sel, {f_nonempty}/{f_queries} hits): p50={fp50:.3} ms | p95={fp95:.3} ms | p99={fp99:.3} ms"
    );

    let _ = std::fs::remove_file(&path);
}
