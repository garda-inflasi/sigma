//! Intervensi & Policy Brief bounded context (#14, #15).
//! LLM brief generation strictly runs outside DB transactions.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    BriefDraft, BriefFacts, KartuIntervensi, TAHAP_CATALOG, TahapDef, ensure_approval_sod,
    find_tahap, generate_template_fallback,
};
pub use ports::{BriefGenerator, IntervensiRepository, PolicyBriefRepository};
pub use service::IntervensiService;
