//! Shared live PostgreSQL handle for `http-admin` (`Extension<AdminLiveDeps>`).

use std::sync::Arc;

use email_adapter::EmailAdapter;
use postgres_primary::{PgAdminMasterOps, PgAuthOps, PgDomainRepo, PgOps1721, PgSecondaryOps};
use redis_adapter::RedisAdapter;

#[derive(Debug, Clone, Default)]
#[deprecated(
    note = "Gunakan State<AppState> + FromRef; lihat docs/refactors/05-fnd-infra-clients-and-appstate.md"
)]
pub struct AdminLiveDeps {
    pub domain: Option<Arc<PgDomainRepo>>,
    pub ops: Option<Arc<PgAdminMasterOps>>,
    pub auth_ops: Option<Arc<PgAuthOps>>,
    pub ops_17_21: Option<Arc<PgOps1721>>,
    pub secondary: Option<Arc<PgSecondaryOps>>,
    pub redis: Option<Arc<RedisAdapter>>,
    pub email: Option<Arc<EmailAdapter>>,
}
