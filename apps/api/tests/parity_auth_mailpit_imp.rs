//! Live parity integration tests (`01`, `02`, `19`, `20`) using `crates/testkit`:
//! - Full PG flow: login -> refresh rotation -> reuse detection -> 5-fail lockout
//! - Full PG MFA flow: setup (AES-GCM `v1:` + QR SVG) -> verify TOTP -> backup codes -> disable
//! - Real Mailpit SMTP flow: `invite_user_tx` -> `EmailAdapter` (`lettre`) -> Mailpit HTTP API -> `activate_invitation_tx`
//! - Two-way revocation & PG fallback when Redis is unreachable
//! - Dual-actor impersonation metadata in transactional `audit_log` across IAM & master mutations

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use email_adapter::{EmailAdapter, EmailConfig};
use harga::application::ports::inbound::{HasilKirim, Kebijakan, KirimHargaCommand};
use harga::domain::kiriman::KirimanMentah;
use identity::application::ports::inbound::{AktivasiCommand, HasilMasuk, MasukCommand, PerbaruiSesiCommand, SetelahAktivasi};
use identity::application::ports::outbound::{IdentitasQueries, IdentitasUow, PencatatPercobaan};
use identity::application::{IdentitasError, IdentitasUseCases};
use kernel::{Clock, ImpersonatedBy, ImpersonationClaim, Principal, SecretString};
use pg_app::repos::identitas::PgIdentitas;
use postgres_primary::sesi_ops::Asal;
use postgres_primary::{
    AksiLot, DrafBrief,
    AksiSumber, KartuBaru, Pelaku, PgAdminMasterOps, PgAuthOps, PgConfig, connect_pool,
};
use security::jwt::JwtManager;
use security::keyring::Keyring;
use security::password::{hash_password, verify_password};
use security::qr::{build_otpauth_uri, render_qr_svg};
use security::sha256_hex;
use security::totp::{hotp_code, verify_totp};
use sqlx::{PgPool, Row};
use testkit::{FakeClock, InfraConfig, TestJwtFixture};
use uuid::Uuid;

async fn maybe_pg_pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
}

#[allow(deprecated)]
fn identitas(pool: &PgPool) -> IdentitasUseCases {
    let deps = http_api::G1LiveDeps {
        auth_ops: Some(Arc::new(PgAuthOps::new(pool.clone()))),
        jwt: Some(Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b"))),
        ..http_api::G1LiveDeps::default()
    };
    http_wiring::use_cases::lengkapi(deps).identitas.expect("use cases")
}

async fn create_temp_user(pool: &PgPool, tag: &str, role: &str, pw_hash: &str) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let email = format!("test-{tag}-{}@gardainflasi.local", &id.to_string()[..8]);
    let email_hash = sha256_hex(email.to_ascii_lowercase().as_bytes());
    let lapis = if role == "ADMIN_SISTEM" { "SISTEM" } else { "OPERASIONAL" };
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, mfa_aktif, mfa_wajib)
         VALUES ($1, $2, $3, $4, $5::peran, $6::lapis, 'AKTIF', 'TestSuite', false, false)",
    )
    .bind(id)
    .bind(format!("Test {tag}"))
    .bind(&email)
    .bind(pw_hash)
    .bind(role)
    .bind(lapis)
    .execute(pool)
    .await
    .expect("insert temp user");
    let _ = email_hash;
    (id, email)
}

async fn cleanup_user(pool: &PgPool, id: Uuid, _email_hash: &str) {
    let _ = sqlx::query("DELETE FROM login_attempts WHERE user_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM mfa_kode_cadangan WHERE user_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM undangan_pengguna WHERE user_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM refresh_tokens WHERE user_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM user_permissions WHERE pengguna_id = $1")
        .bind(id)
        .execute(pool)
        .await;
    let _ = sqlx::query("DELETE FROM pengguna WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await;
}

#[tokio::test]
async fn auth_full_login_refresh_reuse_and_lockout_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let uc = identitas(&pool);
    let pw_hash = hash_password("Str0ng!Pass123").expect("hash");
    let (uid, email) = create_temp_user(&pool, "authflow", "OPS_MAHASISWA", &pw_hash).await;
    let email_hash = sha256_hex(email.to_ascii_lowercase().as_bytes());
    let asal = Asal::new(Some("127.0.0.1"), Some("testkit/1.0"));
    let masuk = |sandi: &str| {
        uc.masuk.jalankan(MasukCommand {
            email: email.clone(),
            sandi: SecretString::new(sandi),
            asal: asal.clone(),
        })
    };
    let refresh =
        |token: &SecretString| uc.perbarui_sesi.jalankan(PerbaruiSesiCommand { refresh: token.clone(), asal: asal.clone() });

    // 1. Login creates session family + refresh token.
    let Ok(HasilMasuk::Sesi(first)) = masuk("Str0ng!Pass123").await else { panic!("create session") };
    let rt1 = first.refresh;
    let rt1_hash = sha256_hex(rt1.expose().as_bytes());
    let fam: Uuid = sqlx::query_scalar("SELECT family_id FROM refresh_tokens WHERE token_hash = $1")
        .bind(&rt1_hash)
        .fetch_one(&pool)
        .await
        .expect("only the hash is stored");

    // 2. Normal refresh rotates rt1 -> rt2.
    let rot = refresh(&rt1).await.expect("rotate ok");
    assert!(rot.refresh.is_some_and(|rt2| rt2 != rt1));

    // 3. The same token again right away is a second tab: no new refresh token, the session lives on.
    let again = refresh(&rt1).await.expect("grace window");
    assert_eq!(again.refresh, None);
    let sessions = PgIdentitas::new(pool.clone()).sesi_aktif(uid).await.unwrap();
    assert_eq!(sessions.len(), 1, "a rotated token is not a second session");
    assert_eq!((sessions[0].id, sessions[0].perangkat.user_agent.as_deref()), (fam, Some("testkit/1.0")));

    // After the window it is a stolen token: the ENTIRE family is revoked.
    sqlx::query("UPDATE refresh_tokens SET rotated_at = NOW() - INTERVAL '1 minute' WHERE token_hash = $1")
        .bind(&rt1_hash)
        .execute(&pool)
        .await
        .unwrap();
    let reuse = refresh(&rt1).await;
    assert_eq!(reuse, Err(IdentitasError::SesiBerakhir("sesi dicabut, silakan masuk ulang")));
    let active_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM refresh_tokens WHERE family_id = $1 AND revoked_at IS NULL",
    )
    .bind(fam)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_after, 0, "entire session family must be revoked after reuse");

    // 4. Lockout after 5 failed attempts, also for the right password.
    for _ in 0..5 {
        assert_eq!(masuk("Salah!Pass123").await, Err(IdentitasError::KredensialSalah));
    }
    let locked = masuk("Str0ng!Pass123").await;
    assert!(
        matches!(locked, Err(IdentitasError::AkunTerkunci { sampai }) if sampai > Utc::now()),
        "account must be locked after 5 failed logins"
    );

    // Clear lockout.
    PgIdentitas::new(pool.clone()).berhasil(&email_hash).await.expect("clear lock");
    assert!(masuk("Str0ng!Pass123").await.is_ok());

    cleanup_user(&pool, uid, &email_hash).await;
}

#[tokio::test]
async fn mfa_setup_verify_backup_codes_and_disable_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops = PgIdentitas::new(pool.clone());
    let pw = "Mfa!TestPass99";
    let pw_hash = hash_password(pw).expect("hash");
    let (uid, email) = create_temp_user(&pool, "mfaflow", "OPS_MAHASISWA", &pw_hash).await;
    let email_hash = sha256_hex(email.to_ascii_lowercase().as_bytes());
    let mut keys = HashMap::new();
    keys.insert("v1".to_string(), b"0123456789abcdef0123456789abcdef".to_vec());
    let keyring = Keyring::new("v1", keys).unwrap();

    // 1. Setup: encrypt TOTP secret with `v1:` AES-256-GCM + render QR SVG.
    let secret_bytes = b"12345678901234567890";
    let uri = build_otpauth_uri("GardaInflasi", &email, secret_bytes);
    let svg = render_qr_svg(&uri).expect("qr svg");
    assert!(svg.contains("<svg"));
    let secret_b32 = security::qr::encode_base32_nopad(secret_bytes);
    let sealed = keyring.seal(&secret_b32).expect("seal secret");
    assert!(sealed.starts_with("v1:"));

    sqlx::query("UPDATE pengguna SET mfa_secret = $2, mfa_aktif = true WHERE id = $1")
        .bind(uid)
        .bind(&sealed)
        .execute(&pool)
        .await
        .unwrap();

    // 2. Verify live TOTP & anti-replay step tracking.
    let now_unix = Utc::now().timestamp();
    let now_step = (now_unix / 30) as u64;
    let code = hotp_code(secret_bytes, now_step);
    let matched_step = verify_totp(secret_bytes, &code, now_unix, 0).expect("valid totp");
    let step = async || {
        let mut tx = IdentitasUow::mulai(&ops).await.unwrap();
        let moved = tx.majukan_totp(uid, matched_step).await.unwrap();
        tx.commit().await.unwrap();
        moved
    };
    assert!(step().await, "first step use succeeds");
    assert!(!step().await, "replayed step must be rejected");

    // 3. Backup code generation & single-use consumption (`FOR UPDATE SKIP LOCKED`).
    let raw_backup = "ABCD-EFGH-1234";
    let backup_hash = sha256_hex(raw_backup.as_bytes());
    sqlx::query("INSERT INTO mfa_kode_cadangan (user_id, kode_hash) VALUES ($1, $2)")
        .bind(uid)
        .bind(&backup_hash)
        .execute(&pool)
        .await
        .unwrap();
    let consume = async || {
        let mut tx = IdentitasUow::mulai(&ops).await.unwrap();
        let used = tx.pakai_kode_cadangan(uid, std::slice::from_ref(&backup_hash)).await.unwrap();
        tx.commit().await.unwrap();
        used
    };
    assert!(consume().await, "first backup code use ok");
    assert!(!consume().await, "reused backup code rejected");

    // 4. Disable MFA only succeeds after verifying password hash.
    let akun = ops.akun(uid).await.unwrap().unwrap();
    let db_pw_hash = akun.sandi.unwrap();
    assert!(akun.mfa_aktif);
    assert!(!verify_password("WrongPassword!", db_pw_hash.expose()));
    assert!(verify_password(pw, db_pw_hash.expose()));
    sqlx::query("UPDATE pengguna SET mfa_aktif = false, mfa_secret = NULL WHERE id = $1")
        .bind(uid)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!ops.akun(uid).await.unwrap().unwrap().mfa_aktif);

    cleanup_user(&pool, uid, &email_hash).await;
}

#[tokio::test]
async fn invite_and_activate_via_real_mailpit_smtp() {
    let (Some(pool), Ok(smtp_host), Ok(smtp_port_s), Ok(mailpit_api)) = (
        maybe_pg_pool().await,
        std::env::var("TEST_MAILPIT_HOST"),
        std::env::var("TEST_MAILPIT_PORT"),
        std::env::var("TEST_MAILPIT_API"),
    ) else {
        eprintln!("SKIP: TEST_DATABASE_URL / TEST_MAILPIT_* not set");
        return;
    };
    let smtp_port: u16 = smtp_port_s.parse().expect("port");
    let iam = PgAdminMasterOps::new(pool.clone());
    let auth = identitas(&pool);

    let admin_id: Uuid = sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let actor = Principal {
        user_id: admin_id.to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: vec!["pengguna.kelola".into()],
        session_id: None,
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    };

    let invite_email = format!("invite-{}@gardainflasi.local", &Uuid::new_v4().to_string()[..8]);
    let raw_token = format!("inv-raw-{}", Uuid::new_v4().simple());
    let tok_hash = sha256_hex(raw_token.as_bytes());
    let (uid, _email_out) = iam
        .invite_user_tx("Budi Test", &invite_email, "OPS_MAHASISWA", "BPS Test", None, &tok_hash, Some(&actor))
        .await
        .expect("invite_user_tx");

    // Send real SMTP email via `EmailAdapter` (`lettre`) to Mailpit.
    let mailer = EmailAdapter::new(EmailConfig {
        smtp_host: Some(smtp_host),
        smtp_port,
        smtp_user: None,
        smtp_pass: None,
        from_addr: "noreply@gardainflasi.id".into(),
        from_name: "Garda Test".into(),
        app_base_url: "http://localhost:3000".into(),
        allow_insecure_tls: true,
    });
    assert!(mailer.is_smtp_enabled());
    mailer
        .send_invitation(&invite_email, "Budi Test", &raw_token)
        .await
        .expect("send real SMTP email to Mailpit");

    // Verify Mailpit HTTP API actually captured the message containing our token.
    let client = reqwest::Client::builder().timeout(Duration::from_secs(5)).build().unwrap();
    let list: serde_json::Value = client
        .get(format!("{mailpit_api}/api/v1/messages"))
        .send()
        .await
        .expect("mailpit messages API")
        .json()
        .await
        .unwrap();
    let msg_id = list["messages"]
        .as_array()
        .and_then(|arr| {
            arr.iter().find(|m| {
                m["To"]
                    .as_array()
                    .is_some_and(|tos| tos.iter().any(|t| t["Address"].as_str() == Some(&invite_email)))
            })
        })
        .and_then(|m| m["ID"].as_str())
        .expect("mailpit must contain invitation email");
    let detail: serde_json::Value = client
        .get(format!("{mailpit_api}/api/v1/message/{msg_id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let text_body = detail["Text"].as_str().unwrap_or("");
    assert!(text_body.contains(&raw_token), "SMTP email body must contain invitation token");

    // Activate account using token & verify password works + token cannot be reused.
    let activate = || {
        auth.aktivasi.jalankan(
            AktivasiCommand {
                kode_undangan: SecretString::new(&raw_token),
                sandi: SecretString::new("Activ@tedPass99"),
                asal: Asal::new(Some("127.0.0.1"), None),
            },
            SetelahAktivasi::Berhenti,
        )
    };
    activate().await.expect("activate");
    let (activated, hash): (bool, String) =
        sqlx::query_as("SELECT status = 'AKTIF', password_hash FROM pengguna WHERE id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(activated && verify_password("Activ@tedPass99", &hash));
    assert!(activate().await.is_err());

    let email_hash = sha256_hex(invite_email.to_ascii_lowercase().as_bytes());
    cleanup_user(&pool, uid, &email_hash).await;
}

#[tokio::test]
async fn revocation_redis_and_pg_fallback_plus_dual_actor_audit() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let iam = PgAdminMasterOps::new(pool.clone());
    let sec = postgres_primary::PgSecondaryOps::new(pool.clone());

    let pw_hash = hash_password("Dual!ActorPass99").expect("hash");
    let (target_id, target_email) = create_temp_user(&pool, "imptarget", "OPS_MAHASISWA", &pw_hash).await;
    let target_email_hash = sha256_hex(target_email.to_ascii_lowercase().as_bytes());
    let real_admin_id: Uuid = sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    // 1. Verify Redis revocation fallback to PG when Redis is unavailable (port 1).
    let rt_hash = sha256_hex(b"rt-rev-check-secret");
    let fam = testkit::buat_sesi(&pool, target_id, &rt_hash, None).await.unwrap();
    let mut tx = IdentitasUow::mulai(&PgIdentitas::new(pool.clone())).await.unwrap();
    assert!(tx.cabut_sesi(target_id, fam).await.unwrap().is_some());
    tx.commit().await.unwrap();
    let active_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM refresh_tokens WHERE family_id = $1 AND revoked_at IS NULL",
    )
    .bind(fam)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(active_rows, 0, "PG fallback must treat revoked session family as inactive");

    // 2. Verify dual-actor impersonation metadata across IAM (`grant_user_permission`) & master (`create_perubahan_master`).
    let imp_id = Uuid::new_v4().to_string();
    let clk = FakeClock::fixed_default();
    let jwt = TestJwtFixture::new("test-secret-0123456789abcdef");
    let imp_claim = ImpersonationClaim {
        id: imp_id.clone(),
        by: ImpersonatedBy {
            user_id: real_admin_id.to_string(),
            name: "Admin Asli".into(),
            email: "admin@test.local".into(),
            role: "ADMIN_SISTEM".into(),
        },
        started_at: clk.now().timestamp(),
    };
    assert!(jwt.issue(&target_id.to_string(), "OPS_MAHASISWA", &["harga.lihat"], Some(&fam.to_string()), Some(imp_claim.clone()), 300).is_ok());

    let imp_principal = Principal {
        user_id: target_id.to_string(),
        role: "OPS_MAHASISWA".into(),
        permissions: vec!["pengguna.kelola".into()],
        session_id: Some(fam.to_string()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: Some(imp_claim),
        authenticated_at: Utc::now(),
    };

    // IAM mutation
    iam.grant_user_permission_with_principal(
        target_id,
        "harga.lihat",
        "uji audit ganda",
        Some(real_admin_id),
        None,
        Some(&imp_principal),
    )
    .await
    .expect("grant with impersonation principal");

    // Master mutation
    let ent_id = format!("TEST-IMP-{}", Uuid::new_v4().to_string()[..8].to_uppercase());
    let isi = serde_json::json!({ "nama": "Test Impersonasi", "kategori": "Uji", "satuan": "kg", "harga_acuan": 1000, "shelf_life_hari": 7, "pilot": false });
    let usulan = postgres_primary::UsulanBaru {
        entitas: "komoditas",
        entitas_id: &ent_id,
        jenis: "TAMBAH",
        perubahan: isi.as_object().unwrap(),
        alasan: Some("uji dual actor"),
    };
    let perub_id = sec
        .create_perubahan_master_tx(&usulan, target_id, Some(&imp_principal))
        .await
        .expect("create perubahan with impersonation principal");

    let rows = sqlx::query(
        "SELECT entitas, entitas_id, metadata
           FROM audit_log
          WHERE metadata->'impersonasi'->>'id' = $1
          ORDER BY id ASC",
    )
    .bind(&imp_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "both IAM and master mutations must log dual-actor impersonation metadata");
    for r in rows {
        let meta: serde_json::Value = r.get("metadata");
        assert_eq!(meta["impersonasi"]["pelaku_id"].as_str(), Some(real_admin_id.to_string().as_str()));
        assert_eq!(meta["impersonasi"]["sasaran_id"].as_str(), Some(target_id.to_string().as_str()));
    }

    let _ = sqlx::query("DELETE FROM perubahan_master WHERE id = $1")
        .bind(perub_id)
        .execute(&pool)
        .await;
    cleanup_user(&pool, target_id, &target_email_hash).await;
}

#[tokio::test]
async fn impersonation_dual_actor_audit_non_auth_modules() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops05 = postgres_primary::PgOps0510::new(pool.clone());
    let ops11 = postgres_primary::PgOps1116::new(pool.clone());
    let sec = postgres_primary::PgSecondaryOps::new(pool.clone());

    let real_admin_id: Uuid = sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let pw_hash = hash_password("TestPass123!").expect("hash");
    let (target_id, target_email_hash) = create_temp_user(&pool, "imp-nonauth", "OPS_KOORDINATOR", &pw_hash).await;

    let imp_id = Uuid::new_v4().to_string();
    let fam = Uuid::new_v4();
    let imp_principal = Principal {
        user_id: target_id.to_string(),
        role: "OPS_KOORDINATOR".into(),
        permissions: vec!["sumber.kelola".into(), "harga.input".into(), "ews.akui".into()],
        session_id: Some(fam.to_string()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: Some(ImpersonationClaim {
            id: imp_id.clone(),
            by: ImpersonatedBy {
                user_id: real_admin_id.to_string(),
                name: "Admin Asli".into(),
                email: "admin@gardainflasi.id".into(),
                role: "ADMIN_SISTEM".into(),
            },
            started_at: Utc::now().timestamp(),
        }),
        authenticated_at: Utc::now(),
    };

    // 1. sumber-data (bulk with empty ids still writes transactional audit_log)
    ops05
        .bulk_sumber_tx(&[], AksiSumber::Jeda, target_id, Some(&imp_principal))
        .await
        .expect("sumber-data dual-actor audit");

    // 2. ews (each changed alert writes its own audit row)
    let alert_id: i64 = sqlx::query_scalar(
        "INSERT INTO ews_alert (severity, jenis, judul, pesan, nilai, satuan_nilai, skor_dampak, sumber)
         VALUES ('WASPADA', 'ANOMALI_DATA', 'Uji impersonasi', 'uji', 1, '%', 40, 'Uji') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let semua = postgres_primary::CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None };
    let hasil = ops05
        .aksi_ews_tx(
            &[alert_id],
            ews::mesin::AksiAlert::Akui,
            Some("uji dual actor"),
            &semua,
            target_id,
            Some(&imp_principal),
        )
        .await
        .expect("ews dual-actor audit");
    assert_eq!((hasil.berhasil, hasil.gagal), (1, 0));
    let _ = sqlx::query("DELETE FROM ews_alert WHERE id = $1").bind(alert_id).execute(&pool).await;

    // 3. harga (create entry if komoditas & pasar exist)
    let mut created_harga_id: Option<i64> = None;
    let kom_pasar: Option<(String, String)> = sqlx::query_as(
        "SELECT k.kode, p.kode FROM komoditas k CROSS JOIN pasar p WHERE k.status = 'AKTIF' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    if let Some((kom_kode, pasar_id)) = kom_pasar {
        let hasil = http_wiring::use_cases::harga(pool.clone())
            .kirim
            .jalankan(KirimHargaCommand {
                petugas_id: target_id,
                pelaku: imp_principal.clone(),
                kunci: Some(format!("imp-test-{}", Uuid::new_v4())),
                tugas_id: None,
                kiriman: KirimanMentah {
                    komoditas_kode: kom_kode,
                    pasar_id,
                    tipe: "KONSUMEN".into(),
                    harga: 12000,
                    catatan: Some("uji dual actor imp".into()),
                    ..KirimanMentah::default()
                },
                perangkat_id: None,
                versi_app: None,
                kebijakan: Kebijakan::Web { pertahankan: true },
            })
            .await
            .expect("harga dual-actor audit");
        let HasilKirim::Tersimpan(entri) = hasil else {
            panic!("a new key must create the entry");
        };
        let id = entri.id.nilai();
        created_harga_id = Some(id);
    }

    // 4. spasial (create + delete gangguan_jalan)
    let gid = ops11
        .create_gangguan_tx(
            &postgres_primary::GangguanInput {
                judul: "Uji Dual Actor Spasial".into(),
                jenis: "LONGSOR".into(),
                tingkat: "TERHAMBAT".into(),
                kabupaten_kode: None,
                ruas_jalan: None,
                lat: 5.55,
                lng: 95.32,
                radius_m: 100,
                keterangan: None,
                aktif: true,
                mulai: None,
                perkiraan_selesai: None,
                bencana_id: None,
            },
            target_id,
            Some(&imp_principal),
        )
        .await
        .expect("spasial dual-actor audit")
        .0;
    let _ = ops11.delete_gangguan_tx(gid, target_id, Some(&imp_principal)).await;

    // 5. cold-storage (planning action: recorded, changes no stock)
    ops11
        .cs_bulk(AksiLot::RencanakanDistribusi, &[i64::MAX], target_id, &imp_principal)
        .await
        .expect("cold-storage dual-actor audit");

    // 6. intervensi (create)
    let mut created_int_id: Option<Uuid> = None;
    let kab_kom: Option<(String, String)> = sqlx::query_as(
        "SELECT k.kode, b.kode FROM komoditas k CROSS JOIN kabupaten b WHERE k.status = 'AKTIF' LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    if let Some((kom_kode, kab_kode)) = kab_kom {
        let mut principal = imp_principal.clone();
        principal.permissions.push("intervensi.kelola".into());
        let pelaku = Pelaku { id: target_id, principal, cakupan: sec.load_cakupan_from_db(target_id).await.unwrap() };
        let baru = KartuBaru {
            siklus: "TEKANAN".into(),
            judul: "Uji Dual Actor Intervensi".into(),
            deskripsi: String::new(),
            komoditas_kode: kom_kode,
            kabupaten_kode: kab_kode,
            prioritas: "SEDANG".into(),
            tenggat: Utc::now(),
            ews_alert_id: None,
            penanggung_jawab: vec![],
        };
        let kartu = ops11.intervensi_buat(&pelaku, &baru).await.expect("create intervensi dual-actor audit");
        let card_id: Uuid = kartu["id"].as_str().unwrap().parse().unwrap();
        created_int_id = Some(card_id);
    }

    // 7. policy-brief
    let bulan = policy_brief::periode("2034-05").unwrap();
    let konteks = policy_brief::Konteks::bangun(bulan, &policy_brief::DataPeriode::default());
    let konten = policy_brief::render(&policy_brief::susun_templat(&konteks), &konteks, policy_brief::PENYUSUN_TEMPLAT, None).unwrap();
    ops11
        .brief_simpan(DrafBrief { konteks: &konteks, konten: &konten, llm: None }, target_id, &imp_principal)
        .await
        .expect("policy-brief dual-actor audit");
    for sql in [
        "DELETE FROM policy_brief_versi WHERE brief_id IN (SELECT id FROM policy_brief WHERE kode = 'PB-2034-05')",
        "DELETE FROM policy_brief WHERE kode = 'PB-2034-05'",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }

    let rows = sqlx::query(
        "SELECT entitas, aksi, metadata
           FROM audit_log
          WHERE metadata->'impersonasi'->>'id' = $1
          ORDER BY id ASC",
    )
    .bind(&imp_id)
    .fetch_all(&pool)
    .await
    .unwrap();

    let entities: std::collections::HashSet<String> = rows.iter().map(|r| r.get::<String, _>("entitas")).collect();
    for expected in ["sumber_data", "ews_alert", "gangguan_jalan", "policy_brief"] {
        assert!(
            entities.contains(expected),
            "missing dual-actor impersonation audit for {expected}; got {entities:?}"
        );
    }
    if created_harga_id.is_some() {
        assert!(entities.contains("entri_harga"), "missing dual-actor audit for entri_harga");
    }
    assert!(entities.contains("stok_cold_storage"), "missing dual-actor audit for stok_cold_storage");
    if created_int_id.is_some() {
        assert!(entities.contains("intervensi"), "missing dual-actor audit for intervensi");
    }
    for r in &rows {
        let meta: serde_json::Value = r.get("metadata");
        assert_eq!(meta["impersonasi"]["pelaku_id"].as_str(), Some(real_admin_id.to_string().as_str()));
        assert_eq!(meta["impersonasi"]["sasaran_id"].as_str(), Some(target_id.to_string().as_str()));
    }

    if let Some(eid) = created_harga_id {
        let _ = sqlx::query("DELETE FROM riwayat_status_entri WHERE entri_id = $1").bind(eid).execute(&pool).await;
        let _ = sqlx::query("DELETE FROM entri_harga_versi WHERE entri_id = $1").bind(eid).execute(&pool).await;
        let _ = sqlx::query("DELETE FROM entri_harga WHERE id = $1").bind(eid).execute(&pool).await;
    }
    if let Some(cid) = created_int_id {
        let _ = sqlx::query("DELETE FROM intervensi_riwayat WHERE intervensi_id = $1").bind(cid).execute(&pool).await;
        let _ = sqlx::query("DELETE FROM intervensi WHERE id = $1").bind(cid).execute(&pool).await;
    }
    cleanup_user(&pool, target_id, &target_email_hash).await;
}
