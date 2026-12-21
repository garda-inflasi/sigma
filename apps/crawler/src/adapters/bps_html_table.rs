//! Universal BPS table parser: HTML `<table>` (`rowspan`/`colspan`) + Next.js RSC Type 1/2/3 payloads.
//!
//! Pure Rust implementation with zero `regex` or external HTML parser crate dependency.

use std::collections::{BTreeMap, BTreeSet};

use crawler_core::config::{
    BPS_ACEH_PROVINCE_CODE, BpsTableSourceSpec, match_aceh_bps_region, normalize_alias,
    reference_catalog::parse_indonesian_month,
};
use crawler_core::domain::CrawlerError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BpsExtractedRecord {
    pub judul_tabel: String,
    pub instansi_sumber: String,
    pub url_sumber: String,
    pub kategori_data: String,
    pub waktu_crawl: String,
    pub wilayah: String,
    pub kode_bps: String,
    pub tahun: Option<i32>,
    pub periode: String,
    pub kolom: String,
    pub sub_kelompok: String,
    pub nilai: Option<f64>,
    pub komoditi: String,
    pub extras: BTreeMap<String, String>,
}

/// Normalize Indonesian decimal strings (`117,80`, `1.234,50`) to `f64`; `-`/`...`/empty -> `None`.
pub fn parse_bps_numeric(raw: &str) -> Option<f64> {
    let text = raw
        .replace("&nbsp;", " ")
        .replace('\u{00a0}', " ")
        .trim()
        .to_string();
    let lower = text.to_lowercase();
    if matches!(lower.as_str(), "" | "-" | "--" | "---" | "..." | "n/a" | "na" | "null" | "none") {
        return None;
    }
    let mut cleaned: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    if matches!(cleaned.as_str(), "" | "-" | "." | ",") {
        return None;
    }
    if cleaned.contains(',') && cleaned.contains('.') {
        if cleaned.rfind(',') > cleaned.rfind('.') {
            cleaned = cleaned.replace('.', "").replace(',', ".");
        } else {
            cleaned = cleaned.replace(',', "");
        }
    } else if cleaned.contains(',') {
        let parts: Vec<&str> = cleaned.split(',').collect();
        if parts.len() > 2 && parts[1..].iter().all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit())) {
            cleaned = parts.join("");
        } else {
            cleaned = cleaned.replace(',', ".");
        }
    }
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn find_year(text: &str) -> Option<i32> {
    for tok in text.split(|c: char| !c.is_ascii_digit()) {
        if tok.len() == 4
            && let Ok(y) = tok.parse::<i32>()
            && (1900..=2099).contains(&y)
        {
            return Some(y);
        }
    }
    None
}

fn extract_year_and_period(headers: &[String], fallback_year: Option<i32>) -> (Option<i32>, String) {
    let joined = headers.join(" | ");
    let tahun = find_year(&joined).or(fallback_year);
    let mut periode = headers.last().cloned().unwrap_or_default();
    for lvl in headers.iter().rev() {
        if parse_indonesian_month(lvl).is_some() || lvl.to_lowercase().contains("tahunan") {
            periode = lvl.clone();
            break;
        }
    }
    (tahun, periode)
}

fn extract_query_year(url: &str) -> Option<i32> {
    let parsed = url::Url::parse(url).ok()?;
    for (k, v) in parsed.query_pairs() {
        if k == "year" {
            return v.parse::<i32>().ok();
        }
    }
    None
}

/// Concatenate the text a Next.js page streams through `self.__next_f.push([1,"..."])`.
///
/// Every chunk is a JSON string literal, so it is decoded as one: rewriting escapes by hand turned a
/// `\r\n` inside a table note into a raw line break and made the whole payload invalid JSON.
fn decode_rsc_stream(html: &str) -> String {
    const PUSH: &str = "self.__next_f.push([1,";
    let mut out = String::new();
    let mut rest = html;
    while let Some(pos) = rest.find(PUSH) {
        rest = &rest[pos + PUSH.len()..];
        if let Some(chunk) = first_json_value::<String>(rest) {
            out.push_str(&chunk);
        }
    }
    out
}

/// Parse the JSON value at the start of `text`, ignoring whatever follows it.
fn first_json_value<T: serde::de::DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::Deserializer::from_str(text).into_iter::<T>().next()?.ok()
}

fn find_ascii_ci(text: &str, needle: &str) -> Option<usize> {
    text.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Extract BPS Type 1 HTML `<table>`, Type 2 JSON (`datacontent`), or Type 3 regional JSON.
pub fn extract_bps_table_from_response(
    html_text: &str,
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
) -> Result<(String, Value, Vec<BpsExtractedRecord>, usize), CrawlerError> {
    let fallback_year = extract_query_year(spec.url);

    let stream = decode_rsc_stream(html_text);

    // 1. Type 2 JSON (`"status":"OK"... "datacontent":{...}`)
    if let Some(pos) = stream.find("\"status\":\"OK\"")
        && let Some(brace_start) = stream[..pos].rfind('{')
        && let Some(val) = first_json_value::<Value>(&stream[brace_start..])
        && val.get("datacontent").is_some()
    {
        let (recs, total) = parse_type2_bps_json(&val, spec, crawl_timestamp_iso);
        return Ok(("bps_type2_json".into(), val, recs, total));
    }

    // 2. Type 3 JSON (`"data":[{"label":...,"variables":...}]`)
    if let Some(pos) = stream.find("\"data\":[{\"label\":")
        && let Some(rows) = first_json_value::<Value>(&stream[pos + "\"data\":".len()..])
    {
        let payload = serde_json::json!({ "columns": {}, "data": rows });
        let (recs, total) = parse_type3_bps_json(&payload, spec, crawl_timestamp_iso, fallback_year);
        return Ok(("bps_type3_json".into(), payload, recs, total));
    }

    // 3. HTML `<table>`, in the page itself or inside the stream
    let html_candidate = if let Some(start) = find_ascii_ci(html_text, "<table") {
        &html_text[start..]
    } else if let Some(start) = find_ascii_ci(&stream, "<table") {
        let end = find_ascii_ci(&stream[start..], "</table>").map_or(stream.len(), |rel| start + rel + 8);
        &stream[start..end]
    } else {
        return Err(CrawlerError::SchemaValidation(format!(
            "payload tabel BPS tidak ditemukan pada {}",
            spec.url
        )));
    };

    let (recs, total) = parse_html_table_records(html_candidate, spec, crawl_timestamp_iso, fallback_year)?;
    Ok((
        "html_table".into(),
        serde_json::json!({ "html_length": html_candidate.len() }),
        recs,
        total,
    ))
}

fn val_key(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

pub fn parse_type2_bps_json(
    payload: &Value,
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
) -> (Vec<BpsExtractedRecord>, usize) {
    let vars = payload.get("var").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let Some(first_var) = vars.first() else {
        return (Vec::new(), 0);
    };
    let var_val = val_key(first_var.get("val").unwrap_or(&Value::Null));
    let default_tv = vec![serde_json::json!({"val": 0, "label": "Tidak ada"})];
    let turvars = payload.get("turvar").and_then(Value::as_array).filter(|a| !a.is_empty()).unwrap_or(&default_tv);
    let vervars = payload.get("vervar").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let tahuns = payload.get("tahun").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let default_tt = vec![serde_json::json!({"val": 0, "label": "Tahunan"})];
    let turtahuns = payload.get("turtahun").and_then(Value::as_array).filter(|a| !a.is_empty()).unwrap_or(&default_tt);
    let datacontent = payload.get("datacontent").and_then(Value::as_object);

    let mut records = Vec::new();
    for vv in vervars {
        let label = vv.get("label").and_then(Value::as_str).unwrap_or("");
        let Some((kode_bps, wilayah)) = match_aceh_bps_region(label, None) else {
            continue;
        };
        let vv_val = val_key(vv.get("val").unwrap_or(&Value::Null));
        for tv in turvars {
            let sub_label = tv.get("label").and_then(Value::as_str).unwrap_or("").trim();
            let tv_val = val_key(tv.get("val").unwrap_or(&Value::Null));
            for th in tahuns {
                let th_label = th.get("label").map(val_key).unwrap_or_default();
                let year = th_label.trim().parse::<i32>().ok();
                let th_val = val_key(th.get("val").unwrap_or(&Value::Null));
                for tt in turtahuns {
                    let tt_label = tt.get("label").and_then(Value::as_str).unwrap_or("").trim();
                    let tt_val = val_key(tt.get("val").unwrap_or(&Value::Null));
                    let cell_key = format!("{vv_val}{var_val}{tv_val}{th_val}{tt_val}");
                    let nilai = datacontent
                        .and_then(|dc| dc.get(&cell_key))
                        .and_then(|v| match v {
                            Value::Number(n) => n.as_f64(),
                            Value::String(s) => parse_bps_numeric(s),
                            _ => None,
                        });
                    let kolom = if !sub_label.eq_ignore_ascii_case("tidak ada") {
                        format!("{sub_label} > {} > {tt_label}", year.map(|y| y.to_string()).unwrap_or_default())
                    } else {
                        format!("{} > {tt_label}", year.map(|y| y.to_string()).unwrap_or_default())
                    };
                    records.push(BpsExtractedRecord {
                        judul_tabel: spec.title.into(),
                        instansi_sumber: spec.institution.into(),
                        url_sumber: spec.url.into(),
                        kategori_data: spec.category.into(),
                        waktu_crawl: crawl_timestamp_iso.into(),
                        wilayah: wilayah.into(),
                        kode_bps: kode_bps.into(),
                        tahun: year,
                        periode: tt_label.into(),
                        kolom,
                        sub_kelompok: sub_label.into(),
                        nilai,
                        komoditi: String::new(),
                        extras: BTreeMap::new(),
                    });
                }
            }
        }
    }
    (records, vervars.len())
}

pub fn parse_type3_bps_json(
    payload: &Value,
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
    fallback_year: Option<i32>,
) -> (Vec<BpsExtractedRecord>, usize) {
    let columns_meta = payload.get("columns").and_then(Value::as_object);
    let rows = payload.get("data").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut records = Vec::new();
    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let label = obj.get("label").and_then(Value::as_str).unwrap_or("");
        let kode_wil = obj.get("kode_wilayah").and_then(Value::as_str);
        let Some((kode_bps, wilayah)) = match_aceh_bps_region(label, kode_wil) else {
            continue;
        };
        let Some(vars) = obj.get("variables").and_then(Value::as_object) else {
            continue;
        };
        for (var_key, cell) in vars {
            let col_name = columns_meta
                .and_then(|cm| cm.get(var_key))
                .and_then(|m| m.get("nama_variabel"))
                .and_then(Value::as_str)
                .unwrap_or(var_key)
                .trim()
                .to_string();
            let (tahun, periode) = extract_year_and_period(std::slice::from_ref(&col_name), fallback_year);
            let raw_val = cell.get("value").unwrap_or(cell);
            let nilai = match raw_val {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => parse_bps_numeric(s),
                _ => None,
            };
            records.push(BpsExtractedRecord {
                judul_tabel: spec.title.into(),
                instansi_sumber: spec.institution.into(),
                url_sumber: spec.url.into(),
                kategori_data: spec.category.into(),
                waktu_crawl: crawl_timestamp_iso.into(),
                wilayah: wilayah.into(),
                kode_bps: kode_bps.into(),
                tahun,
                periode: if periode.is_empty() {
                    tahun.map(|y| y.to_string()).unwrap_or_default()
                } else {
                    periode
                },
                kolom: col_name.clone(),
                sub_kelompok: col_name,
                nilai,
                komoditi: String::new(),
                extras: BTreeMap::new(),
            });
        }
    }
    (records, rows.len())
}

#[derive(Debug, Clone)]
struct HtmlCell {
    text: String,
    rowspan: usize,
    colspan: usize,
}

pub(crate) fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_attr_usize(attrs: &str, name: &str) -> usize {
    let lower = attrs.to_ascii_lowercase();
    let needle = format!("{name}=");
    let Some(pos) = lower.find(&needle) else {
        return 1;
    };
    let rest = lower[pos + needle.len()..].trim_start();
    let rest = rest.trim_start_matches(['"', '\'']);
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<usize>().ok().unwrap_or(1).max(1)
}

fn parse_simple_rows(section_html: &str) -> Vec<Vec<HtmlCell>> {
    let lower = section_html.to_ascii_lowercase();
    let mut rows = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<tr") {
        let tr_start = pos + rel;
        let Some(tag_end_rel) = lower[tr_start..].find('>') else {
            break;
        };
        let body_start = tr_start + tag_end_rel + 1;
        let Some(tr_end_rel) = lower[body_start..].find("</tr>") else {
            break;
        };
        let tr_inner = &section_html[body_start..body_start + tr_end_rel];
        let tr_inner_lower = &lower[body_start..body_start + tr_end_rel];
        let mut cells = Vec::new();
        let mut cpos = 0usize;
        while cpos < tr_inner_lower.len() {
            let next_td = tr_inner_lower[cpos..].find("<td");
            let next_th = tr_inner_lower[cpos..].find("<th");
            let (rel_c, close_tag) = match (next_td, next_th) {
                (Some(a), Some(b)) if a <= b => (a, "</td>"),
                (Some(_), Some(b)) => (b, "</th>"),
                (Some(a), None) => (a, "</td>"),
                (None, Some(b)) => (b, "</th>"),
                (None, None) => break,
            };
            let cs = cpos + rel_c;
            let Some(cend_tag_rel) = tr_inner_lower[cs..].find('>') else {
                break;
            };
            let attrs = &tr_inner[cs..cs + cend_tag_rel];
            let content_start = cs + cend_tag_rel + 1;
            let Some(close_rel) = tr_inner_lower[content_start..].find(close_tag) else {
                break;
            };
            let text = strip_html_tags(&tr_inner[content_start..content_start + close_rel]);
            cells.push(HtmlCell {
                text,
                rowspan: parse_attr_usize(attrs, "rowspan"),
                colspan: parse_attr_usize(attrs, "colspan"),
            });
            cpos = content_start + close_rel + close_tag.len();
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
        pos = body_start + tr_end_rel + 5;
    }
    rows
}

fn expand_grid(rows: &[Vec<HtmlCell>]) -> Vec<Vec<String>> {
    let mut grid: Vec<Vec<Option<String>>> = Vec::new();
    for (r_idx, row) in rows.iter().enumerate() {
        while grid.len() <= r_idx {
            grid.push(Vec::new());
        }
        let mut c_idx = 0usize;
        for cell in row {
            while c_idx < grid[r_idx].len() && grid[r_idx][c_idx].is_some() {
                c_idx += 1;
            }
            for dr in 0..cell.rowspan {
                while grid.len() <= r_idx + dr {
                    grid.push(Vec::new());
                }
                let target = &mut grid[r_idx + dr];
                while target.len() < c_idx + cell.colspan {
                    target.push(None);
                }
                for item in &mut target[c_idx..c_idx + cell.colspan] {
                    *item = Some(cell.text.clone());
                }
            }
            c_idx += cell.colspan;
        }
    }
    let max_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    grid.into_iter()
        .map(|row| {
            (0..max_cols)
                .map(|i| row.get(i).and_then(Clone::clone).unwrap_or_default())
                .collect()
        })
        .collect()
}

/// Number in strict Indonesian notation (`14.490` is fourteen thousand); `None` for any other text.
fn parse_indonesian_number(raw: &str) -> Option<f64> {
    let text = raw.trim();
    if !text.starts_with(|c: char| c.is_ascii_digit() || c == '-')
        || !text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
    {
        return None;
    }
    text.replace('.', "").replace(',', ".").parse().ok()
}

/// Tables stacked in one sheet without `<thead>`, each under its own title and header rows
/// year > area > measure, with the row labels repeated next to later years (BPS table 70).
///
/// Only the average per capita of each area is taken. The columns per expenditure bracket would add more
/// than 100,000 values that nothing uses. `None` when the sheet does not have this shape.
fn parse_stacked_tables(
    grid: &[Vec<String>],
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
) -> Option<Vec<BpsExtractedRecord>> {
    let year_of = |cell: &str| (cell.trim().len() == 4).then(|| find_year(cell)).flatten();
    let is_year_row =
        |row: &[String]| row.iter().filter_map(|c| year_of(c)).collect::<BTreeSet<i32>>().len() >= 2;
    let starts: Vec<usize> = (0..grid.len()).filter(|&r| is_year_row(&grid[r])).collect();

    let mut records = Vec::new();
    for (i, &start) in starts.iter().enumerate() {
        // The nearest title above says what the numbers mean; both words occur, the first one counts.
        let jenis = grid[..start].iter().rev().find_map(|row| {
            let title = row.first()?.to_lowercase();
            match (title.find("konsumsi"), title.find("pengeluaran")) {
                (Some(k), Some(p)) if p < k => Some("Pengeluaran"),
                (Some(_), _) => Some("Konsumsi"),
                (None, Some(_)) => Some("Pengeluaran"),
                (None, None) => None,
            }
        })?;
        // The label cell spans all header rows, so the data starts where it ends.
        let label = grid[start].first().filter(|c| !c.trim().is_empty() && year_of(c).is_none())?;
        let body = (start..grid.len()).find(|&r| grid[r].first() != Some(label))?;
        let (areas, measures) = (grid.get(start + 1)?, &grid[body - 1]);

        let mut label_col = 0;
        let mut columns: Vec<(usize, usize, i32, &str)> = Vec::new();
        for (c, cell) in grid[start].iter().enumerate() {
            match year_of(cell) {
                Some(year) => {
                    // The source writes "Rata‑Rata" with a non-breaking hyphen.
                    if measures[c].replace('\u{2011}', "-").to_lowercase().starts_with("rata-rata") {
                        columns.push((c, label_col, year, areas[c].trim()));
                    }
                }
                None if !cell.trim().is_empty() => label_col = c,
                None => {}
            }
        }
        if columns.is_empty() || body < start + 2 {
            return None;
        }

        let end = starts.get(i + 1).copied().unwrap_or(grid.len());
        let label_cols: BTreeSet<usize> = columns.iter().map(|c| c.1).collect();
        let mut kelompok: BTreeMap<usize, String> = BTreeMap::new();
        let mut seen: BTreeMap<(usize, String), u32> = BTreeMap::new();
        for row in &grid[body..end] {
            let mut names: BTreeMap<usize, String> = BTreeMap::new();
            for &c in &label_cols {
                let label = row[c].trim();
                if !label.is_empty() && !label.chars().any(char::is_lowercase) {
                    kelompok.insert(c, label.to_string());
                }
                // "Mie instan" is listed under two groups; without a number both would share one series.
                let times = seen.entry((c, label.to_string())).and_modify(|n| *n += 1).or_insert(1);
                names.insert(c, if *times > 1 { format!("{label} ({times})") } else { label.to_string() });
            }
            for &(c, label_col, year, area) in &columns {
                if row[label_col].trim().is_empty() {
                    continue;
                }
                let komoditi = names[&label_col].as_str();
                let is_group = !komoditi.chars().any(char::is_lowercase);
                // The source fills groups that have no total of their own with zero.
                let nilai = parse_indonesian_number(&row[c]).filter(|v| !(is_group && *v == 0.0));
                if nilai.is_none() && row[c].chars().any(char::is_alphabetic) {
                    continue; // title or footnote stretched over the data columns
                }
                let satuan = if jenis == "Pengeluaran" { "Rp/kapita/minggu" } else { "satuan komoditi/kapita/minggu" };
                records.push(BpsExtractedRecord {
                    judul_tabel: spec.title.into(),
                    instansi_sumber: spec.institution.into(),
                    url_sumber: spec.url.into(),
                    kategori_data: spec.category.into(),
                    waktu_crawl: crawl_timestamp_iso.into(),
                    wilayah: "Aceh".into(),
                    kode_bps: BPS_ACEH_PROVINCE_CODE.into(),
                    tahun: Some(year),
                    periode: year.to_string(),
                    kolom: format!("{jenis} > {year} > {area}"),
                    sub_kelompok: jenis.into(),
                    nilai,
                    komoditi: komoditi.into(),
                    extras: BTreeMap::from([
                        ("provinsi".into(), "Aceh".into()),
                        ("jenis_nilai".into(), jenis.to_lowercase()),
                        ("kelompok".into(), kelompok.get(&label_col).cloned().unwrap_or_default()),
                        ("satuan".into(), satuan.into()),
                    ]),
                });
            }
        }
    }
    (!records.is_empty()).then_some(records)
}

pub fn parse_html_table_records(
    html_text: &str,
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
    fallback_year: Option<i32>,
) -> Result<(Vec<BpsExtractedRecord>, usize), CrawlerError> {
    let lower = html_text.to_ascii_lowercase();
    let Some(t_start) = lower.find("<table") else {
        return Err(CrawlerError::SchemaValidation(format!(
            "elemen <table> tidak ditemukan pada {}",
            spec.url
        )));
    };
    let t_end = lower[t_start..]
        .find("</table>")
        .map(|rel| t_start + rel + 8)
        .unwrap_or(html_text.len());
    let table_html = &html_text[t_start..t_end];
    let t_lower = &lower[t_start..t_end];

    let (head_rows, body_rows) = if let (Some(hs), Some(he)) = (t_lower.find("<thead"), t_lower.find("</thead>")) {
        let head = parse_simple_rows(&table_html[hs..he + 8]);
        let body = parse_simple_rows(&table_html[he + 8..]);
        (head, body)
    } else {
        let all = parse_simple_rows(table_html);
        if all.len() <= 1 {
            (all, Vec::new())
        } else {
            (vec![all[0].clone()], all[1..].to_vec())
        }
    };

    let head_grid = expand_grid(&head_rows);
    let body_grid = expand_grid(&body_rows);
    if head_grid.is_empty() || body_grid.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let n_cols = head_grid
        .first()
        .map(Vec::len)
        .unwrap_or(0)
        .max(body_grid.iter().map(Vec::len).max().unwrap_or(0));
    let mut col_headers = Vec::with_capacity(n_cols);
    for c_idx in 0..n_cols {
        let mut levels: Vec<String> = Vec::new();
        for h_row in &head_grid {
            let val = h_row.get(c_idx).map(|s| s.trim()).unwrap_or("");
            if !val.is_empty() && levels.last().map(String::as_str) != Some(val) {
                levels.push(val.to_string());
            }
        }
        col_headers.push(levels);
    }
    // Columns that share one header would all be stored under the same series key: wrong data, and
    // hundreds of thousands of records for the widest tables. Report the layout instead of guessing.
    let distinct: BTreeSet<&Vec<String>> = col_headers.iter().skip(1).collect();
    if n_cols > 2 && distinct.len() * 2 < n_cols - 1 {
        let rows: Vec<Vec<HtmlCell>> = head_rows.into_iter().chain(body_rows).collect();
        if let Some(records) = parse_stacked_tables(&expand_grid(&rows), spec, crawl_timestamp_iso) {
            return Ok((records, rows.len()));
        }
        return Err(CrawlerError::UnsupportedLayout(format!(
            "header bertingkat tanpa <thead> ({} baris x {n_cols} kolom) pada {}",
            body_grid.len(),
            spec.url
        )));
    }

    let mut records = Vec::new();
    for row in &body_grid {
        let first = row.first().map(|s| s.trim()).unwrap_or("");
        if first.is_empty() || matches!(normalize_alias(first).as_str(), "jumlah" | "total" | "catatan" | "sumber") {
            continue;
        }
        let (kode_bps, wilayah_name, komoditi) = if spec.aceh_specific_rows {
            (BPS_ACEH_PROVINCE_CODE.to_string(), "Aceh".to_string(), first.to_string())
        } else if let Some((k, w)) = match_aceh_bps_region(first, None) {
            (k.to_string(), w.to_string(), String::new())
        } else {
            continue;
        };

        for c_idx in 1..n_cols {
            let raw_cell = row.get(c_idx).map(String::as_str).unwrap_or("");
            let headers = col_headers.get(c_idx).map(Vec::as_slice).unwrap_or(&[]);
            let kolom = if headers.is_empty() {
                format!("kolom_{c_idx}")
            } else {
                headers.join(" > ")
            };
            let (tahun, periode) = extract_year_and_period(headers, fallback_year);
            let nilai = parse_bps_numeric(raw_cell);
            let mut extras = BTreeMap::new();
            if spec.aceh_specific_rows {
                extras.insert("provinsi".into(), "Aceh".into());
            }
            records.push(BpsExtractedRecord {
                judul_tabel: spec.title.into(),
                instansi_sumber: spec.institution.into(),
                url_sumber: spec.url.into(),
                kategori_data: spec.category.into(),
                waktu_crawl: crawl_timestamp_iso.into(),
                wilayah: wilayah_name.clone(),
                kode_bps: kode_bps.clone(),
                tahun,
                periode,
                kolom,
                sub_kelompok: headers.first().cloned().unwrap_or_default(),
                nilai,
                komoditi: komoditi.clone(),
                extras,
            });
        }
    }
    Ok((records, body_grid.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawler_core::config::BPS_70_TABLES;

    /// Wrap a payload the way BPS pages do, split over two stream chunks.
    fn page(payload: &str) -> String {
        let (a, b) = payload.split_at(payload.len() / 2);
        let chunk = |t: &str| serde_json::to_string(t).unwrap_or_default().replace('<', "\\u003c");
        format!(
            "<html><script>self.__next_f.push([1,{}])</script><script>self.__next_f.push([1,{}])</script></html>",
            chunk(a),
            chunk(b)
        )
    }

    fn extract(html: &str) -> Result<(String, usize), CrawlerError> {
        extract_bps_table_from_response(html, &BPS_70_TABLES[21], "2026-12-21T00:00:00Z")
            .map(|(fmt, _, recs, _)| (fmt, recs.len()))
    }

    #[test]
    fn line_breaks_and_quotes_in_the_note_do_not_hide_the_table() {
        let payload = serde_json::json!({
            "status": "OK",
            "var": [{"val": 2250, "label": "Inflasi", "note": "<p class=\"x\">Baris 1\r\nBaris 2\n\"kutip\"</p>"}],
            "turvar": [{"val": 1, "label": "Makanan"}],
            "vervar": [{"val": 1, "label": "KAB ACEH TENGAH"}, {"val": 2, "label": "MEULABOH"}],
            "tahun": [{"val": 126, "label": "2026"}],
            "turtahun": [{"val": 1, "label": "Januari"}],
            "datacontent": {"1225011261": 7.65}
        });
        // The page puts `status` first inside the object.
        let body = payload.to_string().replacen('{', "{\"status\":\"OK\",", 1);
        let got = extract(&page(&format!("5:[\"$\",{body}]"))).map(|(fmt, _)| fmt);
        assert_eq!(got.ok().as_deref(), Some("bps_type2_json"));
    }

    /// Layout of table 70, reduced to two years: a second label column, two stacked tables.
    #[test]
    fn stacked_tables_give_one_value_per_commodity_area_and_year() {
        let td = |v: &str, attr: &str| format!("<td{attr}>{v}</td>");
        let sheet = |title: &str, rows: &[[&str; 14]]| {
            let year = |y: &str| td(y, " colspan=\"6\"");
            let areas = td("Perkotaan", " colspan=\"3\"") + &td("Perkotaan + Perdesaan", " colspan=\"3\"");
            let measures = (td("Golongan Pengeluaran", " colspan=\"2\"") + &td("Rata\u{2011}Rata per Kapita", " rowspan=\"2\"")).repeat(4);
            let body: String =
                rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().map(|c| td(c, "")).collect::<String>())).collect();
            format!(
                "<tr>{}{}</tr><tr><td>PROVINSI ACEH</td>{}</tr><tr>{}{}{}{}</tr><tr>{}</tr><tr>{measures}</tr><tr>{}</tr>{body}\
                 <tr><td colspan=\"4\">Diolah dari Susenas 2025, BPS</td>{}</tr>",
                td(title, " colspan=\"5\""),
                "<td></td>".repeat(9),
                "<td></td>".repeat(13),
                td("Komoditi Makanan", " rowspan=\"4\""),
                year("2018"),
                td("Tambahan Komoditi", " rowspan=\"4\""),
                year("2022"),
                areas.repeat(2),
                (td("&lt; 150 000", "") + &td("150 000", "")).repeat(4),
                "<td></td>".repeat(10),
            )
        };
        let table = format!(
            "<table>{}{}</table>",
            sheet(
                "Rata-rata Konsumsi per Kapita menurut Golongan Pengeluaran, 2018-2022",
                &[
                    ["PADI", "9", "9", "0,000", "9", "9", "0,000", "PADI", "9", "9", "0,000", "9", "9", "0,000"],
                    ["Tongkol, tuna", "9", "9", "1,474", "9", "9", "1,728", "Tongkol", "9", "9", "0,164", "9", "9", "0,2"],
                    ["", "", "", "", "", "", "", "Tuna", "9", "9", "0,028", "9", "9", "-"],
                    ["JADI", "9", "9", "0,000", "9", "9", "0,000", "JADI", "9", "9", "0,000", "9", "9", "0,000"],
                    ["Tongkol, tuna", "9", "9", "0,1", "9", "9", "-", "Tuna", "9", "9", "0,3", "9", "9", "-"],
                ],
            ),
            sheet(
                "Rata-rata Pengeluaran per Kapita menurut Komoditi, 2018-2022",
                &[["PADI", "9", "9", "14.490", "9", "9", "1.148.734", "PADI", "9", "9", "16.548", "9", "9", "138"]],
            )
        );
        let recs = extract_bps_table_from_response(&page(&table), &BPS_70_TABLES[69], "2026-12-21T00:00:00Z")
            .map(|(_, _, recs, _)| recs)
            .unwrap_or_default();
        let got: Vec<(&str, &str, f64)> =
            recs.iter().filter_map(|r| Some((r.komoditi.as_str(), r.kolom.as_str(), r.nilai?))).collect();
        assert_eq!(
            got,
            [
                ("Tongkol, tuna", "Konsumsi > 2018 > Perkotaan", 1.474),
                ("Tongkol, tuna", "Konsumsi > 2018 > Perkotaan + Perdesaan", 1.728),
                ("Tongkol", "Konsumsi > 2022 > Perkotaan", 0.164),
                ("Tongkol", "Konsumsi > 2022 > Perkotaan + Perdesaan", 0.2),
                ("Tuna", "Konsumsi > 2022 > Perkotaan", 0.028),
                ("Tongkol, tuna (2)", "Konsumsi > 2018 > Perkotaan", 0.1),
                ("Tuna (2)", "Konsumsi > 2022 > Perkotaan", 0.3),
                ("PADI", "Pengeluaran > 2018 > Perkotaan", 14_490.0),
                ("PADI", "Pengeluaran > 2018 > Perkotaan + Perdesaan", 1_148_734.0),
                ("PADI", "Pengeluaran > 2022 > Perkotaan", 16_548.0),
                ("PADI", "Pengeluaran > 2022 > Perkotaan + Perdesaan", 138.0),
            ]
        );
        assert_eq!(recs.iter().find(|r| r.komoditi == "Tuna (2)").map(|r| r.extras["kelompok"].as_str()), Some("JADI"));
    }

    #[test]
    fn columns_that_cannot_be_told_apart_are_refused() {
        // The title spans only part of the columns, and the header below it has a single year.
        let cells = |v: &str| format!("<td>{v}</td>").repeat(8);
        let table = format!(
            "<table><tr><td colspan=\"3\">Konsumsi 2018-2026</td>{}</tr>\
             <tr><td rowspan=\"2\">Komoditi</td>{}</tr><tr>{}</tr>\
             <tr><td>Kota Banda Aceh</td>{}</tr></table>",
            "<td></td>".repeat(6),
            cells("2018"),
            cells("Kota"),
            cells("1,5")
        );
        let err = extract(&page(&table)).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains("header bertingkat tanpa <thead>"), "{err}");
    }

    #[test]
    fn table_inside_the_stream_is_found_and_missing_payload_is_an_error() {
        let table = "<TABLE><tr><th>Wilayah</th><th>2026</th></tr><tr><td>Kota Banda Aceh</td><td>1,5</td></tr></TABLE>";
        assert_eq!(extract(&page(table)).ok(), Some(("html_table".into(), 1)));
        assert!(extract("<html><p>pemeliharaan</p></html>").is_err());
    }
}
