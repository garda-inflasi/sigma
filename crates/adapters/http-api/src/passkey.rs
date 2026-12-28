//! Signing in with a passkey, and the passkeys of the signed-in account. Policies are in `auth.rs`.

use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use http::HeaderMap;
use http_core::{ClientIp, LimitedJson};
use identity::application::IdentitasError;
use identity::application::ports::inbound::{
    AwalPasskey, DaftarPasskeyCommand, KonfirmasiSandiCommand, MasukPasskeyCommand,
};
use identity::domain::passkey::Passkey;
use kernel::{Principal, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{galat, identitas, jawab_sesi, pesan};
use crate::live::G1LiveDeps;
use crate::sesi::sesi_pemanggil;

type Deps = Option<Extension<G1LiveDeps>>;
type Caller = Option<Extension<Principal>>;
type Ip = Option<Extension<ClientIp>>;
type Hasil = Result<Response, Box<Response>>;

fn tolak(e: IdentitasError) -> Box<Response> {
    Box::new(galat(e))
}

fn jawab(hasil: Hasil) -> Response {
    hasil.unwrap_or_else(|r| *r)
}

fn ok(data: Value) -> Response {
    Json(json!({ "code": "OK", "data": data })).into_response()
}

fn awal_json(a: &AwalPasskey) -> Value {
    json!({ "tantangan": a.tantangan.expose(), "opsi": a.opsi })
}

fn passkey_json(p: &Passkey) -> Value {
    json!({ "id": p.id, "nama": p.nama, "dibuat_pada": p.dibuat, "terakhir_dipakai": p.terakhir_dipakai })
}

async fn status(deps: Deps) -> Response {
    let uc = deps.and_then(|Extension(d)| d.identitas);
    ok(json!({ "aktif": uc.is_some_and(|u| u.masuk_passkey.is_aktif()) }))
}

async fn mulai_masuk(deps: Deps, ip: Ip, headers: HeaderMap) -> Response {
    let mulai = async {
        let (uc, _) = identitas(&deps, &ip, &headers)?;
        Ok(ok(awal_json(&uc.masuk_passkey.mulai().await.map_err(tolak)?)))
    };
    jawab(mulai.await)
}

#[derive(Deserialize)]
struct MasukReq {
    tantangan: String,
    kredensial: Value,
}

async fn masuk(deps: Deps, ip: Ip, headers: HeaderMap, LimitedJson(b): LimitedJson<MasukReq>) -> Response {
    let masuk = async {
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = MasukPasskeyCommand { tantangan: SecretString::new(b.tantangan), jawaban: b.kredensial, asal };
        let sesi = uc.masuk_passkey.jalankan(cmd).await.map_err(tolak)?;
        Ok(jawab_sesi(sesi, "Login berhasil"))
    };
    jawab(masuk.await)
}

async fn daftar(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let baca = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, _) = identitas(&deps, &ip, &headers)?;
        let isi = uc.kelola_passkey.daftar(pemanggil.pengguna_id).await.map_err(tolak)?;
        Ok(ok(isi.iter().map(passkey_json).collect()))
    };
    jawab(baca.await)
}

async fn hapus(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let hapus = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let id = Uuid::parse_str(&id).map_err(|_| tolak(IdentitasError::PasskeyTidakAda))?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        uc.kelola_passkey.hapus(pemanggil.pengguna_id, id, asal).await.map_err(tolak)?;
        Ok(pesan("Perangkat dihapus"))
    };
    jawab(hapus.await)
}

#[derive(Deserialize)]
struct MulaiDaftarReq {
    password: String,
}

async fn mulai_daftar(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<MulaiDaftarReq>,
) -> Response {
    let mulai = async {
        let pengguna_id = sesi_pemanggil(&principal)?.pengguna_id;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = KonfirmasiSandiCommand { pengguna_id, sandi: SecretString::new(b.password), asal };
        Ok(ok(awal_json(&uc.daftar_passkey.mulai(cmd).await.map_err(tolak)?)))
    };
    jawab(mulai.await)
}

#[derive(Deserialize)]
struct DaftarReq {
    tantangan: String,
    kredensial: Value,
    nama: Option<String>,
}

async fn selesai_daftar(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<DaftarReq>,
) -> Response {
    let simpan = async {
        let pengguna_id = sesi_pemanggil(&principal)?.pengguna_id;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let tantangan = SecretString::new(b.tantangan);
        let cmd = DaftarPasskeyCommand { pengguna_id, tantangan, jawaban: b.kredensial, nama: b.nama, asal };
        Ok(ok(passkey_json(&uc.daftar_passkey.jalankan(cmd).await.map_err(tolak)?)))
    };
    jawab(simpan.await)
}

pub(crate) fn routes() -> Router {
    Router::new()
        .route("/v1/auth/passkey/status", get(status))
        .route("/v1/auth/passkey/masuk/mulai", post(mulai_masuk))
        .route("/v1/auth/passkey/masuk/selesai", post(masuk))
        .route("/v1/auth/passkey", get(daftar))
        .route("/v1/auth/passkey/{id}", delete(hapus))
        .route("/v1/auth/passkey/daftar/mulai", post(mulai_daftar))
        .route("/v1/auth/passkey/daftar/selesai", post(selesai_daftar))
}
