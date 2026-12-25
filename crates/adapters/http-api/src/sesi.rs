//! Sessions of the signed-in account: refresh, sign-out, device list, history and account activity.

use axum::Json;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Days, NaiveDate, NaiveTime, SecondsFormat, Utc};
use geoip::device_label;
use http::{HeaderMap, header};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode};
use kernel::{Principal, TokenClaims, decode_cursor, encode_cursor};
use postgres_primary::impersonasi_ops::Pemanggil;
use postgres_primary::sesi_ops::{Asal, HasilRefresh, SaringAktivitas, SesiRefresh, StatusRiwayat};
use postgres_primary::{PgAuthOps, PgDomainRepo};
use security::jwt::{DEFAULT_ACCESS_TTL_SECS, DEFAULT_API_AUDIENCE, DEFAULT_ISSUER};
use security::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::new_opaque_token;
use crate::impersonation::{impersonation_claims, pemanggil};
use crate::live::G1LiveDeps;

pub(crate) const REFRESH_TTL_HOURS: i64 = 24;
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
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    }
}

/// After a credential change: other devices are signed out, this session continues with new tokens.
/// `None` means the change itself succeeded but the caller has to sign in again.
pub(crate) async fn renew_current_session(live: &G1LiveDeps, p: &Principal, asal: &Asal) -> Option<(String, String)> {
    let (domain, auth, jwt) = (live.domain.as_ref()?, live.auth_ops.as_ref()?, live.jwt.as_ref()?);
    let uid = Uuid::parse_str(&p.user_id).ok()?;
    let refresh = new_opaque_token();
    let (family, revoked) = auth
        .replace_current_session(uid, sid(p), &sha256_hex(refresh.as_bytes()), REFRESH_TTL_HOURS, asal)
        .await
        .inspect_err(|e| tracing::error!(error = %e, "gagal mengganti sesi setelah perubahan kredensial"))
        .ok()?;
    mark_revoked(live, &revoked).await;
    let me = domain.get_me(&p.user_id).await.ok().flatten()?;
    let access = jwt
        .sign(&claims_for(domain, uid, &me, family).await)
        .inspect_err(|e| tracing::error!(error = %e, "gagal menandatangani token baru"))
        .ok()?;
    Some((access, refresh))
}

pub(crate) async fn mark_revoked(live: &G1LiveDeps, families: &[Uuid]) {
    if let Some(redis) = &live.redis {
        for id in families {
            redis.mark_session_revoked(&id.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
        }
    }
}

struct Akun {
    live: G1LiveDeps,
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
    Ok(Akun { auth, uid, sid: sid(&p), live })
}

fn bad_request(text: &str) -> Response {
    ApiError::new(ProblemCode::ValidationFailed, text).into_response()
}

fn ok(data: Value) -> Response {
    Json(json!({ "code": "OK", "data": data })).into_response()
}

#[derive(Debug, Deserialize)]
pub(crate) struct RefreshReq {
    refresh_token: String,
}

pub(crate) async fn refresh(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<RefreshReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let (Some(domain), Some(auth), Some(jwt)) = (&live.domain, &live.auth_ops, &live.jwt) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let new_raw = new_opaque_token();
    let old_hash = sha256_hex(body.refresh_token.as_bytes());
    let new_hash = sha256_hex(new_raw.as_bytes());
    let outcome = auth.rotate_refresh_token(&old_hash, &new_hash, REFRESH_TTL_HOURS, &asal(&ip, &headers)).await;
    let (sesi, refresh_token) = match outcome {
        Ok(HasilRefresh::Diputar(sesi)) => (sesi, Some(new_raw)),
        // The other tab already received the only replacement; this one keeps the shared cookie.
        Ok(HasilRefresh::Diulang(sesi)) => (sesi, None),
        Ok(HasilRefresh::DipakaiUlang { family_id }) => {
            tracing::warn!(%family_id, "refresh token lama dipakai ulang; sesi dicabut");
            mark_revoked(&live, &[family_id]).await;
            return ApiError::new(ProblemCode::Unauthorized, "sesi dicabut, silakan masuk ulang").into_response();
        }
        Err(kernel::KernelError::Unauthorized(text)) => {
            return ApiError::new(ProblemCode::Unauthorized, text).into_response();
        }
        Err(e) => return http_core::internal_error("auth", e),
    };
    let SesiRefresh { user_id, family_id, impersonasi } = sesi;
    let running = if impersonasi.is_some() {
        match auth.check_impersonation(Pemanggil { user_id, sid: Some(family_id), impersonasi }).await {
            Ok(Some(rec)) => Some(rec),
            Ok(None) => {
                mark_revoked(&live, &[family_id]).await;
                return ApiError::new(ProblemCode::Unauthorized, "sesi impersonasi telah berakhir").into_response();
            }
            Err(e) => return http_core::internal_error("auth", e),
        }
    } else {
        None
    };
    let me = match domain.get_me(&user_id.to_string()).await {
        Ok(Some(me)) if me["status"] == "AKTIF" => me,
        Ok(_) => return ApiError::new(ProblemCode::Unauthorized, "pengguna tidak aktif").into_response(),
        Err(e) => return http_core::internal_error("auth", e),
    };
    let claims = match &running {
        Some(rec) => impersonation_claims(domain, &me, rec).await,
        None => claims_for(domain, user_id, &me, family_id).await,
    };
    match jwt.sign(&claims) {
        Ok(access_token) => {
            let mut data = json!({
                "access_token": access_token,
                "token_type": "Bearer",
                "expires_in": claims.exp - Utc::now().timestamp(),
            });
            if let Some(token) = refresh_token {
                data["refresh_token"] = token.into();
            }
            ok(data)
        }
        Err(e) => http_core::internal_error("auth", e),
    }
}

pub(crate) async fn logout(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let running = principal.as_ref().and_then(|Extension(p)| pemanggil(p)?.impersonasi);
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let asal = asal(&ip, &headers);
    if let Some(id) = running {
        match a.auth.end_impersonation(id, "LOGOUT", None, &asal).await {
            Ok(ended) => mark_revoked(&a.live, ended.as_slice()).await,
            Err(e) => return http_core::internal_error("auth", e),
        }
        if let Some(redis) = &a.live.redis {
            redis.set_impersonation_status(&id.to_string(), false, 300).await;
        }
    } else if let Some(id) = a.sid {
        if let Err(e) = a.auth.revoke_session_audited(a.uid, id, "LOGOUT", &asal).await {
            return http_core::internal_error("auth", e);
        }
        mark_revoked(&a.live, &[id]).await;
    }
    Json(json!({ "code": "OK", "message": "Logout berhasil" })).into_response()
}

pub(crate) async fn logout_all(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    match akun(deps, principal) {
        Ok(a) => revoke_many(&a, None, "LOGOUT_ALL", &asal(&ip, &headers)).await,
        Err(r) => *r,
    }
}

pub(crate) async fn revoke_others(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    if a.sid.is_none() {
        let text = "sesi ini dibuat sebelum pembaruan sistem, masuk ulang lalu coba lagi";
        return ApiError::new(ProblemCode::Conflict, text).into_response();
    }
    revoke_many(&a, a.sid, "REVOKE_OTHER_SESSIONS", &asal(&ip, &headers)).await
}

async fn revoke_many(a: &Akun, keep: Option<Uuid>, aksi: &str, asal: &Asal) -> Response {
    match a.auth.revoke_sessions_audited(a.uid, keep, (a.uid, aksi), asal).await {
        Ok(ended) => {
            mark_revoked(&a.live, &ended).await;
            ok(json!({ "dicabut": ended.len() }))
        }
        Err(e) => http_core::internal_error("auth", e),
    }
}

pub(crate) async fn revoke_one(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let not_found = || ApiError::new(ProblemCode::NotFound, "Sesi tidak ditemukan").into_response();
    let Ok(family) = Uuid::parse_str(&id) else {
        return not_found();
    };
    if a.sid == Some(family) {
        return bad_request("sesi yang sedang dipakai tidak dapat dicabut dari daftar, gunakan keluar");
    }
    match a.auth.revoke_session_audited(a.uid, family, "REVOKE_SESSION", &asal(&ip, &headers)).await {
        Ok(true) => {
            mark_revoked(&a.live, &[family]).await;
            ok(json!({ "id": family }))
        }
        Ok(false) => not_found(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

/// Drops empty optional fields: the web treats a missing field as "unknown".
fn compact(mut value: Value) -> Value {
    if let Some(obj) = value.as_object_mut() {
        obj.retain(|_, v| !v.is_null());
    }
    value
}

pub(crate) async fn list(deps: Deps, principal: Caller) -> Response {
    let a = match akun(deps, principal) {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.auth.list_sessions(a.uid).await {
        Ok(rows) => ok(rows
            .into_iter()
            .map(|s| {
                compact(json!({
                    "id": s.id,
                    "perangkat": device_label(s.user_agent.as_deref().unwrap_or_default()),
                    "user_agent": s.user_agent,
                    "ip": s.ip,
                    "dibuat_pada": s.mulai,
                    "terakhir_dipakai_pada": s.terakhir_dipakai,
                    "kedaluwarsa_pada": s.kedaluwarsa,
                    "saat_ini": a.sid == Some(s.id),
                }))
            })
            .collect()),
        Err(e) => http_core::internal_error("auth", e),
    }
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
