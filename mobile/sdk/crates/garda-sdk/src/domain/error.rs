//! Errors that already carry an action, so screens need not know codes or HTTP statuses.

use std::fmt;

use serde_json::Value;

use crate::contract::AppScreen;
use crate::contract::error_codes::ERROR_CODES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Refresh the token once, then repeat.
    RefreshSession,
    /// Safe to send again later, after `retry_after_seconds` when present.
    Retry,
    OpenScreen(AppScreen),
    ShowMessage,
}

/// Where the error came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The server answered with `{error}`.
    Server {
        status: u16,
        code: String,
    },
    /// Answered, but not as in the contract: a proxy page, truncated, or a required field is missing.
    MalformedResponse {
        status: u16,
    },
    ResponseTooLarge,
    /// No answer: no signal, DNS, or a dropped connection.
    Network,
    Timeout,
    /// The server certificate is not valid.
    Certificate,
    AddressRejected,
    StorageFull,
    /// The database file exists, but its key is missing from the vault or does not match.
    StorageKeyLost,
    Storage,
    Vault,
    /// What the user entered is not possible; the message says why.
    InvalidInput,
}

/// `Debug` leaves out message and details on purpose: both can hold prices or user input.
#[derive(Clone, PartialEq)]
pub struct SdkError {
    pub kind: ErrorKind,
    pub action: RecoveryAction,
    /// Text for the user.
    pub message: String,
    /// `details` from the server, e.g. the wrong field.
    pub details: Box<Value>,
    pub request_id: Option<String>,
    pub retry_after_seconds: Option<u32>,
}

impl SdkError {
    pub fn local(kind: ErrorKind) -> Self {
        let (action, message) = match &kind {
            ErrorKind::Network => (
                RecoveryAction::Retry,
                "Tidak ada sinyal. Coba lagi saat tersambung.",
            ),
            ErrorKind::Timeout => (RecoveryAction::Retry, "Server terlalu lama menjawab. Coba lagi."),
            ErrorKind::Certificate => (
                RecoveryAction::ShowMessage,
                "Koneksi tidak aman. Ganti jaringan, lalu coba lagi.",
            ),
            ErrorKind::MalformedResponse { status } | ErrorKind::Server { status, .. } => {
                action_for_status(*status)
            }
            ErrorKind::StorageFull => (
                RecoveryAction::ShowMessage,
                "Penyimpanan ponsel penuh. Kosongkan ruang, lalu coba lagi.",
            ),
            ErrorKind::StorageKeyLost => (
                RecoveryAction::OpenScreen(AppScreen::SignIn),
                "Data di ponsel ini tidak bisa dibuka. Masuk lagi.",
            ),
            ErrorKind::InvalidInput => (RecoveryAction::ShowMessage, "Isian belum benar."),
            ErrorKind::ResponseTooLarge
            | ErrorKind::AddressRejected
            | ErrorKind::Storage
            | ErrorKind::Vault => (
                RecoveryAction::ShowMessage,
                "Aplikasi bermasalah. Tutup lalu buka lagi.",
            ),
        };
        Self {
            kind,
            action,
            message: message.into(),
            details: Box::default(),
            request_id: None,
            retry_after_seconds: None,
        }
    }

    pub fn invalid_input(message: &str) -> Self {
        Self {
            message: message.into(),
            ..Self::local(ErrorKind::InvalidInput)
        }
    }

    /// Code of the server, if it answered with one.
    pub fn code(&self) -> Option<&str> {
        match &self.kind {
            ErrorKind::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    /// Action and text from the contract. An unknown code uses its HTTP status, so the server may add codes.
    pub fn server(status: u16, code: &str) -> Self {
        let fallback = Self::local(ErrorKind::Server {
            status,
            code: code.into(),
        });
        match ERROR_CODES.iter().find(|(known, ..)| *known == code) {
            Some((_, action, text)) => Self {
                action: *action,
                message: (*text).into(),
                ..fallback
            },
            None => fallback,
        }
    }
}

fn action_for_status(status: u16) -> (RecoveryAction, &'static str) {
    match status {
        401 => (
            RecoveryAction::RefreshSession,
            "Sesi berakhir. Silakan masuk lagi.",
        ),
        426 => (
            RecoveryAction::OpenScreen(AppScreen::UpdateApp),
            "Aplikasi perlu diperbarui.",
        ),
        408 | 429 | 500..=599 => (
            RecoveryAction::Retry,
            "Server sedang bermasalah. Coba lagi nanti.",
        ),
        // An unreadable success: repeating would give the same answer.
        _ => (RecoveryAction::ShowMessage, "Permintaan tidak bisa diproses."),
    }
}

impl fmt::Debug for SdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SdkError")
            .field("kind", &self.kind)
            .field("action", &self.action)
            .field("request_id", &self.request_id)
            .field("retry_after_seconds", &self.retry_after_seconds)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for SdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for SdkError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_of_the_contract_has_its_action_and_text() {
        let contract: Value =
            serde_json::from_str(include_str!("../../../../../../openapi/mobile.json")).unwrap();
        let entries = contract["components"]["x-kode-galat"].as_array().unwrap();
        assert!(!entries.is_empty());
        for entry in entries {
            for status in entry["status"].as_array().unwrap() {
                let g = SdkError::server(status.as_u64().unwrap() as u16, entry["code"].as_str().unwrap());
                let (action, screens) = match g.action {
                    RecoveryAction::RefreshSession => ("REFRESH", None),
                    RecoveryAction::Retry => ("ULANGI", None),
                    RecoveryAction::ShowMessage => ("TAMPILKAN", None),
                    RecoveryAction::OpenScreen(screen) => ("BUKA_LAYAR", Some(screen.contract_name())),
                };
                assert_eq!(
                    (entry["aksi"].as_str(), entry["layar"].as_str()),
                    (Some(action), screens),
                    "{entry}"
                );
                assert_eq!(entry["teks"].as_str(), Some(g.message.as_str()));
            }
        }
    }

    #[test]
    fn an_unknown_code_falls_back_to_its_status() {
        for (status, action) in [
            (401, RecoveryAction::RefreshSession),
            (418, RecoveryAction::ShowMessage),
            (426, RecoveryAction::OpenScreen(AppScreen::UpdateApp)),
            (429, RecoveryAction::Retry),
            (503, RecoveryAction::Retry),
            (0, RecoveryAction::ShowMessage),
        ] {
            for code in ["MADE_UP_CODE", "", "\u{0}🦀"] {
                let g = SdkError::server(status, code);
                assert_eq!(g.action, action, "{status}");
                assert!(!g.message.is_empty());
            }
        }
    }

    #[test]
    fn debug_leaves_out_what_the_user_typed() {
        let g = SdkError {
            message: "SECRET".into(),
            details: Box::new("SECRET".into()),
            ..SdkError::server(422, "X")
        };
        assert!(!format!("{g:?} {g}").contains("SECRET"));
    }
}
