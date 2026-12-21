//! Universal BPS table parser: HTML `<table>` (`rowspan`/`colspan`) + Next.js RSC Type 1/2/3 payloads.
//!
//! Pure Rust implementation with zero `regex` or external HTML parser crate dependency.

use std::collections::BTreeMap;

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

fn extract_balanced_json(text: &str, start_idx: usize, open_ch: char, close_ch: char) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (offset, &b) in bytes[start_idx..].iter().enumerate() {
        let ch = b as char;
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == open_ch {
            depth += 1;
        } else if ch == close_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(&text[start_idx..=start_idx + offset]);
            }
        }
    }
    None
}

fn unescape_rsc_slice(slice: &str) -> String {
    slice
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
        .replace("\\u003c", "<")
        .replace("\\u003e", ">")
        .replace("\\u0026", "&")
        .replace("\\r\\n", "\n")
        .replace("\\n", "\n")
}

/// Extract BPS Type 1 HTML `<table>`, Type 2 JSON (`datacontent`), or Type 3 regional JSON.
pub fn extract_bps_table_from_response(
    html_text: &str,
    spec: &BpsTableSourceSpec,
    crawl_timestamp_iso: &str,
) -> Result<(String, Value, Vec<BpsExtractedRecord>, usize), CrawlerError> {
    let fallback_year = extract_query_year(spec.url);

    // 1. Type 2 JSON (`"status":"OK"... "datacontent":{...}`)
    if let Some(pos) = html_text.find("\\\"status\\\":\\\"OK\\\"")
        && let Some(brace_start) = html_text[..pos].rfind('{')
    {
        let unescaped = unescape_rsc_slice(&html_text[brace_start..]);
        if unescaped.contains("\"datacontent\"")
            && let Some(json_str) = extract_balanced_json(&unescaped, 0, '{', '}')
            && let Ok(val) = serde_json::from_str::<Value>(json_str)
        {
            let (recs, total) = parse_type2_bps_json(&val, spec, crawl_timestamp_iso);
            return Ok(("bps_type2_json".into(), val, recs, total));
        }
    }

    // 2. Type 3 JSON (`"data":[{"label":...,"variables":...}]`)
    if let Some(pos) = html_text.find("\\\"data\\\":[{\\\"label\\\":") {
        let arr_start = pos + "\\\"data\\\":".len();
        let unescaped = unescape_rsc_slice(&html_text[arr_start..]);
        if let Some(arr_str) = extract_balanced_json(&unescaped, 0, '[', ']')
            && let Ok(rows) = serde_json::from_str::<Value>(arr_str)
        {
            let payload = serde_json::json!({ "columns": {}, "data": rows });
            let (recs, total) = parse_type3_bps_json(&payload, spec, crawl_timestamp_iso, fallback_year);
            return Ok(("bps_type3_json".into(), payload, recs, total));
        }
    }

    // 3. Raw or escaped HTML `<table>`
    let html_candidate = if html_text.to_lowercase().contains("<table") {
        html_text.to_string()
    } else if let Some(idx) = html_text.to_lowercase().find("\\u003ctable") {
        let slice_end = html_text[idx..]
            .to_lowercase()
            .find("\\u003c/table\\u003e")
            .map(|rel| idx + rel + 22)
            .unwrap_or_else(|| html_text.len());
        unescape_rsc_slice(&html_text[idx..slice_end.min(html_text.len())])
    } else {
        return Err(CrawlerError::SchemaValidation(format!(
            "payload tabel BPS tidak ditemukan pada {}",
            spec.url
        )));
    };

    let (recs, total) = parse_html_table_records(&html_candidate, spec, crawl_timestamp_iso, fallback_year)?;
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

fn strip_html_tags(input: &str) -> String {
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
