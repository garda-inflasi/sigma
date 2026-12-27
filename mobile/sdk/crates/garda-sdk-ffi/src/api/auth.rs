use flutter_rust_bridge::frb;
use garda_sdk::domain::secret::Secret;
use garda_sdk::domain::session;

use super::error::SdkException;
use super::sdk::Sdk;

/// Step the server demands before it opens anything else.
#[derive(Debug, Clone, Copy)]
pub enum RequiredAction {
    ChangePassword,
    EnableTwoFactor,
}

impl From<session::RequiredAction> for RequiredAction {
    fn from(action: session::RequiredAction) -> Self {
        match action {
            session::RequiredAction::ChangePassword => Self::ChangePassword,
            session::RequiredAction::EnableTwoFactor => Self::EnableTwoFactor,
        }
    }
}

pub struct Session {
    pub account_id: String,
    /// Only known right after signing in.
    pub account_name: Option<String>,
    pub required_action: Option<RequiredAction>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Session({:?})", self.required_action)
    }
}

impl From<session::Session> for Session {
    fn from(session: session::Session) -> Self {
        Self {
            account_id: session.account_id.to_string(),
            account_name: session.account_name,
            required_action: session.required_action.map(Into::into),
        }
    }
}

/// `None` in place of a session: a two-factor code comes first.
fn signed_in(result: session::SignInResult) -> Option<Session> {
    match result {
        session::SignInResult::SignedIn(session) | session::SignInResult::ActionRequired(session, _) => {
            Some(session.into())
        }
        session::SignInResult::TwoFactorRequired => None,
    }
}

/// What an authenticator app needs. Shown once.
pub struct TwoFactorSetup {
    pub secret: String,
    pub otpauth_url: String,
}

impl std::fmt::Debug for TwoFactorSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TwoFactorSetup")
    }
}

pub struct TwoFactorConfirmation {
    pub session: Session,
    /// Shown once.
    pub backup_codes: Vec<String>,
}

impl std::fmt::Debug for TwoFactorConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TwoFactorConfirmation({:?})", self.session)
    }
}

impl Sdk {
    /// Session on this phone, also offline. `None` means sign in.
    pub async fn restore_session(&self) -> Option<Session> {
        let session = self.composition.restore_session.execute(&self.vault).await;
        session.map(Into::into)
    }

    pub async fn last_email(&self) -> Option<String> {
        self.composition.restore_session.last_email(&self.vault).await
    }

    /// `None` means that [`Self::verify_two_factor`] comes next.
    pub async fn sign_in(&self, email: String, password: String) -> Result<Option<Session>, SdkException> {
        let use_case = &self.composition.sign_in;
        let result = use_case
            .execute(&self.vault, &email, &Secret::new(password))
            .await?;
        Ok(signed_in(result))
    }

    pub async fn verify_two_factor(
        &self,
        code: String,
        is_backup_code: bool,
    ) -> Result<Option<Session>, SdkException> {
        let use_case = &self.composition.verify_two_factor;
        let result = use_case
            .execute(&self.vault, &Secret::new(code), is_backup_code)
            .await?;
        Ok(signed_in(result))
    }

    #[frb(sync)]
    pub fn cancel_two_factor(&self) {
        self.composition.verify_two_factor.cancel();
    }

    pub async fn request_password_reset(&self, email: String) -> Result<(), SdkException> {
        Ok(self.composition.request_password_reset.execute(&email).await?)
    }

    /// `link_token` comes from the link in the email.
    pub async fn reset_password(&self, link_token: String, password: String) -> Result<(), SdkException> {
        let use_case = &self.composition.reset_password;
        Ok(use_case
            .execute(&Secret::new(link_token), &Secret::new(password))
            .await?)
    }

    pub async fn activate_account(
        &self,
        invitation_token: String,
        password: String,
    ) -> Result<Option<Session>, SdkException> {
        let use_case = &self.composition.activate_account;
        let (token, password) = (Secret::new(invitation_token), Secret::new(password));
        Ok(signed_in(use_case.execute(&self.vault, &token, &password).await?))
    }

    pub async fn change_password(
        &self,
        current_password: String,
        new_password: String,
    ) -> Result<Session, SdkException> {
        let use_case = &self.composition.change_password;
        let (current, new) = (Secret::new(current_password), Secret::new(new_password));
        Ok(use_case.execute(&self.vault, &current, &new).await?.into())
    }

    pub async fn set_up_two_factor(&self) -> Result<TwoFactorSetup, SdkException> {
        let setup = self.composition.set_up_two_factor.execute(&self.vault).await?;
        Ok(TwoFactorSetup {
            secret: setup.secret.expose().to_owned(),
            otpauth_url: setup.otpauth_url.expose().to_owned(),
        })
    }

    pub async fn confirm_two_factor(&self, code: String) -> Result<TwoFactorConfirmation, SdkException> {
        let use_case = &self.composition.confirm_two_factor;
        let (session, codes) = use_case.execute(&self.vault, &Secret::new(code)).await?;
        Ok(TwoFactorConfirmation {
            session: session.into(),
            backup_codes: codes.iter().map(|code| code.expose().to_owned()).collect(),
        })
    }

    /// Works offline. Call [`Self::revoke_pending_sessions`] afterwards. `discard_queue` deletes what was not sent.
    pub async fn sign_out(&self, discard_queue: bool) -> Result<(), SdkException> {
        Ok(self
            .composition
            .sign_out
            .execute(&self.vault, discard_queue)
            .await?)
    }

    /// Needs a signal; without it nothing is deleted either.
    pub async fn sign_out_everywhere(&self, discard_queue: bool) -> Result<(), SdkException> {
        Ok(self
            .composition
            .sign_out_everywhere
            .execute(&self.vault, discard_queue)
            .await?)
    }

    /// Tells the server about sessions that were signed out offline.
    pub async fn revoke_pending_sessions(&self) {
        self.composition.sign_out.revoke_pending(&self.vault).await;
    }
}
