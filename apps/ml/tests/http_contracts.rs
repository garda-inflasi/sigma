use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ml_http::control::{CycleExecutor, PipelineControlState, build_control_router};
use ml_http::inference::build_inference_router;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn send_http(addr: std::net::SocketAddr, method: &str, path: &str, body: Option<&str>) -> (String, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let payload = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head.lines().next().unwrap_or("").to_string(), resp_body.to_string())
}

#[tokio::test]
async fn inference_http_server_matches_python_golden_contract_and_rejects_bad_payload() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, build_inference_router()).await;
    });

    // 1. /health
    let (st, body) = send_http(addr, "GET", "/health", None).await;
    assert!(st.contains("200"), "{st}");
    assert!(body.contains("\"status\":\"ok\""), "{body}");

    // 2. /train using real Python golden input points
    let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/python_parity/inference_golden.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();
    let train_req = json!({
        "komoditas_kode": "CBM-KRT",
        "horizon": [7, 14, 30],
        "seri": [{ "id": "1171", "titik": golden["input_points"] }],
    });
    let (st, body) = send_http(addr, "POST", "/train", Some(&train_req.to_string())).await;
    assert!(st.contains("200"), "{st}: {body}");
    let train_resp: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(train_resp["ringkasan"]["n_seri_ok"], 1);
    let seri = &train_resp["seri"][0];
    assert_eq!(seri["status"], "OK");
    assert_eq!(seri["algoritma"], golden["train_output"]["algoritma"]);
    assert_eq!(seri["params"], golden["train_output"]["params"]);

    // 3. /predict using trained parameters -> matches golden rounded IDR forecast within 1 Rp.
    let predict_req = json!({
        "komoditas_kode": "CBM-KRT",
        "horizon": [7, 14, 30],
        "seri": [{
            "id": "1171",
            "algoritma": seri["algoritma"],
            "params": seri["params"],
            "galat_rmse": seri["galat_rmse"],
            "titik": golden["input_points"],
        }],
    });
    let (st, body) = send_http(addr, "POST", "/predict", Some(&predict_req.to_string())).await;
    assert!(st.contains("200"), "{st}: {body}");
    let pred_resp: Value = serde_json::from_str(&body).unwrap();
    let ramalan = pred_resp["seri"][0]["ramalan"].as_array().unwrap();
    let py_ramalan = golden["predict_output"]["ramalan"].as_array().unwrap();
    assert_eq!(ramalan.len(), py_ramalan.len());
    for (r, p) in ramalan.iter().zip(py_ramalan.iter()) {
        assert_eq!(r["horizon_hari"], p["horizon_hari"]);
        assert_eq!(r["tanggal_target"], p["tanggal_target"]);
        assert!((r["nilai"].as_f64().unwrap() - p["nilai"].as_f64().unwrap()).abs() <= 1.0);
    }

    // 4. Negative price payload rejected with 400.
    let bad_req = json!({
        "horizon": [7],
        "seri": [{ "id": "bad", "titik": [{ "tanggal": "2026-06-01", "nilai": -100.0 }] }],
    });
    let (st, _) = send_http(addr, "POST", "/train", Some(&bad_req.to_string())).await;
    assert!(st.contains("400"), "{st}");
}

#[tokio::test]
async fn refresh_and_evaluate_count_only_real_work() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, build_inference_router()).await;
    });
    let call = async |path: &str, body: Value| -> (String, Value) {
        let (st, text) = send_http(addr, "POST", path, Some(&body.to_string())).await;
        (st, serde_json::from_str(&text).unwrap_or(Value::Null))
    };

    // Nothing to work on: an honest zero with the reason, not an error and not invented rows.
    let (st, answer) = call("/refresh", json!({ "source": "apiv2" })).await;
    assert!(st.contains("200"), "{st}");
    assert_eq!(answer["proyeksi"], 0);
    assert!(answer["pesan"].as_str().is_some_and(|m| !m.is_empty()));
    let (st, answer) = call("/evaluate", json!({})).await;
    assert!(st.contains("200"), "{st}");
    assert_eq!((&answer["dievaluasi"], &answer["mape"]), (&json!(0), &Value::Null));

    // Two series, one of them with too many gaps: only the usable one counts.
    let points = |step: i64| -> Vec<Value> {
        let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        (0..40)
            .map(|i| {
                json!({ "tanggal": (start + chrono::TimeDelta::days(i * step)).to_string(), "nilai": 40_000 + i * 10 })
            })
            .collect()
    };
    let series = |id: &str, step: i64| {
        json!({
            "id": id, "algoritma": "naive", "params": {},
            "galat_rmse": { "7": 500.0, "14": 700.0 }, "titik": points(step),
        })
    };
    let (st, answer) = call(
        "/refresh",
        json!({ "komoditas_kode": "CBM-KRT", "horizon": [7, 14], "seri": [series("1171", 1), series("1174", 9)] }),
    )
    .await;
    assert!(st.contains("200"), "{st}: {answer}");
    assert_eq!(answer["proyeksi"], 2);
    assert_eq!(answer["seri"][0]["ramalan"][1]["nilai"], 40_390);
    assert_eq!(answer["seri"][1]["status"], "DILEWATI");
    assert!(answer.get("pesan").is_none());

    let (st, answer) = call(
        "/evaluate",
        json!({ "pasangan": [
            { "id": "1", "nilai": 51_000, "realisasi": 50_000 },
            { "id": "2", "nilai": 48_500, "realisasi": 50_000 },
        ] }),
    )
    .await;
    assert!(st.contains("200"), "{st}");
    assert_eq!(answer["dievaluasi"], 2);
    assert_eq!(answer["mape"], 2.5);
    assert_eq!(answer["hasil"][1], json!({ "id": "2", "galat_pct": -3.0 }));

    let (st, _) = call("/evaluate", json!({ "pasangan": [{ "id": "1", "nilai": 1, "realisasi": 0 }] })).await;
    assert!(st.contains("400"), "{st}");
}

#[tokio::test]
async fn control_plane_enforces_anti_double_run_and_reports_progress() {
    let executor: CycleExecutor = Arc::new(|progress, _request| {
        Box::pin(async move {
            progress("TRAINING", 50, "Melatih model...", Some("C20260630T10Z"));
            tokio::time::sleep(Duration::from_millis(120)).await;
            Ok(json!({ "cycle_id": "C20260630T10Z", "status": "BERHASIL" }))
        })
    });
    let state = PipelineControlState::new(executor);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, build_control_router(state)).await;
    });

    let (st, body) = send_http(addr, "GET", "/health", None).await;
    assert!(st.contains("200") && body.contains("\"ok\":true"));

    let (st1, _) = send_http(addr, "POST", "/run", None).await;
    assert!(st1.contains("202"), "first run should return 202: {st1}");

    // Second immediate trigger must be rejected with 409 Conflict.
    let (st2, _) = send_http(addr, "POST", "/run", None).await;
    assert!(st2.contains("409"), "concurrent run must return 409: {st2}");

    // Wait for completion and verify /status snapshot.
    tokio::time::sleep(Duration::from_millis(220)).await;
    let (st3, body) = send_http(addr, "GET", "/status", None).await;
    assert!(st3.contains("200"), "{st3}");
    let snap: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(snap["berjalan"], false);
    assert_eq!(snap["tahap"], "SELESAI");
    assert_eq!(snap["progress_pct"], 100);
    assert_eq!(snap["cycle_id"], "C20260630T10Z");
}

#[tokio::test]
async fn control_plane_passes_the_trigger_and_reports_a_skip_without_error() {
    let seen: Arc<std::sync::Mutex<Vec<ml_http::control::CycleRequest>>> = Arc::default();
    let sink = seen.clone();
    let executor: CycleExecutor = Arc::new(move |_progress, request| {
        sink.lock().unwrap().push(request);
        Box::pin(async { Ok(json!({ "status": "SKIPPED", "pesan": "belum ada data harga baru" })) })
    });
    let state = PipelineControlState::new(executor);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, build_control_router(state)).await;
    });

    let (bad, _) = send_http(addr, "POST", "/run", Some("{bukan json")).await;
    assert!(bad.contains("400"), "{bad}");

    let body = json!({ "raw_key": "raw/a.parquet", "sumber": "PIHPS", "dataset": "d", "run_id": "R1" });
    for payload in [body.to_string(), "{}".to_string()] {
        let (st, _) = send_http(addr, "POST", "/run", Some(&payload)).await;
        assert!(st.contains("202"), "{st}");
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let (_, body) = send_http(addr, "GET", "/status", None).await;
    let snap: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((&snap["tahap"], &snap["error"]), (&json!("SKIPPED"), &Value::Null));
    assert_eq!(snap["hasil"]["pesan"], "belum ada data harga baru");

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].raw_key.as_deref(), Some("raw/a.parquet"));
    assert_eq!(seen[1], ml_http::control::CycleRequest::default());
}

#[tokio::test]
async fn new_data_that_arrives_during_a_run_is_trained_on_right_after_it() {
    let seen: Arc<std::sync::Mutex<Vec<ml_http::control::CycleRequest>>> = Arc::default();
    let sink = seen.clone();
    let executor: CycleExecutor = Arc::new(move |_progress, request| {
        sink.lock().unwrap().push(request);
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            Ok(json!({ "cycle_id": "C20261225T00Z", "status": "BERHASIL" }))
        })
    });
    let state = PipelineControlState::new(executor);
    let from = |sumber: &str| ml_http::control::CycleRequest {
        raw_key: Some(format!("raw/{sumber}.parquet")),
        sumber: Some(sumber.into()),
        ..Default::default()
    };
    assert!(state.start(None, Default::default()).0.is_some());
    // Two crawls and a button press during the run: one more run, for the data.
    assert!(state.start(None, from("PIHPS")).0.is_none());
    assert!(state.start(None, from("SP2KP")).0.is_none());
    assert!(state.start(None, Default::default()).0.is_none());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!state.snapshot().berjalan);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!((seen[1].sumber.as_deref(), &seen[1].raw_key), (Some("SP2KP"), &None));
}
