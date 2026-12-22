//! Small helpers shared by the `/v1/*` handlers: envelope, paging, caller identity and ids as the web sends them.

use axum::Json;
use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use http::{HeaderValue, StatusCode};
use http_core::{ApiError, DataEnv, ProblemCode};
use kernel::{KernelError, Principal, normalize_multiline};
use postgres_primary::Rujukan;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;

/// Total rows of a paged list; the web reads this header, not `meta`.
pub const TOTAL_HEADER: &str = "x-total-count";

pub fn ok(data: impl Into<Value>) -> Response {
    let data: Value = data.into();
    Json(json!({ "code": "OK", "data": data })).into_response()
}

pub fn galat(kode: ProblemCode, pesan: impl Into<String>) -> Response {
    ApiError::new(kode, pesan).into_response()
}

pub fn tidak_siap(nama: &str) -> Response {
    galat(ProblemCode::ServiceUnavailable, format!("adapter {nama} belum di-wire"))
}

/// Refusal with a domain code of its own (`MASTER_DIRUJUK`, …), so the web can suggest what to do next.
pub fn galat_kode(status: u16, kode: &str, pesan: &str) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(json!({ "code": kode, "message": pesan, "detail": pesan }))).into_response()
}

/// Requested page, already limited to `1..=maks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Halaman {
    pub page: i64,
    pub limit: i64,
}

impl Halaman {
    pub fn baru(page: Option<i64>, limit: Option<i64>, bawaan: i64, maks: i64) -> Self {
        Self { page: page.unwrap_or(1).clamp(1, 1_000_000), limit: limit.unwrap_or(bawaan).clamp(1, maks) }
    }

    pub fn offset(self) -> i64 {
        (self.page - 1) * self.limit
    }

    pub fn jawab(self, data: Vec<Value>, total: i64) -> Response {
        let meta = json!({ "total": total, "page": self.page, "limit": self.limit });
        let mut resp = Json(json!({ "code": "OK", "data": data, "meta": meta })).into_response();
        if let Ok(v) = HeaderValue::from_str(&total.to_string()) {
            resp.headers_mut().insert(TOTAL_HEADER, v);
        }
        resp
    }
}

/// The signed-in caller and their user id.
pub fn pemanggil(principal: Option<Extension<Principal>>) -> Result<(Principal, Uuid), Box<Response>> {
    let Some(Extension(p)) = principal else {
        return Err(Box::new(galat(ProblemCode::Unauthorized, "tidak terautentikasi")));
    };
    match Uuid::parse_str(&p.user_id) {
        Ok(uid) => Ok((p, uid)),
        Err(_) => Err(Box::new(galat(ProblemCode::Unauthorized, "identitas pengguna tidak valid"))),
    }
}

/// Query value without surrounding blanks; an empty one counts as not given.
pub fn teks(nilai: Option<String>) -> Option<String> {
    nilai.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Free text of a body; blank counts as not given, control characters and more than `maks` characters are refused.
pub fn catatan_bersih(nama: &str, nilai: Option<&str>, maks: usize) -> Result<Option<String>, KernelError> {
    match nilai {
        Some(v) if !v.trim().is_empty() => normalize_multiline(nama, v, 1, maks, false).map(Some),
        _ => Ok(None),
    }
}

/// Reference in a path, or `404` with `pesan` when it cannot be one.
pub fn rujukan(raw: &str, pesan: &str) -> Result<Rujukan, Box<Response>> {
    Rujukan::parse(raw).ok_or_else(|| Box::new(galat(ProblemCode::NotFound, pesan)))
}

/// Row id in a body: the web sends ids as strings, older clients as numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdBaris(pub i64);

impl<'de> Deserialize<'de> for IdBaris {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let id = match Value::deserialize(d)? {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        id.filter(|v| *v > 0).map(Self).ok_or_else(|| serde::de::Error::custom("id harus bilangan bulat positif"))
    }
}

/// Body of every `POST /v1/{sumber}/bulk`; `aksi` is the older name of `action`.
#[derive(Debug, Deserialize)]
pub struct BulkReq {
    #[serde(alias = "aksi")]
    pub action: String,
    pub ids: Vec<IdBaris>,
    pub alasan: Option<String>,
}

impl BulkReq {
    /// Distinct ids in their order, or `400` when there are none or more than `maks`.
    pub fn daftar_id(&self, maks: usize) -> Result<Vec<i64>, Box<Response>> {
        if self.ids.is_empty() || self.ids.len() > maks {
            return Err(Box::new(galat(
                ProblemCode::ValidationFailed,
                format!("jumlah ids harus 1 hingga {maks}"),
            )));
        }
        let mut unik = Vec::with_capacity(self.ids.len());
        for IdBaris(id) in &self.ids {
            if !unik.contains(id) {
                unik.push(*id);
            }
        }
        Ok(unik)
    }
}

/// Whether seed rows (`sumber = 'DEMO'`) are left out of a read: in the production data environment, which is also
/// what a request without `X-Garda-Data-Env` gets. Staging keeps them, labelled.
pub fn tanpa_demo(env: Option<&Extension<DataEnv>>) -> bool {
    env.is_none_or(|Extension(e)| *e == DataEnv::Prod)
}

/// Cached dashboards are keyed by this epoch; raise it after data they show has changed.
pub async fn naikkan_epoch_dashboard(live: &G1LiveDeps) {
    if let Some(redis) = &live.redis
        && let Err(err) = redis.incr_epoch("apiv2:dash:epoch").await
    {
        tracing::warn!(error = %err, "gagal menaikkan epoch cache dashboard");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_body_of_the_web_is_accepted() {
        let b: BulkReq = serde_json::from_value(json!({ "action": "validasi", "ids": ["12", "7", 12] })).unwrap();
        assert_eq!((b.action.as_str(), b.daftar_id(10).unwrap()), ("validasi", vec![12, 7]));
        let lama: BulkReq = serde_json::from_value(json!({ "aksi": "VALIDASI", "ids": [3] })).unwrap();
        assert_eq!(lama.daftar_id(10).unwrap(), [3]);
        assert!(serde_json::from_value::<BulkReq>(json!({ "action": "x", "ids": ["abc"] })).is_err());
        assert!(lama.daftar_id(0).is_err());
    }

    #[test]
    fn paged_answer_carries_the_total_header() {
        let h = Halaman::baru(Some(3), Some(5000), 100, 1000);
        assert_eq!((h.limit, h.offset()), (1000, 2000));
        let resp = h.jawab(vec![], 42);
        assert_eq!(resp.headers()[TOTAL_HEADER], "42");
    }

    #[test]
    fn demo_rows_are_left_out_unless_staging_is_asked_for() {
        assert!(tanpa_demo(None));
        assert!(tanpa_demo(Some(&Extension(DataEnv::Prod))));
        assert!(!tanpa_demo(Some(&Extension(DataEnv::Staging))));
    }

    #[test]
    fn blank_query_values_are_ignored() {
        assert_eq!(teks(Some("  ".into())), None);
        assert_eq!(teks(Some(" 1171 ".into())), Some("1171".into()));
    }
}
