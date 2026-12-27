use garda_sdk::domain::account_activity;
use garda_sdk::domain::secret::Secret;

use super::error::SdkException;
use super::price::parse_id;
use super::sdk::Sdk;

/// A phone or browser that is signed in. Times are milliseconds since 1970.
pub struct DeviceSession {
    pub id: String,
    pub device_name: String,
    pub app_name: Option<String>,
    pub app_version: Option<String>,
    pub operating_system: Option<String>,
    pub city: Option<String>,
    pub is_web: bool,
    pub is_this_device: bool,
    pub is_new_location: bool,
    pub last_active_at: i64,
}

impl std::fmt::Debug for DeviceSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeviceSession({})", self.id)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SignInEventKind {
    SignedIn,
    Failed,
    SignedOut,
    Refreshed,
}

#[derive(Debug, Clone, Copy)]
pub enum SignInMethod {
    Password,
    Google,
}

pub struct SignInEvent {
    pub kind: SignInEventKind,
    pub method: Option<SignInMethod>,
    pub device_name: Option<String>,
    pub city: Option<String>,
    pub happened_at: i64,
}

impl std::fmt::Debug for SignInEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SignInEvent({:?})", self.kind)
    }
}

#[derive(Debug)]
pub struct SignInHistoryPage {
    pub events: Vec<SignInEvent>,
    /// `None` on the last page.
    pub next_cursor: Option<String>,
}

pub struct Activity {
    /// Ready to show.
    pub summary: String,
    pub happened_at: i64,
}

impl std::fmt::Debug for Activity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Activity")
    }
}

#[derive(Debug)]
pub struct ActivityPage {
    pub activities: Vec<Activity>,
    pub next_cursor: Option<String>,
}

impl Sdk {
    pub async fn disable_two_factor(&self, password: String) -> Result<(), SdkException> {
        let use_case = &self.composition.disable_two_factor;
        Ok(use_case.execute(&self.vault, &Secret::new(password)).await?)
    }

    /// Shown once; the old codes stop working.
    pub async fn create_backup_codes(&self, password: String) -> Result<Vec<String>, SdkException> {
        let use_case = &self.composition.create_backup_codes;
        let codes = use_case.execute(&self.vault, &Secret::new(password)).await?;
        Ok(codes.iter().map(|code| code.expose().to_owned()).collect())
    }

    /// This phone first.
    pub async fn load_sessions(&self) -> Result<Vec<DeviceSession>, SdkException> {
        let sessions = self.composition.load_sessions.execute(&self.vault).await?;
        let sessions = sessions.into_iter().map(|session| DeviceSession {
            id: session.id,
            device_name: session.device_name,
            app_name: session.app_name,
            app_version: session.app_version,
            operating_system: session.operating_system,
            city: session.city,
            is_web: session.is_web,
            is_this_device: session.is_this_device,
            is_new_location: session.is_new_location,
            last_active_at: session.last_active_at.timestamp_millis(),
        });
        Ok(sessions.collect())
    }

    pub async fn revoke_session(&self, session_id: String) -> Result<(), SdkException> {
        let use_case = &self.composition.revoke_session;
        Ok(use_case.execute(&self.vault, parse_id(&session_id)?).await?)
    }

    /// How many devices were signed out.
    pub async fn revoke_other_sessions(&self) -> Result<u32, SdkException> {
        let count = self
            .composition
            .revoke_other_sessions
            .execute(&self.vault)
            .await?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    pub async fn load_sign_in_history(
        &self,
        cursor: Option<String>,
    ) -> Result<SignInHistoryPage, SdkException> {
        let use_case = &self.composition.load_sign_in_history;
        let page = use_case.execute(&self.vault, cursor).await?;
        let events = page.items.into_iter().map(|event| SignInEvent {
            kind: match event.kind {
                account_activity::SignInEventKind::SignedIn => SignInEventKind::SignedIn,
                account_activity::SignInEventKind::Failed => SignInEventKind::Failed,
                account_activity::SignInEventKind::SignedOut => SignInEventKind::SignedOut,
                account_activity::SignInEventKind::Refreshed => SignInEventKind::Refreshed,
            },
            method: event.method.map(|method| match method {
                account_activity::SignInMethod::Password => SignInMethod::Password,
                account_activity::SignInMethod::Google => SignInMethod::Google,
            }),
            device_name: event.device_name,
            city: event.city,
            happened_at: event.happened_at.timestamp_millis(),
        });
        Ok(SignInHistoryPage {
            events: events.collect(),
            next_cursor: page.next_cursor,
        })
    }

    pub async fn load_activity(&self, cursor: Option<String>) -> Result<ActivityPage, SdkException> {
        let page = self
            .composition
            .load_activity
            .execute(&self.vault, cursor)
            .await?;
        let activities = page.items.into_iter().map(|activity| Activity {
            summary: activity.summary,
            happened_at: activity.happened_at.timestamp_millis(),
        });
        Ok(ActivityPage {
            activities: activities.collect(),
            next_cursor: page.next_cursor,
        })
    }

    /// Signs out and deletes everything of this account on the phone, also what was not sent.
    pub async fn erase_local_data(&self) -> Result<(), SdkException> {
        Ok(self.composition.erase_local_data.execute(&self.vault).await?)
    }

    /// `token` comes from the push service. It is not stored on the phone.
    pub async fn register_push_token(&self, token: String) -> Result<(), SdkException> {
        let use_case = &self.composition.register_push_token;
        Ok(use_case.execute(&self.vault, &Secret::new(token)).await?)
    }

    /// Before signing out. Does nothing when nothing was registered.
    pub async fn remove_push_token(&self) -> Result<(), SdkException> {
        Ok(self.composition.remove_push_token.execute(&self.vault).await?)
    }
}
