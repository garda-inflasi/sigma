use bytes::Bytes;
use chrono::{NaiveDate, Utc};
use ml_data::artifact_store::{AsyncObjectStore, S3ObjectStore, sha256_hex};
use ml_data::medallion::{decode_raw_prices_parquet, encode_raw_prices_parquet};
use ml_data::schemas::RawPriceRecord;
use ml_domain::enums::SourceStatus;

#[tokio::test]
async fn cloudflare_r2_parquet_zstd_and_cas_roundtrip() {
    // Resolved like the services, so tests write to this environment's bucket and no other.
    let env = kernel::S3Env::from_process_env().expect("pengaturan S3 tidak valid");
    if !env.is_configured() {
        eprintln!("skip r2_roundtrip: S3_* tidak disetel");
        return;
    }
    let store = S3ObjectStore::build(
        &env.endpoint,
        &env.region,
        &env.bucket,
        env.access_key_id.expose(),
        env.secret_access_key.expose(),
        env.endpoint.starts_with("http://"),
    )
    .expect("build S3ObjectStore");

    let day = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
    let probe_id = format!("{}", Utc::now().timestamp_millis());
    let key = format!("_healthcheck/mlv2-m1-{probe_id}/part-000.parquet");
    let manifest_key = format!("_healthcheck/mlv2-m1-{probe_id}/manifest.json");

    let rows = vec![RawPriceRecord {
        record_id: format!("PIHPS:probe:{probe_id}"),
        sumber: "PIHPS".into(),
        dataset: "harga_pangan_harian".into(),
        kunci_seri: "CBM-KRT:1171".into(),
        indikator: "harga".into(),
        komoditas_kode: Some("CBM-KRT".into()),
        kabupaten_kode: Some("1171".into()),
        satuan: "Rp/kg".into(),
        frekuensi: "HARIAN".into(),
        periode: day,
        nilai: Some(43_000.0),
        is_carried_forward: false,
        last_available_date: Some(day),
        crawled_at: Utc::now(),
        crawl_date: "2026-06-30".into(),
        source_status: SourceStatus::Fresh,
        run_id: probe_id.clone(),
        jenis_data: "HISTORIS".into(),
        status_validasi: None,
    }];

    // 1. Upload zstd Parquet & verify SHA-256 on download.
    let parquet_bytes = encode_raw_prices_parquet(&rows).expect("encode parquet");
    let expected_sha = sha256_hex(&parquet_bytes);
    store.put_bytes(&key, parquet_bytes).await.expect("upload parquet");

    let verified = store
        .get_verified(&key, &expected_sha)
        .await
        .expect("verified download");
    let decoded = decode_raw_prices_parquet(verified).expect("decode parquet");
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].nilai, Some(43_000.0));

    // 2. Test ETag CAS manifest create -> conflict -> update.
    let tag1 = store
        .put_manifest_cas(&manifest_key, Bytes::from_static(b"{\"v\":1}"), None)
        .await
        .expect("cas create");
    assert!(
        store
            .put_manifest_cas(&manifest_key, Bytes::from_static(b"{\"v\":2}"), None)
            .await
            .is_err()
    );
    let _tag2 = store
        .put_manifest_cas(&manifest_key, Bytes::from_static(b"{\"v\":2}"), Some(&tag1))
        .await
        .expect("cas update");

    // 3. Cleanup probe objects.
    store.delete_key(&key).await.expect("cleanup parquet");
    store.delete_key(&manifest_key).await.expect("cleanup manifest");
}
