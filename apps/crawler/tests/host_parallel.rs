#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
//! One worker per host, at most ten at once. The `_pg` tests need `TEST_DATABASE_URL`.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use crawler::config::{CrawlerConfig, parse_max_workers};
use crawler::orchestrator::{CrawlOrchestrator, RunRange, RunReport, select_ml_trigger};
use crawler::storage::Zone1ParquetWriter;
use crawler_core::domain::{
    BLOCKED_CAPTCHA, CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RunSummary, SourceAdapter, SourceStatus, TimeSeriesSpec, TriggerType,
};
use pg_shared::HostLocks;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio_util::sync::CancellationToken;

/// Counts how many fetches run at once, in total and per host.
#[derive(Default)]
struct Probe {
    state: Mutex<ProbeState>,
}

#[derive(Default)]
struct ProbeState {
    active: usize,
    peak: usize,
    hosts: HashMap<String, (usize, usize)>,
    order: Vec<String>,
}

struct Visit<'a>(&'a Probe, String);

impl Probe {
    fn enter(&self, host: &str, label: String) -> Visit<'_> {
        let mut s = self.state.lock().unwrap();
        s.active += 1;
        s.peak = s.peak.max(s.active);
        let h = s.hosts.entry(host.into()).or_default();
        h.0 += 1;
        h.1 = h.1.max(h.0);
        s.order.push(label);
        Visit(self, host.into())
    }
    fn peak(&self) -> usize {
        self.state.lock().unwrap().peak
    }
    fn host_peak(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .hosts
            .values()
            .map(|h| h.1)
            .max()
            .unwrap_or(0)
    }
    fn order(&self) -> Vec<String> {
        self.state.lock().unwrap().order.clone()
    }
}

impl Drop for Visit<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.state.lock() {
            s.active -= 1;
            if let Some(h) = s.hosts.get_mut(&self.1) {
                h.0 -= 1;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Behaviour {
    Works,
    Fails,
    Panics,
    Captcha,
    LeavesItsHost,
    /// The source answers without prices, as on a holiday.
    Empty,
    /// The only failures are ones the adapter calls harmless.
    Tolerated,
}

struct FakeSource {
    code: &'static str,
    host: String,
    datasets: usize,
    takes: Duration,
    behaviour: Behaviour,
    probe: Arc<Probe>,
}

#[async_trait]
impl SourceAdapter for FakeSource {
    fn source_code(&self) -> &'static str {
        self.code
    }
    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        (0..self.datasets)
            .map(|i| DatasetDefinition::new(format!("ds{i}"), "raw_uji", "daily", 2, 0))
            .collect()
    }
    fn target_url(&self, _: &DatasetDefinition) -> String {
        format!("https://{}/data", self.host)
    }
    fn expected_series(&self, _: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        Vec::new()
    }
    async fn fetch_daily(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        today: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        self.fetch(ds, client, today).await
    }
    async fn fetch_backfill(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        start: NaiveDate,
        _: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        self.fetch(ds, client, start).await
    }
}

impl FakeSource {
    async fn fetch(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        day: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let _visit = self
            .probe
            .enter(&self.host, format!("{}:{}:{}", self.code, ds.name, day.year()));
        tokio::time::sleep(self.takes).await;
        match self.behaviour {
            Behaviour::Works => {}
            Behaviour::Fails => return Err(CrawlerError::CircuitOpen(self.host.clone())),
            Behaviour::Panics => panic!("uji panic"),
            Behaviour::Captcha => return Ok(vec![FetchOutcome::skipped(BLOCKED_CAPTCHA, "uji")]),
            Behaviour::Empty => return Ok(vec![FetchOutcome { request_count: 1, ..FetchOutcome::default() }]),
            Behaviour::Tolerated => {
                return Ok(vec![FetchOutcome {
                    request_count: 1,
                    failed_count: 1,
                    tolerated_count: 1,
                    ..FetchOutcome::default()
                }]);
            }
            Behaviour::LeavesItsHost => {
                return client
                    .get_json("https://lain.uji/x", &[])
                    .await
                    .map(|_| Vec::new());
            }
        }
        let spec = TimeSeriesSpec {
            source_code: self.code.into(),
            dataset_name: ds.name.clone(),
            collection: ds.collection.clone(),
            series_key: "uji:11".into(),
            indicator: "uji".into(),
            unit: "x".into(),
            frequency: Frequency::Daily,
            commodity_code: None,
            regency_code: Some("11".into()),
            source_url: String::new(),
            validation_status: String::new(),
        };
        let mut out = FetchOutcome::default();
        out.points
            .push(DataPoint::fresh(spec, day, 1.0, "https://uji/", BTreeMap::new()));
        Ok(vec![out])
    }
}

fn source(code: &'static str, host: &str, probe: &Arc<Probe>) -> FakeSource {
    FakeSource {
        code,
        host: host.into(),
        datasets: 1,
        takes: Duration::from_millis(100),
        behaviour: Behaviour::Works,
        probe: probe.clone(),
    }
}

fn dynamic(sources: Vec<FakeSource>) -> Vec<Arc<dyn SourceAdapter>> {
    sources
        .into_iter()
        .map(|s| Arc::new(s) as Arc<dyn SourceAdapter>)
        .collect()
}

const CODES: [&str; 12] = [
    "UJI_H00", "UJI_H01", "UJI_H02", "UJI_H03", "UJI_H04", "UJI_H05", "UJI_H06", "UJI_H07", "UJI_H08",
    "UJI_H09", "UJI_H10", "UJI_H11",
];

fn twelve_hosts(probe: &Arc<Probe>) -> Vec<Arc<dyn SourceAdapter>> {
    dynamic(
        CODES
            .iter()
            .map(|c| source(c, &format!("{}.uji", c.to_lowercase()), probe))
            .collect(),
    )
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("garda-uji-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn orchestrator(name: &str, pool: Option<PgPool>, connections: u32) -> CrawlOrchestrator {
    let cfg = CrawlerConfig {
        db_max_connections: connections,
        ..CrawlerConfig::from_env().unwrap()
    };
    let dir = std::env::temp_dir().join(format!("garda-uji-host-{name}-{}", std::process::id()));
    CrawlOrchestrator::new(cfg, Zone1ParquetWriter::local_only(dir, "uji", "raw"), pool)
}

async fn run(
    orch: &CrawlOrchestrator,
    sources: Vec<Arc<dyn SourceAdapter>>,
    trigger: TriggerType,
) -> RunReport {
    let work = orch.run_adapters(
        sources,
        trigger,
        RunRange::default(),
        CancellationToken::new(),
        None,
    );
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .expect("macet")
        .expect("run")
}

async fn pool(connections: u32) -> Option<PgPool> {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return None;
    };
    let options = PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(Duration::from_secs(5));
    Some(options.connect(&dsn).await.unwrap())
}

async fn clear(pool: &PgPool, codes: &[&str]) {
    for table in ["crawl_runs", "crawl_data_keys", "crawl_backfill_checkpoint"] {
        let codes: Vec<String> = codes.iter().map(|c| (*c).to_string()).collect();
        sqlx::query(&format!("DELETE FROM public.{table} WHERE sumber = ANY($1)"))
            .bind(codes)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// `(rows written, distinct keys)` of a source.
async fn stored(pool: &PgPool, code: &str) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT coalesce(sum(jumlah_baru), 0)::int8 FROM crawl_runs WHERE sumber = $1),
                (SELECT count(*) FROM crawl_data_keys WHERE sumber = $1)",
    )
    .bind(code)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn the_worker_limit_is_one_to_ten() {
    assert_eq!(parse_max_workers(None).unwrap(), 10);
    assert_eq!(parse_max_workers(Some(" 3 ")).unwrap(), 3);
    for bad in ["0", "11", "-1", "banyak"] {
        assert!(parse_max_workers(Some(bad)).is_err(), "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn twelve_hosts_all_finish_with_at_most_ten_at_once() {
    let probe = Arc::new(Probe::default());
    let report = run(
        &orchestrator("dua-belas", None, 6),
        twelve_hosts(&probe),
        TriggerType::Manual,
    )
    .await;
    assert_eq!(report.summaries.len(), 12);
    assert!(report.summaries.iter().all(|s| s.status != SourceStatus::Error));
    assert_eq!((probe.peak(), probe.host_peak()), (10, 1));
    // The order of the plan is kept, whatever finished first.
    assert!(report.summaries.iter().map(|s| s.source_code.as_str()).eq(CODES));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_runs_of_one_process_share_the_limit() {
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("bersama", None, 6);
    tokio::join!(
        run(&orch, twelve_hosts(&probe), TriggerType::Manual),
        run(&orch, twelve_hosts(&probe), TriggerType::Backfill)
    );
    assert_eq!(probe.peak(), 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_sources_on_one_host_share_a_worker() {
    let probe = Arc::new(Probe::default());
    let mut a = source("UJI_A", "sama.uji", &probe);
    a.datasets = 3;
    let sources = dynamic(vec![
        a,
        source("UJI_B", "SAMA.uji", &probe),
        source("UJI_C", "lain.uji", &probe),
    ]);
    let report = run(&orchestrator("sama", None, 6), sources, TriggerType::Manual).await;
    assert_eq!(
        (report.summaries.len(), probe.peak(), probe.host_peak()),
        (5, 2, 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_or_panicking_host_leaves_the_others_alone() {
    let probe = Arc::new(Probe::default());
    let with = |code, host: &str, behaviour| FakeSource {
        behaviour,
        takes: Duration::from_millis(10),
        ..source(code, host, &probe)
    };
    let sources = dynamic(vec![
        with("UJI_PANIK", "panik.uji", Behaviour::Panics),
        with("UJI_GAGAL", "gagal.uji", Behaviour::Fails),
        with("UJI_CAPTCHA", "captcha.uji", Behaviour::Captcha),
        with("UJI_KELUAR", "keluar.uji", Behaviour::LeavesItsHost),
        FakeSource {
            datasets: 3,
            ..source("UJI_SEHAT", "sehat.uji", &probe)
        },
    ]);
    let report = run(&orchestrator("gagal", None, 6), sources, TriggerType::Manual).await;
    let of = |code: &str| {
        report
            .summaries
            .iter()
            .filter(|s| s.source_code == code)
            .collect::<Vec<_>>()
    };
    assert_eq!(of("UJI_SEHAT").len(), 3);
    assert!(of("UJI_SEHAT").iter().all(|s| s.new_count == 1));
    assert_eq!(of("UJI_PANIK")[0].status, SourceStatus::Error);
    assert!(of("UJI_PANIK")[0].message.contains("berhenti tak terduga"));
    assert_eq!(of("UJI_GAGAL")[0].status, SourceStatus::Error);
    assert_eq!(of("UJI_CAPTCHA")[0].status, SourceStatus::Skipped);
    assert!(
        of("UJI_KELUAR")[0].message.contains("ditolak"),
        "{}",
        of("UJI_KELUAR")[0].message
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn two_instances_never_share_a_host_and_run_a_slot_once_pg() {
    let (Some(a), Some(b)) = (pool(4).await, pool(4).await) else {
        return;
    };
    clear(&a, &["UJI_DUA"]).await;
    folder("dua");
    let probe = Arc::new(Probe::default());
    let sources = || {
        dynamic(vec![FakeSource {
            datasets: 4,
            ..source("UJI_DUA", "dua.uji", &probe)
        }])
    };
    // Two pools are two sets of sessions, as two processes have.
    let (first, second) = (
        orchestrator("dua", Some(a.clone()), 4),
        orchestrator("dua", Some(b), 4),
    );
    let (x, y) = tokio::join!(
        run(&first, sources(), TriggerType::Scheduled),
        run(&second, sources(), TriggerType::Scheduled)
    );
    assert_eq!(
        x.summaries.len() + y.summaries.len(),
        4,
        "tiap potongan slot tepat sekali"
    );
    let (x, y) = tokio::join!(
        run(&first, sources(), TriggerType::Manual),
        run(&second, sources(), TriggerType::Backfill)
    );
    assert_eq!((x.summaries.len(), y.postponed_hosts.len()), (4, 0));
    assert_eq!(probe.host_peak(), 1);
    assert!(
        select_ml_trigger(&x.summaries).is_none(),
        "tanpa baris baru ML tidak dipicu"
    );
    clear(&a, &["UJI_DUA"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_pool_does_not_deadlock_pg() {
    let Some(small) = pool(2).await else { return };
    clear(&small, &CODES).await;
    folder("kecil");
    let probe = Arc::new(Probe::default());
    let report = run(
        &orchestrator("kecil", Some(small.clone()), 2),
        twelve_hosts(&probe),
        TriggerType::Scheduled,
    )
    .await;
    assert_eq!(
        report.summaries.iter().filter(|s| s.new_count == 1).count(),
        12,
        "{:?}",
        report.summaries
    );
    assert_eq!(probe.peak(), 10);
    clear(&small, &CODES).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pool_without_room_for_storing_is_refused_pg() {
    let Some(single) = pool(1).await else { return };
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("satu", Some(single), 1);
    let work = orch.run_adapters(
        twelve_hosts(&probe),
        TriggerType::Manual,
        RunRange::default(),
        CancellationToken::new(),
        None,
    );
    let error = work.await.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(error.contains("CRAWLER_DB_MAX_CONNS"), "{error}");
    assert!(probe.order().is_empty(), "tidak ada permintaan sebelum ditolak");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_host_is_postponed_without_losing_its_slot_pg() {
    let Some(db) = pool(6).await else { return };
    clear(&db, &["UJI_SIBUK", "UJI_BEBAS"]).await;
    folder("sibuk");
    let probe = Arc::new(Probe::default());
    let sources = || {
        dynamic(vec![
            source("UJI_SIBUK", "sibuk.uji", &probe),
            source("UJI_BEBAS", "bebas.uji", &probe),
        ])
    };
    let orch = orchestrator("sibuk", Some(db.clone()), 6).with_host_wait(Duration::from_millis(1500));
    let other = HostLocks::open(&db).await.unwrap();
    assert!(other.try_lock("sibuk.uji").await.unwrap());

    let first = run(&orch, sources(), TriggerType::Scheduled).await;
    assert_eq!(first.postponed_hosts, ["sibuk.uji"]);
    let skipped = first
        .summaries
        .iter()
        .find(|s| s.source_code == "UJI_SIBUK")
        .unwrap();
    assert!(
        skipped.status == SourceStatus::Skipped && skipped.message.starts_with("DILEWATI: host sibuk.uji")
    );
    assert_eq!(probe.order().len(), 1, "host lain tetap jalan");

    other.close().await;
    let second = run(&orch, sources(), TriggerType::Scheduled).await;
    assert!(second.postponed_hosts.is_empty());
    assert_eq!(second.summaries.len(), 1, "hanya yang tertunda");
    assert_eq!(second.summaries[0].new_count, 1);
    clear(&db, &["UJI_SIBUK", "UJI_BEBAS"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backfill_gives_way_to_a_daily_run_pg() {
    let Some(db) = pool(8).await else { return };
    clear(&db, &["UJI_LAMA", "UJI_HARIAN"]).await;
    folder("giliran");
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("giliran", Some(db.clone()), 8);
    let long = FakeSource {
        takes: Duration::from_millis(700),
        ..source("UJI_LAMA", "giliran.uji", &probe)
    };
    let range = RunRange {
        from: NaiveDate::from_ymd_opt(2017, 1, 1),
        to: None,
    };
    let backfill = orch.run_adapters(
        dynamic(vec![long]),
        TriggerType::Backfill,
        range,
        CancellationToken::new(),
        None,
    );
    let daily = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        run(
            &orch,
            dynamic(vec![source("UJI_HARIAN", "giliran.uji", &probe)]),
            TriggerType::Scheduled,
        )
        .await
    };
    let (backfill, daily) = tokio::join!(backfill, daily);
    let backfill = backfill.unwrap();
    assert_eq!(
        (backfill.summaries.len(), daily.summaries.len(), probe.host_peak()),
        (10, 1, 1)
    );
    let order = probe.order();
    let at = order.iter().position(|l| l.starts_with("UJI_HARIAN")).unwrap();
    assert!(at < 6, "harian harus menyela backfill: {order:?}");
    clear(&db, &["UJI_LAMA", "UJI_HARIAN"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_backfill_resumes_without_missing_or_double_rows_pg() {
    let Some(db) = pool(6).await else { return };
    clear(&db, &["UJI_BATAL"]).await;
    let dir = folder("batal");
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("batal", Some(db.clone()), 6);
    let sources = || {
        dynamic(vec![FakeSource {
            datasets: 2,
            ..source("UJI_BATAL", "batal.uji", &probe)
        }])
    };
    let range = RunRange {
        from: NaiveDate::from_ymd_opt(2017, 1, 1),
        to: None,
    };
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let begun = std::time::Instant::now();
    // Cancel while the piece after the third is being read, however slow the machine is.
    let after_three = move |_: &str, _: &str, done: usize, _: usize, summary: Option<&RunSummary>| {
        if done == 0 {
            eprintln!("potongan pertama mulai setelah {:?}", begun.elapsed());
        }
        if done == 3 && summary.is_none() {
            stop.cancel();
        }
    };
    let first = orch
        .run_adapters(
            sources(),
            TriggerType::Backfill,
            range,
            cancel,
            Some(&after_three),
        )
        .await
        .unwrap();
    assert!(
        (3..20).contains(&first.summaries.len()),
        "{}",
        first.summaries.len()
    );
    assert!(orch.wait_idle(Duration::from_secs(1)).await);

    let second = orch
        .run_adapters(
            sources(),
            TriggerType::Backfill,
            range,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(first.summaries.len() + second.summaries.len(), 20);
    assert_eq!(stored(&db, "UJI_BATAL").await, (20, 20));
    std::fs::remove_dir_all(dir).unwrap();
    clear(&db, &["UJI_BATAL"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn losing_the_lock_connection_stops_the_host_and_keeps_the_rest_due_pg() {
    let Some(db) = pool(6).await else { return };
    clear(&db, &["UJI_PUTUS"]).await;
    folder("putus");
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("putus", Some(db.clone()), 6);
    let sources = || {
        dynamic(vec![FakeSource {
            datasets: 5,
            takes: Duration::from_millis(400),
            ..source("UJI_PUTUS", "putus.uji", &probe)
        }])
    };
    let cut = async {
        tokio::time::sleep(Duration::from_millis(600)).await;
        let n: i64 = sqlx::query_scalar(
            "SELECT count(pg_terminate_backend(pid)) FROM pg_locks l
              CROSS JOIN (SELECT hashtextextended('garda.job.crawler.host.putus.uji', 0) AS k) h
              WHERE l.locktype = 'advisory' AND l.granted
                AND l.classid::int8 = ((h.k >> 32) & 4294967295) AND l.objid::int8 = (h.k & 4294967295)",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(n, 1);
    };
    let (first, ()) = tokio::join!(run(&orch, sources(), TriggerType::Scheduled), cut);
    assert_eq!(first.postponed_hosts, ["putus.uji"]);
    run(&orch, sources(), TriggerType::Scheduled).await;
    assert_eq!(stored(&db, "UJI_PUTUS").await, (5, 5));
    clear(&db, &["UJI_PUTUS"]).await;
}

/// A holiday answer or a province the portal cannot serve: not red, no training, and stored rows stay as they were.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_answer_keeps_stored_rows_and_starts_no_training_pg() {
    const CODE: &str = "UJI_LIBUR";
    let Some(db) = pool(6).await else { return };
    clear(&db, &[CODE]).await;
    let probe = Arc::new(Probe::default());
    let orch = orchestrator("libur", Some(db.clone()), 6);
    let with = |behaviour| dynamic(vec![FakeSource { behaviour, ..source(CODE, "libur.uji", &probe) }]);

    let first = run(&orch, with(Behaviour::Works), TriggerType::Manual).await;
    assert_eq!(first.summaries[0].status, SourceStatus::Fresh, "{}", first.summaries[0].message);
    let before = stored(&db, CODE).await;
    for (behaviour, says) in [(Behaviour::Empty, "NO_NEW_DATA"), (Behaviour::Tolerated, "gagal 1/1")] {
        let report = run(&orch, with(behaviour), TriggerType::Manual).await;
        let s = &report.summaries[0];
        assert_eq!((s.status, s.new_count), (SourceStatus::StaleCarriedForward, 0), "{}", s.message);
        assert!(s.message.contains(says), "{}", s.message);
        assert!(select_ml_trigger(&report.summaries).is_none());
        assert_eq!(stored(&db, CODE).await, before);
    }
    clear(&db, &[CODE]).await;
    let _ = std::fs::remove_dir_all(folder("libur"));
}
