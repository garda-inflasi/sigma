use garda_sdk::domain::error::{ErrorKind, RecoveryAction, SdkError};

#[derive(Debug)]
pub enum ErrorAction {
    /// The session must be refreshed.
    RefreshSession,
    Retry,
    /// Screen name from the contract, e.g. `perbarui-aplikasi`.
    OpenScreen(String),
    ShowMessage,
}

/// An error that is ready to be shown.
pub struct SdkException {
    pub action: ErrorAction,
    pub message: String,
    /// Code from the server; `None` when the error happened on the phone.
    pub code: Option<String>,
    pub request_id: Option<String>,
    pub retry_after_seconds: Option<u32>,
    /// The server was not reached at all.
    pub is_offline: bool,
}

impl std::fmt::Debug for SdkException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SdkException({:?}, {:?})", self.code, self.request_id)
    }
}

impl From<SdkError> for SdkException {
    fn from(error: SdkError) -> Self {
        let action = match error.action {
            RecoveryAction::RefreshSession => ErrorAction::RefreshSession,
            RecoveryAction::Retry => ErrorAction::Retry,
            RecoveryAction::OpenScreen(screen) => ErrorAction::OpenScreen(screen.contract_name().into()),
            RecoveryAction::ShowMessage => ErrorAction::ShowMessage,
        };
        let is_offline = error.kind == ErrorKind::Network;
        let code = match error.kind {
            ErrorKind::Server { code, .. } => Some(code),
            _ => None,
        };
        Self {
            action,
            message: error.message,
            code,
            request_id: error.request_id,
            retry_after_seconds: error.retry_after_seconds,
            is_offline,
        }
    }
}
