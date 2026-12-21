//! Re-exported HTTP extractors (`LimitedJson`, `AuthUser` principal alias).

pub use http_core::{ClientIp, LimitedJson};
pub use kernel::Principal as AuthUser;
