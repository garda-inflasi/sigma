//! `X-Client-Key` BFF verification & `StaffContext` extractor metadata.

use http::HeaderMap;
use http_core::{ApiError, ClientIp, ProblemCode};
use kernel::{Principal, SecretString};
use security::constant_time_eq;

#[derive(Debug, Clone, Default)]
pub struct AdminAccessConfig {
    /// When `Some`, every admin request MUST present matching `X-Client-Key`.
    pub required_client_key: Option<SecretString>,
}

pub fn check_client_key(cfg: &AdminAccessConfig, headers: &HeaderMap) -> Result<(), ApiError> {
    let Some(ref expected) = cfg.required_client_key else {
        return Ok(());
    };
    let provided = headers
        .get("x-client-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if provided.is_empty()
        || !constant_time_eq(provided.as_bytes(), expected.expose().as_bytes())
    {
        return Err(ApiError::new(
            ProblemCode::Unauthorized,
            "X-Client-Key tidak valid atau tidak ada",
        ));
    }
    Ok(())
}

/// Extracted context attached to transactional `audit_log` writes inside admin handlers.
#[derive(Debug, Clone)]
pub struct StaffContext {
    pub principal: Principal,
    pub client_ip: String,
    pub user_agent: Option<String>,
    pub request_id: String,
}

impl StaffContext {
    pub fn from_parts(
        principal: Principal,
        ip: Option<&ClientIp>,
        headers: &HeaderMap,
        request_id: Option<&String>,
    ) -> Self {
        Self {
            principal,
            client_ip: ip.map_or_else(|| "unknown".into(), |c| c.0.clone()),
            user_agent: headers
                .get(http::header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned),
            request_id: request_id.cloned().unwrap_or_default(),
        }
    }
}
