use std::sync::Arc;

use crate::application::ports::{
    ApiRequest, CacheEntry, Clock, HttpMethod, LocalStorage, StorageChange, TokenVault,
};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{ACCEPTED_AT, ACCEPTED_VERSION, IS_ACCEPTANCE_REQUIRED, is_on};
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, cached};
use crate::contract::types::KodeEtikDto;
use crate::domain::code_of_conduct::{CodeOfConduct, CodeOfConductPoint};
use crate::domain::error::{ErrorKind, SdkError};

const SOURCE: &str = "code_of_conduct";

fn from_contract(storage: &dyn LocalStorage, answer: KodeEtikDto) -> Result<CodeOfConduct, SdkError> {
    let accepted_here = if storage.read_value(ACCEPTED_VERSION)?.as_ref() == Some(&answer.versi) {
        storage
            .read_value(ACCEPTED_AT)?
            .and_then(|time| time.parse().ok())
    } else {
        None
    };
    let points = answer.poin.into_iter().map(|point| CodeOfConductPoint {
        title: point.judul,
        text: point.isi,
    });
    Ok(CodeOfConduct {
        version: answer.versi,
        title: answer.judul,
        points: points.collect(),
        accepted_at: answer.disetujui_pada.or(accepted_here),
    })
}

/// The code of conduct in force. `None` means there is none, and prices are accepted without it.
#[derive(Debug)]
pub struct LoadCodeOfConduct {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl LoadCodeOfConduct {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Option<CodeOfConduct>, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let fetch = CachedFetch {
            sessions: self.sessions.clone(),
            clock: self.clock.clone(),
        };
        let reader = Reader {
            vault,
            account_id,
            storage: &*storage,
        };
        let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/kode-etik");
        let answer = match fetch
            .execute::<Option<KodeEtikDto>>(reader, SOURCE, request)
            .await
        {
            Err(error) if matches!(error.kind, ErrorKind::Server { status: 404, .. }) => {
                // Remembered, so the gate also stays open without a signal.
                let none = CacheEntry {
                    body: b"null".to_vec(),
                    etag: None,
                    server_time: self.clock.now(),
                };
                storage.write_cache(SOURCE, &none)?;
                None
            }
            result => result?.value,
        };
        let is_required = answer
            .as_ref()
            .is_some_and(|answer| answer.disetujui_pada.is_none());
        if !is_required && is_on(&*storage, IS_ACCEPTANCE_REQUIRED)? {
            storage.commit(&[StorageChange::SetValue(IS_ACCEPTANCE_REQUIRED, None)])?;
        }
        answer.map(|answer| from_contract(&*storage, answer)).transpose()
    }

    /// What this phone knows, without asking the server.
    pub(crate) fn known(storage: &dyn LocalStorage) -> Result<Option<CodeOfConduct>, SdkError> {
        let answer = cached::<Option<KodeEtikDto>>(storage, SOURCE)?.and_then(|answer| answer.value);
        answer.map(|answer| from_contract(storage, answer)).transpose()
    }

    pub async fn cached(&self, vault: &dyn TokenVault) -> Result<Option<CodeOfConduct>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        Self::known(&*storage)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{SignedIn, error, response, time};
    use crate::application::usecases::accept_code_of_conduct::AcceptCodeOfConduct;

    fn answer(version: &str) -> crate::application::ports::ApiResponse {
        response(
            200,
            &json!({"data": {
                "versi": version, "judul": "Kode etik", "disetujui_pada": null,
                "poin": [{"judul": "Hadir di lokasi", "isi": "Catat di pasar."}, {"judul": null, "isi": "Jujur."}],
            }}),
        )
    }

    #[tokio::test]
    async fn an_acceptance_counts_at_once_but_only_for_its_version() {
        let env = SignedIn::replying([Ok(answer("v1.0")), Ok(answer("v1.0")), Ok(answer("v2.0"))]);
        let load = LoadCodeOfConduct {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        let accept = AcceptCodeOfConduct {
            sessions: env.sessions.clone(),
            queue: env.queue.clone(),
            clock: env.clock.clone(),
        };
        let first = load.execute(&env.vault).await.unwrap().unwrap();
        assert_eq!((first.points.len(), first.accepted_at), (2, None));
        accept.execute(&env.vault, "v1.0").await.unwrap();
        accept.execute(&env.vault, "v1.0").await.unwrap();
        assert_eq!(env.storage.jobs().unwrap().len(), 1);
        for _ in 0..2 {
            let known = load.cached(&env.vault).await.unwrap().unwrap();
            assert_eq!(known.accepted_at, Some(time(30)));
            load.execute(&env.vault).await.unwrap();
        }
        let next = load.cached(&env.vault).await.unwrap().unwrap();
        assert_eq!((next.version.as_str(), next.accepted_at), ("v2.0", None));
    }

    #[tokio::test]
    async fn without_a_code_of_conduct_there_is_no_gate() {
        let env = SignedIn::replying([Ok(answer("v1.0")), Ok(error(404, "TIDAK_DITEMUKAN"))]);
        let load = LoadCodeOfConduct {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        load.execute(&env.vault).await.unwrap();
        assert_eq!(load.execute(&env.vault).await.unwrap(), None);
        assert_eq!(load.cached(&env.vault).await.unwrap(), None);
    }
}
