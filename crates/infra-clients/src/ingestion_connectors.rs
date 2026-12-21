//! Feature-gated adapter implementing `domain::ingestion::ConnectorPort` over
//! `ingestion_connectors::IngestionClient` (SSRF guard, robots.txt, rate limit,
//! exponential backoff retry, circuit breaker, env-only `SecretString` API keys).

use async_trait::async_trait;
use domain::ingestion::ConnectorPort;
pub use ingestion_connectors::*;
use kernel::KernelError;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct HttpIngestionConnector {
    client: IngestionClient,
    config: ConnectorConfig,
    cancel: CancellationToken,
}

impl HttpIngestionConnector {
    pub fn new(client: IngestionClient, config: ConnectorConfig, cancel: CancellationToken) -> Self {
        Self {
            client,
            config,
            cancel,
        }
    }

    pub fn from_env(kind: ConnectorKind, cancel: CancellationToken) -> Self {
        Self {
            client: IngestionClient::default(),
            config: ConnectorConfig::from_env(kind),
            cancel,
        }
    }
}

#[async_trait]
impl ConnectorPort for HttpIngestionConnector {
    fn source_code(&self) -> &'static str {
        self.config.kind.as_str()
    }

    async fn fetch_raw_json(&self, url: &str) -> Result<Value, KernelError> {
        self.client.fetch_json(&self.config, url, &self.cancel).await
    }
}
