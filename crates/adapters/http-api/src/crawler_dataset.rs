//! `/v1/crawler/datasets*`: every crawl run that stored a raw Zone 1 Parquet file, and a paged, filtered preview of
//! one file for the superadmin dataset viewer.
//!
//! The object key comes from `crawl_runs.s3_prefix` of the run in the path, never from the client, and must be a
//! Parquet file under `raw/` of the bucket the API serves. Bucket names and full URLs are never sent back.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, Path, Query};
use axum::response::Response;
use axum::routing::get;
use chrono::{DateTime, FixedOffset, Utc};
use http::{HeaderValue, Method};
use http_core::{ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, normalize_single_line, reject_unsafe_chars, validate_bounded_int, validate_code};
use object_store_adapter::S3ArchiveReader;
use object_store_adapter::raw_preview::{PreviewFilter, PreviewResult, RecentObjects, raw_parquet_key};
use postgres_primary::{GrupDataset, PgCrawlerDatasetOps, RunDataset, SaringRunDataset};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::live::G1LiveDeps;
use crate::umum::{TOTAL_HEADER, galat, ok, teks, tidak_siap};

pub const CRAWLER_DATASET_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (
        Method::GET,
        "/v1/crawler/datasets",
        "sumber.lihat",
        64 * 1024,
        10,
        "Daftar dataset & riwayat run crawler berarsip Parquet",
    ),
    (
        Method::GET,
        "/v1/crawler/datasets/{run_id}/preview",
        "sumber.lihat",
        64 * 1024,
        30,
        "Pratinjau isi Parquet Zone 1 satu run (terpaginasi, tersaring)",
    ),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in CRAWLER_DATASET_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/crawler/datasets", get(daftar_dataset))
        .route("/v1/crawler/datasets/{run_id}/preview", get(pratinjau_dataset))
}

const MAKS_RUN: i64 = 200;
const BAWAAN_RUN: i64 = 50;
const MAKS_BARIS: i64 = 200;
const BAWAAN_BARIS: i64 = 100;
const MAKS_HALAMAN: i64 = 100_000;
const MAKS_RUN_ID: usize = 160;
const MAKS_Q: usize = 100;
const PESAN_TANPA_ARSIP: &str = "Arsip run ini tidak tersedia di object storage";

/// Two raw files of up to 12 MiB stay in memory, so paging or exporting one run downloads it once.
static ARSIP_TERBARU: RecentObjects = RecentObjects::new(2, 24 * 1024 * 1024);
/// At most two files are downloaded and decoded at a time (the API container has 256 MiB).
static GERBANG: Semaphore = Semaphore::const_new(2);

type Deps = Option<Extension<G1LiveDeps>>;

fn galat_kernel(e: KernelError) -> Response {
    match e {
        KernelError::Validation(m) => galat(ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => galat(ProblemCode::NotFound, m),
        KernelError::Conflict(m) => galat(ProblemCode::Conflict, m),
        other => http_core::internal_error("crawler-dataset", other),
    }
}

/// `run_id` of a crawl run (`2026-12-22T013955:PIHPS:pihps_harga_pangan_harian:BACKFILL`): `[A-Za-z0-9._:-]`,
/// 1 to 160 characters, without `..`.
pub fn validate_run_id(raw: &str) -> Result<String, KernelError> {
    reject_unsafe_chars("run_id", raw, false)?;
    let s = raw.trim();
    if s.is_empty() || s.len() > MAKS_RUN_ID {
        return Err(KernelError::Validation(format!(
            "run_id harus sepanjang 1–{MAKS_RUN_ID} karakter"
        )));
    }
    let boleh = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-');
    if s.contains("..") || !s.bytes().all(boleh) {
        return Err(KernelError::Validation(
            "run_id hanya boleh berisi huruf, angka, titik, titik dua, garis bawah, atau tanda hubung".into(),
        ));
    }
    Ok(s.to_string())
}

/// Whole number of a query in `min..=max`; blank means `bawaan`.
fn bilangan(nama: &str, raw: Option<String>, bawaan: i64, min: i64, max: i64) -> Result<i64, KernelError> {
    let Some(raw) = teks(raw) else { return Ok(bawaan) };
    reject_unsafe_chars(nama, &raw, false)?;
    let n = raw
        .parse::<i64>()
        .map_err(|_| KernelError::Validation(format!("{nama} harus bilangan bulat")))?;
    validate_bounded_int(nama, n, min, max)
}

fn kode(nama: &str, raw: Option<String>, maks: usize) -> Result<Option<String>, KernelError> {
    teks(raw).map(|v| validate_code(nama, &v, 1, maks)).transpose()
}

fn tanggal(nama: &str, raw: Option<String>) -> Result<Option<String>, KernelError> {
    teks(raw)
        .map(|v| kernel::validate_iso_date(nama, &v).map(|d| d.to_string()))
        .transpose()
}

fn siapkan(deps: &Deps) -> Result<(G1LiveDeps, PgCrawlerDatasetOps), Box<Response>> {
    let Some(Extension(live)) = deps else {
        return Err(Box::new(tidak_siap("crawler-dataset")));
    };
    let Some(ops) = live.ops_05_10.as_ref().map(|o| o.crawler_dataset()) else {
        return Err(Box::new(tidak_siap("crawler-dataset")));
    };
    Ok((live.clone(), ops))
}

/// Time in Western Indonesia (UTC+7), as the crawler schedule is written.
fn wib(t: DateTime<Utc>) -> String {
    match FixedOffset::east_opt(7 * 3600) {
        Some(zona) => t.with_timezone(&zona).format("%Y-%m-%d %H:%M:%S WIB").to_string(),
        None => t.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
    }
}

/// Label of a run status as the viewer names it; `STALE_CARRIED_FORWARD` is shown as `BASI`.
pub fn label_status(status: &str) -> &str {
    match status {
        "STALE_CARRIED_FORWARD" => "BASI",
        other => other,
    }
}

/// Folder of a run relative to the bucket (`raw/sumber=…/run_id=…/`), when the viewer can read it.
fn lokasi_relatif(r: &RunDataset, s3: Option<&S3ArchiveReader>) -> Option<String> {
    let bucket = s3?.bucket();
    raw_parquet_key(&r.s3_prefix, bucket).ok()?;
    let folder = r.s3_prefix.trim().strip_prefix("s3://")?.strip_prefix(bucket)?.strip_prefix('/')?;
    Some(folder.to_string())
}

fn run_json(r: &RunDataset, s3: Option<&S3ArchiveReader>) -> Value {
    let lokasi = lokasi_relatif(r, s3);
    json!({
        "run_id": r.run_id,
        "sumber": r.sumber,
        "dataset": r.dataset,
        "status": r.status,
        "status_label": label_status(&r.status),
        "pemicu": r.pemicu,
        "mulai": r.mulai,
        "selesai": r.selesai,
        "selesai_wib": r.selesai.map(wib),
        "crawl_date": r.crawl_date,
        "last_available_date": r.last_available_date,
        "periode_dari": r.periode_dari,
        "periode_sampai": r.periode_sampai,
        "jumlah_baru": r.jumlah_baru,
        "jumlah_diteruskan": r.jumlah_diteruskan,
        "payload_sha256": r.payload_sha256.trim(),
        "pesan": r.pesan,
        "arsip_tersedia": lokasi.is_some(),
        "lokasi_arsip": lokasi,
    })
}

fn grup_json(g: &GrupDataset, s3: Option<&S3ArchiveReader>) -> Value {
    json!({
        "sumber": g.terbaru.sumber,
        "dataset": g.terbaru.dataset,
        "jumlah_run": g.jumlah_run,
        "run_terbaru": run_json(&g.terbaru, s3),
    })
}

fn dengan_total(mut resp: Response, total: u64) -> Response {
    if let Ok(v) = HeaderValue::from_str(&total.to_string()) {
        resp.headers_mut().insert(TOTAL_HEADER, v);
    }
    resp
}

#[derive(Debug, Default, Deserialize)]
struct DaftarQuery {
    sumber: Option<String>,
    dataset: Option<String>,
    tahun: Option<String>,
    page: Option<String>,
    limit: Option<String>,
}

fn saring_daftar(q: DaftarQuery) -> Result<(SaringRunDataset, i64), KernelError> {
    let page = bilangan("page", q.page, 1, 1, MAKS_HALAMAN)?;
    let limit = bilangan("limit", q.limit, BAWAAN_RUN, 1, MAKS_RUN)?;
    let tahun = bilangan("tahun", q.tahun, 0, 2000, 2100)?;
    let saring = SaringRunDataset {
        sumber: kode("sumber", q.sumber, 32)?,
        dataset: kode("dataset", q.dataset, 80)?,
        tahun: i32::try_from(tahun).ok().filter(|t| *t > 0),
        limit,
        offset: (page - 1) * limit,
    };
    Ok((saring, page))
}

async fn daftar_dataset(deps: Deps, Query(q): Query<DaftarQuery>) -> Response {
    let (saring, page) = match saring_daftar(q) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let (live, ops) = match siapkan(&deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let (runs, total) = match ops.daftar_run(&saring).await {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let grup = match ops.grup_dataset(saring.sumber.as_deref()).await {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let cakupan = match (saring.sumber.as_deref(), saring.dataset.as_deref()) {
        (Some(s), Some(d)) => match ops.cakupan(s, d).await {
            Ok(v) => v,
            Err(e) => return galat_kernel(e),
        },
        _ => Vec::new(),
    };
    let s3 = live.s3.as_deref();
    let data = json!({
        "cakupan": cakupan.iter().map(|c| json!({
            "tahun": c.tahun, "jumlah_run": c.jumlah_run, "jumlah_baris": c.jumlah_baris,
        })).collect::<Vec<_>>(),
        "runs": runs.iter().map(|r| run_json(r, s3)).collect::<Vec<_>>(),
        "grup": grup.iter().map(|g| grup_json(g, s3)).collect::<Vec<_>>(),
        "halaman": { "page": page, "limit": saring.limit, "total": total },
        "object_storage_siap": s3.is_some(),
    });
    dengan_total(ok(data), u64::try_from(total).unwrap_or(0))
}

#[derive(Debug, Default, Deserialize)]
struct PratinjauQuery {
    page: Option<String>,
    limit: Option<String>,
    q: Option<String>,
    kabupaten: Option<String>,
    komoditas: Option<String>,
    indikator: Option<String>,
    periode_dari: Option<String>,
    periode_sampai: Option<String>,
}

/// Validated query of one preview: the filter, the page and its size.
fn saring_pratinjau(q: PratinjauQuery) -> Result<(PreviewFilter, i64, i64), KernelError> {
    let page = bilangan("page", q.page, 1, 1, MAKS_HALAMAN)?;
    let limit = bilangan("limit", q.limit, BAWAAN_BARIS, 1, MAKS_BARIS)?;
    let cari = teks(q.q)
        .map(|v| normalize_single_line("q", &v, 1, MAKS_Q))
        .transpose()?;
    let kabupaten = teks(q.kabupaten)
        .map(|v| kernel::validate_wilayah_kode(&v))
        .transpose()?;
    let filter = PreviewFilter {
        q: cari,
        kabupaten_kode: kabupaten,
        komoditas_kode: kode("komoditas", q.komoditas, 64)?,
        indikator: kode("indikator", q.indikator, 120)?,
        periode_dari: tanggal("periode_dari", q.periode_dari)?,
        periode_sampai: tanggal("periode_sampai", q.periode_sampai)?,
    };
    if let (Some(dari), Some(sampai)) = (&filter.periode_dari, &filter.periode_sampai)
        && dari > sampai
    {
        return Err(KernelError::Validation(
            "periode_dari tidak boleh melewati periode_sampai".into(),
        ));
    }
    Ok((filter, page, limit))
}

/// Answer of a preview: the run's metadata, the page as table rows and as JSON, and the manifest.
pub fn jawaban_pratinjau(
    run: &RunDataset,
    lokasi_arsip: &str,
    hasil: &PreviewResult,
    manifest: Option<Value>,
    page: i64,
    limit: i64,
) -> Value {
    let tercatat = run.payload_sha256.trim();
    let sha_cocok = (!tercatat.is_empty()).then(|| tercatat.eq_ignore_ascii_case(&hasil.sha256));
    let p = &hasil.page;
    let jumlah_halaman = p
        .total_cocok
        .div_ceil(u64::try_from(limit.max(1)).unwrap_or(1))
        .max(1);
    json!({
        "meta": {
            "run_id": run.run_id,
            "sumber": run.sumber,
            "dataset": run.dataset,
            "status": run.status,
            "status_label": label_status(&run.status),
            "pemicu": run.pemicu,
            "mulai": run.mulai,
            "selesai": run.selesai,
            "selesai_wib": run.selesai.map(wib),
            "crawl_date": run.crawl_date,
            "last_available_date": run.last_available_date,
            "jumlah_baru": run.jumlah_baru,
            "jumlah_diteruskan": run.jumlah_diteruskan,
            "jumlah_baris": p.total_baris,
            "payload_sha256": tercatat,
            "sha256_berkas": hasil.sha256,
            "sha256_cocok": sha_cocok,
            "ukuran_byte": hasil.ukuran_byte,
            "lokasi_arsip": lokasi_arsip,
            "pesan": run.pesan,
        },
        "columns": p.columns.iter().map(|c| json!({ "nama": c.nama, "tipe": c.tipe })).collect::<Vec<_>>(),
        "rows": p.rows,
        "raw_json": { "manifest": manifest, "baris": p.rows_json },
        "halaman": {
            "page": page,
            "limit": limit,
            "total_cocok": p.total_cocok,
            "total_baris": p.total_baris,
            "jumlah_halaman": jumlah_halaman,
        },
    })
}

async fn pratinjau_dataset(
    deps: Deps,
    Path(run_id): Path<String>,
    Query(q): Query<PratinjauQuery>,
) -> Response {
    let run_id = match validate_run_id(&run_id) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let (filter, page, limit) = match saring_pratinjau(q) {
        Ok(v) => v,
        Err(e) => return galat_kernel(e),
    };
    let (live, ops) = match siapkan(&deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let run = match ops.run_by_id(&run_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return galat(ProblemCode::NotFound, "Run crawler tidak ditemukan"),
        Err(e) => return galat_kernel(e),
    };
    if run.s3_prefix.trim().is_empty() {
        return galat(
            ProblemCode::Conflict,
            format!(
                "Run ini tidak menyimpan arsip Parquet (status {}).",
                label_status(&run.status)
            ),
        );
    }
    let Some(s3) = live.s3.clone() else {
        return tidak_siap("object storage (S3/R2)");
    };
    pratinjau_run(&run, &s3, &filter, page, limit).await
}

/// Preview of a run already loaded from the database.
pub async fn pratinjau_run(
    run: &RunDataset,
    s3: &Arc<S3ArchiveReader>,
    filter: &PreviewFilter,
    page: i64,
    limit: i64,
) -> Response {
    let key = match raw_parquet_key(&run.s3_prefix, s3.bucket()) {
        Ok(k) => k,
        Err(alasan) => {
            tracing::warn!(run_id = %run.run_id, alasan = alasan.as_str(), "arsip run ditolak oleh dataset viewer");
            return galat(ProblemCode::Conflict, PESAN_TANPA_ARSIP);
        }
    };
    let lokasi = key
        .rsplit_once('/')
        .map_or(key.as_str(), |(folder, _)| folder)
        .to_string()
        + "/";
    let Ok(_izin) = GERBANG.acquire().await else {
        return galat(
            ProblemCode::ServiceUnavailable,
            "Pratinjau dataset sedang tidak tersedia",
        );
    };
    let offset = u64::try_from((page - 1) * limit).unwrap_or(0);
    let baris = usize::try_from(limit).unwrap_or(1);
    let hasil = match s3
        .preview_raw_parquet(&key, filter, offset, baris, Some(&ARSIP_TERBARU))
        .await
    {
        Ok(h) => h,
        Err(KernelError::NotFound(_)) => {
            return galat(
                ProblemCode::NotFound,
                "Berkas Parquet run ini tidak ditemukan di object storage",
            );
        }
        Err(e) => return galat_kernel(e),
    };
    let manifest = s3.read_run_manifest(&run.run_id).await;
    let total = hasil.page.total_cocok;
    dengan_total(
        ok(jawaban_pratinjau(run, &lokasi, &hasil, manifest, page, limit)),
        total,
    )
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use chrono::NaiveDate;
    use object_store_adapter::raw_preview::{PreviewColumn, PreviewPage};
    use serde_json::Map;

    use super::*;

    fn run(prefix: &str) -> RunDataset {
        RunDataset {
            run_id: "2026-12-22T07:LAPANGAN:entri_harga:JADWAL".into(),
            sumber: "LAPANGAN".into(),
            dataset: "entri_harga".into(),
            status: "STALE_CARRIED_FORWARD".into(),
            pemicu: "JADWAL".into(),
            mulai: "2026-12-22T00:00:00Z".parse().unwrap(),
            selesai: Some("2026-12-22T00:00:30Z".parse().unwrap()),
            crawl_date: NaiveDate::from_ymd_opt(2026, 12, 22).unwrap(),
            last_available_date: NaiveDate::from_ymd_opt(2026, 12, 21),
            periode_dari: None,
            periode_sampai: None,
            jumlah_baru: 12,
            jumlah_diteruskan: 0,
            s3_prefix: prefix.into(),
            payload_sha256: "AB12".into(),
            pesan: "uji".into(),
        }
    }

    async fn badan(resp: Response) -> (u16, Value) {
        let status = resp.status().as_u16();
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[test]
    fn run_ids_of_the_crawler_pass_and_paths_do_not() {
        for ok in [
            "2026-12-22T013955:PIHPS:pihps_harga_pangan_harian:BACKFILL",
            "2026-12-22T07:LAPANGAN:entri_harga:JADWAL",
            "a",
        ] {
            assert_eq!(validate_run_id(ok).unwrap(), ok);
        }
        let panjang = "a".repeat(161);
        for bad in [
            "",
            " ",
            "../raw",
            "a/b",
            "a..b",
            "a b",
            "a%2Fb",
            "a\nb",
            "s3://x",
            panjang.as_str(),
        ] {
            assert!(validate_run_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn preview_query_is_validated() {
        let q = |f: fn(&mut PratinjauQuery)| {
            let mut q = PratinjauQuery::default();
            f(&mut q);
            saring_pratinjau(q)
        };
        let (f, page, limit) = q(|_| {}).unwrap();
        assert!(f.is_empty());
        assert_eq!((page, limit), (1, BAWAAN_BARIS));
        let (f, _, _) = q(|q| {
            q.q = Some("  beras ".into());
            q.kabupaten = Some("1171".into());
            q.periode_dari = Some("2026-12-01".into());
        })
        .unwrap();
        assert_eq!(
            (
                f.q.as_deref(),
                f.kabupaten_kode.as_deref(),
                f.periode_dari.as_deref()
            ),
            (Some("beras"), Some("1171"), Some("2026-12-01"))
        );
        assert!(q(|q| q.limit = Some("201".into())).is_err());
        assert!(q(|q| q.page = Some("0".into())).is_err());
        assert!(q(|q| q.page = Some("satu".into())).is_err());
        assert!(q(|q| q.kabupaten = Some("11/71".into())).is_err());
        assert!(q(|q| q.q = Some("<script>".into())).is_err());
        assert!(q(|q| q.periode_dari = Some("2026-13-01".into())).is_err());
        assert!(
            q(|q| {
                q.periode_dari = Some("2026-12-02".into());
                q.periode_sampai = Some("2026-12-01".into());
            })
            .is_err()
        );
    }

    #[tokio::test]
    async fn archives_outside_the_own_bucket_are_refused_without_naming_them() {
        let s3 = Arc::new(S3ArchiveReader::in_memory("garda-uji"));
        let f = PreviewFilter::default();
        for prefix in [
            "s3://bucket-lain/raw/sumber=X/run_id=1/",
            "/data/raw/sumber=X/run_id=1/",
            "s3://garda-uji/raw/../rahasia/",
            "s3://garda-uji/raw/_shadow/run_id=1/",
            "s3://garda-uji/curated/x/",
        ] {
            let (status, body) = badan(pratinjau_run(&run(prefix), &s3, &f, 1, 10).await).await;
            assert_eq!(status, 409, "{prefix}");
            let teks = body.to_string();
            assert!(
                !teks.contains("bucket-lain") && !teks.contains("rahasia") && !teks.contains("/data/"),
                "{teks}"
            );
        }
        let (status, body) =
            badan(pratinjau_run(&run("s3://garda-uji/raw/sumber=X/run_id=1/"), &s3, &f, 1, 10).await).await;
        assert_eq!(status, 404);
        assert!(!body.to_string().contains("sumber=X"), "{body}");
    }

    #[test]
    fn answer_carries_metadata_rows_and_manifest_without_the_bucket() {
        let mut baris = Map::new();
        baris.insert("kabupaten_kode".into(), json!("1171"));
        let hasil = PreviewResult {
            page: PreviewPage {
                columns: vec![PreviewColumn {
                    nama: "kabupaten_kode".into(),
                    tipe: "teks",
                }],
                rows: vec![baris.clone()],
                rows_json: vec![baris],
                total_cocok: 201,
                total_baris: 900,
            },
            ukuran_byte: 4096,
            sha256: "ab12".into(),
        };
        let r = run("s3://garda-uji/raw/sumber=LAPANGAN/run_id=1/");
        let v = jawaban_pratinjau(
            &r,
            "raw/sumber=LAPANGAN/run_id=1/",
            &hasil,
            Some(json!({ "row_count": 900 })),
            2,
            100,
        );
        assert_eq!(v["meta"]["status_label"], json!("BASI"));
        assert_eq!(v["meta"]["selesai_wib"], json!("2026-12-22 07:00:30 WIB"));
        assert_eq!(v["meta"]["sha256_cocok"], json!(true));
        assert_eq!(v["meta"]["ukuran_byte"], json!(4096));
        assert_eq!(v["meta"]["jumlah_baris"], json!(900));
        assert_eq!(
            v["halaman"],
            json!({ "page": 2, "limit": 100, "total_cocok": 201, "total_baris": 900, "jumlah_halaman": 3 })
        );
        assert_eq!(
            v["columns"],
            json!([{ "nama": "kabupaten_kode", "tipe": "teks" }])
        );
        assert_eq!(v["rows"][0]["kabupaten_kode"], json!("1171"));
        assert_eq!(v["raw_json"]["manifest"]["row_count"], json!(900));
        assert!(!v.to_string().contains("s3://"), "{v}");

        let mut tanpa_sha = r.clone();
        tanpa_sha.payload_sha256 = "  ".into();
        assert_eq!(
            jawaban_pratinjau(&tanpa_sha, "", &hasil, None, 1, 100)["meta"]["sha256_cocok"],
            Value::Null
        );
    }

    #[test]
    fn listed_runs_name_only_the_relative_folder() {
        let s3 = S3ArchiveReader::in_memory("garda-uji");
        let v = run_json(&run("s3://garda-uji/raw/sumber=LAPANGAN/run_id=1/"), Some(&s3));
        assert_eq!(
            (v["arsip_tersedia"].clone(), v["lokasi_arsip"].clone()),
            (json!(true), json!("raw/sumber=LAPANGAN/run_id=1/"))
        );
        let lain = run_json(&run("s3://lain/raw/sumber=LAPANGAN/run_id=1/"), Some(&s3));
        assert_eq!(
            (lain["arsip_tersedia"].clone(), lain["lokasi_arsip"].clone()),
            (json!(false), Value::Null)
        );
        assert_eq!(
            run_json(&run("s3://garda-uji/raw/x/"), None)["arsip_tersedia"],
            json!(false)
        );
        assert!(!lain.to_string().contains("s3://"));
        assert_eq!(v["payload_sha256"], json!("AB12"));
    }
}
