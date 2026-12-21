//! Re-export shared `runtime::AppConfig` so `apps/apiv2` uses the single workspace runtime crate.

pub use runtime::{AppConfig, DEV_JWT_SECRET};
