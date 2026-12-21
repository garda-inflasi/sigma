//! Feature-gated external infrastructure clients (`default = []`).
//!
//! IMPORTANT: `domain` is strictly optional and ONLY enabled by `ml-client` and `ingestion`,
//! guaranteeing `apps/mlv2` (using `object-storage` only) never pulls `domain` transitively.

#[cfg(feature = "valkey")]
pub mod valkey {
    pub use redis_adapter::*;
}

#[cfg(feature = "object-storage")]
pub mod object_storage {
    pub use object_store_adapter::*;
}

#[cfg(feature = "email")]
pub mod email {
    pub use email_adapter::*;
}

#[cfg(feature = "geoip")]
pub mod geoip {
    pub use ::geoip::*;
}

#[cfg(feature = "valhalla")]
pub mod valhalla {
    pub use routing_valhalla::*;
}

#[cfg(feature = "claude")]
pub mod claude {
    pub use llm_claude::*;
}

#[cfg(feature = "webpush")]
pub mod webpush {
    pub use ::webpush::*;
}

#[cfg(feature = "sso")]
pub mod sso {
    pub use sso_oidc::*;
}

#[cfg(feature = "security")]
pub mod security {
    pub use ::security::*;
}

#[cfg(feature = "ml-client")]
pub mod ml_client {
    //! Outbound ML service HTTP client marker module (full transfer from `http-api/src/ml_client.rs` in Task 07).
    pub const MODULE_NAME: &str = "ml-client";
}

#[cfg(feature = "ingestion")]
pub mod ingestion_connectors;
