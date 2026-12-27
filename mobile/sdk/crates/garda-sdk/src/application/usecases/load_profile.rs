use std::sync::Arc;

use crate::application::ports::{ApiRequest, Clock, HttpMethod, TokenVault};
use crate::application::session_manager::{PROFILE, SessionManager};
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, Timestamped, cached};
use crate::contract::types::ProfilDto;
use crate::domain::error::SdkError;
use crate::domain::profile::Profile;

pub(crate) fn from_contract(profile: ProfilDto) -> Profile {
    let (regency_code, regency_name) = profile
        .kabupaten
        .map(|regency| (regency.kode, regency.nama))
        .unzip();
    Profile {
        name: profile.nama,
        email: profile.email,
        phone: profile.telepon,
        role: profile.peran.label,
        regency_code,
        regency_name,
        permissions: profile.izin,
        is_two_factor_on: profile.mfa_aktif,
        is_two_factor_required: profile.mfa_wajib,
        backup_codes_left: profile.kode_cadangan_tersisa,
    }
}

fn converted(answer: Timestamped<ProfilDto>) -> Timestamped<Profile> {
    Timestamped {
        value: from_contract(answer.value),
        server_time: answer.server_time,
        is_from_cache: answer.is_from_cache,
    }
}

/// Who is signed in.
#[derive(Debug)]
pub struct LoadProfile {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl LoadProfile {
    /// As stored when signing in, or loaded since.
    pub async fn cached(&self, vault: &dyn TokenVault) -> Result<Option<Timestamped<Profile>>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        Ok(cached::<ProfilDto>(&*storage, PROFILE)?.map(converted))
    }

    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Timestamped<Profile>, SdkError> {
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
        let request = ApiRequest::new(HttpMethod::Get, "/v1/auth/me");
        let answer = fetch.execute::<ProfilDto>(reader, PROFILE, request).await?;
        Ok(converted(answer))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{ACCOUNT, SignedIn, response};
    use crate::domain::error::ErrorKind;

    pub(crate) fn profile() -> Value {
        json!({
            "id": ACCOUNT, "nama": "Aulia Rahman", "email": "aulia@contoh.id", "telepon": null,
            "peran": {"kode": "OPS_MAHASISWA", "label": "Petugas Lapangan"},
            "kabupaten": {"kode": "1171", "nama": "Kota Banda Aceh"}, "izin": ["harga.input"],
            "mfa_aktif": true, "mfa_wajib": false, "kode_cadangan_tersisa": 8,
            "wajib_ganti_password": false, "wajib_setup_mfa": false,
        })
    }

    #[tokio::test]
    async fn the_profile_is_readable_without_a_signal() {
        let env = SignedIn::replying([
            Ok(response(200, &json!({"data": profile()}))),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
        ]);
        let use_case = LoadProfile {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        let loaded = use_case.execute(&env.vault).await.unwrap().value;
        assert!(loaded.may_record() && loaded.backup_codes_left == Some(8));
        let offline = use_case.execute(&env.vault).await.unwrap();
        assert!(offline.is_from_cache && offline.value == loaded);
    }
}
