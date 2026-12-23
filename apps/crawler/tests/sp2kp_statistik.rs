//! The three SP2KP statistics datasets, on trimmed answers of the real site.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use chrono::NaiveDate;
use crawler::adapters::sp2kp::statistik::{parse_master, parse_report};
use crawler::adapters::sp2kp::tabulasi::parse_tabulation;
use crawler::adapters::sp2kp::{Sp2kpKemendagAdapter, StatisticsSettings};
use crawler::config::{parse_commodity_type, parse_tableau_view};
use crawler::polite_http::{PoliteHttpClient, PoliteHttpConfig, redact_secrets};
use crawler_core::config::reference_catalog::sp2kp_to_bps;
use crawler_core::config::source_specs::is_archive_only;
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, HttpSession, HttpTransport, SourceAdapter,
};
use crawler_core::incremental::dedup_points;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const MARKET: &str = "sp2kp_harga_pasar_aceh";
const VARIANT: &str = "sp2kp_harga_variant_aceh";
const TABULATION: &str = "sp2kp_tabulasi_harga_aceh";
const TICKET: &str = "TIKETRAHASIA:abc";
const COOKIE: &str = "workgroup_session_id=KUKIRAHASIA";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/sp2kp/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture")
}

fn json_of(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).expect("json")
}

fn date(text: &str) -> NaiveDate {
    text.parse().expect("date")
}

/// Replays the site; `answer` may override any address.
struct Site {
    calls: Mutex<Vec<(String, BTreeMap<String, String>)>>,
    overrides: Vec<(&'static str, Value)>,
    /// Answers of the CSV address in turn; the last one repeats.
    csv: Mutex<Vec<Result<String, CrawlerError>>>,
    ticket: &'static str,
}

impl Site {
    fn new() -> Self {
        Self {
            calls: Mutex::default(),
            overrides: Vec::new(),
            csv: Mutex::new(vec![Ok(fixture("tabulasi.csv"))]),
            ticket: TICKET,
        }
    }

    fn with(mut self, path: &'static str, answer: Value) -> Self {
        self.overrides.push((path, answer));
        self
    }

    fn csv(self, answers: Vec<Result<String, CrawlerError>>) -> Self {
        Self {
            csv: Mutex::new(answers),
            ..self
        }
    }

    fn answer(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError> {
        let params = params
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        self.calls.lock().expect("lock").push((url.into(), params));
        if let Some((_, v)) = self.overrides.iter().find(|(path, _)| url.ends_with(path)) {
            return match v.as_str() {
                Some("CAPTCHA") => Err(CrawlerError::AntiBotChallenge("BLOCKED_CAPTCHA: uji".into())),
                Some(e) => Err(CrawlerError::HttpFetch(e.into())),
                None => Ok(v.clone()),
            };
        }
        Ok(match url.rsplit('/').next().unwrap_or_default() {
            "latest-price-dates" => json_of("tanggal_terbaru.json"),
            "variant" => json_of("statistik_variant.json"),
            "11" => json_of("statistik_kabkota.json"),
            "pasar" => json_of("statistik_pasar.json"),
            "export-area-daily-json" => json_of("statistik_wilayah.json"),
            "export-variant-daily-json" => json_of("statistik_komoditas.json"),
            other => panic!("alamat tak terduga: {other}"),
        })
    }

    fn count(&self, path: &str) -> usize {
        self.calls
            .lock()
            .expect("lock")
            .iter()
            .filter(|(u, _)| u.contains(path))
            .count()
    }
}

#[async_trait::async_trait]
impl HttpTransport for Site {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError> {
        self.answer(url, params)
    }
    async fn post_form_json(&self, url: &str, form: &[(&str, String)]) -> Result<Value, CrawlerError> {
        self.answer(url, form)
    }
    async fn get_text(&self, url: &str, _: &[(&str, String)]) -> Result<String, CrawlerError> {
        self.calls
            .lock()
            .expect("lock")
            .push((url.into(), BTreeMap::new()));
        Ok(self.ticket.into())
    }
    async fn open_session(&self, url: &str) -> Result<HttpSession, CrawlerError> {
        self.calls
            .lock()
            .expect("lock")
            .push((url.into(), BTreeMap::new()));
        Ok(HttpSession {
            host: "analitik.kemendag.go.id".into(),
            cookies: COOKIE.into(),
        })
    }
    async fn get_text_in_session(
        &self,
        _: &HttpSession,
        url: &str,
        params: &[(&str, String)],
        timeout: Duration,
    ) -> Result<String, CrawlerError> {
        assert!(timeout >= Duration::from_secs(60));
        let params = params
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        self.calls.lock().expect("lock").push((url.into(), params));
        let mut csv = self.csv.lock().expect("lock");
        if csv.len() > 1 {
            csv.remove(0)
        } else {
            csv[0].as_ref().map(Clone::clone).map_err(|e| match e {
                CrawlerError::SessionRejected(m) => CrawlerError::SessionRejected(m.clone()),
                CrawlerError::AntiBotChallenge(m) => CrawlerError::AntiBotChallenge(m.clone()),
                other => CrawlerError::HttpFetch(other.to_string()),
            })
        }
    }
    fn redact_secrets(&self, text: &str) -> String {
        redact_secrets(text, &[])
    }
}

fn adapter() -> Sp2kpKemendagAdapter {
    Sp2kpKemendagAdapter::new("https://api-sp2kp.kemendag.go.id", None)
        .with_statistics(StatisticsSettings::default())
}

fn dataset(adapter: &Sp2kpKemendagAdapter, name: &str) -> DatasetDefinition {
    adapter
        .list_datasets()
        .into_iter()
        .find(|d| d.name == name)
        .expect("dataset")
}

async fn try_backfill(site: &Site, name: &str, from: &str, to: &str) -> Result<FetchOutcome, CrawlerError> {
    let adapter = adapter();
    let ds = dataset(&adapter, name);
    adapter
        .fetch_backfill(&ds, site, date(from), date(to))
        .await
        .map(|mut o| o.remove(0))
}

async fn november(site: &Site, name: &str) -> FetchOutcome {
    try_backfill(site, name, "2026-11-01", "2026-11-30")
        .await
        .expect("fetch")
}

fn value(points: &[DataPoint], key: &str, day: &str) -> Option<Option<f64>> {
    points
        .iter()
        .find(|p| p.series.series_key == key && p.period == date(day))
        .map(|p| p.value)
}

#[test]
fn an_answer_without_data_is_not_a_failure_but_a_changed_one_is() {
    assert_eq!(
        parse_report(&json_of("statistik_kosong.json"), "variant_id", "variant").expect("null"),
        []
    );
    for broken in [
        json!({}),
        json!({"data": "x"}),
        json!({"data": [{"variant_id": 1}]}),
    ] {
        assert!(
            matches!(
                parse_report(&broken, "variant_id", "variant"),
                Err(CrawlerError::SchemaValidation(_))
            ),
            "{broken}"
        );
    }
}

#[test]
fn weekends_stay_only_when_somebody_reported() {
    let rows = parse_report(&json_of("statistik_akhir_pekan.json"), "variant_id", "variant").expect("rows");
    let on = |d: &str| rows[0].days.iter().find(|(x, _)| *x == date(d)).map(|(_, p)| *p);
    assert_eq!(on("2024-04-07"), Some(Some(12_921.0)), "Minggu dengan laporan");
    assert_eq!(on("2024-04-13"), Some(Some(12_921.0)), "Sabtu dengan laporan");
    assert_eq!(on("2024-04-06"), None, "Sabtu tanpa laporan");
    assert_eq!(on("2024-04-10"), Some(None), "hari kerja tanpa laporan = NULL");
}

#[tokio::test]
async fn market_prices_are_unpivoted_with_stable_keys() {
    let out = november(&Site::new(), MARKET).await;
    let key = "sp2kp52:pasar130";
    assert_eq!(value(&out.points, key, "2026-11-02"), Some(Some(15_000.0)));
    assert_eq!(value(&out.points, key, "2026-11-07"), None);
    // 2 markets x 2 variants x 7 working days.
    assert_eq!(out.points.len(), 28);
    let p = out
        .points
        .iter()
        .find(|p| p.series.series_key == key)
        .expect("point");
    assert_eq!(
        (p.series.indicator.as_str(), p.series.regency_code.as_deref()),
        ("harga_pasar", Some("1113"))
    );
    for (name, expected) in [
        ("provinsi", json!("Aceh")),
        ("kabupaten_kota", json!("Kab. Gayo Lues")),
        ("pasar", json!("Pasar Terpadu Blangkejeren")),
        ("pasar_id", json!(130)),
        ("pasar_kode", json!("1113001")),
        ("variant", json!("Beras Medium")),
        ("variant_id", json!(52)),
    ] {
        assert_eq!(p.attributes.get(name), Some(&expected), "{name}");
    }
}

/// SP2KP and BPS number the regencies differently: 1105 is Aceh Barat there and Aceh Timur for BPS.
#[tokio::test]
async fn regencies_get_their_bps_code_by_name() {
    let site = Site::new();
    let out = november(&site, VARIANT).await;
    let p = out
        .points
        .iter()
        .find(|p| p.series.series_key == "sp2kp52:1105")
        .expect("point");
    assert_eq!(
        (p.series.regency_code.as_deref(), p.value),
        (Some("1107"), Some(14_150.0))
    );
    assert_eq!(p.attributes["wilayah_kode"], json!("1105"));
    assert_eq!(p.attributes["wilayah_pasar"], json!(""));
    assert_eq!(
        site.count("export-variant-daily-json"),
        3,
        "satu permintaan per variant"
    );
    assert_eq!(
        value(&out.points, "sp2kp52:1105", "2026-11-09"),
        Some(Some(14_300.0))
    );
    let master = parse_master(
        &json_of("statistik_variant.json"),
        &json_of("statistik_kabkota.json"),
        &json_of("statistik_pasar.json"),
    )
    .expect("master");
    assert_eq!(
        master.regencies.iter().filter(|r| r.bps_code.is_some()).count(),
        23
    );
    // The fixed table of the older datasets says the same as the names SP2KP publishes.
    for r in &master.regencies {
        assert_eq!(r.bps_code.as_deref(), sp2kp_to_bps(&r.code), "{}", r.name);
    }
}

#[tokio::test]
async fn new_markets_and_variants_come_along_and_a_broken_master_stops_the_dataset() {
    let mut markets = json_of("statistik_pasar.json");
    let mut extra = markets["data"][0].clone();
    extra["id"] = json!(999);
    markets["data"].as_array_mut().expect("rows").push(extra);
    let site = Site::new().with("/master/api/pasar", markets);
    assert!(
        november(&site, MARKET)
            .await
            .points
            .iter()
            .any(|p| p.series.series_key == "sp2kp52:pasar999")
    );

    let mut variants = json_of("statistik_variant.json");
    let mut extra = variants["data"][0].clone();
    extra["id"] = json!(777);
    variants["data"].as_array_mut().expect("rows").push(extra);
    let site = Site::new().with("/master/api/variant", variants);
    assert!(
        november(&site, VARIANT)
            .await
            .points
            .iter()
            .any(|p| p.series.series_key == "sp2kp777:1105")
    );

    for broken in [json!("HTTP 500"), json!({"data": []})] {
        let site = Site::new().with("/master/api/pasar", broken);
        let err = try_backfill(&site, MARKET, "2026-11-01", "2026-11-30")
            .await
            .expect_err("master rusak");
        assert!(err.to_string().contains("master SP2KP tidak terbaca"), "{err}");
    }
}

#[tokio::test]
async fn an_empty_month_costs_one_probe_shared_by_both_datasets() {
    let site = Site::new().with("export-area-daily-json", json_of("statistik_kosong.json"));
    let adapter = adapter();
    for name in [MARKET, VARIANT] {
        let ds = dataset(&adapter, name);
        let out = adapter
            .fetch_backfill(&ds, &site, date("2024-01-01"), date("2024-01-31"))
            .await
            .expect("fetch")
            .remove(0);
        assert_eq!(
            (out.points.len(), out.failed_count, out.skipped_reason),
            (0, 0, None),
            "{name}"
        );
    }
    assert_eq!((site.count("export-"), site.count("/master/")), (1, 0));
}

#[tokio::test]
async fn a_captcha_halfway_stops_with_its_code() {
    let site = Site::new().with("export-variant-daily-json", json!("CAPTCHA"));
    let reason = november(&site, VARIANT).await.skipped_reason.unwrap_or_default();
    assert!(
        reason.starts_with("DILEWATI: ") && reason.contains("BLOCKED_CAPTCHA"),
        "{reason}"
    );
    assert_eq!(site.count("export-variant-daily-json"), 1);
}

#[test]
fn backfills_start_where_each_dataset_begins() {
    let adapter = adapter();
    let first = |n: &str| adapter.first_day(&dataset(&adapter, n));
    assert_eq!(first(MARKET), Some(date("2020-01-01")));
    assert_eq!(first(TABULATION), Some(date("2026-01-01")));
    assert_eq!(first("sp2kp_kemendag_harian"), None);
    let chunks = adapter.backfill_chunks(
        &dataset(&adapter, TABULATION),
        date("2024-01-01"),
        date("2026-03-10"),
    );
    assert_eq!(
        (chunks.len(), chunks[2].start, chunks[0].end),
        (3, date("2026-01-01"), date("2026-03-10"))
    );
    let hosts = |n: &str| adapter.companion_hosts(&dataset(&adapter, n));
    assert_eq!(
        (hosts(TABULATION), hosts(MARKET)),
        (vec!["analitik.kemendag.go.id".to_string()], vec![])
    );
}

#[test]
fn the_csv_is_read_in_indonesian_notation() {
    let rows = parse_tabulation(&fixture("tabulasi.csv")).expect("rows");
    assert_eq!(rows.len(), 7);
    assert_eq!(
        (rows[0].date, rows[0].reference, rows[0].price),
        (date("2026-11-02"), Some(41_500.0), Some(30_000.0))
    );
    assert_eq!(rows[2].price, Some(28_333.33));
    assert_eq!((rows[4].reference, rows[4].price), (None, Some(70_000.0)));
    assert_eq!((rows[6].date, rows[6].price), (date("2026-11-12"), None));
    let renamed = fixture("tabulasi.csv").replace("Level 2 All", "Harga");
    assert!(parse_tabulation(&renamed).is_err_and(|e| e.to_string().contains("Level 2 All")));
}

#[tokio::test]
async fn the_tabulation_gives_price_and_reference_as_two_series() {
    let site = Site::new();
    let out = november(&site, TABULATION).await;
    assert_eq!(out.points.len(), 14);
    assert_eq!(
        value(&out.points, "harga:bawang-merah:1105", "2026-11-02"),
        Some(Some(30_000.0))
    );
    assert_eq!(
        value(&out.points, "het_ha:bawang-merah:1105", "2026-11-02"),
        Some(Some(41_500.0))
    );
    let p = out
        .points
        .iter()
        .find(|p| p.series.series_key == "harga:bawang-merah:1105")
        .expect("point");
    assert_eq!(p.series.regency_code.as_deref(), Some("1107"));
    let calls = site.calls.lock().expect("lock");
    let (_, params) = calls.iter().find(|(u, _)| u.ends_with(".csv")).expect("csv");
    assert_eq!(
        (params["Tanggal Awal"].as_str(), params["Tanggal Akhir"].as_str()),
        ("2026-11-01", "2026-11-30")
    );
}

/// Tableau answers a month before its history with 2 January 2026.
#[tokio::test]
async fn rows_outside_the_requested_month_are_refused_and_the_month_stays_open() {
    let site = Site::new().csv(vec![Ok(fixture("tabulasi_luar_rentang.csv"))]);
    let out = try_backfill(&site, TABULATION, "2024-02-01", "2024-02-29")
        .await
        .expect("fetch");
    assert!(out.points.is_empty() && out.raw_captures.is_empty());
    let reason = out.skipped_reason.expect("bulan tidak dicatat terisi");
    assert!(reason.contains("2026-01-02"), "{reason}");
}

#[tokio::test]
async fn a_closed_tableau_door_skips_without_leaking_secrets() {
    let refused = || Err(CrawlerError::SessionRejected("HTTP 302".into()));
    let captcha = || Err(CrawlerError::AntiBotChallenge("BLOCKED_CAPTCHA: uji".into()));
    for (site, tickets, csvs, expected) in [
        (
            Site {
                ticket: "-1",
                ..Site::new()
            },
            3,
            0,
            "-1",
        ),
        (Site::new().csv(vec![refused()]), 2, 2, "HTTP 302"),
        (Site::new().csv(vec![captcha()]), 1, 1, "BLOCKED_CAPTCHA"),
    ] {
        let out = november(&site, TABULATION).await;
        let reason = out.skipped_reason.clone().unwrap_or_default();
        assert!(
            reason.starts_with("DILEWATI: ") && reason.contains(expected),
            "{reason}"
        );
        assert_eq!(
            (site.count("token-harga-public"), site.count(".csv")),
            (tickets, csvs),
            "{expected}"
        );
        let shown = format!("{out:?}");
        assert!(!shown.contains("RAHASIA"), "{shown}");
    }
    // An expired session is replaced once and the month still arrives.
    let site = Site::new().csv(vec![refused(), Ok(fixture("tabulasi.csv"))]);
    let out = november(&site, TABULATION).await;
    assert_eq!((out.points.len(), out.skipped_reason.is_none()), (14, true));
    assert!(!format!("{out:?}").contains("RAHASIA"));
    // A view that moved names the setting to change.
    let site = Site::new().csv(vec![Err(CrawlerError::HttpFetch("HTTP 500".into()))]);
    let err = try_backfill(&site, TABULATION, "2026-11-01", "2026-11-30")
        .await
        .expect_err("view hilang");
    assert!(err.to_string().contains("SP2KP_TABLEAU_VIEW"), "{err}");
}

#[tokio::test]
async fn a_second_run_stores_nothing_and_a_late_report_is_a_revision() {
    for name in [MARKET, VARIANT, TABULATION] {
        let first = november(&Site::new(), name).await.points;
        let rows = first.len();
        let done = dedup_points(first.clone(), &HashMap::new(), true);
        assert_eq!(
            (done.summary.baru, done.summary.duplikat),
            (rows, 0),
            "{name}: kunci unik"
        );
        let stored: HashMap<_, _> = done
            .fresh_keys
            .into_iter()
            .map(|k| ((k.series_key, k.period), k.hash))
            .collect();
        let again = dedup_points(november(&Site::new(), name).await.points, &stored, true);
        assert_eq!((again.fresh.len(), again.summary.duplikat), (0, rows), "{name}");
    }
    let mut late = november(&Site::new(), TABULATION).await.points;
    let stored: HashMap<_, _> = dedup_points(late.clone(), &HashMap::new(), true)
        .fresh_keys
        .into_iter()
        .map(|k| ((k.series_key, k.period), k.hash))
        .collect();
    late.iter_mut()
        .find(|p| p.value.is_none() && p.series.series_key.starts_with("harga:"))
        .expect("NULL")
        .value = Some(70_000.0);
    let out = dedup_points(late, &stored, true);
    assert_eq!((out.summary.revisi, out.summary.baru, out.fresh.len()), (1, 0, 1));
}

#[test]
fn the_archive_datasets_are_the_ones_training_leaves_out() {
    for name in [MARKET, VARIANT, TABULATION] {
        assert!(
            is_archive_only(name) && ml_data::raw_discovery::NON_PRICE_DATASETS.contains(&name),
            "{name}"
        );
    }
    assert!(!is_archive_only("sp2kp_kemendag_harian"));
}

#[test]
fn settings_refuse_what_is_not_an_id_or_a_view() {
    assert_eq!(
        (
            parse_commodity_type(None).ok(),
            parse_commodity_type(Some("2")).ok()
        ),
        (Some(1), Some(2))
    );
    assert!(parse_commodity_type(Some("0")).is_err() && parse_commodity_type(Some("1,2")).is_err());
    assert_eq!(
        parse_tableau_view(Some("Buku_1/Lembar")).ok().as_deref(),
        Some("Buku_1/Lembar")
    );
    for bad in ["Buku", "../x", "a/b/c", "a/b?c", "//evil.example"] {
        assert!(parse_tableau_view(Some(bad)).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn sessions_keep_their_cookies_on_one_host_and_out_of_messages() {
    let app = Router::new()
        .route(
            "/trusted/{ticket}/views/x",
            get(|| async {
                let mut headers = HeaderMap::new();
                headers.append(
                    header::SET_COOKIE,
                    "sid=KUKIRAHASIA; Path=/; HttpOnly".parse().expect("header"),
                );
                headers.append(header::SET_COOKIE, "xsrf=b; Path=/".parse().expect("header"));
                headers.insert(header::LOCATION, "/views/x".parse().expect("header"));
                (StatusCode::FOUND, headers)
            }),
        )
        .route(
            "/tolak/{ticket}",
            get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "gagal") }),
        )
        .route(
            "/x.csv",
            get(|headers: HeaderMap| async move {
                match headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
                    Some("sid=KUKIRAHASIA; xsrf=b") => "a,b\n".into_response(),
                    _ => (StatusCode::FOUND, [(header::LOCATION, "/auth/signin?x=1")]).into_response(),
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let cfg = PoliteHttpConfig {
        allow_private_for_test: true,
        max_attempts: 1,
        ..PoliteHttpConfig::production("garda-crawler/2.0".into(), 0, Default::default(), Vec::new())
    };
    let http = PoliteHttpClient::new(cfg, CancellationToken::new()).expect("client");
    let wait = Duration::from_secs(60);
    let base = format!("http://localhost:{port}");

    let session = http
        .open_session(&format!("{base}/trusted/{TICKET}/views/x?:embed=yes"))
        .await
        .expect("sesi");
    assert!(!format!("{session:?}").contains("RAHASIA"));
    let csv = http
        .get_text_in_session(&session, &format!("{base}/x.csv"), &[], wait)
        .await
        .expect("csv");
    assert_eq!(csv, "a,b\n");
    let expired = HttpSession {
        cookies: "sid=lama".into(),
        ..session.clone()
    };
    let err = http
        .get_text_in_session(&expired, &format!("{base}/x.csv"), &[], wait)
        .await;
    assert!(matches!(err, Err(CrawlerError::SessionRejected(_))), "{err:?}");
    let elsewhere = http
        .get_text_in_session(&session, &format!("http://127.0.0.1:{port}/x.csv"), &[], wait)
        .await;
    assert!(elsewhere.is_err_and(|e| e.to_string().contains("host lain")));
    let refused = http
        .open_session(&format!("{base}/tolak/{TICKET}"))
        .await
        .expect_err("ditolak");
    assert!(
        matches!(refused, CrawlerError::SessionRejected(_)) && !refused.to_string().contains("RAHASIA"),
        "{refused}"
    );
    assert!(!redact_secrets(&format!("GET {base}/trusted/{TICKET}/views/x"), &[]).contains("RAHASIA"));
}
