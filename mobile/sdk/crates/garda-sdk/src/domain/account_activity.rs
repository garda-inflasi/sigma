//! Where and how the account is used.

use chrono::{DateTime, Utc};

/// A phone or browser that is signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSession {
    pub id: String,
    pub device_name: String,
    /// `Garda Lapangan`, or the name of a browser.
    pub app_name: Option<String>,
    pub app_version: Option<String>,
    pub operating_system: Option<String>,
    /// Estimated from the IP address.
    pub city: Option<String>,
    pub is_web: bool,
    pub is_this_device: bool,
    /// A city this account did not sign in from in the last 90 days.
    pub is_new_location: bool,
    pub last_active_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInEventKind {
    SignedIn,
    Failed,
    SignedOut,
    Refreshed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInMethod {
    Password,
    Google,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInEvent {
    pub kind: SignInEventKind,
    pub method: Option<SignInMethod>,
    pub device_name: Option<String>,
    pub city: Option<String>,
    pub happened_at: DateTime<Utc>,
}

/// Something that was done by or to this account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// A sentence of the server, shown as it is.
    pub summary: String,
    pub happened_at: DateTime<Utc>,
}

/// Part of a list, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// `None` on the last page.
    pub next_cursor: Option<String>,
}
