//! Paged, filtered and redacted read of one Zone 1 raw Parquet file for the crawler dataset viewer.
//!
//! The object key always comes from `crawl_runs.s3_prefix`, never from a client, and must name a Parquet file under
//! `raw/` of the bucket this reader serves. Columns are read by name, so files with extra or missing columns still
//! open; only the requested page is turned into JSON.

use std::collections::VecDeque;
use std::sync::Mutex;

use arrow_array::cast::AsArray;
use arrow_array::temporal_conversions::as_date;
use arrow_array::types::{
    Date32Type, Float32Type, Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, UInt8Type, UInt16Type,
    UInt32Type, UInt64Type,
};
use arrow_array::{Array, ArrayRef, RecordBatch};
use arrow_schema::{DataType, Schema};
use bytes::Bytes;
use kernel::KernelError;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

use crate::S3ArchiveReader;

/// Folder of every raw crawler object in the bucket.
pub const RAW_PREFIX: &str = "raw";
/// Largest raw Parquet file the viewer downloads (the API container has 256 MiB of memory).
pub const MAX_PREVIEW_BYTES: u64 = 32 * 1024 * 1024;
/// Largest manifest read next to a run.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Rows decoded at a time; the whole file is never held as rows.
const BATCH_ROWS: usize = 1024;
/// Replacement for personal identifiers and secrets.
pub const REDACTED: &str = "[disamarkan]";
const SHADOW_MARKER: &str = "_shadow/";
/// The crawler writes one file per run into the folder named by `s3_prefix`.
const PART_FILE: &str = "part-000.parquet";
const ATRIBUT: &str = "atribut_json";
const URL_SUMBER: &str = "url_sumber";

/// Why a recorded `s3_prefix` cannot be read by the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    /// The run stored nothing.
    Empty,
    /// A local path or another scheme: written without object storage.
    NotObjectStorage,
    ForeignBucket,
    OutsideRaw,
    /// Traversal, shadow data or characters a key of the crawler never has.
    Unsafe,
    NotParquet,
}

impl KeyRefusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::NotObjectStorage => "not_object_storage",
            Self::ForeignBucket => "foreign_bucket",
            Self::OutsideRaw => "outside_raw",
            Self::Unsafe => "unsafe",
            Self::NotParquet => "not_parquet",
        }
    }
}

/// Parquet key of a run from its recorded `s3://<bucket>/raw/…/` folder (or file), for the bucket of this reader.
pub fn raw_parquet_key(s3_prefix: &str, bucket: &str) -> Result<String, KeyRefusal> {
    let recorded = s3_prefix.trim();
    if recorded.is_empty() {
        return Err(KeyRefusal::Empty);
    }
    let rest = recorded
        .strip_prefix("s3://")
        .ok_or(KeyRefusal::NotObjectStorage)?;
    if !rest.contains('/') {
        return Err(KeyRefusal::NotObjectStorage);
    }
    let own = if bucket.is_empty() { None } else { rest.strip_prefix(bucket) };
    let key = own
        .and_then(|r| r.strip_prefix('/'))
        .ok_or(KeyRefusal::ForeignBucket)?;
    if !key.starts_with(&format!("{RAW_PREFIX}/")) {
        return Err(KeyRefusal::OutsideRaw);
    }
    let unsafe_char =
        |c: char| c.is_control() || matches!(c, '\\' | '?' | '#' | '%' | '\'' | '"' | '<' | '>');
    if key.contains("..") || key.contains("//") || key.contains(SHADOW_MARKER) || key.chars().any(unsafe_char)
    {
        return Err(KeyRefusal::Unsafe);
    }
    let key = if key.ends_with('/') {
        format!("{key}{PART_FILE}")
    } else {
        key.to_string()
    };
    if key.ends_with(".parquet") {
        Ok(key)
    } else {
        Err(KeyRefusal::NotParquet)
    }
}

/// Manifest key written by the crawler next to every run (`raw/_manifests/run_id=<id>.json`).
pub fn manifest_key(run_id: &str) -> String {
    format!("{RAW_PREFIX}/_manifests/run_id={run_id}.json")
}

/// Lowercase hex SHA-256 of `bytes` (the crawler records the same digest of the Parquet file).
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Filters of one preview. Codes match exactly, `periode` is an inclusive `YYYY-MM-DD` range, `q` is a
/// case-insensitive substring over every text and number column.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewFilter {
    pub q: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub indikator: Option<String>,
    pub periode_dari: Option<String>,
    pub periode_sampai: Option<String>,
}

impl PreviewFilter {
    pub fn is_empty(&self) -> bool {
        [
            &self.q,
            &self.kabupaten_kode,
            &self.komoditas_kode,
            &self.indikator,
            &self.periode_dari,
            &self.periode_sampai,
        ]
        .iter()
        .all(|v| v.as_deref().is_none_or(|s| s.is_empty()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewColumn {
    pub nama: String,
    /// `teks`, `angka`, `boolean`, `tanggal`, `json` or `lainnya`.
    pub tipe: &'static str,
}

/// One page of a raw file.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewPage {
    pub columns: Vec<PreviewColumn>,
    /// Rows for a table: scalars only, `atribut_json` as compact redacted JSON text.
    pub rows: Vec<Map<String, Value>>,
    /// The same rows with `atribut_json` as a JSON object.
    pub rows_json: Vec<Map<String, Value>>,
    pub total_cocok: u64,
    pub total_baris: u64,
}

/// A downloaded raw file with what the viewer reports about it.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewResult {
    pub page: PreviewPage,
    pub ukuran_byte: u64,
    pub sha256: String,
}

/// Small in-process cache of immutable raw objects, so paging through one run does not download it again.
#[derive(Debug)]
pub struct RecentObjects {
    slots: Mutex<VecDeque<(String, Bytes)>>,
    max_items: usize,
    max_bytes: usize,
}

impl RecentObjects {
    pub const fn new(max_items: usize, max_bytes: usize) -> Self {
        Self {
            slots: Mutex::new(VecDeque::new()),
            max_items,
            max_bytes,
        }
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, VecDeque<(String, Bytes)>> {
        // A panic while holding the lock leaves only a list of immutable objects behind; keep using it.
        self.slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn get(&self, key: &str) -> Option<Bytes> {
        let mut slots = self.slots();
        let pos = slots.iter().position(|(k, _)| k == key)?;
        let hit = slots.remove(pos)?;
        let bytes = hit.1.clone();
        slots.push_front(hit);
        Some(bytes)
    }

    pub fn put(&self, key: &str, bytes: Bytes) {
        if self.max_items == 0 || bytes.len() > self.max_bytes {
            return;
        }
        let mut slots = self.slots();
        slots.retain(|(k, _)| k != key);
        slots.push_front((key.to_string(), bytes));
        while slots.len() > self.max_items
            || slots.iter().map(|(_, b)| b.len()).sum::<usize>() > self.max_bytes
        {
            slots.pop_back();
        }
    }
}

impl S3ArchiveReader {
    /// One page of a raw Zone 1 file at `key`, downloaded only when it is at most [`MAX_PREVIEW_BYTES`].
    pub async fn preview_raw_parquet(
        &self,
        key: &str,
        filter: &PreviewFilter,
        offset: u64,
        limit: usize,
        cache: Option<&RecentObjects>,
    ) -> Result<PreviewResult, KernelError> {
        let bytes = match cache.and_then(|c| c.get(key)) {
            Some(b) => b,
            None => {
                let b = self.get_bytes_bounded(key, MAX_PREVIEW_BYTES).await?;
                if let Some(c) = cache {
                    c.put(key, b.clone());
                }
                b
            }
        };
        let filter = filter.clone();
        tokio::task::spawn_blocking(move || {
            let sha256 = sha256_hex(&bytes);
            let ukuran_byte = bytes.len() as u64;
            read_preview_page(bytes, &filter, offset, limit).map(|page| PreviewResult {
                page,
                ukuran_byte,
                sha256,
            })
        })
        .await
        .map_err(|e| KernelError::Internal(format!("tugas baca Parquet terhenti: {e}")))?
    }

    /// The manifest of a run, or `None` when it is missing, too large or not JSON.
    pub async fn read_run_manifest(&self, run_id: &str) -> Option<Value> {
        let bytes = self
            .get_bytes_bounded(&manifest_key(run_id), MAX_MANIFEST_BYTES)
            .await
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

/// Decode `bytes` batch by batch, count the rows matching `filter`, and keep those in `[offset, offset + limit)`.
pub fn read_preview_page(
    bytes: Bytes,
    filter: &PreviewFilter,
    offset: u64,
    limit: usize,
) -> Result<PreviewPage, KernelError> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(bytes).map_err(unreadable)?;
    let total_baris = u64::try_from(builder.metadata().file_metadata().num_rows()).unwrap_or(0);
    let schema = builder.schema().clone();
    let columns: Vec<PreviewColumn> = schema
        .fields()
        .iter()
        .map(|f| PreviewColumn {
            nama: f.name().clone(),
            tipe: type_label(f.name(), f.data_type()),
        })
        .collect();
    let limit = limit.max(1);
    let mut page = PreviewPage {
        columns,
        rows: Vec::new(),
        rows_json: Vec::new(),
        total_cocok: 0,
        total_baris,
    };

    if filter.is_empty() {
        // Without filters every row matches: decode only the requested slice.
        page.total_cocok = total_baris;
        let Ok(skip) = usize::try_from(offset) else {
            return Ok(page);
        };
        if offset >= total_baris {
            return Ok(page);
        }
        let reader = builder
            .with_batch_size(BATCH_ROWS)
            .with_offset(skip)
            .with_limit(limit)
            .build()
            .map_err(unreadable)?;
        for batch in reader {
            let batch = batch.map_err(unreadable)?;
            for i in 0..batch.num_rows() {
                if page.rows.len() < limit {
                    push_row(&mut page, &schema, &batch, i);
                }
            }
        }
        return Ok(page);
    }

    let plan = FilterPlan::new(&schema, filter);
    let reader = builder.with_batch_size(BATCH_ROWS).build().map_err(unreadable)?;
    for batch in reader {
        let batch = batch.map_err(unreadable)?;
        for i in 0..batch.num_rows() {
            if !plan.matches(&batch, i) {
                continue;
            }
            if page.total_cocok >= offset && page.rows.len() < limit {
                push_row(&mut page, &schema, &batch, i);
            }
            page.total_cocok += 1;
        }
    }
    Ok(page)
}

/// A file the Parquet reader rejects; the reader's own message stays out of the answer.
fn unreadable<E>(_: E) -> KernelError {
    KernelError::Conflict("Berkas Parquet run ini rusak atau formatnya tidak dikenal".into())
}

fn type_label(name: &str, dt: &DataType) -> &'static str {
    match dt {
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View if name == ATRIBUT => "json",
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "teks",
        DataType::Boolean => "boolean",
        DataType::Date32 => "tanggal",
        dt if is_number(dt) => "angka",
        _ => "lainnya",
    }
}

fn is_number(dt: &DataType) -> bool {
    matches!(
        dt,
        DataType::Float32
            | DataType::Float64
            | DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::Int64
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64
    )
}

fn str_at(col: &ArrayRef, i: usize) -> Option<&str> {
    if col.is_null(i) {
        return None;
    }
    match col.data_type() {
        DataType::Utf8 => col.as_string_opt::<i32>().map(|a| a.value(i)),
        DataType::LargeUtf8 => col.as_string_opt::<i64>().map(|a| a.value(i)),
        DataType::Utf8View => col.as_string_view_opt().map(|a| a.value(i)),
        _ => None,
    }
}

fn prim<T: arrow_array::ArrowPrimitiveType>(col: &ArrayRef, i: usize) -> Option<T::Native> {
    col.as_primitive_opt::<T>().map(|a| a.value(i))
}

fn number_at(col: &ArrayRef, i: usize) -> Option<Value> {
    let int = |v: Option<i64>| v.map(|v| Value::Number(v.into()));
    let uint = |v: Option<u64>| v.map(|v| Value::Number(v.into()));
    // NaN and infinities have no JSON form: they read as null.
    let float = |v: Option<f64>| Some(v.and_then(Number::from_f64).map_or(Value::Null, Value::Number));
    match col.data_type() {
        DataType::Float64 => float(prim::<Float64Type>(col, i)),
        DataType::Float32 => float(prim::<Float32Type>(col, i).map(f64::from)),
        DataType::Int8 => int(prim::<Int8Type>(col, i).map(i64::from)),
        DataType::Int16 => int(prim::<Int16Type>(col, i).map(i64::from)),
        DataType::Int32 => int(prim::<Int32Type>(col, i).map(i64::from)),
        DataType::Int64 => int(prim::<Int64Type>(col, i)),
        DataType::UInt8 => uint(prim::<UInt8Type>(col, i).map(u64::from)),
        DataType::UInt16 => uint(prim::<UInt16Type>(col, i).map(u64::from)),
        DataType::UInt32 => uint(prim::<UInt32Type>(col, i).map(u64::from)),
        DataType::UInt64 => uint(prim::<UInt64Type>(col, i)),
        _ => None,
    }
}

/// Value of one cell as JSON; types the viewer does not know read as null.
fn cell(col: &ArrayRef, i: usize) -> Value {
    if col.is_null(i) {
        return Value::Null;
    }
    if let Some(s) = str_at(col, i) {
        return Value::String(s.to_string());
    }
    match col.data_type() {
        DataType::Boolean => col
            .as_boolean_opt()
            .map_or(Value::Null, |a| Value::Bool(a.value(i))),
        DataType::Date32 => prim::<Date32Type>(col, i)
            .and_then(|d| as_date::<Date32Type>(i64::from(d)))
            .map_or(Value::Null, |d| Value::String(d.to_string())),
        _ => number_at(col, i).unwrap_or(Value::Null),
    }
}

/// `atribut_json` as an object with personal identifiers replaced; text that is not JSON stays text.
fn attributes(raw: &str) -> Value {
    match serde_json::from_str::<Value>(raw) {
        Ok(mut v) => {
            redact_personal(&mut v);
            v
        }
        Err(_) => Value::String(raw.to_string()),
    }
}

fn compact(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn push_row(page: &mut PreviewPage, schema: &Schema, batch: &RecordBatch, i: usize) {
    let mut table = Map::new();
    let mut json = Map::new();
    for (j, field) in schema.fields().iter().enumerate() {
        let Some(col) = batch.columns().get(j) else {
            continue;
        };
        let name = field.name().as_str();
        let value = cell(col, i);
        match (name, value) {
            (ATRIBUT, Value::String(raw)) => {
                let parsed = attributes(&raw);
                table.insert(name.to_string(), Value::String(compact(&parsed)));
                json.insert(name.to_string(), parsed);
            }
            (URL_SUMBER, Value::String(raw)) => {
                let clean = Value::String(sanitize_source_url(&raw));
                table.insert(name.to_string(), clean.clone());
                json.insert(name.to_string(), clean);
            }
            (_, value) => {
                table.insert(name.to_string(), value.clone());
                json.insert(name.to_string(), value);
            }
        }
    }
    page.rows.push(table);
    page.rows_json.push(json);
}

/// Columns the filters read, looked up by name once per file.
struct FilterPlan<'a> {
    filter: &'a PreviewFilter,
    q: Option<String>,
    exact: Vec<(Option<usize>, &'a str)>,
    periode: Option<usize>,
    searchable: Vec<(usize, Searchable)>,
}

#[derive(Clone, Copy)]
enum Searchable {
    Text,
    Attributes,
    Url,
    Number,
}

impl<'a> FilterPlan<'a> {
    fn new(schema: &Schema, filter: &'a PreviewFilter) -> Self {
        let idx = |name: &str| schema.index_of(name).ok();
        let given = |v: &'a Option<String>| v.as_deref().filter(|s| !s.is_empty());
        let exact = [
            ("kabupaten_kode", given(&filter.kabupaten_kode)),
            ("komoditas_kode", given(&filter.komoditas_kode)),
            ("indikator", given(&filter.indikator)),
        ]
        .into_iter()
        .filter_map(|(col, want)| want.map(|w| (idx(col), w)))
        .collect();
        let searchable = schema
            .fields()
            .iter()
            .enumerate()
            .filter_map(|(j, f)| {
                let kind = match (f.name().as_str(), f.data_type()) {
                    (ATRIBUT, _) => Searchable::Attributes,
                    (URL_SUMBER, _) => Searchable::Url,
                    (_, DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View) => Searchable::Text,
                    (_, dt) if is_number(dt) => Searchable::Number,
                    _ => return None,
                };
                Some((j, kind))
            })
            .collect();
        Self {
            filter,
            q: given(&filter.q).map(str::to_lowercase),
            exact,
            periode: idx("periode"),
            searchable,
        }
    }

    fn matches(&self, batch: &RecordBatch, i: usize) -> bool {
        let col = |j: usize| batch.columns().get(j);
        for (j, want) in &self.exact {
            // A filter on a column the file does not have matches nothing.
            if j.and_then(col).and_then(|c| str_at(c, i)) != Some(*want) {
                return false;
            }
        }
        let dari = self.filter.periode_dari.as_deref().filter(|s| !s.is_empty());
        let sampai = self.filter.periode_sampai.as_deref().filter(|s| !s.is_empty());
        if dari.is_some() || sampai.is_some() {
            let Some(p) = self.periode.and_then(col).and_then(|c| str_at(c, i)) else {
                return false;
            };
            let day = p.get(..10).unwrap_or(p);
            if dari.is_some_and(|d| day < d) || sampai.is_some_and(|s| day > s) {
                return false;
            }
        }
        let Some(q) = &self.q else { return true };
        self.searchable.iter().any(|(j, kind)| {
            let Some(c) = col(*j) else { return false };
            match kind {
                Searchable::Text => str_at(c, i).is_some_and(|s| contains_ci(s, q)),
                // Search what the viewer shows, so a hidden value cannot be found by guessing it.
                Searchable::Attributes => str_at(c, i)
                    .is_some_and(|s| contains_ci(s, q) && contains_ci(&compact(&attributes(s)), q)),
                Searchable::Url => {
                    str_at(c, i).is_some_and(|s| contains_ci(s, q) && contains_ci(&sanitize_source_url(s), q))
                }
                Searchable::Number => {
                    !c.is_null(i)
                        && matches!(number_at(c, i), Some(Value::Number(n)) if n.to_string().contains(q.as_str()))
                }
            }
        })
    }
}

/// Case-insensitive substring test; `needle` is already lowercase.
fn contains_ci(hay: &str, needle: &str) -> bool {
    if needle.is_ascii() {
        let (h, n) = (hay.as_bytes(), needle.as_bytes());
        return n.is_empty() || h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n));
    }
    hay.to_lowercase().contains(needle)
}

/// Keys whose values identify a person or are secrets.
fn is_personal_key(key: &str) -> bool {
    const EXACT: &[&str] = &[
        "nik",
        "hp",
        "no_hp",
        "nomor_hp",
        "nama_pengguna",
        "user_id",
        "pengguna_id",
        "ip",
        "ip_address",
        "alamat_ip",
        "user_agent",
        "idempotency_key",
    ];
    const PREFIX: &[&str] = &["petugas", "pelapor", "foto", "nik_"];
    const CONTAINS: &[&str] = &[
        "email", "telepon", "phone", "password", "sandi", "secret", "rahasia", "token", "api_key", "apikey",
    ];
    let k = key.trim().to_ascii_lowercase();
    EXACT.contains(&k.as_str())
        || PREFIX.iter().any(|p| k.starts_with(p))
        || CONTAINS.iter().any(|c| k.contains(c))
        || k.ends_with("_oleh")
        || k.ends_with("_nik")
}

/// Replace personal identifiers and secrets anywhere in `v` with [`REDACTED`].
pub fn redact_personal(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if is_personal_key(k) {
                    *val = Value::String(REDACTED.into());
                } else {
                    redact_personal(val);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact_personal),
        _ => {}
    }
}

fn is_secret_param(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["key", "token", "secret", "signature", "password", "auth", "sig"]
        .iter()
        .any(|s| n.contains(s))
}

/// Source URL without credentials: user info dropped, secret query values and `/key/<value>` segments hidden.
pub fn sanitize_source_url(raw: &str) -> String {
    let no_fragment = raw.split_once('#').map_or(raw, |(u, _)| u);
    let (base, query) = no_fragment
        .split_once('?')
        .map_or((no_fragment, None), |(b, q)| (b, Some(q)));
    let base = match base.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            if path.is_empty() && !rest.contains('/') {
                format!("{scheme}://{host}")
            } else {
                format!("{scheme}://{host}/{path}")
            }
        }
        None => base.to_string(),
    };
    let mut segments: Vec<String> = Vec::new();
    let mut hide_next = false;
    for seg in base.split('/') {
        if hide_next && !seg.is_empty() {
            segments.push(REDACTED.into());
            hide_next = false;
            continue;
        }
        hide_next = ["key", "apikey", "token"]
            .iter()
            .any(|s| seg.eq_ignore_ascii_case(s));
        segments.push(seg.to_string());
    }
    let mut out = segments.join("/");
    if let Some(q) = query {
        let params: Vec<String> = q
            .split('&')
            .map(|p| match p.split_once('=') {
                Some((k, _)) if is_secret_param(k) => format!("{k}={REDACTED}"),
                _ => p.to_string(),
            })
            .collect();
        out.push('?');
        out.push_str(&params.join("&"));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use arrow_array::{BooleanArray, Float64Array, StringArray};
    use arrow_schema::Field;
    use object_store::{ObjectStore, ObjectStoreExt};
    use object_store::memory::InMemory;
    use object_store::path::Path as ObjPath;
    use parquet::arrow::ArrowWriter;
    use parquet::basic::{Compression, ZstdLevel};
    use parquet::file::properties::WriterProperties;
    use serde_json::json;

    use super::*;

    struct Baris<'a> {
        kab: Option<&'a str>,
        kom: Option<&'a str>,
        indikator: &'a str,
        periode: &'a str,
        nilai: Option<f64>,
        atribut: &'a str,
    }

    /// A Zone 1-shaped file (a subset of the 18 columns plus one the crawler does not write).
    fn parquet(rows: &[Baris<'_>]) -> Bytes {
        let schema = Arc::new(Schema::new(vec![
            Field::new("sumber", DataType::Utf8, false),
            Field::new("indikator", DataType::Utf8, false),
            Field::new("komoditas_kode", DataType::Utf8, true),
            Field::new("kabupaten_kode", DataType::Utf8, true),
            Field::new("periode", DataType::Utf8, false),
            Field::new("nilai", DataType::Float64, true),
            Field::new("is_carried_forward", DataType::Boolean, false),
            Field::new("url_sumber", DataType::Utf8, false),
            Field::new("atribut_json", DataType::Utf8, false),
            Field::new("kolom_baru", DataType::Utf8, true),
        ]));
        let s = |f: &dyn Fn(&Baris<'_>) -> Option<String>| -> ArrayRef {
            Arc::new(rows.iter().map(f).collect::<StringArray>())
        };
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                s(&|_| Some("LAPANGAN".into())),
                s(&|r| Some(r.indikator.into())),
                s(&|r| r.kom.map(Into::into)),
                s(&|r| r.kab.map(Into::into)),
                s(&|r| Some(r.periode.into())),
                Arc::new(rows.iter().map(|r| r.nilai).collect::<Float64Array>()),
                Arc::new(rows.iter().map(|_| Some(false)).collect::<BooleanArray>()),
                s(&|_| {
                    Some("https://user:pw@api.example.go.id/v1/key/RAHASIA123/data?key=abc&tahun=2026".into())
                }),
                s(&|r| Some(r.atribut.into())),
                s(&|_| None),
            ],
        )
        .unwrap();
        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::try_new(3).unwrap()))
            .set_max_row_group_row_count(Some(4))
            .build();
        let mut out = Vec::new();
        let mut w = ArrowWriter::try_new(&mut out, schema, Some(props)).unwrap();
        w.write(&batch).unwrap();
        w.close().unwrap();
        Bytes::from(out)
    }

    fn contoh() -> Bytes {
        let mut rows = Vec::new();
        for (n, kab) in ["1171", "1172", "1101"].iter().enumerate() {
            for hari in 1..=4 {
                rows.push(Baris {
                    kab: Some(kab),
                    kom: Some(if hari % 2 == 0 { "BRS" } else { "CBM" }),
                    indikator: if hari % 2 == 0 { "harga_eceran_BRS" } else { "harga_eceran_CBM" },
                    periode: ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"][hari - 1],
                    nilai: Some(10_000.0 * (n as f64 + 1.0) + hari as f64),
                    atribut: r#"{"entri_id":7,"pasar_id":"P-01","petugas_nama":"Budi","divalidasi_oleh":"u-9","detail":{"email":"a@b.id","catatan":"Pasar Aceh"}}"#,
                });
            }
        }
        rows.push(Baris {
            kab: None,
            kom: None,
            indikator: "ihk",
            periode: "2026-11-01",
            nilai: None,
            atribut: "bukan json",
        });
        parquet(&rows)
    }

    fn saring(f: impl FnOnce(&mut PreviewFilter)) -> PreviewFilter {
        let mut p = PreviewFilter::default();
        f(&mut p);
        p
    }

    #[test]
    fn unfiltered_page_reads_only_its_slice_and_counts_every_row() {
        let page = read_preview_page(contoh(), &PreviewFilter::default(), 5, 4).unwrap();
        assert_eq!((page.total_baris, page.total_cocok, page.rows.len()), (13, 13, 4));
        assert_eq!(page.rows[0]["kabupaten_kode"], json!("1172"));
        assert_eq!(page.rows[0]["periode"], json!("2026-12-02"));
        let past = read_preview_page(contoh(), &PreviewFilter::default(), 13, 4).unwrap();
        assert_eq!((past.total_cocok, past.rows.len()), (13, 0));
        let last = read_preview_page(contoh(), &PreviewFilter::default(), 12, 100).unwrap();
        assert_eq!(last.rows.len(), 1);
        assert_eq!(last.rows[0]["nilai"], Value::Null);
        assert_eq!(last.rows[0]["kabupaten_kode"], Value::Null);
    }

    #[test]
    fn columns_are_read_by_name_with_their_kind() {
        let page = read_preview_page(contoh(), &PreviewFilter::default(), 0, 1).unwrap();
        let kinds: Vec<(&str, &str)> = page.columns.iter().map(|c| (c.nama.as_str(), c.tipe)).collect();
        assert_eq!(kinds[0], ("sumber", "teks"));
        assert!(kinds.contains(&("nilai", "angka")));
        assert!(kinds.contains(&("is_carried_forward", "boolean")));
        assert!(kinds.contains(&("atribut_json", "json")));
        // An extra column is shown; the columns the file lacks (run_id, …) simply do not appear.
        assert!(kinds.contains(&("kolom_baru", "teks")));
        assert!(!kinds.iter().any(|(n, _)| *n == "run_id"));
        assert_eq!(page.rows[0]["kolom_baru"], Value::Null);
        assert_eq!(page.rows[0]["is_carried_forward"], json!(false));
    }

    #[test]
    fn filters_combine_and_pagination_applies_to_the_matches() {
        let f = saring(|f| {
            f.kabupaten_kode = Some("1172".into());
            f.komoditas_kode = Some("BRS".into());
        });
        let page = read_preview_page(contoh(), &f, 0, 10).unwrap();
        assert_eq!((page.total_cocok, page.rows.len()), (2, 2));
        assert!(
            page.rows
                .iter()
                .all(|r| r["kabupaten_kode"] == json!("1172") && r["komoditas_kode"] == json!("BRS"))
        );

        let f = saring(|f| {
            f.periode_dari = Some("2026-12-02".into());
            f.periode_sampai = Some("2026-12-03".into());
        });
        let page = read_preview_page(contoh(), &f, 4, 10).unwrap();
        assert_eq!((page.total_cocok, page.rows.len()), (6, 2));
        assert_eq!(page.rows[0]["kabupaten_kode"], json!("1101"));

        let f = saring(|f| f.indikator = Some("harga_eceran_CBM".into()));
        assert_eq!(read_preview_page(contoh(), &f, 0, 1).unwrap().total_cocok, 6);
        let f = saring(|f| f.periode_sampai = Some("2026-11-30".into()));
        assert_eq!(read_preview_page(contoh(), &f, 0, 10).unwrap().total_cocok, 1);
    }

    #[test]
    fn search_is_case_insensitive_over_text_numbers_and_visible_attributes() {
        let cari = |q: &str| {
            read_preview_page(contoh(), &saring(|f| f.q = Some(q.into())), 0, 50)
                .unwrap()
                .total_cocok
        };
        assert_eq!(cari("pasar aceh"), 12);
        assert_eq!(cari("BUKAN JSON"), 1);
        assert_eq!(cari("30004"), 1);
        assert_eq!(cari("1101"), 4);
        // Redacted values and hidden URL secrets cannot be found by guessing them.
        assert_eq!(cari("budi"), 0);
        assert_eq!(cari("a@b.id"), 0);
        assert_eq!(cari("rahasia123"), 0);
        assert_eq!(cari("tidak-ada"), 0);
    }

    #[test]
    fn a_filter_on_a_missing_column_matches_nothing() {
        let schema = Arc::new(Schema::new(vec![Field::new("periode", DataType::Utf8, false)]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(StringArray::from(vec!["2026-12-01"])) as ArrayRef],
        )
        .unwrap();
        let mut out = Vec::new();
        let mut w = ArrowWriter::try_new(&mut out, schema, None).unwrap();
        w.write(&batch).unwrap();
        w.close().unwrap();
        let f = saring(|f| f.kabupaten_kode = Some("1171".into()));
        let page = read_preview_page(Bytes::from(out.clone()), &f, 0, 10).unwrap();
        assert_eq!((page.total_baris, page.total_cocok), (1, 0));
        let page = read_preview_page(Bytes::from(out), &PreviewFilter::default(), 0, 10).unwrap();
        assert_eq!(page.rows[0].len(), 1);
    }

    #[test]
    fn attributes_are_parsed_and_personal_identifiers_hidden() {
        let page = read_preview_page(contoh(), &PreviewFilter::default(), 0, 1).unwrap();
        let attr = &page.rows_json[0]["atribut_json"];
        assert_eq!(attr["entri_id"], json!(7));
        assert_eq!(attr["pasar_id"], json!("P-01"));
        assert_eq!(attr["petugas_nama"], json!(REDACTED));
        assert_eq!(attr["divalidasi_oleh"], json!(REDACTED));
        assert_eq!(attr["detail"]["email"], json!(REDACTED));
        assert_eq!(attr["detail"]["catatan"], json!("Pasar Aceh"));
        let text = page.rows[0]["atribut_json"].as_str().unwrap();
        assert!(text.contains(REDACTED) && !text.contains("Budi"), "{text}");
        let url = page.rows[0]["url_sumber"].as_str().unwrap();
        assert_eq!(
            url,
            "https://api.example.go.id/v1/key/[disamarkan]/data?key=[disamarkan]&tahun=2026"
        );
        let last = read_preview_page(contoh(), &PreviewFilter::default(), 12, 1).unwrap();
        assert_eq!(last.rows_json[0]["atribut_json"], json!("bukan json"));
    }

    #[test]
    fn personal_keys_are_recognised_without_hiding_ordinary_ones() {
        for k in [
            "petugas_id",
            "Divalidasi_Oleh",
            "dipublikasi_oleh",
            "email_pelapor",
            "no_hp",
            "NIK",
            "foto_url",
            "idempotency_key",
            "api_token",
        ] {
            assert!(is_personal_key(k), "{k}");
        }
        for k in [
            "entri_id",
            "pasar_id",
            "tipe",
            "deret",
            "teknik_budidaya",
            "satuan",
            "kode_bps",
        ] {
            assert!(!is_personal_key(k), "{k}");
        }
        assert_eq!(
            sanitize_source_url("postgres://ml.v_raw_harga"),
            "postgres://ml.v_raw_harga"
        );
        assert_eq!(
            sanitize_source_url("https://x.id/a?b=1#frag"),
            "https://x.id/a?b=1"
        );
    }

    #[test]
    fn an_unreadable_file_is_a_conflict_without_details() {
        let err = read_preview_page(
            Bytes::from_static(b"bukan parquet"),
            &PreviewFilter::default(),
            0,
            10,
        )
        .unwrap_err();
        assert!(
            matches!(err, KernelError::Conflict(ref m) if !m.contains("parquet::")),
            "{err:?}"
        );
    }

    #[test]
    fn keys_come_only_from_raw_parquet_of_the_own_bucket() {
        let ok = raw_parquet_key(
            "s3://garda/raw/sumber=PIHPS/dataset=h/dt=2026-12-22/run_id=2026-12-22T01:PIHPS:h:JADWAL/",
            "garda",
        );
        assert_eq!(
            ok.unwrap(),
            "raw/sumber=PIHPS/dataset=h/dt=2026-12-22/run_id=2026-12-22T01:PIHPS:h:JADWAL/part-000.parquet"
        );
        assert_eq!(
            raw_parquet_key(" s3://garda/raw/a/b.parquet ", "garda").unwrap(),
            "raw/a/b.parquet"
        );
        let tolak = |p: &str| raw_parquet_key(p, "garda").unwrap_err();
        assert_eq!(tolak(""), KeyRefusal::Empty);
        assert_eq!(
            tolak("/data/raw/sumber=X/run_id=1/"),
            KeyRefusal::NotObjectStorage
        );
        assert_eq!(tolak("./raw/x/"), KeyRefusal::NotObjectStorage);
        assert_eq!(tolak("s3://lain/raw/x/"), KeyRefusal::ForeignBucket);
        assert_eq!(tolak("s3://garda-lain/raw/x/"), KeyRefusal::ForeignBucket);
        // Environments that share a bucket never read each other's folder.
        assert_eq!(raw_parquet_key("s3://garda/dev/raw/a.parquet", "garda/dev").unwrap(), "raw/a.parquet");
        assert_eq!(raw_parquet_key("s3://garda/raw/a.parquet", "garda/dev").unwrap_err(), KeyRefusal::ForeignBucket);
        assert_eq!(tolak("s3://garda/dev/raw/a.parquet"), KeyRefusal::OutsideRaw);
        assert_eq!(tolak("s3://garda"), KeyRefusal::NotObjectStorage);
        assert_eq!(tolak("s3://garda/curated/x/"), KeyRefusal::OutsideRaw);
        assert_eq!(tolak("s3://garda/raw/../secrets/x.parquet"), KeyRefusal::Unsafe);
        assert_eq!(tolak("s3://garda/raw/_shadow/x/"), KeyRefusal::Unsafe);
        assert_eq!(tolak("s3://garda/raw/a%2F..%2Fb/"), KeyRefusal::Unsafe);
        assert_eq!(tolak("s3://garda/raw//x/"), KeyRefusal::Unsafe);
        assert_eq!(tolak("s3://garda/raw/x/manifest.json"), KeyRefusal::NotParquet);
        assert_eq!(
            raw_parquet_key("s3://garda/raw/x/", "").unwrap_err(),
            KeyRefusal::ForeignBucket
        );
        assert_eq!(manifest_key("r:1"), "raw/_manifests/run_id=r:1.json");
    }

    #[test]
    fn recent_objects_keep_the_newest_within_their_limits() {
        let c = RecentObjects::new(2, 10);
        c.put("a", Bytes::from_static(b"1234"));
        c.put("b", Bytes::from_static(b"1234"));
        assert!(c.get("a").is_some());
        c.put("c", Bytes::from_static(b"1234"));
        assert!(c.get("b").is_none(), "least recently used is dropped");
        assert!(c.get("a").is_some() && c.get("c").is_some());
        c.put("besar", Bytes::from_static(b"12345678901"));
        assert!(c.get("besar").is_none());
    }

    #[tokio::test]
    async fn preview_downloads_within_the_cap_and_reports_size_and_digest() {
        let store: Arc<dyn ObjectStore> = Arc::new(InMemory::new());
        let reader = S3ArchiveReader::with_store(store.clone(), "garda");
        let data = contoh();
        let key = "raw/sumber=LAPANGAN/dataset=entri_harga/dt=2026-12-22/run_id=r1/part-000.parquet";
        store.put(&ObjPath::from(key), data.clone().into()).await.unwrap();
        let cache = RecentObjects::new(2, 1 << 20);
        let f = saring(|f| f.kabupaten_kode = Some("1171".into()));
        let hasil = reader
            .preview_raw_parquet(key, &f, 0, 2, Some(&cache))
            .await
            .unwrap();
        assert_eq!((hasil.page.total_cocok, hasil.page.rows.len()), (4, 2));
        assert_eq!(hasil.ukuran_byte, data.len() as u64);
        assert_eq!(hasil.sha256, sha256_hex(&data));
        assert_eq!(reader.head_size(key).await.unwrap(), data.len() as u64);
        // Served from the cache once the object is gone.
        store.delete(&ObjPath::from(key)).await.unwrap();
        assert!(
            reader
                .preview_raw_parquet(key, &f, 0, 2, Some(&cache))
                .await
                .is_ok()
        );

        let missing = reader
            .preview_raw_parquet("raw/x/part-000.parquet", &f, 0, 2, None)
            .await
            .unwrap_err();
        assert!(
            matches!(missing, KernelError::NotFound(ref m) if !m.contains("raw/x")),
            "{missing:?}"
        );

        let besar = "raw/ukuran-lebih/part-000.parquet";
        store
            .put(&ObjPath::from(besar), vec![0u8; 2048].into())
            .await
            .unwrap();
        let err = reader.get_bytes_bounded(besar, 1024).await.unwrap_err();
        assert!(
            matches!(err, KernelError::Conflict(ref m) if !m.contains("ukuran-lebih") && m.contains("2.0 KiB")),
            "{err:?}"
        );

        assert!(reader.read_run_manifest("r1").await.is_none());
        store
            .put(
                &ObjPath::from(manifest_key("r1").as_str()),
                br#"{"row_count":13}"#.to_vec().into(),
            )
            .await
            .unwrap();
        assert_eq!(
            reader.read_run_manifest("r1").await,
            Some(json!({ "row_count": 13 }))
        );
    }
}
