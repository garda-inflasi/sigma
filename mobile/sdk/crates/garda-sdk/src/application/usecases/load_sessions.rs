use std::sync::Arc;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::SesiPerangkatDto;
use crate::domain::account_activity::DeviceSession;
use crate::domain::error::SdkError;

/// Every phone and browser that is signed in, this one first.
#[derive(Debug)]
pub struct LoadSessions {
    pub sessions: Arc<SessionManager>,
}

impl LoadSessions {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Vec<DeviceSession>, SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest::new(HttpMethod::Get, "/v1/auth/sessions");
        let answer: Vec<SesiPerangkatDto> = self
            .sessions
            .request(vault, account_id, request)
            .await?
            .decode()?;
        let mut devices: Vec<DeviceSession> = answer
            .into_iter()
            .map(|session| DeviceSession {
                id: session.id.to_string(),
                device_name: session.perangkat,
                app_name: session.browser_app,
                app_version: session.versi_app,
                operating_system: session.os,
                city: session.kota,
                is_web: session.klien == "WEB",
                is_this_device: session.saat_ini,
                is_new_location: session.lokasi_baru,
                last_active_at: session.terakhir_aktif,
            })
            .collect();
        devices.sort_by_key(|device| !device.is_this_device);
        Ok(devices)
    }
}
