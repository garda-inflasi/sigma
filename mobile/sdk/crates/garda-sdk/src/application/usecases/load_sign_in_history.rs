use std::sync::Arc;

use serde::de::DeserializeOwned;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::KejadianDto;
use crate::domain::account_activity::{Page, SignInEvent, SignInEventKind, SignInMethod};
use crate::domain::error::SdkError;

/// One page of a list that is only shown with a signal.
pub(crate) async fn load_page<T: DeserializeOwned>(
    sessions: &SessionManager,
    vault: &dyn TokenVault,
    path: &str,
    cursor: Option<String>,
) -> Result<Page<T>, SdkError> {
    let account_id = sessions.require_account()?;
    let request = ApiRequest {
        query: cursor.map(|cursor| ("cursor", cursor)).into_iter().collect(),
        ..ApiRequest::new(HttpMethod::Get, path)
    };
    let payload = sessions.request(vault, account_id, request).await?;
    Ok(Page {
        items: payload.decode()?,
        next_cursor: payload.next_cursor,
    })
}

#[derive(Debug)]
pub struct LoadSignInHistory {
    pub sessions: Arc<SessionManager>,
}

impl LoadSignInHistory {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        cursor: Option<String>,
    ) -> Result<Page<SignInEvent>, SdkError> {
        let page: Page<KejadianDto> =
            load_page(&self.sessions, vault, "/v1/auth/me/riwayat-sesi", cursor).await?;
        // A kind this version does not know is left out: there would be nothing to say about it.
        let items = page.items.into_iter().filter_map(|event| {
            Some(SignInEvent {
                kind: match event.jenis.as_str() {
                    "MASUK" => SignInEventKind::SignedIn,
                    "GAGAL" => SignInEventKind::Failed,
                    "KELUAR" => SignInEventKind::SignedOut,
                    "REFRESH" => SignInEventKind::Refreshed,
                    _ => return None,
                },
                method: match event.metode.as_deref() {
                    Some("SANDI") => Some(SignInMethod::Password),
                    Some("GOOGLE") => Some(SignInMethod::Google),
                    _ => None,
                },
                device_name: event.perangkat,
                city: event.kota,
                happened_at: event.waktu,
            })
        });
        Ok(Page {
            items: items.collect(),
            next_cursor: page.next_cursor,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{SignedIn, response, time};
    use crate::application::usecases::load_activity::LoadActivity;

    #[tokio::test]
    async fn pages_follow_the_cursor_of_the_server() {
        let events = json!([
            {"jenis": "GAGAL", "waktu": time(5)},
            {"jenis": "BARU", "waktu": time(4)},
            {"jenis": "MASUK", "waktu": time(3), "metode": "GOOGLE", "perangkat": "Redmi", "kota": "Banda Aceh"},
        ]);
        let activity = json!([{"waktu": time(2), "aksi": "X", "ringkasan": "Memperbarui profil"}]);
        let env = SignedIn::replying([
            Ok(response(200, &json!({"data": events, "next_cursor": "a/b=="}))),
            Ok(response(200, &json!({"data": activity}))),
        ]);
        let history = LoadSignInHistory {
            sessions: env.sessions.clone(),
        };
        let page = history.execute(&env.vault, None).await.unwrap();
        let kinds: Vec<_> = page.items.iter().map(|event| event.kind).collect();
        assert_eq!(kinds, [SignInEventKind::Failed, SignInEventKind::SignedIn]);
        assert_eq!(page.items[1].method, Some(SignInMethod::Google));
        let activity = LoadActivity {
            sessions: env.sessions.clone(),
        };
        let page = activity.execute(&env.vault, page.next_cursor).await.unwrap();
        assert_eq!(page.items[0].summary, "Memperbarui profil");
        assert_eq!(page.next_cursor, None);
        assert_eq!(
            env.transport.last_request().query,
            [("cursor", "a/b==".to_owned())]
        );
    }
}
