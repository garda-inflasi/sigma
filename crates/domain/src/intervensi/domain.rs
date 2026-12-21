//! Facade for `intervensi` & `policy_brief` pure domain rules.

pub mod intervensi;
pub mod policy_brief;

pub use intervensi::{KartuIntervensi, TAHAP_CATALOG, TahapDef, ensure_approval_sod, find_tahap};
pub use policy_brief::{BriefDraft, BriefFacts, generate_template_fallback};
