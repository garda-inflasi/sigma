//! Sessions of the signed-in account: refresh, sign-out, device list, history and account activity.

use axum::Json;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Days, NaiveDate, NaiveTime, SecondsFormat, Utc};
use geoip::device_label;
use http::{HeaderMap, header};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode};
use identity::application::IdentitasError;
use identity::application::ports::inbound::{BuktiKeluar, PerbaruiSesiCommand, SesiPemanggil, SesiSaya};
use identity::domain::aktivitas::PerangkatSesi;
use kernel::{Principal, SecretString, TokenClaims, decode_cursor, encode_cursor};
use postgres_primary::sesi_ops::{Asal, SaringAktivitas, StatusRiwayat};
use postgres_primary::{PgAuthOps, PgDomainRepo};
use security::jwt::{DEFAULT_ACCESS_TTL_SECS, DEFAULT_ISSUER};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{galat, identitas};
use crate::impersonation::pemanggil;
use crate::live::G1LiveDeps;

const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 100;
const WIB_OFFSET_SECS: i32 = 7 * 3600;

type Deps = Option<Extension<G1LiveDeps>>;
type Caller = Option<Extension<Principal>>;
type Ip = Option<Extension<ClientIp>>;

pub(crate) fn asal(ip: &Ip, headers: &HeaderMap) -> Asal {
    Asal::new(
        ip.as_ref().map(|Extension(c)| c.0.as_str()),
        headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()),
    )
}

pub(crate) fn sid(p: &Principal) -> Option<Uuid> {
    p.session_id.as_deref().and_then(|s| Uuid::parse_str(s).ok())
}

/// Access-token claims of the account described by `me` (`PgDomainRepo::get_me`), bound to session `sid`.
/// The audience is filled in by `JwtManager::sign_access`.
pub(crate) async fn claims_for(domain: &PgDomainRepo, uid: Uuid, me: &Value, sid: Uuid) -> TokenClaims {
    let role = me["role"].as_str().unwrap_or_default().to_string();
    let permissions = domain.effective_permissions(uid, &role).await.unwrap_or_default();
    let text = |key: &str| me[key].as_str().map(ToOwned::to_owned);
    let now = Utc::now().timestamp();
    TokenClaims {
        user_id: uid.to_string(),
        permissions,
        wajib_ganti_password: me["wajib_ganti_password"].as_bool().unwrap_or(false),
        wajib_setup_mfa: me["mfa_setup_diwajibkan"].as_bool().unwrap_or(false),
        sid: Some(sid.to_string()),
        metode_login: None,
        name: text("nama"),
        email: text("email"),
        org: text("lembaga"),
        kab: text("kabupaten_kode"),
        role,
        imp: None,
        iss: DEFAULT_ISSUER.into(),
        aud: Vec::new(),
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    }
}

pub(crate) async fn mark_revoked(live: &G1LiveDeps, families: &[Uuid]) {
    if let Some(redis) = &live.redis {
        for id in families {
            redis.mark_session_revoked(&id.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
        }
    }
}

pub(crate) fn sesi_pemanggil(principal: &Caller) -> Result<SesiPemanggil, Box<Response>> {
    let p = principal.as_ref().and_then(|Extension(p)| pemanggil(p));
    p.map(|p| SesiPemanggil { pengguna_id: p.user_id, sesi_id: p.sid, impersonasi_id: p.impersonasi })
        .ok_or_else(|| Box::new(ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response()))
}

struct Akun {
    auth: std::sync::Arc<PgAuthOps>,
    uid: Uuid,
    sid: Option<Uuid>,
}

fn akun(deps: Deps, principal: Caller) -> Result<Akun, Box<Response>> {
    let fail = |code, text: &str| Box::new(ApiError::new(code, text).into_response());
    let Some(Extension(p)) = principal else {
        return Err(fail(ProblemCode::Unauthorized, "tidak terautentikasi"));
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return Err(fail(ProblemCode::ValidationFailed, "user_id tidak valid"));
    };
    let Some(Extension(live)) = deps else {
        return Err(fail(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire"));
    };
    let Some(auth) = live.auth_ops.clone() else {
        return Err(fail(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire"));
    };
    Ok(Akun { auth, uid, sid: sid(&p) })
}

fn bad_request(text: &str) -> Response {
    ApiError::new(ProblemCode::ValidationFailed, text).into_response()
}

fn ok(data: Value) -> Response {
    Json(json!({ "code": "OK", "data": data })).into_response()
}

#[derive(Deserialize)]
pub(crate) struct RefreshReq {
    refresh_token: String,
}

pub(crate) async fn refresh(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<RefreshReq>,
) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let cmd = PerbaruiSesiCommand { refresh: SecretString::new(body.refresh_token), asal };
    match uc.perbarui_sesi.jalankan(cmd).await {
        Ok(s) => {
            let mut data = json!({
                "access_token": s.akses.expose(),
                "token_type": "Bearer",
                "expires_in": s.berlaku_detik,
            });
            // Without one, another tab already received the only replacement; this one keeps the shared cookie.
            if let Some(token) = s.refresh {
                data["refresh_token"] = token.expose().into();
            }
            ok(data)
        }
        Err(e) => galat(e),
    }
}

pub(crate) async fn logout(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let sesi = match sesi_pemanggil(&principal) {
        Ok(s) => s,
        Err(r) => return *r,
    };
    match uc.keluar.jalankan(BuktiKeluar::Pemanggil(sesi), asal).await {
        Ok(()) => Json(json!({ "code": "OK", "message": "Logout berhasil" })).into_response(),
        Err(e) => galat(e),
    }
}

pub(crate) async fn logout_all(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match uc.keluar_semua.jalankan(a.uid, asal).await {
        Ok(jumlah) => ok(json!({ "dicabut": jumlah })),
        Err(e) => galat(e),
    }
}

pub(crate) async fn revoke_others(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let cabut = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let jumlah = uc.cabut_sesi_lain.jalankan(pemanggil, asal).await.map_err(|e| Box::new(galat(e)))?;
        Ok(ok(json!({ "dicabut": jumlah })))
    };
    cabut.await.unwrap_or_else(|r: Box<Response>| *r)
}

pub(crate) async fn revoke_one(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let cabut = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let hasil = match Uuid::parse_str(&id) {
            Ok(sesi) => uc.cabut_sesi.jalankan(pemanggil, sesi, asal).await.map(|()| sesi),
            Err(_) => Err(IdentitasError::SesiTidakAda),
        };
        Ok(ok(json!({ "id": hasil.map_err(|e| Box::new(galat(e)))? })))
    };
    cabut.await.unwrap_or_else(|r: Box<Response>| *r)
}

/// Drops empty optional fields: the web treats a missing field as "unknown".
pub(crate) fn compact(mut value: Value) -> Value {
    if let Some(obj) = value.as_object_mut() {
        obj.retain(|_, v| !v.is_null());
    }
    value
}

/// Name of a device for its owner: as the phone calls itself, else from the user agent.
pub fn nama_perangkat(p: &PerangkatSesi) -> String {
    match (&p.nama, p.platform.as_deref()) {
        (Some(nama), _) => nama.clone(),
        (None, Some("android")) => "Perangkat Android".into(),
        (None, Some("ios")) => "Perangkat iOS".into(),
        _ => device_label(p.user_agent.as_deref().unwrap_or_default()),
    }
}

pub(crate) async fn list(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let baca = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, _) = identitas(&deps, &ip, &headers)?;
        let semua = uc.daftar_sesi.jalankan(pemanggil).await.map_err(|e| Box::new(galat(e)))?;
        Ok(ok(semua
            .into_iter()
            .map(|SesiSaya { sesi: s, is_saat_ini }| {
                compact(json!({
                    "id": s.id,
                    "perangkat": nama_perangkat(&s.perangkat),
                    "user_agent": s.perangkat.user_agent,
                    "ip": s.ip,
                    "dibuat_pada": s.mulai,
                    "terakhir_dipakai_pada": s.terakhir_dipakai,
                    "kedaluwarsa_pada": s.kedaluwarsa,
                    "saat_ini": is_saat_ini,
                }))
            })
            .collect()))
    };
    baca.await.unwrap_or_else(|r: Box<Response>| *r)
}

fn page_size(limit: Option<i64>) -> i64 {
    limit.filter(|n| *n > 0).unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT)
}

/// One page of `rows` (read with one extra row) and the cursor of the next one.
fn page<T>(mut rows: Vec<T>, limit: i64, cursor: impl Fn(&T) -> String, item: impl Fn(T) -> Value) -> Value {
    let limit = limit as usize;
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = if more { rows.last().map(cursor) } else { None };
    let items: Vec<Value> = rows.into_iter().map(|r| compact(item(r))).collect();
    compact(json!({ "items": items, "next_cursor": next }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct HistoryQuery {
    status: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
}

pub(crate) async fn history(deps: Deps, principal: Caller, Query(q): Query<HistoryQuery>) -> Response {
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let status = match q.status.as_deref() {
        None | Some("" | "semua") => StatusRiwayat::Semua,
        Some("aktif") => StatusRiwayat::Aktif,
        Some("berakhir") => StatusRiwayat::Berakhir,
        Some(_) => return bad_request("Status atau cursor tidak valid"),
    };
    let Ok(after) = decode_cursor::<Uuid>(q.cursor.as_deref()) else {
        return bad_request("Status atau cursor tidak valid");
    };
    let limit = page_size(q.limit);
    match a.auth.session_history(a.uid, status, after, limit + 1).await {
        Ok(rows) => ok(page(
            rows,
            limit,
            |s| encode_cursor(s.mulai, &s.id.to_string()),
            |s| {
                json!({
                    "id": s.id,
                    "perangkat": device_label(s.user_agent.as_deref().unwrap_or_default()),
                    "ip": s.ip,
                    "mulai_pada": s.mulai,
                    "terakhir_dipakai_pada": s.terakhir_dipakai,
                    "berakhir_pada": s.berakhir,
                    "status": s.status,
                    "saat_ini": a.sid == Some(s.id),
                })
            },
        )),
        Err(e) => http_core::internal_error("auth", e),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ActivityQuery {
    aksi: Option<String>,
    hasil: Option<String>,
    sebagai: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
}

/// RFC 3339, or a date read as midnight WIB; `end` moves a date to the start of the following day.
fn boundary(raw: Option<&str>, end: bool) -> Result<Option<DateTime<Utc>>, ()> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if let Ok(at) = DateTime::parse_from_rfc3339(raw) {
        return Ok(Some(at.to_utc()));
    }
    let day: NaiveDate = raw.parse().map_err(|_| ())?;
    let day = if end { day.checked_add_days(Days::new(1)).ok_or(())? } else { day };
    let wib = chrono::FixedOffset::east_opt(WIB_OFFSET_SECS).ok_or(())?;
    let at = day.and_time(NaiveTime::MIN).and_local_timezone(wib).single().ok_or(())?;
    Ok(Some(at.to_utc()))
}

pub(crate) async fn activity(deps: Deps, principal: Caller, Query(q): Query<ActivityQuery>) -> Response {
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let sebagai_pelaku = match q.sebagai.as_deref() {
        None | Some("" | "semua") => None,
        Some("pelaku") => Some(true),
        Some("sasaran") => Some(false),
        Some(_) => return bad_request("Nilai sebagai harus pelaku, sasaran, atau semua"),
    };
    let hasil = q.hasil.filter(|h| !h.is_empty());
    if hasil.as_deref().is_some_and(|h| !matches!(h, "BERHASIL" | "GAGAL" | "DITOLAK")) {
        return bad_request("Nilai hasil harus BERHASIL, GAGAL, atau DITOLAK");
    }
    let (Ok(dari), Ok(sebelum)) = (boundary(q.dari.as_deref(), false), boundary(q.sampai.as_deref(), true)) else {
        return bad_request("Tanggal harus RFC 3339 atau YYYY-MM-DD");
    };
    let Ok(setelah) = decode_cursor::<i64>(q.cursor.as_deref()) else {
        return bad_request("Cursor tidak valid");
    };
    let aksi = q.aksi.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let saring = SaringAktivitas { aksi, hasil, sebagai_pelaku, dari, sebelum, setelah };
    let limit = page_size(q.limit);
    match a.auth.list_activity(a.uid, &saring, limit + 1).await {
        Ok(rows) => ok(page(
            rows,
            limit,
            |r| encode_cursor(r.waktu, &r.id.to_string()),
            |r| {
                json!({
                    "id": r.id.to_string(),
                    "waktu": r.waktu.to_rfc3339_opts(SecondsFormat::Micros, true),
                    "aksi": r.aksi,
                    "entitas": r.entitas,
                    "entitas_id": r.entitas_id,
                    "hasil": r.hasil,
                    "sebagai": if r.pelaku { "pelaku" } else { "sasaran" },
                    "perangkat": r.user_agent.as_deref().map(device_label),
                    "ip": r.ip,
                    "oleh_peran": r.oleh_peran,
                })
            },
        )),
        Err(e) => http_core::internal_error("auth", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_cover_whole_days_in_wib() {
        let at = |raw, end| boundary(Some(raw), end).unwrap().unwrap().to_rfc3339();
        assert_eq!(at("2026-12-25", false), "2026-12-24T17:00:00+00:00");
        assert_eq!(at("2026-12-25", true), "2026-12-25T17:00:00+00:00");
        assert_eq!(at("2026-12-25T08:00:00Z", true), "2026-12-25T08:00:00+00:00");
        assert_eq!(boundary(Some(""), false), Ok(None));
        assert!(boundary(Some("kemarin"), false).is_err());
    }

    #[test]
    fn a_page_has_a_cursor_only_when_more_rows_follow() {
        let view = |rows: Vec<i64>| page(rows, 2, |n| n.to_string(), |n| json!({ "n": n, "kosong": null }));
        assert_eq!(view(vec![1, 2, 3]), json!({ "items": [{ "n": 1 }, { "n": 2 }], "next_cursor": "2" }));
        assert_eq!(view(vec![1, 2]), json!({ "items": [{ "n": 1 }, { "n": 2 }] }));
    }
}
