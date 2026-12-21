//! Pure audit event envelope & appender port (zero SQLx dependency).

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::KernelError;
use crate::identity::ActorContext;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: Option<String>,
    pub hasil: String,
    pub actor: Option<ActorContext>,
    pub metadata: Value,
}

impl AuditEvent {
    pub fn new(aksi: impl Into<String>, entitas: impl Into<String>, hasil: impl Into<String>) -> Self {
        Self {
            aksi: aksi.into(),
            entitas: entitas.into(),
            entitas_id: None,
            hasil: hasil.into(),
            actor: None,
            metadata: Value::Object(serde_json::Map::new()),
        }
    }

    pub fn with_actor(mut self, actor: ActorContext) -> Self {
        self.actor = Some(actor);
        self
    }

    pub fn with_entity_id(mut self, id: impl Into<String>) -> Self {
        self.entitas_id = Some(id.into());
        self
    }
}

#[async_trait]
pub trait AuditAppender: Send + Sync {
    async fn append(&self, event: &AuditEvent) -> Result<(), KernelError>;
}
