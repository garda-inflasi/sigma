//! HTTP adapters for `mlv2` (milestone M5):
//! - Stateless inference & simulation API (`:8000`): `/health`, `/train`, `/predict`
//! - Internal control plane (`:8092`): `/health`, `/status`, `/run`

pub mod control;
pub mod inference;

pub use ml_domain;
