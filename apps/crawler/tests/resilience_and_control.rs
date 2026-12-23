#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDate;
use crawler::adapters::bps::BpsWebApiAdapter;
use crawler::adapters::create_adapter;
use crawler::config::{CrawlerConfig, parse_api_skip_robots_hosts};
use crawler::control::{ControlRunExecutor, CrawlerControlState, RunOptions, build_control_router};
use crawler::ops::{ReadinessState, build_ops_router};
use crawler::polite_http::{
    PoliteHttpClient, PoliteHttpConfig, parse_robots, redact_secrets, validate_outbound_url,
};
use crawler_core::domain::{CrawlerError, HttpTransport, RunSummary, SourceAdapter, SourceStatus};
use kernel::SecretString;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

#[test]
fn robots_txt_and_ssrf_and_secret_redaction() {
    let robots = "User-agent: *\nDisallow: /alerts/\nAllow: /alerts/public/\n";
    let policy = parse_robots(robots, "garda-crawler/2.0");
    assert!(!policy.is_allowed("/alerts/nowcast/id"));
    assert!(policy.is_allowed("/alerts/public/feed"));
    assert!(policy.is_allowed("/publik/prakiraan-cuaca"));

    // SSRF guards
    assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
    assert!(validate_outbound_url("http://127.0.0.1:8080/secret", false).is_err());
    assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data/", false).is_err());
    assert!(validate_outbound_url("http://10.0.0.1/internal", false).is_err());
    assert!(validate_outbound_url("https://api.bmkg.go.id/publik/prakiraan-cuaca", false).is_ok());

    // Secret redaction
    let secrets = vec!["SUPER_SECRET_XYZ".to_string()];
    let raw = "GET https://api.bps.go.id/key/SECRET_PATH?api_key=ABC&token=DEF msg=SUPER_SECRET_XYZ";
    let masked = redact_secrets(raw, &secrets);
    assert!(!masked.contains("SECRET_PATH"));
    assert!(!masked.contains("ABC"));
    assert!(!masked.contains("DEF"));
    assert!(!masked.contains("SUPER_SECRET_XYZ"));
}

#[tokio::test]
async fn control_http_contract_matches_python_test_control_http() {
    let control = CrawlerControlState::new();
    let captured = Arc::new(Mutex::new(Vec::<(Vec<String>, RunOptions, String)>::new()));
    let cap_clone = captured.clone();
    let exec: ControlRunExecutor = Arc::new(move |_st, sources, options, job_id| {
        if let Ok(mut guard) = cap_clone.lock() {
            guard.push((sources, options, job_id));
        }
    });
    let app = build_control_router(control.clone(), None, exec);

    // GET /health -> 200 {"ok": true}
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 4096).await.expect("bytes")).expect("json");
    assert_eq!(body, json!({"ok": true}));

    // GET /status -> exact keys
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/status").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);
    let status: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(status["berjalan"], json!(false));
    for key in ["job_id", "sumber", "gagal_saja", "tahap", "progress_pct", "logs", "hasil", "jadwal", "slot_terakhir"] {
        assert!(status.get(key).is_some(), "missing status key: {key}");
    }

    // POST /run -> 202 accepted
    let run_req = Request::builder()
        .method(Method::POST)
        .uri("/run")
        .header("content-type", "application/json")
        .body(Body::from(json!({"sumber": ["PIHPS", "BMKG"], "gagal_saja": false, "job_id": "j-1"}).to_string()))
        .expect("req");
    let resp = app.clone().oneshot(run_req).await.expect("resp");
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let acc: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(acc["accepted"], json!(true));
    assert_eq!(acc["state"]["berjalan"], json!(true));

    // Double run while active -> 409 SEDANG_BERJALAN
    let dup_req = Request::builder()
        .method(Method::POST)
        .uri("/run")
        .header("content-type", "application/json")
        .body(Body::from(json!({"sumber": ["PIHPS"], "job_id": "j-2"}).to_string()))
        .expect("req");
    let resp = app.clone().oneshot(dup_req).await.expect("resp");
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let conflict: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(conflict["error"], json!("SEDANG_BERJALAN"));

    // After that run, a forced run reaches the executor with `force` and says so in the log.
    control.finish(None);
    let forced = Request::builder()
        .method(Method::POST)
        .uri("/run")
        .header("content-type", "application/json")
        .body(Body::from(json!({"sumber": ["PIHPS"], "force": true, "job_id": "j-3"}).to_string()))
        .expect("req");
    let resp = app.oneshot(forced).await.expect("resp");
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    assert!(control.snapshot().logs.iter().any(|l| l.contains("Mode paksa")));
    assert_eq!(
        *captured.lock().expect("lock"),
        vec![
            (vec!["PIHPS".into(), "BMKG".into()], RunOptions::default(), "j-1".into()),
            (vec!["PIHPS".into()], RunOptions { force: true, ..RunOptions::default() }, "j-3".into()),
        ]
    );
}

/// `mode: full_backfill` runs next to a manual crawl instead of blocking it, and only for sources with a history.
#[tokio::test]
async fn backfill_has_its_own_state_and_checks_its_request() {
    let captured = Arc::new(Mutex::new(Vec::<(Vec<String>, RunOptions)>::new()));
    let seen = captured.clone();
    let exec: ControlRunExecutor =
        Arc::new(move |_st, sources, options, _job| seen.lock().expect("lock").push((sources, options)));
    let app = build_control_router(CrawlerControlState::new(), None, exec);
    let post = async |body: Value| {
        let req = Request::builder().method(Method::POST).uri("/run").header("content-type", "application/json");
        let resp = app.clone().oneshot(req.body(Body::from(body.to_string())).expect("req")).await.expect("resp");
        let status = resp.status();
        let body: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 65536).await.expect("bytes")).expect("json");
        (status, body)
    };

    let (status, body) =
        post(json!({"sumber": ["djpk", "SP2KP"], "mode": "full_backfill", "from": "2011-01-01", "job_id": "b-1"})).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!((&body["state"]["berjalan"], &body["state"]["backfill"]["berjalan"]), (&json!(false), &json!(true)));
    assert_eq!(post(json!({"sumber": ["DJPK"], "mode": "full_backfill"})).await.0, StatusCode::CONFLICT);
    assert_eq!(post(json!({"sumber": ["PIHPS"]})).await.0, StatusCode::ACCEPTED, "crawl manual tetap bisa jalan");

    for bad in [
        json!({"mode": "full_backfill"}),
        json!({"sumber": ["BMKG"], "mode": "full_backfill"}),
        json!({"sumber": ["DJPK"], "mode": "full_backfill", "from": "2026-01-01", "to": "2025-01-01"}),
        json!({"sumber": ["DJPK"], "from": "2025-01-01"}),
        json!({"sumber": ["DJPK"], "mode": "lain"}),
    ] {
        assert_eq!(post(bad.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let runs = captured.lock().expect("lock");
    assert_eq!(runs.len(), 2);
    let range = runs[0].1.backfill.expect("rentang");
    assert_eq!((range.from, range.to), (NaiveDate::from_ymd_opt(2011, 1, 1), None));
    assert_eq!(runs[0].0, ["DJPK", "SP2KP"]);
    assert_eq!(runs[1].1.backfill, None);
}

#[tokio::test]
async fn ops_router_healthz_and_readyz_behave_properly() {
    let readiness = ReadinessState::new();
    let app = build_ops_router(readiness.clone(), None);
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/readyz").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);

    readiness.shutting_down.store(true, std::sync::atomic::Ordering::Release);
    let resp = app
        .oneshot(Request::builder().uri("/readyz").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Upstream whose `robots.txt` forbids everything, counting data requests.
async fn spawn_upstream(status: StatusCode, challenge: bool) -> (u16, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    let app = Router::new()
        .route("/robots.txt", get(|| async { "User-agent: *\nDisallow: /\n" }))
        .route(
            "/v1/archive",
            get(move || {
                seen.fetch_add(1, Ordering::SeqCst);
                async move {
                    let header = if challenge { "challenge" } else { "" };
                    (status, [("cf-mitigated", header)], Json(json!({"ok": true})))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, hits)
}

fn client(allow_hosts: &[&str], delay_ms: u64, private_ok: bool) -> PoliteHttpClient {
    let hosts: BTreeSet<String> = allow_hosts.iter().map(|h| (*h).to_string()).collect();
    let cfg = PoliteHttpConfig {
        allow_private_for_test: private_ok,
        max_attempts: 1,
        circuit_open_duration: Duration::from_secs(30),
        ..PoliteHttpConfig::production("garda-crawler/2.0".into(), delay_ms, hosts, Vec::new())
    };
    PoliteHttpClient::new(cfg, CancellationToken::new()).expect("client")
}

#[tokio::test]
async fn robots_allowlist_opens_only_the_named_api_host() {
    // `localhost` and `127.0.0.1` reach the same server but are different hosts to the policy.
    let (port, hits) = spawn_upstream(StatusCode::OK, false).await;
    let http = client(&["localhost"], 0, true);
    let allowed = format!("http://localhost:{port}/v1/archive");
    let other = format!("http://127.0.0.1:{port}/v1/archive");

    assert_eq!(http.get_json(&allowed, &[]).await.expect("host di allowlist"), json!({"ok": true}));
    assert!(matches!(http.get_json(&other, &[]).await, Err(CrawlerError::RobotsDisallowed(_))));
    // HTML scraping obeys robots.txt even on an allowlisted host.
    assert!(matches!(http.get_text(&allowed, &[]).await, Err(CrawlerError::RobotsDisallowed(_))));
    assert_eq!(hits.load(Ordering::SeqCst), 1, "jalur terlarang tidak pernah diminta");
}

#[tokio::test]
async fn robots_allowlist_keeps_ssrf_rate_limit_and_circuit_breaker() {
    let (port, hits) = spawn_upstream(StatusCode::INTERNAL_SERVER_ERROR, false).await;
    let url = format!("http://localhost:{port}/v1/archive");

    let guarded = client(&["localhost"], 0, false);
    assert!(matches!(guarded.get_json(&url, &[]).await, Err(CrawlerError::SsrfBlocked(_))));

    let http = client(&["localhost"], 60, true);
    let started = std::time::Instant::now();
    for _ in 0..3 {
        assert!(matches!(http.get_json(&url, &[]).await, Err(CrawlerError::TransientFetch(_))));
    }
    assert!(started.elapsed() >= Duration::from_millis(120), "jeda per host tetap berlaku");
    assert!(matches!(http.get_json(&url, &[]).await, Err(CrawlerError::CircuitOpen(_))));
    assert_eq!(hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn antibot_challenge_is_reported_and_not_retried() {
    let (port, hits) = spawn_upstream(StatusCode::FORBIDDEN, true).await;
    let http = client(&["localhost"], 0, true);
    let err = http.get_json(&format!("http://localhost:{port}/v1/archive"), &[]).await;
    assert!(matches!(err, Err(CrawlerError::AntiBotChallenge(_))), "{err:?}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

/// A form query obeys the same guards as a GET, and a demand for a CAPTCHA stops it with a clear code.
#[tokio::test]
async fn form_queries_are_guarded_and_captcha_is_never_answered() {
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    let app = Router::new()
        .route("/data", post(|body: String| async move { Json(json!({"status": "success", "form": body})) }))
        .route("/json", post(move || {
            seen.fetch_add(1, Ordering::SeqCst);
            async { Json(json!({"status": "error", "message": "Token reCAPTCHA tidak valid"})) }
        }))
        .route("/html", post(|| async { "<html><div class=\"cf-turnstile\"></div></html>" }))
        .route("/tolak", post(|| async { (StatusCode::FORBIDDEN, "captcha required") }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let http = client(&["localhost"], 0, true);
    let url = |path: &str| format!("http://localhost:{port}{path}");
    let form = [("tanggal", "2026-12-18".to_string())];

    let ok = http.post_form_json(&url("/data"), &form).await.expect("data");
    assert_eq!(ok["form"], json!("tanggal=2026-12-18"));
    for path in ["/json", "/html", "/tolak"] {
        let err = http.post_form_json(&url(path), &form).await;
        assert!(matches!(&err, Err(CrawlerError::AntiBotChallenge(m)) if m.contains("BLOCKED_CAPTCHA")), "{path}: {err:?}");
    }
    assert_eq!(hits.load(Ordering::SeqCst), 1, "CAPTCHA tidak dicoba ulang");
    let guarded = client(&["localhost"], 0, false);
    assert!(matches!(guarded.post_form_json(&url("/data"), &form).await, Err(CrawlerError::SsrfBlocked(_))));
}

/// Every SP2KP and DJPK dataset reports a CAPTCHA as skipped, with the code operators look for.
#[tokio::test]
async fn official_sources_stop_at_a_captcha() {
    let cfg = CrawlerConfig::from_env().expect("config");
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    for source in ["SP2KP", "DJPK"] {
        let adapter = create_adapter(source, &cfg, None).expect("adapter");
        for ds in adapter.list_datasets() {
            let http = FakeTransport::new(|| Err(CrawlerError::AntiBotChallenge("BLOCKED_CAPTCHA: uji".into())));
            let out = adapter.fetch_daily(&ds, &http, day).await.expect("fetch").remove(0);
            let reason = out.skipped_reason.unwrap_or_default();
            assert!(reason.starts_with("DILEWATI: ") && reason.contains("BLOCKED_CAPTCHA"), "{}: {reason}", ds.name);
            assert_eq!(http.calls.lock().expect("lock").len(), 1, "{}: berhenti setelah satu permintaan", ds.name);
        }
    }
}

#[test]
fn robots_allowlist_setting_accepts_exact_hosts_only() {
    let hosts = parse_api_skip_robots_hosts("archive-api.open-meteo.com, API.Example.org").expect("valid");
    assert!(hosts.contains("archive-api.open-meteo.com") && hosts.contains("api.example.org"));
    assert!(parse_api_skip_robots_hosts("none").expect("none").is_empty());
    for bad in ["*", "*.open-meteo.com", "https://archive-api.open-meteo.com", "localhost"] {
        assert!(parse_api_skip_robots_hosts(bad).is_err(), "{bad}");
    }
}

type RecordedCall = (String, Vec<(String, String)>);

/// Transport that records requests and answers every one the same way.
struct FakeTransport {
    calls: Mutex<Vec<RecordedCall>>,
    reply: fn() -> Result<Value, CrawlerError>,
}

impl FakeTransport {
    fn new(reply: fn() -> Result<Value, CrawlerError>) -> Self {
        Self { calls: Mutex::new(Vec::new()), reply }
    }
}

#[async_trait::async_trait]
impl HttpTransport for FakeTransport {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError> {
        let params = params.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
        self.calls.lock().expect("lock").push((url.into(), params));
        (self.reply)()
    }
    async fn get_text(&self, url: &str, _: &[(&str, String)]) -> Result<String, CrawlerError> {
        self.calls.lock().expect("lock").push((url.into(), Vec::new()));
        (self.reply)().map(|v| v.as_str().unwrap_or_default().to_string())
    }
    fn redact_secrets(&self, text: &str) -> String {
        text.into()
    }
}

async fn fetch_first_dataset(source: &str, http: &FakeTransport) -> crawler_core::domain::FetchOutcome {
    let cfg = CrawlerConfig::from_env().expect("config");
    let adapter = create_adapter(source, &cfg, Some(vec!["1171".into(), "1174".into()])).expect("adapter");
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let ds = &adapter.list_datasets()[0];
    adapter.fetch_daily(ds, http, day).await.expect("fetch").remove(0)
}

#[tokio::test]
async fn pihps_requests_the_daily_report_type() {
    // Without `tipe_laporan` BI answers 200 with an empty list for every region.
    let http = FakeTransport::new(|| Ok(json!({"data": []})));
    fetch_first_dataset("PIHPS", &http).await;
    let calls = http.calls.lock().expect("lock");
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|(_, p)| p.contains(&("tipe_laporan".into(), "1".into()))));
}

#[tokio::test]
async fn bmkg_challenge_skips_the_dataset_after_one_request() {
    let http = FakeTransport::new(|| Err(CrawlerError::AntiBotChallenge("HTTP 403".into())));
    let out = fetch_first_dataset("BMKG", &http).await;
    assert!(out.skipped_reason.is_some_and(|r| r.starts_with("DILEWATI: ") && r.contains("anti-bot")));
    let calls = http.calls.lock().expect("lock");
    assert_eq!(calls.len(), 1, "tidak mengulang ke wilayah lain");
    assert_eq!(calls[0].0, "https://www.bmkg.go.id/publik/cuaca/11.71.01.2001");
}

/// Without a key these sources say which variable to fill and send nothing, not even to a public page.
#[tokio::test]
async fn sources_without_their_key_are_skipped_without_a_request() {
    for (source, variable) in [("BPS", "BPS_API_KEY"), ("BAPANAS", "BAPANAS_API_KEY")] {
        let http = FakeTransport::new(|| Ok(json!({})));
        let out = fetch_first_dataset(source, &http).await;
        let reason = out.skipped_reason.unwrap_or_default();
        assert!(reason.starts_with("DILEWATI: ") && reason.contains(variable), "{source}: {reason}");
        assert_eq!((out.points.len(), out.failed_count), (0, 0), "{source}");
        assert!(http.calls.lock().expect("lock").is_empty(), "{source}");
    }
}

#[tokio::test]
async fn bps_key_without_variable_ids_names_the_missing_ones() {
    let adapter = BpsWebApiAdapter::new(Some(SecretString::new("uji")), Default::default(), None);
    let http = FakeTransport::new(|| Ok(json!({})));
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let ds = adapter.list_datasets().into_iter().find(|d| d.name == "bps_inflasi").expect("bps_inflasi");
    let out = adapter.fetch_daily(&ds, &http, day).await.expect("fetch").remove(0);
    let reason = out.skipped_reason.unwrap_or_default();
    assert!(reason.contains("inflasi_yoy") && reason.contains("BPS_VARIABEL_JSON"), "{reason}");
    assert!(http.calls.lock().expect("lock").is_empty());
}

/// National NTP table: one row per province, the general NTP in the `Petani` column (no `Jumlah`).
fn bps_ntp_payload() -> Result<Value, CrawlerError> {
    Ok(json!({
        "status": "OK",
        "data-availability": "available",
        "var": [{"val": 1741, "label": "NTP menurut Provinsi (2018=100)"}],
        "turvar": [{"val": 6, "label": "Petani"}, {"val": 7, "label": "Petani Tanaman Pangan"}],
        "vervar": [{"val": 1100, "label": "ACEH"}, {"val": 1200, "label": "SUMATERA UTARA"}],
        "tahun": [{"val": 125, "label": "2025"}],
        "turtahun": [{"val": 1, "label": "Januari"}, {"val": 13, "label": "Tahunan"}],
        "datacontent": {
            "1100174161251": 121.82, "1100174171251": 98.5, "1200174161251": 117.0, "11001741612513": 124.0
        }
    }))
}

async fn fetch_bps(
    dataset: &str,
    variables: &[(&str, &str)],
    http: &FakeTransport,
) -> crawler_core::domain::FetchOutcome {
    let vars = variables
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    let adapter = BpsWebApiAdapter::new(Some(SecretString::new("uji")), vars, None);
    let ds = adapter
        .list_datasets()
        .into_iter()
        .find(|d| d.name == dataset)
        .expect("dataset");
    let day = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    adapter
        .fetch_daily(&ds, http, day)
        .await
        .expect("fetch")
        .remove(0)
}

#[tokio::test]
async fn bps_variable_can_name_its_domain_and_column() {
    let http = FakeTransport::new(bps_ntp_payload);
    let out = fetch_bps(
        "bps_pertanian",
        &[("ntp", "0000:1741:6"), ("produksi_padi", "-")],
        &http,
    )
    .await;
    let ntp: Vec<(String, Option<f64>)> = out
        .points
        .iter()
        .map(|p| (format!("{}@{}", p.series.series_key, p.period), p.value))
        .collect();
    // Only the Petani column, only Aceh, and the annual average row is not a month.
    let aceh_jan = ("ntp:11@2025-01-01".to_string(), Some(121.82));
    // The fake transport answers 2025 data for both requested years, hence the same point twice.
    assert_eq!(ntp, vec![aceh_jan.clone(), aceh_jan]);
    assert_eq!(out.failed_count, 0);
    assert!(
        out.warnings
            .iter()
            .any(|w| w.starts_with("produksi_padi: sengaja dilewati")),
        "{:?}",
        out.warnings
    );
    let calls = http.calls.lock().expect("lock");
    assert_eq!(
        calls.len(),
        2,
        "ntp untuk 2025 dan 2026, produksi_padi tidak diminta"
    );
    assert!(
        calls
            .iter()
            .all(|(url, _)| url.contains("/domain/0000/var/1741/")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn bps_missing_column_is_rejected_not_guessed() {
    let http = FakeTransport::new(bps_ntp_payload);
    let out = fetch_bps(
        "bps_pertanian",
        &[("ntp", "0000:1741:99"), ("produksi_padi", "-")],
        &http,
    )
    .await;
    assert!(out.points.is_empty());
    assert_eq!(out.rejected_counts.get("turvar_tidak_ada"), Some(&2));
}

#[tokio::test]
async fn bps_annual_indicators_reach_back_two_years() {
    let http = FakeTransport::new(|| Ok(json!({"status": "OK", "data-availability": "not-available"})));
    let out = fetch_bps("bps_kehutanan", &[("produksi_kayu", "0000:2165")], &http).await;
    assert_eq!((out.failed_count, out.request_count), (0, 3));
    let calls = http.calls.lock().expect("lock");
    let years: Vec<&str> = calls
        .iter()
        .filter_map(|(u, _)| u.split("/th/").nth(1)?.split('/').next())
        .collect();
    assert_eq!(years, ["124", "125", "126"]);
}

#[test]
fn bps_variable_json_accepts_only_known_formats() {
    use crawler::config::parse_bps_variables_json;
    let ok = parse_bps_variables_json(
        r#"{"tpt":"206","ntp":"0000:1741:6","upah_buruh":"0000:583","x":"-","ihk":2,"kosong":""}"#,
    )
    .expect("valid");
    assert_eq!(ok.get("ntp").map(String::as_str), Some("0000:1741:6"));
    assert_eq!(ok.get("ihk").map(String::as_str), Some("2"));
    assert!(!ok.contains_key("kosong"));
    for bad in [
        r#"{"ntp":"00:1741"}"#,
        r#"{"ntp":"1741/../x"}"#,
        r#"{"ntp":"0000:1741:6:1"}"#,
        r#"{"ntp":"abc"}"#,
    ] {
        let err = parse_bps_variables_json(bad).expect_err(bad).to_string();
        assert!(err.contains("BPS_VARIABEL_JSON.ntp"), "{err}");
    }
}

#[tokio::test]
async fn unsupported_bps_layout_is_skipped_with_its_reason() {
    let http = FakeTransport::new(|| {
        let row = |cell: &str| format!("<td>{cell}</td>").repeat(8);
        Ok(json!(format!(
            "<table><tr><td colspan=\"3\">Judul</td></tr><tr><td>Komoditi</td>{}</tr><tr><td>Beras</td>{}</tr></table>",
            row("2018"),
            row("1,5")
        )))
    });
    let out = fetch_first_dataset("BPS_TABLES", &http).await;
    assert!(out.points.is_empty());
    assert!(out.skipped_reason.is_some_and(|r| r.contains("tata letak belum didukung")));
}

#[test]
fn deliberate_skip_is_logged_as_skip_not_error() {
    let control = CrawlerControlState::new();
    let summary = |status| RunSummary {
        run_id: "r".into(),
        source_code: "BMKG".into(),
        dataset_name: "peringatan_dini_cuaca".into(),
        crawl_date: "2026-12-21".into(),
        status,
        new_count: 0,
        carried_forward_count: 0,
        duplicate_count: 0,
        last_available_date: None,
        message: "DILEWATI: robots.txt".into(),
        parquet_key: None,
        identical_to_stored: false,
    };
    control.record_progress("BMKG", "peringatan_dini_cuaca", 1, 2, Some(&summary(SourceStatus::Skipped)));
    control.record_progress("BMKG", "prakiraan_cuaca_adm4", 2, 2, Some(&summary(SourceStatus::Error)));
    let snap = control.snapshot();
    assert!(snap.logs[0].starts_with("[SKIP] BMKG/peringatan_dini_cuaca"), "{:?}", snap.logs);
    assert!(snap.logs[1].starts_with("[ERROR] "));
    assert_eq!(snap.hasil[0].status, "SKIPPED");
}
