#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, Utc};
use crawler_core::config::{
    BPS_70_TABLES, REGENCIES, bps_70_dataset_defs, match_aceh_bps_region,
};
use crawler_core::domain::{DataPoint, Frequency, TimeSeriesSpec};
use crawler_core::schema::{
    build_manifest, build_manifest_key, build_raw_parquet_key, compute_payload_sha256,
    decode_parquet_zstd, encode_parquet_zstd, raw_zone1_arrow_schema,
    serialize_points_to_raw_rows,
};
use crawler_core::validation::{
    CarryForwardCandidate, REASON_NON_POSITIVE, REASON_OUT_OF_BOUNDS, REASON_UNIT_MISMATCH,
    build_carry_forward_points, is_valid_weather_value, parse_decimal, validate_macro_period,
    validate_price,
};
use serde_json::json;

#[test]
fn bps_70_catalog_has_all_70_unique_entries() {
    assert_eq!(BPS_70_TABLES.len(), 70);
    let defs = bps_70_dataset_defs();
    assert_eq!(defs.len(), 70);
    let unique_names: BTreeSet<_> = defs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(unique_names.len(), 70);
    assert!(BPS_70_TABLES[69].aceh_specific_rows);
    assert_eq!(BPS_70_TABLES[68].table_type(), 3);
    assert_eq!(BPS_70_TABLES[69].table_type(), 1);
}

#[test]
fn reference_catalog_matches_aceh_strictly() {
    assert_eq!(REGENCIES.len(), 23);
    assert_eq!(match_aceh_bps_region("Kota Banda Aceh", None), Some(("1171", "Kota Banda Aceh")));
    assert_eq!(match_aceh_bps_region("Meulaboh", None), Some(("1107", "Kab. Aceh Barat")));
    assert_eq!(match_aceh_bps_region("PROV. ACEH", None), Some(("11", "Provinsi Aceh")));
    assert_eq!(match_aceh_bps_region("Jakarta Pusat", None), None);
}

#[test]
fn normalizers_and_validation_rules_match_python() {
    assert_eq!(parse_decimal(&json!("15,850")), Some(15_850.0));
    assert_eq!(parse_decimal(&json!("15.850")), Some(15_850.0));
    assert_eq!(parse_decimal(&json!("1.234,50")), Some(1_234.5));
    assert_eq!(parse_decimal(&json!("Rp 17.000")), Some(17_000.0));
    assert_eq!(parse_decimal(&json!("-")), None);

    assert_eq!(validate_price(0.0, 15_000.0, "kg", "Rp/kg"), Some(REASON_NON_POSITIVE));
    assert_eq!(validate_price(20_000_000.0, 0.0, "", ""), Some(REASON_OUT_OF_BOUNDS));
    assert_eq!(validate_price(15_000.0, 15_000.0, "gram", "Rp/kg"), Some(REASON_UNIT_MISMATCH));
    assert_eq!(validate_price(15_000.0, 15_000.0, "kg", "Rp/kg"), None);

    assert!(is_valid_weather_value("curah_hujan_harian", 12.5));
    assert!(!is_valid_weather_value("curah_hujan_harian", -1.0));
    assert!(is_valid_weather_value("suhu_rata", 27.5));
    assert!(is_valid_weather_value("kelembapan_rata", 85.0));

    let today = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let far = NaiveDate::from_ymd_opt(2028, 1, 1).expect("date");
    assert!(validate_macro_period(far, Some(today)).is_some());
    assert!(validate_macro_period(today, Some(today)).is_none());
}

#[test]
fn carry_forward_preserves_origin_and_flags_missing_history() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let prev = NaiveDate::from_ymd_opt(2026, 12, 20).expect("date");
    let mk = |key: &str| TimeSeriesSpec {
        source_code: "PIHPS".into(),
        dataset_name: "pihps_harga_pangan_harian".into(),
        collection: "raw_pangan_harian".into(),
        series_key: key.into(),
        indicator: "harga".into(),
        unit: "Rp/kg".into(),
        frequency: Frequency::Daily,
        commodity_code: Some("BRS-PRE".into()),
        regency_code: Some("1171".into()),
        source_url: "https://www.bi.go.id".into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    };
    let expected = vec![mk("A:1171"), mk("B:1171"), mk("C:1171")];
    let covered = BTreeSet::from(["A:1171".to_string()]);
    let history = BTreeMap::from([(
        "B:1171".to_string(),
        CarryForwardCandidate {
            origin_id: "origin-b".into(),
            period: prev,
            value: 16_000.0,
            validation_status: "DIVALIDASI".into(),
        },
    )]);

    let (carried, missing) = build_carry_forward_points(&expected, &covered, &history, day);
    assert_eq!(carried.len(), 1);
    assert!(carried[0].is_carried_forward);
    assert_eq!(carried[0].value, Some(16_000.0));
    assert_eq!(carried[0].attributes.get("id_asal"), Some(&json!("origin-b")));
    assert_eq!(carried[0].attributes.get("last_available_date"), Some(&json!("2026-12-20")));
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].series_key, "C:1171");
}

#[test]
fn canonical_sha256_ignores_volatile_waktu_crawl() {
    let a = json!({"b": 1, "a": 2, "waktu_crawl": "2026-01-01T00:00:00Z"});
    let b = json!({"a": 2, "b": 1, "waktu_crawl": "2026-12-21T09:00:00Z"});
    assert_eq!(compute_payload_sha256(&a).expect("sha a"), compute_payload_sha256(&b).expect("sha b"));
}

#[test]
fn parquet_zstd_18_column_roundtrip_and_keys() {
    let schema = raw_zone1_arrow_schema();
    assert_eq!(schema.fields().len(), 18);

    let key = build_raw_parquet_key("", "pihps", "PIHPS_HARGA", "2026-12-21", "run-1");
    assert_eq!(key, "sumber=PIHPS/dataset=pihps_harga/dt=2026-12-21/run_id=run-1/part-000.parquet");
    assert_eq!(build_manifest_key("", "run-1"), "_manifests/run_id=run-1.json");
    assert_eq!(build_manifest_key("raw", "run-1"), "raw/_manifests/run_id=run-1.json");

    let series = TimeSeriesSpec {
        source_code: "PIHPS".into(),
        dataset_name: "pihps_harga_pangan_harian".into(),
        collection: "raw_pangan_harian".into(),
        series_key: "BRS-PRE:1171".into(),
        indicator: "harga".into(),
        unit: "Rp/kg".into(),
        frequency: Frequency::Daily,
        commodity_code: Some("BRS-PRE".into()),
        regency_code: Some("1171".into()),
        source_url: "https://www.bi.go.id".into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    };
    let pt = DataPoint::fresh(
        series,
        NaiveDate::from_ymd_opt(2026, 12, 20).expect("date"),
        17_250.0,
        "https://www.bi.go.id",
        BTreeMap::from([("pasar_tipe".into(), json!("pasar_tradisional"))]),
    );
    let now = Utc::now();
    let rows = serialize_points_to_raw_rows(&[pt], now, "2026-12-21", "run-1", false).expect("rows");
    let bytes = encode_parquet_zstd(&rows).expect("encode");
    let decoded = decode_parquet_zstd(bytes.clone()).expect("decode");
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].kunci_seri, "BRS-PRE:1171");
    assert_eq!(decoded[0].nilai, Some(17_250.0));
    assert!(!decoded[0].is_carried_forward);

    let manifest = build_manifest(
        "run-1",
        "PIHPS",
        "pihps_harga_pangan_harian",
        "2026-12-21",
        &key,
        decoded.len(),
        bytes.len(),
        "abc",
        Some(NaiveDate::from_ymd_opt(2026, 12, 20).expect("date")),
        now,
    );
    assert_eq!(manifest.schema_version, "v1");
    assert_eq!(manifest.row_count, 1);
}
