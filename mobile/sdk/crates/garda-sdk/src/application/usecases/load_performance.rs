use std::sync::Arc;

use crate::application::ports::{ApiRequest, Clock, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, Timestamped, cached};
use crate::contract::types::KinerjaDto;
use crate::domain::error::SdkError;
use crate::domain::performance::Performance;

const SOURCE: &str = "performance";

fn from_contract(answer: Timestamped<KinerjaDto>) -> Timestamped<Performance> {
    let performance = answer.value;
    Timestamped {
        value: Performance {
            month: performance.periode,
            sent_entries: performance.entri_terkirim,
            completed_tasks_percent: performance.persen_tugas_selesai,
            on_time_percent: performance.persen_tepat_waktu,
            accepted_entries_percent: performance.persen_lolos_validasi,
            updated_at: performance.diperbarui_pada,
        },
        server_time: answer.server_time,
        is_from_cache: answer.is_from_cache,
    }
}

/// Own numbers of the current month, as the server counts them.
#[derive(Debug)]
pub struct LoadPerformance {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl LoadPerformance {
    pub async fn cached(&self, vault: &dyn TokenVault) -> Result<Option<Timestamped<Performance>>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        Ok(cached::<KinerjaDto>(&*storage, SOURCE)?.map(from_contract))
    }

    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Timestamped<Performance>, SdkError> {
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
        let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/kinerja");
        Ok(from_contract(
            fetch.execute::<KinerjaDto>(reader, SOURCE, request).await?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{SignedIn, response, time};

    /// R5
    #[tokio::test]
    async fn a_month_without_anything_to_count_has_no_percentages() {
        let empty = json!({"periode": "2026-12", "entri_terkirim": 0, "persen_tugas_selesai": null,
                           "diperbarui_pada": time(3)});
        let env = SignedIn::replying([Ok(response(200, &json!({"data": empty})))]);
        let use_case = LoadPerformance {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        assert!(use_case.cached(&env.vault).await.unwrap().is_none());
        let loaded = use_case.execute(&env.vault).await.unwrap().value;
        assert_eq!((loaded.month.as_str(), loaded.sent_entries), ("2026-12", 0));
        assert_eq!(
            [
                loaded.completed_tasks_percent,
                loaded.on_time_percent,
                loaded.accepted_entries_percent
            ],
            [None; 3]
        );
        assert_eq!(use_case.cached(&env.vault).await.unwrap().unwrap().value, loaded);
    }
}
