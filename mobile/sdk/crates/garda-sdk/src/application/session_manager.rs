//! The session of this phone: one access token in memory, one refresh token in the vault, and one refresh at a time.

use std::sync::{Arc, PoisonError};

use async_lock::Mutex;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::application::api_client::{ApiClient, ApiPayload};
use crate::application::ports::{
    ApiRequest, CacheEntry, Clock, EventPublisher, HttpMethod, LocalStorage, Preferences, SdkEvent,
    TokenVault,
};
use crate::application::usecases::open_storage::OpenStorage;
use crate::contract::AppScreen;
use crate::contract::types::{KeluarReq, ProfilDto, RefreshReq, SesiDto, TokenDto};
use crate::domain::error::{ErrorKind, RecoveryAction, SdkError};
use crate::domain::secret::Secret;
use crate::domain::session::{RequiredAction, Session, SignInResult};

const ACTIVE_ACCOUNT: &str = "session.active_account";
const REQUIRED_ACTION: &str = "session.required_action";
const LAST_EMAIL: &str = "last_email";
const CLOCK_AHEAD: &str = "clock_ahead_seconds";
const PENDING_REVOCATIONS: &str = "pending_revocations";
/// Cache entry of the own profile.
pub(crate) const PROFILE: &str = "profile";
/// A token this close to its end is refreshed first, so it does not run out on the way.
const EXPIRY_MARGIN: Duration = Duration::seconds(30);

fn refresh_token_key(account_id: Uuid) -> String {
    format!("refresh_token.{account_id}")
}

struct AccessToken {
    account_id: Uuid,
    token: Secret,
    expires_at: DateTime<Utc>,
}

/// Password accepted, code still missing. Kept in memory only.
#[derive(Clone)]
struct PendingTwoFactor {
    token: Secret,
    expires_at: DateTime<Utc>,
    email: String,
}

pub struct SessionManager {
    client: Arc<ApiClient>,
    clock: Arc<dyn Clock>,
    preferences: Arc<dyn Preferences>,
    events: Arc<dyn EventPublisher>,
    storage: Arc<OpenStorage>,
    /// Held during a refresh and whenever the tokens change, so there is never more than one of either.
    access: Mutex<Option<AccessToken>>,
    /// Held while revoking, so two callers do not send the same token.
    revoking: Mutex<()>,
    pending: std::sync::Mutex<Option<PendingTwoFactor>>,
}

impl std::fmt::Debug for SessionManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionManager")
    }
}

fn session_ended(error: SdkError) -> SdkError {
    SdkError {
        action: RecoveryAction::OpenScreen(AppScreen::SignIn),
        ..error
    }
}

fn no_session() -> SdkError {
    session_ended(SdkError::server(401, "TOKEN_TIDAK_VALID"))
}

/// Only an answer of our server counts: a 401 of a Wi-Fi login page must not end the session.
fn is_refusal(error: &SdkError) -> bool {
    matches!(error.kind, ErrorKind::Server { status: 401, .. })
        && error.action == RecoveryAction::RefreshSession
}

impl SessionManager {
    pub fn new(
        client: Arc<ApiClient>,
        clock: Arc<dyn Clock>,
        preferences: Arc<dyn Preferences>,
        events: Arc<dyn EventPublisher>,
        storage: Arc<OpenStorage>,
    ) -> Self {
        Self {
            client,
            clock,
            preferences,
            events,
            storage,
            access: Mutex::new(None),
            revoking: Mutex::new(()),
            pending: std::sync::Mutex::new(None),
        }
    }

    pub(crate) fn client(&self) -> &ApiClient {
        &self.client
    }

    pub fn active_account(&self) -> Option<Uuid> {
        self.preferences.read(ACTIVE_ACCOUNT)?.parse().ok()
    }

    pub(crate) fn require_account(&self) -> Result<Uuid, SdkError> {
        self.active_account().ok_or_else(no_session)
    }

    /// Session stored on this phone, without asking the server. An unreadable vault is not an error: the officer signs in
    /// again and the queue stays.
    pub(crate) async fn restore(&self, vault: &dyn TokenVault) -> Option<Session> {
        let account_id = self.active_account()?;
        match vault.read(&refresh_token_key(account_id)).await {
            Ok(Some(_)) => Some(Session {
                account_id,
                account_name: None,
                required_action: self.required_action(),
            }),
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(error = ?error, "vault is unreadable");
                None
            }
        }
    }

    pub(crate) async fn last_email(&self, vault: &dyn TokenVault) -> Option<String> {
        let email = vault.read(LAST_EMAIL).await.ok()??;
        Some(email.expose().to_owned())
    }

    /// Storage of the account that is signed in.
    pub async fn storage(&self, vault: &dyn TokenVault) -> Result<(Uuid, Arc<dyn LocalStorage>), SdkError> {
        let account_id = self.require_account()?;
        Ok((account_id, self.storage.execute(vault, account_id).await?))
    }

    /// Sends `request` as `account_id`. A refused token is refreshed once; when that fails too, the session ends.
    pub async fn request(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
        request: ApiRequest,
    ) -> Result<ApiPayload, SdkError> {
        let token = self.access_token(vault, account_id, None).await?;
        let request = ApiRequest {
            access_token: Some(token.clone()),
            ..request
        };
        let error = match self.client.request(&request).await {
            Err(error) if error.action == RecoveryAction::RefreshSession => error,
            result => {
                return result
                    .inspect(|payload| self.compare_clocks(payload))
                    .inspect_err(|error| self.notice_required_action(error));
            }
        };
        tracing::debug!(error = ?error, "access token refused");
        let token = self.access_token(vault, account_id, Some(&token)).await?;
        let request = ApiRequest {
            access_token: Some(token.clone()),
            ..request
        };
        let result = self.client.request(&request).await;
        match result {
            Err(error) if is_refusal(&error) => {
                let mut access = self.access.lock().await;
                // Someone else may have replaced the token in the meantime.
                if access.as_ref().is_some_and(|current| current.token == token) {
                    self.end(vault, account_id, &mut access).await;
                }
                Err(session_ended(error))
            }
            result => result.inspect_err(|error| self.notice_required_action(error)),
        }
    }

    fn compare_clocks(&self, payload: &ApiPayload) {
        let Some(server_time) = payload.server_time else {
            return;
        };
        let seconds = (self.clock.now() - server_time).num_seconds();
        // `Date` has whole seconds and the answer took time to arrive.
        if (seconds - self.clock_ahead().num_seconds()).abs() > 5 {
            let _ = self.preferences.write(CLOCK_AHEAD, Some(&seconds.to_string()));
        }
    }

    /// How far the clock of the phone is ahead of the server; negative when it is behind.
    pub(crate) fn clock_ahead(&self) -> Duration {
        let seconds = self
            .preferences
            .read(CLOCK_AHEAD)
            .and_then(|text| text.parse().ok());
        Duration::try_seconds(seconds.unwrap_or(0)).unwrap_or_default()
    }

    /// Time of the server, also without a signal.
    pub(crate) fn server_now(&self) -> DateTime<Utc> {
        self.clock.now() - self.clock_ahead()
    }

    /// `refused` is the token the server just rejected.
    async fn access_token(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
        refused: Option<&Secret>,
    ) -> Result<Secret, SdkError> {
        let mut access = self.access.lock().await;
        self.valid_token(vault, account_id, refused, &mut access).await
    }

    async fn valid_token(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
        refused: Option<&Secret>,
        access: &mut Option<AccessToken>,
    ) -> Result<Secret, SdkError> {
        if self.active_account() != Some(account_id) {
            return Err(no_session());
        }
        if let Some(current) = &*access
            && current.account_id == account_id
            && current.expires_at - EXPIRY_MARGIN > self.clock.now()
            && Some(&current.token) != refused
        {
            return Ok(current.token.clone());
        }
        let key = refresh_token_key(account_id);
        let Some(refresh_token) = vault.read(&key).await? else {
            self.end(vault, account_id, access).await;
            return Err(no_session());
        };
        let mut body = RefreshReq {
            refresh_token: refresh_token.expose().to_owned(),
        };
        let request = ApiRequest {
            // The server gives the same replacement until it is used, so a lost answer is simply asked again.
            is_repeatable: true,
            ..ApiRequest::new(HttpMethod::Post, "/v1/auth/refresh").with_json(&body)?
        };
        body.refresh_token.zeroize();
        let payload = match self.client.request(&request).await {
            Err(error) if is_refusal(&error) => {
                self.end(vault, account_id, access).await;
                return Err(session_ended(error));
            }
            result => result?,
        };
        let tokens: TokenDto = payload.decode()?;
        // Stored before it is used: the server ends the session when an old token returns after its replacement was used.
        // Without a replacement in the answer the stored one stays valid.
        if let Some(replacement) = tokens.refresh_token {
            vault.write(&key, &Secret::new(replacement)).await?;
        }
        self.store_required_action(RequiredAction::from_flags(
            tokens.wajib_ganti_password,
            tokens.wajib_setup_mfa,
        ))?;
        let token = Secret::new(tokens.access_token);
        *access = Some(self.with_expiry(account_id, token.clone(), tokens.expires_in));
        Ok(token)
    }

    fn with_expiry(&self, account_id: Uuid, token: Secret, expires_in: i64) -> AccessToken {
        AccessToken {
            account_id,
            token,
            expires_at: self.expiry(expires_in),
        }
    }

    fn expiry(&self, seconds: i64) -> DateTime<Utc> {
        self.clock.now() + Duration::seconds(seconds.clamp(0, 86_400))
    }

    /// Forgets the tokens. The queue, cache and photos of the account stay.
    async fn end(&self, vault: &dyn TokenVault, account_id: Uuid, access: &mut Option<AccessToken>) {
        self.forget(vault, account_id, access).await;
        self.events.publish(SdkEvent::SessionEnded);
    }

    async fn forget(&self, vault: &dyn TokenVault, account_id: Uuid, access: &mut Option<AccessToken>) {
        *access = None;
        // Without the active account the session is over, even when the vault refuses to delete.
        for key in [ACTIVE_ACCOUNT, REQUIRED_ACTION] {
            if let Err(error) = self.preferences.write(key, None) {
                tracing::warn!(error = ?error, "session was not forgotten");
            }
        }
        if let Err(error) = vault.delete(&refresh_token_key(account_id)).await {
            tracing::warn!(error = ?error, "refresh token was not deleted");
        }
    }

    /// Turns the answer of a sign-in into a session, or remembers that a code is needed.
    pub(crate) async fn open(
        &self,
        vault: &dyn TokenVault,
        answer: SesiDto,
        email: Option<&str>,
    ) -> Result<SignInResult, SdkError> {
        let malformed = || SdkError::local(ErrorKind::MalformedResponse { status: 200 });
        if answer.mfa_required {
            let pending = PendingTwoFactor {
                token: Secret::new(answer.mfa_token.ok_or_else(malformed)?),
                expires_at: self.expiry(answer.expires_in),
                email: email.unwrap_or_default().to_owned(),
            };
            self.set_pending(Some(pending));
            return Ok(SignInResult::TwoFactorRequired);
        }
        let token = Secret::new(answer.access_token.ok_or_else(malformed)?);
        let refresh_token = Secret::new(answer.refresh_token.ok_or_else(malformed)?);
        let request = ApiRequest {
            access_token: Some(token.clone()),
            ..ApiRequest::new(HttpMethod::Get, "/v1/auth/me")
        };
        let payload = self.client.request(&request).await?;
        let profile: ProfilDto = payload.decode()?;
        // Everything that can fail comes before the session is stored.
        let (storage, is_data_lost) = self.storage.execute_or_start_over(vault, profile.id).await?;
        let entry = CacheEntry {
            body: payload.data.to_string().into_bytes(),
            etag: payload.etag,
            server_time: payload.server_time.unwrap_or_else(|| self.clock.now()),
        };
        storage.write_cache(PROFILE, &entry)?;
        let required_action = RequiredAction::from_flags(answer.wajib_ganti_password, answer.wajib_setup_mfa);
        {
            let mut access = self.access.lock().await;
            vault
                .write(&refresh_token_key(profile.id), &refresh_token)
                .await?;
            self.store_required_action(required_action)?;
            self.preferences
                .write(ACTIVE_ACCOUNT, Some(&profile.id.to_string()))?;
            *access = Some(self.with_expiry(profile.id, token, answer.expires_in));
        }
        // Only saves typing next time.
        let _ = vault.write(LAST_EMAIL, &Secret::new(profile.email)).await;
        self.set_pending(None);
        if is_data_lost {
            self.events.publish(SdkEvent::LocalDataLost);
        }
        let session = Session {
            account_id: profile.id,
            account_name: Some(profile.nama),
            required_action,
        };
        Ok(session.into())
    }

    /// A request whose answer replaces the tokens of this phone. Refreshes wait for it, because the old refresh token is
    /// worthless as soon as the server has handled it.
    pub(crate) async fn replace_tokens(
        &self,
        vault: &dyn TokenVault,
        request: ApiRequest,
        read_answer: impl Fn(&ApiPayload) -> Result<SesiDto, SdkError> + Send,
    ) -> Result<(ApiPayload, Session), SdkError> {
        let account_id = self.require_account()?;
        let mut access = self.access.lock().await;
        let mut token = self.valid_token(vault, account_id, None, &mut access).await?;
        let mut request = ApiRequest {
            access_token: Some(token.clone()),
            ..request
        };
        let mut result = self.client.request(&request).await;
        if result.as_ref().is_err_and(is_refusal) {
            token = self
                .valid_token(vault, account_id, Some(&token), &mut access)
                .await?;
            request.access_token = Some(token);
            result = self.client.request(&request).await;
        }
        let payload = result?;
        let answer = read_answer(&payload)?;
        let malformed = || SdkError::local(ErrorKind::MalformedResponse { status: 200 });
        let refresh_token = Secret::new(answer.refresh_token.ok_or_else(malformed)?);
        let token = Secret::new(answer.access_token.ok_or_else(malformed)?);
        vault
            .write(&refresh_token_key(account_id), &refresh_token)
            .await?;
        let required_action = RequiredAction::from_flags(answer.wajib_ganti_password, answer.wajib_setup_mfa);
        self.store_required_action(required_action)?;
        *access = Some(self.with_expiry(account_id, token, answer.expires_in));
        let session = Session {
            account_id,
            account_name: None,
            required_action,
        };
        Ok((payload, session))
    }

    /// Token of the half-finished sign-in and its email. An expired one is dropped.
    pub(crate) fn pending_two_factor(&self) -> Result<(Secret, String), SdkError> {
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match pending {
            Some(pending) if pending.expires_at > self.clock.now() => Ok((pending.token, pending.email)),
            _ => {
                self.set_pending(None);
                Err(SdkError::server(401, "MFA_KEDALUWARSA"))
            }
        }
    }

    pub(crate) fn drop_pending_two_factor(&self) {
        self.set_pending(None);
    }

    fn set_pending(&self, pending: Option<PendingTwoFactor>) {
        *self.pending.lock().unwrap_or_else(PoisonError::into_inner) = pending;
    }

    /// Ends the session on this phone at once. The server learns it from [`Self::revoke_pending`], now or once there is a
    /// signal.
    pub(crate) async fn sign_out(&self, vault: &dyn TokenVault) -> Result<(), SdkError> {
        let Some(account_id) = self.active_account() else {
            return Ok(());
        };
        let mut access = self.access.lock().await;
        // An unreadable vault must not keep anyone signed in.
        if let Ok(Some(refresh_token)) = vault.read(&refresh_token_key(account_id)).await {
            let _revoking = self.revoking.lock().await;
            let mut tokens = self.pending_revocations(vault).await;
            tokens.push(refresh_token.expose().to_owned());
            self.store_pending_revocations(vault, tokens).await;
        }
        self.forget(vault, account_id, &mut access).await;
        Ok(())
    }

    /// Signs out and deletes everything this phone holds about the account. The key goes first: without it the files are
    /// unreadable, even when the app dies here.
    pub(crate) async fn erase(&self, vault: &dyn TokenVault) -> Result<(), SdkError> {
        let Some(account_id) = self.active_account() else {
            return Ok(());
        };
        let mut access = self.access.lock().await;
        let refresh_token = vault.read(&refresh_token_key(account_id)).await.ok().flatten();
        self.storage.erase(vault, account_id).await?;
        vault.delete(LAST_EMAIL).await?;
        self.forget(vault, account_id, &mut access).await;
        drop(access);
        if let Some(token) = refresh_token
            && let Err(error) = self.revoke(&token).await
        {
            tracing::warn!(error = ?error, "session was not ended on the server");
        }
        Ok(())
    }

    async fn revoke(&self, refresh_token: &Secret) -> Result<ApiPayload, SdkError> {
        let mut body = KeluarReq {
            refresh_token: Some(refresh_token.expose().to_owned()),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/logout").with_json(&body);
        body.refresh_token.zeroize();
        let request = ApiRequest {
            is_repeatable: true,
            ..request?
        };
        self.client.request(&request).await
    }

    /// The server has already ended every session of the account.
    pub(crate) async fn forget_session(&self, vault: &dyn TokenVault, account_id: Uuid) {
        let mut access = self.access.lock().await;
        self.forget(vault, account_id, &mut access).await;
    }

    /// Tells the server about sessions that were signed out here. What cannot be sent stays for the next time.
    pub async fn revoke_pending(&self, vault: &dyn TokenVault) {
        let _revoking = self.revoking.lock().await;
        let tokens = self.pending_revocations(vault).await;
        if tokens.is_empty() {
            return;
        }
        let mut unsent = Vec::new();
        for token in tokens {
            let token = Secret::new(token);
            match self.revoke(&token).await {
                Err(error) if error.action == RecoveryAction::Retry => unsent.push(token.expose().to_owned()),
                _ => {}
            }
        }
        self.store_pending_revocations(vault, unsent).await;
    }

    async fn pending_revocations(&self, vault: &dyn TokenVault) -> Vec<String> {
        match vault.read(PENDING_REVOCATIONS).await {
            Ok(Some(json)) => serde_json::from_str(json.expose()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    async fn store_pending_revocations(&self, vault: &dyn TokenVault, mut tokens: Vec<String>) {
        let result = if tokens.is_empty() {
            vault.delete(PENDING_REVOCATIONS).await
        } else {
            let json = serde_json::to_string(&tokens).unwrap_or_default();
            vault.write(PENDING_REVOCATIONS, &Secret::new(json)).await
        };
        tokens.zeroize();
        if let Err(error) = result {
            tracing::warn!(error = ?error, "revocations were not stored");
        }
    }

    fn required_action(&self) -> Option<RequiredAction> {
        match self.preferences.read(REQUIRED_ACTION)?.as_str() {
            "change_password" => Some(RequiredAction::ChangePassword),
            "enable_two_factor" => Some(RequiredAction::EnableTwoFactor),
            _ => None,
        }
    }

    fn store_required_action(&self, action: Option<RequiredAction>) -> Result<(), SdkError> {
        if self.required_action() == action {
            return Ok(());
        }
        let name = action.map(|action| match action {
            RequiredAction::ChangePassword => "change_password",
            RequiredAction::EnableTwoFactor => "enable_two_factor",
        });
        self.preferences.write(REQUIRED_ACTION, name)
    }

    /// The coordinator can demand a new password while the officer is at work.
    fn notice_required_action(&self, error: &SdkError) {
        let ErrorKind::Server { status: 403, .. } = error.kind else {
            return;
        };
        let action = match error.action {
            RecoveryAction::OpenScreen(AppScreen::ChangePassword) => RequiredAction::ChangePassword,
            RecoveryAction::OpenScreen(AppScreen::EnableTwoFactor) => RequiredAction::EnableTwoFactor,
            _ => return,
        };
        // The event alone already closes the other screens.
        let _ = self.store_required_action(Some(action));
        self.events.publish(SdkEvent::ActionRequired(action));
    }
}

#[cfg(test)]
mod tests;
