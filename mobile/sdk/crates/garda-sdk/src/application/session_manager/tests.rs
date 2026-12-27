use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex as StdMutex, MutexGuard};

use serde_json::{Value, json};

use super::*;
use crate::application::ports::ApiResponse;
use crate::application::testing::{
    FakePreferences, FakeRandomSource, FakeStorageFactory, FakeTokenVault, TestEnvironment, error, response,
};
use crate::application::usecases::change_password::ChangePassword;
use crate::application::usecases::confirm_two_factor::ConfirmTwoFactor;
use crate::application::usecases::sign_in::SignIn;
use crate::application::usecases::sign_out::SignOut;
use crate::application::usecases::sign_out_everywhere::SignOutEverywhere;
use crate::application::usecases::verify_two_factor::VerifyTwoFactor;

const ACCOUNT: Uuid = Uuid::from_u128(7);

/// Behaves like the server: one valid pair of tokens, and the old refresh token repeats its replacement until that is used.
#[derive(Default)]
struct Server {
    generation: AtomicU32,
    is_replacement_used: StdMutex<bool>,
    is_online: StdMutex<bool>,
    lost_answers: AtomicUsize,
    is_revoked: StdMutex<bool>,
    needs_code: StdMutex<bool>,
    must_change_password: StdMutex<bool>,
    revoked: StdMutex<Vec<String>>,
}

fn lock<T>(value: &StdMutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap()
}

impl Server {
    fn session(&self) -> Value {
        let generation = self.generation.load(Ordering::SeqCst);
        json!({"data": {
            "access_token": format!("access-{generation}"), "refresh_token": format!("refresh-{generation}"),
            "expires_in": 900, "mfa_required": false, "mfa_token": null,
            "wajib_ganti_password": *lock(&self.must_change_password), "wajib_setup_mfa": false,
        }})
    }

    fn handle(&self, request: &ApiRequest) -> Result<ApiResponse, ErrorKind> {
        if !*lock(&self.is_online) {
            return Err(ErrorKind::Network);
        }
        let body: Value = request
            .json
            .as_ref()
            .map_or(Value::Null, |json| serde_json::from_slice(json).unwrap());
        let generation = self.generation.load(Ordering::SeqCst);
        let token = request.access_token.as_ref().map(Secret::expose);
        let is_known = token == Some(format!("access-{generation}").as_str()) && !*lock(&self.is_revoked);
        Ok(match request.path.as_str() {
            "/v1/auth/login" if body["password"] != "right" => error(401, "KREDENSIAL_SALAH"),
            "/v1/auth/login" if *lock(&self.needs_code) => response(
                200,
                &json!({"data": {"mfa_required": true, "mfa_token": "m-1", "expires_in": 300,
                                 "wajib_ganti_password": false, "wajib_setup_mfa": false}}),
            ),
            "/v1/auth/login" => response(200, &self.session()),
            "/v1/auth/mfa/validate" if body["mfa_token"] != "m-1" => error(401, "MFA_KEDALUWARSA"),
            // A used code is answered like a wrong one.
            "/v1/auth/mfa/validate" if body["code"] != "123456" => error(401, "MFA_KODE_SALAH"),
            "/v1/auth/mfa/validate" => response(200, &self.session()),
            "/v1/auth/refresh" => {
                let sent = body["refresh_token"].as_str().unwrap().to_owned();
                let is_repeat = generation > 0
                    && sent == format!("refresh-{}", generation - 1)
                    && !*lock(&self.is_replacement_used);
                if *lock(&self.is_revoked) || (sent != format!("refresh-{generation}") && !is_repeat) {
                    *lock(&self.is_revoked) = true;
                    return Ok(error(401, "TOKEN_TIDAK_VALID"));
                }
                if !is_repeat {
                    self.generation.fetch_add(1, Ordering::SeqCst);
                    *lock(&self.is_replacement_used) = false;
                }
                if self.lost_answers.load(Ordering::SeqCst) > 0 {
                    self.lost_answers.fetch_sub(1, Ordering::SeqCst);
                    return Err(ErrorKind::Network);
                }
                response(200, &self.session())
            }
            "/v1/auth/logout" => {
                lock(&self.revoked).push(body["refresh_token"].as_str().unwrap().into());
                response(200, &json!({"data": null}))
            }
            _ if !is_known => error(401, "TOKEN_TIDAK_VALID"),
            path => {
                *lock(&self.is_replacement_used) = true;
                if *lock(&self.must_change_password)
                    && !["/v1/auth/me", "/v1/auth/change-password"].contains(&path)
                {
                    return Ok(error(403, "WAJIB_GANTI_PASSWORD"));
                }
                match path {
                    "/v1/auth/me" => response(
                        200,
                        &json!({"data": {
                            "id": ACCOUNT, "nama": "Aulia Rahman", "email": "aulia@example.go.id", "izin": [],
                            "peran": {"kode": "OPS", "label": "Petugas"}, "mfa_aktif": false, "mfa_wajib": false,
                            "wajib_ganti_password": false, "wajib_setup_mfa": false,
                        }}),
                    ),
                    "/v1/auth/change-password" | "/v1/auth/mfa/verify" => {
                        self.generation.fetch_add(5, Ordering::SeqCst);
                        *lock(&self.must_change_password) = false;
                        let session = self.session();
                        if path == "/v1/auth/change-password" {
                            response(200, &session)
                        } else {
                            let data = json!({"sesi": session["data"], "backup_codes": ["7K2M-9QXT"]});
                            response(200, &json!({ "data": data }))
                        }
                    }
                    _ => response(200, &json!({"data": "ok"})),
                }
            }
        })
    }
}

struct Fixture {
    server: Arc<Server>,
    env: TestEnvironment,
    vault: FakeTokenVault,
    sessions: Arc<SessionManager>,
}

fn fixture() -> Fixture {
    let server = Arc::new(Server::default());
    *lock(&server.is_online) = true;
    let env = TestEnvironment::with_server({
        let server = server.clone();
        move |request| server.handle(request)
    });
    let storage = OpenStorage::new(
        Arc::new(FakeStorageFactory::default()),
        Arc::new(FakeRandomSource),
    );
    let sessions = SessionManager::new(
        env.client.clone(),
        env.clock.clone(),
        Arc::new(FakePreferences::default()),
        env.events.clone(),
        Arc::new(storage),
    );
    Fixture {
        server,
        env,
        vault: FakeTokenVault::default(),
        sessions: Arc::new(sessions),
    }
}

impl Fixture {
    async fn sign_in(&self, password: &str) -> Result<SignInResult, SdkError> {
        let use_case = SignIn {
            sessions: self.sessions.clone(),
            device_name: None,
        };
        use_case
            .execute(&self.vault, " aulia@example.go.id ", &Secret::new(password))
            .await
    }
    async fn verify(&self, code: &str) -> Result<SignInResult, SdkError> {
        let use_case = VerifyTwoFactor {
            sessions: self.sessions.clone(),
            device_name: None,
        };
        use_case.execute(&self.vault, &Secret::new(code), false).await
    }
    async fn get(&self) -> Result<ApiPayload, SdkError> {
        let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/tugas");
        self.sessions.request(&self.vault, ACCOUNT, request).await
    }
    fn stored_token(&self) -> Option<String> {
        self.vault.get(&refresh_token_key(ACCOUNT))
    }
    fn expire_access_token(&self) {
        self.env.clock.advance(Duration::seconds(900));
    }
}

#[tokio::test]
async fn signing_in_stores_the_session_and_works_without_a_second_login() {
    let f = fixture();
    let error = f.sign_in("wrong").await.unwrap_err();
    assert_eq!(error.message, "Email atau kata sandi salah.");
    assert_eq!(f.sessions.restore(&f.vault).await, None);
    let SignInResult::SignedIn(session) = f.sign_in("right").await.unwrap() else {
        panic!("not signed in");
    };
    assert_eq!(session.account_name.as_deref(), Some("Aulia Rahman"));
    assert_eq!(f.sessions.restore(&f.vault).await.unwrap().account_id, ACCOUNT);
    assert_eq!(
        f.sessions.last_email(&f.vault).await.as_deref(),
        Some("aulia@example.go.id")
    );
    f.get().await.unwrap();
    assert_eq!(f.env.transport.count_of("/v1/auth/refresh"), 0);
    f.vault.break_down();
    assert_eq!(
        f.sessions.restore(&f.vault).await,
        None,
        "sign in again, no crash"
    );
    let f = fixture();
    f.sign_in("right").await.unwrap();
    let (_, storage) = f.sessions.storage(&f.vault).await.unwrap();
    assert!(storage.read_cache(PROFILE).unwrap().is_some());
}

/// M1.
#[tokio::test]
async fn twenty_requests_with_an_expired_token_refresh_once() {
    for is_clock_right in [true, false] {
        let f = Arc::new(fixture());
        f.sign_in("right").await.unwrap();
        if is_clock_right {
            f.expire_access_token();
        } else {
            // Only the server knows that the token is over.
            f.server.generation.fetch_add(1, Ordering::SeqCst);
            *lock(&f.server.is_replacement_used) = false;
        }
        let requests: Vec<_> = (0..20)
            .map(|_| {
                let f = f.clone();
                tokio::spawn(async move { f.get().await.is_ok() })
            })
            .collect();
        for request in requests {
            assert!(request.await.unwrap());
        }
        assert_eq!(f.env.transport.count_of("/v1/auth/refresh"), 1);
    }
}

/// M2: also when all attempts of the first call lose the answer.
#[tokio::test]
async fn a_lost_refresh_answer_keeps_the_session() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    f.expire_access_token();
    f.server.lost_answers.store(3, Ordering::SeqCst);
    assert_eq!(f.get().await.unwrap_err().action, RecoveryAction::Retry);
    assert_eq!(f.stored_token().as_deref(), Some("refresh-0"));
    f.get().await.unwrap();
    assert_eq!(f.stored_token().as_deref(), Some("refresh-1"));
    assert!(f.env.events.all().is_empty());
}

/// M3: a token that could not be stored is not used either, so the old one still works.
#[tokio::test]
async fn a_new_token_is_stored_before_it_is_used() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    f.expire_access_token();
    f.vault.reject_writes();
    let sent = f.env.transport.count_of("/v1/lapangan/tugas");
    assert_eq!(f.get().await.unwrap_err().kind, ErrorKind::Vault);
    assert_eq!(f.env.transport.count_of("/v1/lapangan/tugas"), sent);
    assert!(!*lock(&f.server.is_replacement_used));
}

/// M4.
#[tokio::test]
async fn a_refused_refresh_ends_the_session_but_not_the_data() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    *lock(&f.server.is_revoked) = true;
    let error = f.get().await.unwrap_err();
    assert_eq!(error.action, RecoveryAction::OpenScreen(AppScreen::SignIn));
    assert_eq!(f.env.events.all(), [SdkEvent::SessionEnded]);
    assert_eq!((f.stored_token(), f.sessions.active_account()), (None, None));
    *lock(&f.server.is_revoked) = false;
    f.sign_in("right").await.unwrap();
    // The database key is still the old one, so nothing was set aside.
    assert_eq!(f.env.events.all(), [SdkEvent::SessionEnded]);
}

#[tokio::test]
async fn a_wifi_login_page_does_not_end_the_session() {
    let env = TestEnvironment::with_server(|_| Ok(response(401, &json!("<html>"))));
    let preferences = Arc::new(FakePreferences::default());
    preferences
        .write(ACTIVE_ACCOUNT, Some(&ACCOUNT.to_string()))
        .unwrap();
    let vault = FakeTokenVault::default();
    let key = refresh_token_key(ACCOUNT);
    vault.write(&key, &Secret::new("refresh")).await.unwrap();
    let storage = OpenStorage::new(
        Arc::new(FakeStorageFactory::default()),
        Arc::new(FakeRandomSource),
    );
    let sessions = SessionManager::new(
        env.client.clone(),
        env.clock.clone(),
        preferences,
        env.events.clone(),
        Arc::new(storage),
    );
    let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/tugas");
    assert!(sessions.request(&vault, ACCOUNT, request).await.is_err());
    assert!(sessions.restore(&vault).await.is_some() && env.events.all().is_empty());
}

/// M5, M6.
#[tokio::test]
async fn two_factor_opens_nothing_before_the_right_code() {
    let f = fixture();
    *lock(&f.server.needs_code) = true;
    assert_eq!(f.sign_in("right").await.unwrap(), SignInResult::TwoFactorRequired);
    assert!(f.sessions.restore(&f.vault).await.is_none() && f.vault.write_count() == 0);
    let error = f.verify("000000").await.unwrap_err();
    assert_eq!(error.message, "Kode salah. Coba kode terbaru.");
    assert!(matches!(
        f.verify("123456").await.unwrap(),
        SignInResult::SignedIn(_)
    ));

    f.sign_in("right").await.unwrap();
    f.env.clock.advance(Duration::seconds(301));
    let error = f.verify("123456").await.unwrap_err();
    assert_eq!(error.message, "Waktu verifikasi habis. Masuk lagi.");
    assert_eq!(error.action, RecoveryAction::OpenScreen(AppScreen::SignIn));
}

/// M7.
#[tokio::test]
async fn a_forced_password_change_survives_a_restart_and_ends_with_new_tokens() {
    let f = fixture();
    *lock(&f.server.must_change_password) = true;
    assert!(matches!(
        f.sign_in("right").await.unwrap(),
        SignInResult::ActionRequired(_, RequiredAction::ChangePassword)
    ));
    let restored = f.sessions.restore(&f.vault).await.unwrap();
    assert_eq!(restored.required_action, Some(RequiredAction::ChangePassword));
    f.expire_access_token();
    let change = ChangePassword {
        sessions: f.sessions.clone(),
    };
    let session = change
        .execute(&f.vault, &Secret::new("right"), &Secret::new("new"))
        .await
        .unwrap();
    assert_eq!(session.required_action, None);
    assert_eq!(f.sessions.restore(&f.vault).await.unwrap().required_action, None);
    assert_eq!(f.stored_token().as_deref(), Some("refresh-6"));
    f.get().await.unwrap();
}

#[tokio::test]
async fn a_demand_during_work_is_published() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    *lock(&f.server.must_change_password) = true;
    assert!(f.get().await.is_err());
    assert_eq!(
        f.env.events.all(),
        [SdkEvent::ActionRequired(RequiredAction::ChangePassword)]
    );
}

#[tokio::test]
async fn confirming_two_factor_replaces_the_tokens() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    let confirm = ConfirmTwoFactor {
        sessions: f.sessions.clone(),
    };
    let (_, codes) = confirm.execute(&f.vault, &Secret::new("123456")).await.unwrap();
    assert_eq!(codes, [Secret::new("7K2M-9QXT")]);
    assert_eq!(f.stored_token().as_deref(), Some("refresh-5"));
}

#[tokio::test]
async fn signing_out_offline_is_told_to_the_server_later() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    *lock(&f.server.is_online) = false;
    let queue = Arc::new(crate::application::sync_queue::SyncQueue::new(Arc::new(
        crate::application::testing::FakeQueueObserver::default(),
    )));
    let everywhere = SignOutEverywhere {
        sessions: f.sessions.clone(),
        queue: queue.clone(),
    };
    assert!(everywhere.execute(&f.vault, false).await.is_err());
    assert!(f.stored_token().is_some(), "without a signal nothing changes");

    let sign_out = SignOut {
        sessions: f.sessions.clone(),
        queue,
    };
    sign_out.execute(&f.vault, false).await.unwrap();
    sign_out.revoke_pending(&f.vault).await;
    assert!(f.sessions.restore(&f.vault).await.is_none() && f.stored_token().is_none());
    assert!(f.get().await.is_err());
    assert!(f.vault.get(PENDING_REVOCATIONS).is_some());

    *lock(&f.server.is_online) = true;
    sign_out.revoke_pending(&f.vault).await;
    sign_out.revoke_pending(&f.vault).await;
    assert_eq!(*lock(&f.server.revoked), ["refresh-0"]);
    assert_eq!(f.vault.get(PENDING_REVOCATIONS), None);
}

#[tokio::test]
async fn signing_in_after_the_database_key_was_lost_starts_over() {
    let f = fixture();
    f.sign_in("right").await.unwrap();
    // The same storage files with a vault that was wiped.
    let factory = Arc::new(FakeStorageFactory::default());
    let old = OpenStorage::new(factory.clone(), Arc::new(FakeRandomSource));
    old.execute(&f.vault, ACCOUNT).await.unwrap();
    let wiped = FakeTokenVault::default();
    let new = OpenStorage::new(factory, Arc::new(FakeRandomSource));
    assert!(new.execute(&wiped, ACCOUNT).await.is_err());
    let (_, is_data_lost) = new.execute_or_start_over(&wiped, ACCOUNT).await.unwrap();
    assert!(is_data_lost);
}

#[tokio::test]
async fn nothing_secret_is_printed() {
    let f = fixture();
    let result = f.sign_in("right").await.unwrap();
    let printed = format!("{result:?} {:?} {:?}", f.sessions, f.get().await);
    for secret in ["access-", "refresh-", "Aulia", "right"] {
        assert!(!printed.contains(secret), "{printed}");
    }
}
