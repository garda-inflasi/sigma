#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Sign-in, session life and photo ownership over the real mobile and web routers.
//! Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/akun.rs"]
mod bantu;

use axum::http::{Method, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kernel::SecretString;
use postgres_primary::sesi_ops::Klien;
use security::keyring::Keyring;
use security::sha256_hex;
use security::totp::{encode_secret_b64, hotp_code};
use serde_json::{Value, json};
use sqlx::PgPool;
use sso_oidc::SsoConfig;
use uuid::Uuid;

use bantu::{
    CLIENT_ID, PERANGKAT, SANDI, akun, deps, futures, kirim, kirim_lengkap, kode, masuk, mobile, pool, post,
    refresh, ubah, web,
};

/// Client and days until expiry of the newest token of the account.
async fn sesi_terakhir(pool: &PgPool, uid: Uuid) -> (String, f64) {
    sqlx::query_as(
        "SELECT klien, (EXTRACT(EPOCH FROM expires_at - NOW()) / 86400)::float8
           FROM refresh_tokens WHERE user_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(uid)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn mobile_and_web_sessions_are_separate_pg() {
    let Some(pool) = pool().await else { return };
    let (mobile, web) = (mobile(&pool, None), web(&pool));
    let (uid, email) = akun(&pool).await;
    let refresh = async |app: &Router, token: &str| {
        post(app, "/v1/auth/refresh", json!({ "refresh_token": token })).await
    };
    let sessions = async |app: &Router, token: &str| {
        kirim(app, Method::GET, "/v1/auth/sessions", Some(token), Vec::new())
            .await
            .0
    };

    let (status, _) = post(
        &mobile,
        "/v1/auth/login",
        json!({ "email": email, "password": "Salah#2026xx" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (web_access, web_refresh) = masuk(&web, &email).await;
    let (klien, days) = sesi_terakhir(&pool, uid).await;
    assert!(klien == "WEB" && (0.9..1.1).contains(&days), "{klien} {days}");
    let (access, first) = masuk(&mobile, &email).await;
    let (klien, days) = sesi_terakhir(&pool, uid).await;
    assert!(
        klien == "MOBILE" && (29.9..30.1).contains(&days),
        "{klien} {days}"
    );

    // Neither API takes the access or the refresh token of the other.
    assert_eq!(
        (
            sessions(&mobile, &access).await,
            sessions(&web, &web_access).await
        ),
        (StatusCode::OK, StatusCode::OK)
    );
    assert_eq!(sessions(&web, &access).await, StatusCode::UNAUTHORIZED);
    assert_eq!(sessions(&mobile, &web_access).await, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&web, &first).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&mobile, &web_refresh).await.0, StatusCode::UNAUTHORIZED);

    // A lost answer: long after the web's tolerance the same replacement is sent again.
    let second = refresh(&mobile, &first).await.1["data"]["refresh_token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(sesi_terakhir(&pool, uid).await.1 > 29.9);
    let age = "UPDATE refresh_tokens SET rotated_at = rotated_at - INTERVAL '1 hour' WHERE user_id = $1 AND rotated_at IS NOT NULL";
    sqlx::query(age).bind(uid).execute(&pool).await.unwrap();
    let (status, again) = refresh(&mobile, &first).await;
    assert_eq!(
        (status, again["data"]["refresh_token"].as_str()),
        (StatusCode::OK, Some(second.as_str()))
    );

    // Once the replacement was used, the old token is a stolen one: the session ends, the web session does not.
    let (status, third) = refresh(&mobile, &second).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(refresh(&mobile, &first).await.0, StatusCode::UNAUTHORIZED);
    let third = third["data"]["refresh_token"].as_str().unwrap();
    assert_eq!(refresh(&mobile, third).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(sessions(&mobile, &access).await, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&web, &web_refresh).await.0, StatusCode::OK);
}

/// Throw-away RSA key: PKCS#1 DER and modulus.
fn kunci_rsa() -> (Vec<u8>, String) {
    let run = |args: &[&str], input: &[u8]| {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut c = Command::new("openssl")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let _ = c.stdin.take().unwrap().write_all(input); // `genrsa` exits without reading it
        c.wait_with_output().unwrap().stdout
    };
    let pem = run(&["genrsa", "2048"], b"");
    let modulus = String::from_utf8(run(&["rsa", "-noout", "-modulus"], &pem)).unwrap();
    let hex = modulus.trim().strip_prefix("Modulus=").unwrap().to_owned();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    // OpenSSL 3 needs `-traditional` for PKCS#1; LibreSSL does not know it and writes PKCS#1 anyway.
    let mut der = run(&["rsa", "-traditional", "-outform", "DER"], &pem);
    if der.is_empty() {
        der = run(&["rsa", "-outform", "DER"], &pem);
    }
    (der, URL_SAFE_NO_PAD.encode(bytes))
}

#[tokio::test]
async fn google_id_token_signs_in_once_pg() {
    let Some(pool) = pool().await else { return };
    let (der, n) = kunci_rsa();
    let jwks = json!({ "keys": [{ "kty": "RSA", "kid": "uji", "alg": "RS256", "use": "sig", "n": n, "e": "AQAB" }] });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let certs = Router::new().route("/certs", get(move || async move { Json(jwks) }));
    tokio::spawn(async move { axum::serve(listener, certs).await });
    let app = mobile(
        &pool,
        Some(SsoConfig {
            enabled: true,
            client_id: CLIENT_ID.into(),
            client_secret: SecretString::new("rahasia"),
            redirect_uri: base.clone(),
            // The real address keeps the issuer check on.
            authorize_endpoint: sso_oidc::GOOGLE_AUTHORIZE_URL.into(),
            token_endpoint: base.clone(),
            userinfo_endpoint: base.clone(),
            jwks_endpoint: format!("{base}/certs"),
            hosted_domain: None,
        }),
    );
    let (uid, email) = akun(&pool).await;
    let sign = |claims: Value| {
        let mut header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256);
        header.kid = Some("uji".into());
        jsonwebtoken::encode(&header, &claims, &jsonwebtoken::EncodingKey::from_rsa_der(&der)).unwrap()
    };
    let base_claims = json!({
        "iss": "https://accounts.google.com", "aud": CLIENT_ID, "sub": format!("g-{uid}"), "email": email,
        "email_verified": true, "exp": chrono::Utc::now().timestamp() + 600
    });
    let start = async || {
        let (status, body) = post(&app, "/v1/auth/sso/google/mobile/mulai", json!({})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        (body["data"]["state"].clone(), body["data"]["nonce"].clone())
    };
    let sign_in = async |state: &Value, token: String| {
        post(
            &app,
            "/v1/auth/sso/google/mobile",
            json!({ "state": state, "id_token": token }),
        )
        .await
    };

    for (field, wrong, expected) in [
        ("nonce", json!("lain"), StatusCode::UNAUTHORIZED),
        ("aud", json!("aplikasi-lain"), StatusCode::UNAUTHORIZED),
        ("iss", json!("https://palsu.example"), StatusCode::UNAUTHORIZED),
        ("email_verified", json!(false), StatusCode::UNAUTHORIZED),
        ("exp", json!(1_700_000_000), StatusCode::UNAUTHORIZED),
        (
            "email",
            json!("tidak-terdaftar@example.com"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (state, nonce) = start().await;
        let mut claims = base_claims.clone();
        claims["nonce"] = nonce;
        claims[field] = wrong;
        let (status, body) = sign_in(&state, sign(claims)).await;
        assert_eq!(status, expected, "{field}: {body}");
    }

    let (state, nonce) = start().await;
    let mut claims = base_claims.clone();
    claims["nonce"] = nonce;
    let (status, body) = sign_in(&state, sign(claims.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["mfa_required"], false);
    assert_eq!(sesi_terakhir(&pool, uid).await.0, "MOBILE");
    assert_eq!(
        sign_in(&state, sign(claims)).await.0,
        StatusCode::UNAUTHORIZED,
        "the nonce works once"
    );

    // An account with MFA gets a challenge instead of a session.
    sqlx::query("UPDATE pengguna SET mfa_aktif = TRUE WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await
        .unwrap();
    let (state, nonce) = start().await;
    let mut claims = base_claims.clone();
    claims["nonce"] = nonce;
    let (_, body) = sign_in(&state, sign(claims)).await;
    assert_eq!(body["data"]["mfa_required"], true, "{body}");
    assert!(body["data"].get("refresh_token").is_none());
}

#[tokio::test]
async fn unknown_addresses_and_wrong_passwords_look_the_same_and_five_lock_the_account_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let asing = format!("tak-ada-{uid}@gardainflasi.local");
    let coba = async |email: &str, sandi: &str| {
        let isi = json!({ "email": email, "password": sandi, "device": "Galaxy A54" });
        let badan = isi.to_string().into_bytes();
        kirim_lengkap(&app, Method::POST, "/v1/auth/login", None, badan).await
    };
    for ke in 1..=5 {
        let mut jawaban = Vec::new();
        for alamat in [&email, &asing] {
            let (status, _, isi) = coba(alamat, "Salah#2026xx").await;
            assert_eq!(kode(&isi), "KREDENSIAL_SALAH", "{ke}: {isi}");
            jawaban.push((
                status,
                isi["error"]["message"].clone(),
                isi["error"]["details"].clone(),
            ));
        }
        assert_eq!(jawaban[0], jawaban[1]);
        assert_eq!(jawaban[0].0, StatusCode::UNAUTHORIZED);
    }
    for alamat in [&email, &asing] {
        let (status, header, isi) = coba(alamat, SANDI).await;
        assert_eq!(
            (status, kode(&isi)),
            (StatusCode::LOCKED, "AKUN_TERKUNCI"),
            "{isi}"
        );
        let tunggu: u64 = header["retry-after"].to_str().unwrap().parse().unwrap();
        assert!((890..=900).contains(&tunggu), "{tunggu}");
    }
    let tercatat: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM login_attempts WHERE user_id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tercatat, 5);

    // Simultaneous guesses count one by one.
    let (_, lain) = akun(&pool).await;
    let tebak = futures(20, |_| coba(&lain, "Salah#2026xx")).await;
    let diperiksa = tebak
        .iter()
        .filter(|(s, ..)| *s == StatusCode::UNAUTHORIZED)
        .count();
    assert_eq!(diperiksa, 5);

    let (uid, email) = akun(&pool).await;
    ubah(
        &pool,
        "UPDATE pengguna SET status = 'NONAKTIF' WHERE id = $1",
        uid,
    )
    .await;
    assert_eq!(kode(&coba(&email, SANDI).await.2), "KREDENSIAL_SALAH");
}

#[tokio::test]
async fn no_token_is_given_before_the_second_step_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let rahasia = b"12345678901234567890";
    let segel = Keyring::from_env("", false)
        .unwrap()
        .seal(&encode_secret_b64(rahasia))
        .unwrap();
    sqlx::query("UPDATE pengguna SET mfa_aktif = TRUE, mfa_secret = $2 WHERE id = $1")
        .bind(uid)
        .bind(segel)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO mfa_kode_cadangan (user_id, kode_hash) VALUES ($1, $2)")
        .bind(uid)
        .bind(sha256_hex(format!("{uid}:ABCDEFGH23").as_bytes()))
        .execute(&pool)
        .await
        .unwrap();
    let (_, isi) = post(
        &app,
        "/v1/auth/login",
        json!({ "email": email, "password": SANDI }),
    )
    .await;
    let data = isi["data"].as_object().unwrap();
    assert!(
        data["mfa_required"] == true
            && !data.contains_key("access_token")
            && !data.contains_key("refresh_token"),
        "{isi}"
    );
    let sesi: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sesi, 0);

    let validasi = async |tambahan: Value| {
        let mut isi = json!({ "mfa_token": data["mfa_token"] });
        isi.as_object_mut()
            .unwrap()
            .extend(tambahan.as_object().unwrap().clone());
        post(&app, "/v1/auth/mfa/validate", isi).await
    };
    let otp = hotp_code(rahasia, (chrono::Utc::now().timestamp() / 30) as u64);
    for salah in [json!({}), json!({ "code": otp, "backup_code": "ABCDE-FGH23" })] {
        assert_eq!(validasi(salah).await.0, StatusCode::BAD_REQUEST);
    }
    // Each field takes only its own kind of code.
    assert_eq!(
        kode(&validasi(json!({ "code": "ABCDE-FGH23" })).await.1),
        "MFA_KODE_SALAH"
    );
    let (status, isi) = validasi(json!({ "code": otp })).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert!(isi["data"]["refresh_token"].is_string());
    assert_eq!(
        validasi(json!({ "code": otp })).await.0,
        StatusCode::UNAUTHORIZED,
        "used"
    );
    assert_eq!(
        validasi(json!({ "backup_code": "abcde fgh23" })).await.0,
        StatusCode::OK
    );
    for _ in 0..5 {
        assert_eq!(
            validasi(json!({ "backup_code": "ABCDE-FGH23" })).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        validasi(json!({ "code": otp })).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    let (status, isi) = post(
        &app,
        "/v1/auth/mfa/validate",
        json!({ "mfa_token": "palsu", "code": otp }),
    )
    .await;
    assert_eq!(
        (status, kode(&isi)),
        (StatusCode::UNAUTHORIZED, "MFA_KEDALUWARSA")
    );
}

#[tokio::test]
async fn forced_steps_come_before_everything_else_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    for (kolom, tanda, galat) in [
        (
            "wajib_ganti_password",
            "wajib_ganti_password",
            "WAJIB_GANTI_PASSWORD",
        ),
        ("mfa_wajib", "wajib_setup_mfa", "WAJIB_SETUP_MFA"),
    ] {
        let (uid, email) = akun(&pool).await;
        ubah(
            &pool,
            &format!("UPDATE pengguna SET {kolom} = TRUE WHERE id = $1"),
            uid,
        )
        .await;
        let (_, isi) = post(
            &app,
            "/v1/auth/login",
            json!({ "email": email, "password": SANDI }),
        )
        .await;
        assert_eq!(isi["data"][tanda], true, "{isi}");
        let token = isi["data"]["access_token"].as_str().unwrap();
        let (status, isi) = kirim(&app, Method::GET, "/v1/harga/saya", Some(token), Vec::new()).await;
        assert_eq!((status, kode(&isi)), (StatusCode::FORBIDDEN, galat));
    }
}

#[tokio::test]
async fn simultaneous_refreshes_keep_the_user_signed_in_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (_, token) = masuk(&app, &email).await;
    let semua = futures(20, |_| refresh(&app, &token)).await;
    let baru = semua[0].1["data"]["refresh_token"].as_str().unwrap().to_owned();
    for (status, isi) in &semua {
        assert_eq!(*status, StatusCode::OK, "{isi}");
        assert_eq!(isi["data"]["refresh_token"], baru.as_str());
    }
    assert_eq!(refresh(&app, &baru).await.0, StatusCode::OK);

    ubah(
        &pool,
        "UPDATE pengguna SET status = 'NONAKTIF' WHERE id = $1",
        uid,
    )
    .await;
    let token = refresh(&app, &baru).await;
    assert_eq!(token.0, StatusCode::UNAUTHORIZED, "an account that was closed");
}

#[tokio::test]
async fn links_work_once_and_a_reset_ends_every_session_pg() {
    let Some(pool) = pool().await else { return };
    let (app, web) = (mobile(&pool, None), web(&pool));
    let (uid, email) = akun(&pool).await;
    let (_, di_hp) = masuk(&app, &email).await;
    let (_, di_web) = masuk(&web, &email).await;
    for alamat in [email.as_str(), "tak-ada@gardainflasi.local"] {
        let (status, isi) = post(&app, "/v1/auth/forgot-password", json!({ "email": alamat })).await;
        assert_eq!((status, isi), (StatusCode::ACCEPTED, Value::Null));
    }
    let token = format!("reset-{uid}");
    sqlx::query(
        "INSERT INTO password_reset_tokens (user_id, token_hash, expires_at)
         VALUES ($1, $2, NOW() + INTERVAL '1 hour'), ($1, $3, NOW() - INTERVAL '1 second')",
    )
    .bind(uid)
    .bind(sha256_hex(token.as_bytes()))
    .bind(sha256_hex(format!("lama-{token}").as_bytes()))
    .execute(&pool)
    .await
    .unwrap();
    let reset = async |token: &str, sandi: &str| {
        let isi = json!({ "token": token, "password": sandi });
        let (status, isi) = post(&app, "/v1/auth/reset-password", isi).await;
        (status.as_u16(), kode(&isi).to_owned())
    };
    let galat = |kode: &str| (422, kode.to_owned());
    assert_eq!(reset(&token, "lemah").await, galat("PASSWORD_LEMAH"));
    assert_eq!(
        reset(&format!("lama-{token}"), "Baru#Sandi2026").await,
        galat("TAUTAN_TIDAK_BERLAKU")
    );
    assert_eq!(reset(&token, "Baru#Sandi2026").await.0, 204);
    assert_eq!(
        reset(&token, "Lain#Sandi2026").await,
        galat("TAUTAN_TIDAK_BERLAKU")
    );
    assert_eq!(refresh(&app, &di_hp).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&web, &di_web).await.0, StatusCode::UNAUTHORIZED);

    // An invitation signs in at once.
    let (uid, email) = akun(&pool).await;
    ubah(
        &pool,
        "UPDATE pengguna SET status = 'NONAKTIF', password_hash = NULL WHERE id = $1",
        uid,
    )
    .await;
    let kode_undangan = format!("undangan-{uid}");
    sqlx::query(
        "INSERT INTO undangan_pengguna (user_id, token_hash, email, expires_at)
         VALUES ($1, $2, $3, NOW() + INTERVAL '1 hour')",
    )
    .bind(uid)
    .bind(sha256_hex(kode_undangan.as_bytes()))
    .bind(&email)
    .execute(&pool)
    .await
    .unwrap();
    let isi = json!({ "kode_undangan": kode_undangan, "password": SANDI, "device": "Pixel 8" });
    let (status, jawab) = post(&app, "/v1/auth/aktivasi", isi.clone()).await;
    assert_eq!(status, StatusCode::OK, "{jawab}");
    let token = jawab["data"]["refresh_token"].as_str().unwrap();
    assert_eq!(refresh(&app, token).await.0, StatusCode::OK);
    let (status, jawab) = post(&app, "/v1/auth/aktivasi", isi).await;
    assert_eq!(
        (status, kode(&jawab)),
        (StatusCode::UNPROCESSABLE_ENTITY, "TAUTAN_TIDAK_BERLAKU")
    );
}

/// Name, id, version and push tokens of the newest session of the account.
async fn perangkat(pool: &PgPool, uid: Uuid) -> (Option<String>, Option<String>, Option<String>, i64) {
    sqlx::query_as(
        "SELECT perangkat_nama, perangkat_id::text, versi_app,
                (SELECT COUNT(*) FROM perangkat_push p WHERE p.sesi_id = t.family_id)
           FROM refresh_tokens t WHERE user_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(uid)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn leaving_always_works_and_takes_the_push_token_along_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (_, jwt) = deps(&pool, Klien::Mobile, None);
    let (uid, email) = akun(&pool).await;
    let isi = json!({ "email": email, "password": SANDI, "device": "Galaxy A54" });
    let (_, isi) = post(&app, "/v1/auth/login", isi).await;
    let teks = |k: &str| isi["data"][k].as_str().unwrap().to_owned();
    let (akses, token) = (teks("access_token"), teks("refresh_token"));
    let daftar_push = "INSERT INTO perangkat_push (pengguna_id, sesi_id, perangkat_id, platform, token)
        SELECT user_id, family_id, perangkat_id, 'android', 'fcm-' || user_id FROM refresh_tokens
         WHERE user_id = $1 ORDER BY id DESC LIMIT 1";
    ubah(&pool, daftar_push, uid).await;

    // The device and the push token stay with the session when its token is exchanged.
    let (_, isi) = refresh(&app, &token).await;
    let token = isi["data"]["refresh_token"].as_str().unwrap().to_owned();
    let teks = |v: &str| Some(v.to_owned());
    assert_eq!(
        perangkat(&pool, uid).await,
        (teks("Galaxy A54"), teks(PERANGKAT), teks("1.0.0"), 1)
    );

    let klaim = jwt.verify(&akses).unwrap();
    let basi = jwt
        .sign_access(&kernel::TokenClaims {
            exp: chrono::Utc::now().timestamp() - 3600,
            ..klaim
        })
        .unwrap();
    let keluar = async |akses: Option<&str>, isi: Value| {
        let badan = isi.to_string().into_bytes();
        kirim(&app, Method::POST, "/v1/auth/logout", akses, badan).await.0
    };
    for tak_dikenal in [json!({}), json!({ "refresh_token": "entah" })] {
        assert_eq!(
            keluar(Some("bukan.token"), tak_dikenal).await,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(perangkat(&pool, uid).await.3, 1);
    assert_eq!(
        keluar(Some(&basi), json!({ "refresh_token": token })).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(perangkat(&pool, uid).await.3, 0);
    assert_eq!(refresh(&app, &token).await.0, StatusCode::UNAUTHORIZED);
    let sesi = kirim(&app, Method::GET, "/v1/auth/me", Some(&akses), Vec::new()).await;
    assert_eq!(sesi.0, StatusCode::UNAUTHORIZED);

    // Every device at once; the token of the caller is refused afterwards.
    let ((akses, a), (_, b)) = (masuk(&app, &email).await, masuk(&app, &email).await);
    let semua = kirim(
        &app,
        Method::POST,
        "/v1/auth/logout-all",
        Some(&akses),
        Vec::new(),
    )
    .await;
    assert_eq!(semua, (StatusCode::NO_CONTENT, Value::Null));
    for token in [a, b] {
        assert_eq!(refresh(&app, &token).await.0, StatusCode::UNAUTHORIZED);
    }
}
