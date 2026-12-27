use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::{PROFILE, SessionManager};
use crate::application::usecases::cached_fetch::cached;
use crate::contract::types::ProfilDto;
use crate::domain::error::SdkError;

#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub regency_code: Option<String>,
    pub regency_name: Option<String>,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Profile")
    }
}

/// Who is signed in, as stored when signing in.
#[derive(Debug)]
pub struct LoadProfile {
    pub sessions: Arc<SessionManager>,
}

impl LoadProfile {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Option<Profile>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let known = cached::<ProfilDto>(&*storage, PROFILE)?;
        Ok(known.map(|known| {
            let (code, name) = known
                .value
                .kabupaten
                .map(|regency| (regency.kode, regency.nama))
                .unzip();
            Profile {
                name: known.value.nama,
                regency_code: code,
                regency_name: name,
            }
        }))
    }
}
