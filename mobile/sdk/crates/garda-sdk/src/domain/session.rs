use uuid::Uuid;

/// Step the server demands before it opens anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredAction {
    ChangePassword,
    EnableTwoFactor,
}

impl RequiredAction {
    /// The password comes first: turning on two-factor is refused until it is changed.
    pub fn from_flags(must_change_password: bool, must_enable_two_factor: bool) -> Option<Self> {
        match (must_change_password, must_enable_two_factor) {
            (true, _) => Some(Self::ChangePassword),
            (false, true) => Some(Self::EnableTwoFactor),
            (false, false) => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub account_id: Uuid,
    /// Only known right after signing in.
    pub account_name: Option<String>,
    pub required_action: Option<RequiredAction>,
}

/// Leaves out the name.
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Session({}, {:?})", self.account_id, self.required_action)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInResult {
    SignedIn(Session),
    /// Not signed in yet; `VerifyTwoFactor` comes next.
    TwoFactorRequired,
    /// Signed in, but every other screen stays closed.
    ActionRequired(Session, RequiredAction),
}

impl From<Session> for SignInResult {
    fn from(session: Session) -> Self {
        match session.required_action {
            Some(action) => Self::ActionRequired(session, action),
            None => Self::SignedIn(session),
        }
    }
}
