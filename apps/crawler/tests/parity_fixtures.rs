#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::PathBuf;

use bytes::Bytes;
use chrono::{NaiveDate, Utc};
use crawler::adapters::bapanas::parse_bapanas_panel;
use crawler::adapters::bmkg::parse_bmkg_forecast;
use crawler::adapters::bps::{decode_bps_table_token, parse_bps_payload, strip_bps_key};
use crawler::adapters::bps_html_table::parse_html_table_records;
use crawler::adapters::djpk::parse_djpk_apbd_payload;
use crawler::adapters::open_meteo::parse_open_meteo_archive;
use crawler::adapters::pihps::parse_pihps_grid;
use crawler::storage::Zone1ParquetWriter;
use crawler_core::config::BPS_70_TABLES;
use crawler_core::config::reference_catalog::regency_by_code;
use crawler_core::config::source_specs::{bps_datasets, bps_indicator_specs};
use serde_json::{Value, json};

fn fixture_json(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("gagal membaca fixture {}: {e}", path.display()));
    serde_json::from_str(&raw).expect("valid fixture JSON")
}

#[test]
fn pihps_fixture_parses_and_ml_data_decodes_zone1_parquet() {
    let payload = fixture_json("pihps_grid_banda_aceh.json");
    let parsed = parse_pihps_grid(&payload, "1171", 1, "https://www.bi.go.id").expect("parse");
    // 10 mapped commodities x 4 non-dash dates (17/11 is "-")
    assert!(parsed.points.len() >= 36, "expected >=36 points, got {}", parsed.points.len());
    assert!(parsed.points.iter().all(|p| p.series.source_code == "PIHPS"));
    assert!(parsed.points.iter().all(|p| p.value.is_some_and(|v| v > 0.0)));

    // Verify Zone 1 18-col Parquet ZSTD can be read directly by `ml-data::decode_raw_prices_parquet`!
    let rows = crawler_core::schema::serialize_points_to_raw_rows(
        &parsed.points,
        Utc::now(),
        "2026-11-24",
        "parity-run-1",
        false,
    )
    .expect("serialize");
    let pq_bytes = crawler_core::schema::encode_parquet_zstd(&rows).expect("encode zstd");
    let ml_records = ml_data::medallion::decode_raw_prices_parquet(Bytes::from(pq_bytes))
        .expect("ml-data must decode 18-col Zone 1 Parquet directly");
    assert_eq!(ml_records.len(), parsed.points.len());
    assert_eq!(ml_records[0].sumber, "PIHPS");
    assert_eq!(ml_records[0].kabupaten_kode.as_deref(), Some("1171"));
    assert_eq!(ml_records[0].jenis_data, "REALISASI");
}

#[test]
fn bmkg_fixture_aggregates_only_complete_days() {
    let payload = fixture_json("bmkg_banda_aceh.json");
    let day = NaiveDate::from_ymd_opt(2026, 11, 24).expect("date");
    let parsed = parse_bmkg_forecast(&payload, "11.71.01.2001", "1171", day, "https://api.bmkg.go.id")
        .expect("parse");
    // 2026-11-24 has only 5 slots (rejected as incomplete); 25 & 26 have 8 slots each x 3 indicators = 6 points.
    assert_eq!(parsed.points.len(), 6);
    assert_eq!(parsed.rejected_counts.get("hari_tidak_lengkap"), Some(&1));
    assert!(parsed.points.iter().all(|p| p.attributes.get("jenis_data") == Some(&json!("PRAKIRAAN"))));
}

#[test]
fn bmkg_current_endpoint_parses_and_reports_missing_rainfall() {
    // Captured from https://www.bmkg.go.id/publik/cuaca/11.71.01.2001, the 301 target of the old API.
    let payload = fixture_json("bmkg_publik_cuaca_banda_aceh.json");
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let parsed = parse_bmkg_forecast(&payload, "11.71.01.2001", "1171", day, "https://www.bmkg.go.id")
        .expect("parse");
    // Two complete days x (temperature, humidity); the endpoint no longer sends `tp` (rainfall).
    assert_eq!(parsed.points.len(), 4);
    assert!(parsed.points.iter().all(|p| p.series.indicator != "curah_hujan_harian"));
    assert_eq!(parsed.rejected_counts.get("curah_hujan_tidak_disediakan"), Some(&2));
}

#[test]
fn open_meteo_fixture_filters_null_and_negative_rain() {
    let payload = fixture_json("open_meteo_arsip_format_dokumentasi.json");
    let reg = regency_by_code("1171").expect("1171");
    let parsed = parse_open_meteo_archive(&payload, reg, "https://archive-api.open-meteo.com")
        .expect("parse");
    assert_eq!(parsed.rejected_counts.get("curah_hujan_tidak_wajar"), Some(&1));
    assert!(parsed.points.len() >= 8);
}

#[test]
fn bps_fixture_parses_and_filters_unknown_region() {
    let payload = fixture_json("bps_inflasi_yoy_2025.json");
    let ds = bps_datasets()
        .into_iter()
        .find(|d| d.name == "bps_inflasi")
        .expect("bps_inflasi");
    let spec = &bps_indicator_specs("bps_inflasi")[0];
    let parsed = parse_bps_payload(&payload, &ds, spec, "https://webapi.bps.go.id/v1/api").expect("parse");
    assert!(!parsed.points.is_empty());
    assert!(parsed.rejected_counts.get("wilayah_tak_terpetakan").copied().unwrap_or(0) >= 1);
    assert_eq!(decode_bps_table_token("MjI0NSMy").expect("token"), ("2245".into(), "2".into()));
    assert!(!strip_bps_key("https://webapi.bps.go.id/v1/api/list/key/SECRET123/foo").contains("SECRET123"));
}

#[test]
fn bapanas_djpk_and_bps_html_table_parsers_work() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let bp = json!({
        "data": [
            {"name": "Beras Premium", "kabupaten_kode": "1171", "today": "16.000", "date": "2026-12-21"},
            {"name": "Unknown", "today": "1000"}
        ]
    });
    let bp_out = parse_bapanas_panel(&bp, day, "https://panelharga.badanpangan.go.id", "1171").expect("parse");
    assert_eq!(bp_out.points.len(), 1);
    assert_eq!(bp_out.points[0].series.commodity_code.as_deref(), Some("BRS-PRE"));

    let djpk = json!({
        "data": [{"uraian": "Belanja Pegawai", "realisasi": "1.500.000,50"}]
    });
    let djpk_out = parse_djpk_apbd_payload(&djpk, 2025, "01", "09", "https://djpk.kemenkeu.go.id").expect("parse");
    assert_eq!(djpk_out.points.len(), 1);
    assert_eq!(djpk_out.points[0].series.regency_code.as_deref(), Some("1171"));

    let html = r#"<table><thead><tr><th rowspan="2">Wilayah</th><th colspan="2">2025</th></tr><tr><th>Januari</th><th>Februari</th></tr></thead><tbody><tr><td>Kota Banda Aceh</td><td>117,80</td><td>-</td></tr><tr><td>Jakarta Selatan</td><td>110,00</td><td>111,00</td></tr></tbody></table>"#;
    let (recs, total) = parse_html_table_records(html, &BPS_70_TABLES[0], "2026-12-21T00:00:00Z", Some(2025)).expect("html");
    assert_eq!(total, 2);
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].kode_bps, "1171");
    assert_eq!(recs[0].nilai, Some(117.8));
    assert_eq!(recs[1].nilai, None);
}

#[tokio::test]
async fn zone1_writer_enforces_append_only_no_overwrite() {
    let tmp = std::env::temp_dir().join(format!("garda-crawler-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let writer = Zone1ParquetWriter::local_only(&tmp, "data-raw", "");

    let payload = fixture_json("pihps_grid_banda_aceh.json");
    let parsed = parse_pihps_grid(&payload, "1171", 1, "https://www.bi.go.id").expect("parse");
    let res = writer
        .write_run("immutable-run-1", "PIHPS", "pihps_harga_pangan_harian", "2026-12-21", Utc::now(), &parsed.points, false)
        .await
        .expect("first write");
    assert_eq!(res.row_count, parsed.points.len());
    assert!(res.parquet_key.starts_with("sumber=PIHPS/"));

    // Second write with identical run_id MUST fail (immutable append-only).
    let dup = writer
        .write_run("immutable-run-1", "PIHPS", "pihps_harga_pangan_harian", "2026-12-21", Utc::now(), &parsed.points, false)
        .await;
    assert!(dup.is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}
