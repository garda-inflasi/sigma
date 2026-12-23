//! Price tabulation of SP2KP (Statistik > Tabulasi): prices next to their HET/HA per regency.
//!
//! The public page embeds a Tableau view. Like the page, this asks SP2KP for a guest ticket, trades it for a session
//! and then downloads the view as CSV. Ticket and cookies are secrets: they never reach a log, message or file.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::NaiveDate;
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, HttpSession, HttpTransport,
};
use serde_json::json;

use super::statistik::{bps_code, capture, keep_range, nullable_point};
use super::{Collector, Sp2kpKemendagAdapter, VARIANTS, schema, series};

pub(super) const TABLEAU_HOST: &str = "analitik.kemendag.go.id";
const TABLEAU_URL: &str = "https://analitik.kemendag.go.id";
const PATH_TICKET: &str = "/report/api/tableau/token-harga-public";
/// Tickets the public page itself asks for before it gives up.
const TICKET_ATTEMPTS: usize = 3;
/// The view takes 5 to 23 seconds to compute a month.
const CSV_TIMEOUT: Duration = Duration::from_secs(90);

/// One row of the tabulation.
#[derive(Debug, Clone, PartialEq)]
pub struct TabulationRow {
    pub date: NaiveDate,
    pub region: String,
    pub province: String,
    pub regency: String,
    pub commodity: String,
    pub reference: Option<f64>,
    pub price: Option<f64>,
}

/// Records of a CSV text (RFC 4180): quoted fields may hold commas, quotes and line breaks.
fn csv_records(body: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let (mut record, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = body.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => record.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records.retain(|r| r.iter().any(|f| !f.is_empty()));
    records
}

/// `41.500` is 41500 and `10.333,33` is 10333.33; an empty cell or 0 is no report.
fn amount(cell: &str) -> Result<Option<f64>, CrawlerError> {
    let cell = cell.trim();
    if cell.is_empty() {
        return Ok(None);
    }
    let wrong = || schema(format!("angka tabulasi tidak dikenal: '{cell}'"));
    let (whole, fraction) = cell.split_once(',').unwrap_or((cell, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split('.');
    let first = groups.next().unwrap_or_default();
    // Groups of three rule out a decimal point: "10.5" would silently become 105.
    let grouped = groups.all(|g| g.len() == 3 && digits(g));
    if first.is_empty() || !digits(first) || !grouped || !digits(fraction) {
        return Err(wrong());
    }
    let value: f64 = format!("{}.{fraction}0", whole.replace('.', ""))
        .parse()
        .map_err(|_| wrong())?;
    Ok((value > 0.0).then_some(value))
}

/// Parse the CSV of the view. Column names are compared without the blanks Tableau leaves behind them.
pub fn parse_tabulation(body: &str) -> Result<Vec<TabulationRow>, CrawlerError> {
    let mut records = csv_records(body).into_iter();
    let header = records.next().ok_or_else(|| schema("CSV tabulasi kosong"))?;
    let column = |name: &str| {
        header.iter().position(|h| h.trim() == name).ok_or_else(|| {
            schema(format!(
                "CSV tabulasi tanpa kolom '{name}'; isi view Tableau berubah"
            ))
        })
    };
    let (regency, region, commodity) = (
        column("Kabupaten Kota")?,
        column("Kode Wilayah")?,
        column("Komoditas")?,
    );
    let (province, date, reference, price) = (
        column("Provinsi")?,
        column("Tanggal")?,
        column("HET/HA")?,
        column("Level 2 All")?,
    );
    records
        .map(|r| {
            if r.len() != header.len() {
                return Err(schema("baris CSV tabulasi tidak lengkap"));
            }
            let cell = |i: usize| r.get(i).map(|s| s.trim()).unwrap_or_default();
            Ok(TabulationRow {
                date: NaiveDate::parse_from_str(cell(date), "%d/%m/%Y")
                    .map_err(|_| schema(format!("tanggal tabulasi tidak sah: '{}'", cell(date))))?,
                region: cell(region).to_string(),
                province: cell(province).to_string(),
                regency: cell(regency).to_string(),
                commodity: cell(commodity).to_string(),
                reference: amount(cell(reference))?,
                price: amount(cell(price))?,
            })
        })
        .collect()
}

/// Lower-case words joined by `-`: the view names its commodities but gives them no id.
fn slug(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

/// The price (`harga`) and the ceiling or reference price (`het_ha`) of one row, as two series.
pub fn tabulation_points(ds: &DatasetDefinition, row: &TabulationRow, url: &str) -> [DataPoint; 2] {
    let (variant_id, unit) = VARIANTS
        .iter()
        .find(|(_, name, _)| *name == row.commodity)
        .map_or((0, "Rp"), |(id, _, unit)| (*id, *unit));
    let region = bps_code(&row.regency);
    let attributes = BTreeMap::from([
        ("provinsi".to_string(), json!(row.province)),
        ("kabupaten_kota".to_string(), json!(row.regency)),
        ("wilayah_kode".to_string(), json!(row.region)),
        ("komoditas".to_string(), json!(row.commodity)),
    ]);
    [("harga", row.price), ("het_ha", row.reference)].map(|(indicator, value)| {
        let key = format!("{indicator}:{}:{}", slug(&row.commodity), row.region);
        let spec = series(ds, indicator, key, unit, variant_id, region.as_deref(), url);
        nullable_point(spec, row.date, value, attributes.clone())
    })
}

impl Sp2kpKemendagAdapter {
    /// The session of this run, or a new one bought with a fresh ticket.
    async fn tableau_session(&self, client: &dyn HttpTransport) -> Result<HttpSession, CrawlerError> {
        if let Some(known) = self.cached(|c| c.session.clone())? {
            return Ok(known);
        }
        let mut refused = CrawlerError::SessionRejected("SP2KP tidak memberi tiket Tableau (-1)".into());
        for _ in 0..TICKET_ATTEMPTS {
            let answer = client.get_text(&self.url(PATH_TICKET), &[]).await?;
            let ticket = answer.trim().trim_matches('"');
            let well_formed = !ticket.is_empty()
                && ticket.len() <= 200
                && ticket
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'=' | b'.'));
            if ticket == "-1" {
                continue;
            }
            if !well_formed {
                refused = CrawlerError::SessionRejected("tiket Tableau berubah bentuk".into());
                continue;
            }
            let view = &self.statistics.tableau_view;
            match client
                .open_session(&format!("{TABLEAU_URL}/trusted/{ticket}/views/{view}?:embed=yes"))
                .await
            {
                Ok(session) => {
                    self.cached(|c| c.session = Some(session.clone()))?;
                    return Ok(session);
                }
                Err(e @ CrawlerError::SessionRejected(_)) => refused = e,
                Err(e) => return Err(e),
            }
        }
        Err(refused)
    }

    async fn tabulation_csv(
        &self,
        client: &dyn HttpTransport,
        url: &str,
        params: &[(&str, String)],
    ) -> Result<String, CrawlerError> {
        let session = self.tableau_session(client).await?;
        match client
            .get_text_in_session(&session, url, params, CSV_TIMEOUT)
            .await
        {
            // It lasted for the months before; one new session is enough to tell expiry from a closed door.
            Err(CrawlerError::SessionRejected(_)) => {
                self.cached(|c| c.session = None)?;
                let session = self.tableau_session(client).await?;
                client
                    .get_text_in_session(&session, url, params, CSV_TIMEOUT)
                    .await
            }
            other => other,
        }
    }

    pub(super) async fn fetch_tabulation(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut got = Collector::new(client);
        let view = &self.statistics.tableau_view;
        let url = format!("{TABLEAU_URL}/views/{view}.csv");
        let params = [
            ("Provinsi", "Aceh".to_string()),
            ("Tanggal Awal", start.to_string()),
            ("Tanggal Akhir", end.to_string()),
        ];
        let rows = match self
            .tabulation_csv(client, &url, &params)
            .await
            .and_then(|body| parse_tabulation(&body))
        {
            Ok(rows) => rows,
            Err(CrawlerError::SessionRejected(reason)) => {
                return Ok(FetchOutcome::skipped(
                    client.redact_secrets(&format!("jalur CSV Tableau tertutup: {reason}")),
                    "buka halaman Tabulasi SP2KP dan periksa apakah masih terbuka untuk umum",
                ));
            }
            Err(e @ (CrawlerError::AntiBotChallenge(_) | CrawlerError::RobotsDisallowed(_))) => {
                return got.stop(e);
            }
            Err(e @ (CrawlerError::HttpFetch(_) | CrawlerError::TransientFetch(_))) => {
                // Tableau answers 500 both for a view that does not exist and for its own trouble.
                return Err(CrawlerError::HttpFetch(format!(
                    "view Tableau '{view}' tidak terbaca; bila berulang, workbook mungkin berganti: \
                     perbarui SP2KP_TABLEAU_VIEW. {e}"
                )));
            }
            Err(e) => return Err(e),
        };
        got.outcome.request_count = 1;
        let answered = rows.first().map(|r| r.date);
        let mut points: Vec<DataPoint> = rows
            .iter()
            .filter(|r| r.province == "Aceh" && self.wants(bps_code(&r.regency).as_deref()))
            .flat_map(|r| tabulation_points(ds, r, &url))
            .collect();
        drop(rows);
        let any = !points.is_empty();
        keep_range(&mut got.outcome, &mut points, start, end);
        if any && points.is_empty() {
            // Outside its history the view answers with another day instead of nothing. Not an empty month.
            return Ok(FetchOutcome::skipped(
                format!(
                    "tabulasi {start}..{end} tidak tersedia; Tableau menjawab data {}",
                    answered.map(|d| d.to_string()).unwrap_or_default()
                ),
                "minta rentang sejak Januari 2026",
            ));
        }
        got.outcome.raw_captures.push(capture(ds, &url, &params, &points));
        got.outcome.points = points;
        Ok(got.outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indonesian_amounts_never_turn_a_decimal_point_into_thousands() {
        for (cell, value) in [
            ("41.500", Some(41_500.0)),
            ("10.333,33", Some(10_333.33)),
            ("900", Some(900.0)),
            ("1.234.567", Some(1_234_567.0)),
            ("", None),
            ("0", None),
        ] {
            assert_eq!(amount(cell).ok(), Some(value), "{cell}");
        }
        for bad in ["10.5", "x", ",5", "1,2,3", "-5"] {
            assert!(amount(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn quoted_fields_keep_their_commas() {
        assert_eq!(
            csv_records("a,\"1,5\"\r\n\"x \"\"y\"\"\",\n"),
            [vec!["a", "1,5"], vec!["x \"y\"", ""]]
        );
    }
}
