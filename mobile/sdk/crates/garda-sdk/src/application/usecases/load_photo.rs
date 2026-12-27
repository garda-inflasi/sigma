use std::sync::Arc;

use crate::application::ports::{ApiRequest, CachedPhoto, Clock, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::domain::error::{ErrorKind, RecoveryAction, SdkError};
use crate::domain::history::is_server_id;

/// Of all downloaded photos of one account.
const CACHE_LIMIT_BYTES: u64 = 50 * 1024 * 1024;
/// The server accepts photos up to 5 MB.
const MAX_PHOTO_BYTES: usize = 6 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoSize {
    /// 160 px.
    Thumbnail,
    Full,
}

impl PhotoSize {
    fn contract_name(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumb",
            Self::Full => "asli",
        }
    }
}

/// A proof photo from the server. Kept encrypted, so each one is downloaded once.
#[derive(Debug)]
pub struct LoadPhoto {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl LoadPhoto {
    /// `None` when the entry has no photo, or it is not an entry of this officer.
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        entry_id: &str,
        size: PhotoSize,
    ) -> Result<Option<Vec<u8>>, SdkError> {
        if !is_server_id(entry_id) {
            return Ok(None);
        }
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let name = size.contract_name();
        let known = storage.read_cached_photo(entry_id, name, self.clock.now())?;
        if size == PhotoSize::Thumbnail
            && let Some(photo) = known
        {
            // Small ones are not worth a request each; opening the entry finds out whether the photo was replaced.
            return Ok(Some(photo.bytes));
        }
        let request = ApiRequest {
            query: vec![("ukuran", name.to_owned())],
            etag: known.as_ref().and_then(|photo| photo.etag.clone()),
            expects_photo: true,
            max_response_bytes: MAX_PHOTO_BYTES,
            ..ApiRequest::new(HttpMethod::Get, format!("/v1/lapangan/harga/{entry_id}/foto"))
        };
        let payload = match (self.sessions.request(vault, account_id, request).await, known) {
            (Ok(payload), Some(photo)) if payload.status == 304 => return Ok(Some(photo.bytes)),
            (Err(error), Some(photo)) if error.action == RecoveryAction::Retry => {
                return Ok(Some(photo.bytes));
            }
            (Err(error), _) if matches!(error.kind, ErrorKind::Server { status: 404, .. }) => {
                storage.forget_cached_photo(entry_id)?;
                return Ok(None);
            }
            (result, _) => result?,
        };
        if payload.photo.is_empty() {
            return Err(SdkError::local(ErrorKind::MalformedResponse {
                status: payload.status,
            }));
        }
        if size == PhotoSize::Full {
            // It is new or was replaced, so the small one may be outdated.
            storage.forget_cached_photo(entry_id)?;
        }
        let photo = CachedPhoto {
            bytes: payload.photo,
            etag: payload.etag,
        };
        // A full phone still shows the photo.
        if let Err(error) =
            storage.write_cached_photo(entry_id, name, &photo, self.clock.now(), CACHE_LIMIT_BYTES)
        {
            tracing::warn!(error = ?error, "photo was not kept");
        }
        Ok(Some(photo.bytes))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::ports::ApiResponse;
    use crate::application::testing::{SignedIn, error, response};

    fn photo(marker: u8, etag: &str) -> ApiResponse {
        ApiResponse {
            body: vec![0xff, 0xd8, 0xff, marker],
            etag: Some(etag.into()),
            ..response(200, &json!(null))
        }
    }

    async fn load(env: &SignedIn, size: PhotoSize) -> Result<Option<Vec<u8>>, SdkError> {
        let use_case = LoadPhoto {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        use_case.execute(&env.vault, "8812", size).await
    }

    #[tokio::test]
    async fn a_small_photo_is_downloaded_once_and_a_full_one_only_when_it_changed() {
        let unchanged = ApiResponse {
            body: vec![],
            ..response(304, &json!(null))
        };
        let env = SignedIn::replying([
            Ok(photo(1, "\"a\"")),
            Ok(photo(2, "\"a\"")),
            Ok(unchanged),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Ok(photo(3, "\"b\"")),
            Ok(photo(4, "\"b\"")),
        ]);
        let last = |photo: Option<Vec<u8>>| photo.unwrap()[3];
        assert_eq!(last(load(&env, PhotoSize::Full).await.unwrap()), 1);
        for _ in 0..2 {
            assert_eq!(last(load(&env, PhotoSize::Thumbnail).await.unwrap()), 2);
        }
        assert_eq!(last(load(&env, PhotoSize::Full).await.unwrap()), 1);
        assert_eq!(env.transport.last_request().etag.as_deref(), Some("\"a\""));
        assert_eq!(last(load(&env, PhotoSize::Full).await.unwrap()), 1, "offline");
        // Replaced on the server: the small one is loaded again too.
        assert_eq!(last(load(&env, PhotoSize::Full).await.unwrap()), 3);
        assert_eq!(last(load(&env, PhotoSize::Thumbnail).await.unwrap()), 4);
    }

    #[tokio::test]
    async fn only_pictures_are_photos_and_a_missing_one_is_no_error() {
        let page = ApiResponse {
            body: b"<html>login wifi</html>".to_vec(),
            ..response(200, &json!(null))
        };
        let env = SignedIn::replying([Ok(page), Ok(error(404, "TIDAK_DITEMUKAN"))]);
        assert_eq!(
            load(&env, PhotoSize::Full).await.unwrap_err().kind,
            ErrorKind::MalformedResponse { status: 200 }
        );
        assert_eq!(load(&env, PhotoSize::Full).await.unwrap(), None);
    }
}
