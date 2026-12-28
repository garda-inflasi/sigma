//! WebAuthn relying party. Every ceremony requires user verification, so a passkey proves both the device and its owner.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use thiserror::Error;
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};
use webauthn_rs_proto::{AuthenticatorAttachment, ResidentKeyRequirement};

const RP_NAME: &str = "Garda Inflasi";

#[derive(Debug, Error)]
pub enum PasskeyError {
    /// The answer of the device does not hold up.
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Internal(String),
}

fn rejected(e: impl std::fmt::Display) -> PasskeyError {
    PasskeyError::Rejected(e.to_string())
}

fn internal(e: impl std::fmt::Display) -> PasskeyError {
    PasskeyError::Internal(e.to_string())
}

/// A public key to store, and the id the device names it by.
#[derive(Debug)]
pub struct NewCredential {
    pub credential_id: String,
    pub key: Value,
}

#[derive(Debug)]
pub struct PasskeyAdapter {
    webauthn: Webauthn,
}

impl PasskeyAdapter {
    /// `app_url` is the address people open; passkeys only work there.
    pub fn new(app_url: &str) -> Result<Self, PasskeyError> {
        let origin = Url::parse(app_url).map_err(internal)?;
        let host = origin
            .domain()
            .ok_or_else(|| internal("alamat aplikasi harus memakai nama domain"))?;
        let webauthn = WebauthnBuilder::new(host, &origin)
            .and_then(|b| {
                // On a developer's machine the web is opened through the proxy (80) or `next dev` (3000).
                b.rp_name(RP_NAME).allow_any_port(host == "localhost").build()
            })
            .map_err(internal)?;
        Ok(Self { webauthn })
    }

    pub fn from_env() -> Option<Self> {
        let url = std::env::var("APP_BASE_URL")
            .ok()
            .filter(|u| !u.trim().is_empty())?;
        Self::new(url.trim()).ok()
    }

    /// Options for `navigator.credentials.create`, and the state to keep on the server.
    pub fn start_registration(
        &self,
        user_id: Uuid,
        email: &str,
        name: &str,
        existing: &[Value],
    ) -> Result<(Value, String), PasskeyError> {
        let known = existing
            .iter()
            .map(|k| serde_json::from_value::<Passkey>(k.clone()).map(|k| k.cred_id().clone()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(internal)?;
        let (mut options, state) = self
            .webauthn
            .start_passkey_registration(user_id, email, name, Some(known))
            .map_err(internal)?;
        // The sensor of this device, and a key it can offer without asking for an e-mail first.
        if let Some(s) = options.public_key.authenticator_selection.as_mut() {
            s.authenticator_attachment = Some(AuthenticatorAttachment::Platform);
            s.resident_key = Some(ResidentKeyRequirement::Required);
            s.require_resident_key = true;
        }
        let options = serde_json::to_value(&options.public_key).map_err(internal)?;
        Ok((options, serde_json::to_string(&state).map_err(internal)?))
    }

    pub fn finish_registration(&self, state: &str, answer: &Value) -> Result<NewCredential, PasskeyError> {
        let state: PasskeyRegistration = serde_json::from_str(state).map_err(internal)?;
        let answer: RegisterPublicKeyCredential = serde_json::from_value(answer.clone()).map_err(rejected)?;
        let key = self
            .webauthn
            .finish_passkey_registration(&answer, &state)
            .map_err(rejected)?;
        Ok(NewCredential {
            credential_id: URL_SAFE_NO_PAD.encode(key.cred_id()),
            key: serde_json::to_value(&key).map_err(internal)?,
        })
    }

    /// Options for `navigator.credentials.get`, and the state to keep on the server.
    pub fn start_login(&self) -> Result<(Value, String), PasskeyError> {
        let (options, state) = self
            .webauthn
            .start_discoverable_authentication()
            .map_err(internal)?;
        let options = serde_json::to_value(&options.public_key).map_err(internal)?;
        Ok((options, serde_json::to_string(&state).map_err(internal)?))
    }

    /// Account and credential the answer claims to be of. Nothing is proven yet.
    pub fn identify(&self, answer: &Value) -> Option<(Uuid, String)> {
        let answer: PublicKeyCredential = serde_json::from_value(answer.clone()).ok()?;
        let (user_id, credential_id) = self.webauthn.identify_discoverable_authentication(&answer).ok()?;
        Some((user_id, URL_SAFE_NO_PAD.encode(credential_id)))
    }

    /// Check the signature against the stored `key`; returns the key with its new counter.
    pub fn finish_login(&self, state: &str, answer: &Value, key: &Value) -> Result<Value, PasskeyError> {
        let state: DiscoverableAuthentication = serde_json::from_str(state).map_err(internal)?;
        let answer: PublicKeyCredential = serde_json::from_value(answer.clone()).map_err(rejected)?;
        let mut key: Passkey = serde_json::from_value(key.clone()).map_err(internal)?;
        let result = self
            .webauthn
            .finish_discoverable_authentication_v2(&answer, state, &key)
            .map_err(rejected)?;
        key.update_credential(&result);
        serde_json::to_value(&key).map_err(internal)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn options_ask_for_the_sensor_of_the_device_and_an_ip_address_is_refused() {
        assert!(PasskeyAdapter::new("http://127.0.0.1:3000").is_err());
        let rp = PasskeyAdapter::new("https://app.contoh.id").unwrap();
        let (o, _) = rp
            .start_registration(Uuid::nil(), "a@contoh.id", "A", &[])
            .unwrap();
        assert_eq!(o["rp"]["id"], "app.contoh.id");
        let s = &o["authenticatorSelection"];
        assert_eq!(
            (&s["authenticatorAttachment"], &s["residentKey"]),
            (&"platform".into(), &"required".into())
        );
        assert_eq!(s["userVerification"], "required");
        let (o, _) = rp.start_login().unwrap();
        assert_eq!(
            (&o["userVerification"], &o["allowCredentials"]),
            (&"required".into(), &Value::Array(vec![]))
        );
    }
}
