//! Shared live dependency handle injected via Axum `Extension` for `http-api` endpoints.

use std::path::PathBuf;
use std::sync::Arc;

use email_adapter::EmailAdapter;
use geoip::GeoIpAdapter;
use harga::application::HargaUseCases;
use identity::application::IdentitasUseCases;
use lapangan::application::LapanganUseCases;
use notifikasi::application::NotifikasiUseCases;
use llm_claude::ClaudeBriefAdapter;
use object_store_adapter::S3ArchiveReader;
use passkey_adapter::PasskeyAdapter;
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{PgAdminMasterOps, PgAuthOps, PgDomainRepo, PgG1Repo, PgMedallionOps, PgOps0510, PgOps1116, PgOps1721, PgSecondaryOps};
use redis_adapter::RedisAdapter;
use routing_valhalla::ValhallaAdapter;
use security::jwt::JwtManager;
use security::keyring::Keyring;
use sso_oidc::SsoOidcAdapter;
use tokio::sync::broadcast;
use webpush::WebPushAdapter;

use crate::ml_client::MlServiceClient;

#[derive(Debug, Clone, Default)]
#[deprecated(
    note = "Gunakan State<AppState> + FromRef; lihat docs/refactors/05-fnd-infra-clients-and-appstate.md"
)]
pub struct G1LiveDeps {
    /// Application served: decides how long a session lives and which refresh tokens are accepted.
    pub klien: Klien,
    pub pg: Option<Arc<PgG1Repo>>,
    pub domain: Option<Arc<PgDomainRepo>>,
    pub auth_ops: Option<Arc<PgAuthOps>>,
    pub master_ops: Option<Arc<PgAdminMasterOps>>,
    pub harga: Option<HargaUseCases>,
    pub lapangan: Option<LapanganUseCases>,
    pub identitas: Option<IdentitasUseCases>,
    pub notifikasi: Option<NotifikasiUseCases>,
    pub ops_05_10: Option<Arc<PgOps0510>>,
    pub ops_11_16: Option<Arc<PgOps1116>>,
    pub ops_17_21: Option<Arc<PgOps1721>>,
    pub secondary: Option<Arc<PgSecondaryOps>>,
    pub medallion: Option<Arc<PgMedallionOps>>,
    pub redis: Option<Arc<RedisAdapter>>,
    pub jwt: Option<Arc<JwtManager>>,
    pub keyring: Option<Arc<Keyring>>,
    pub email: Option<Arc<EmailAdapter>>,
    pub sso: Option<Arc<SsoOidcAdapter>>,
    pub passkey: Option<Arc<PasskeyAdapter>>,
    pub geoip: Option<Arc<GeoIpAdapter>>,
    pub s3: Option<Arc<S3ArchiveReader>>,
    pub ml_client: Option<Arc<MlServiceClient>>,
    pub valhalla: Option<Arc<ValhallaAdapter>>,
    pub claude: Option<Arc<ClaudeBriefAdapter>>,
    pub webpush: Option<Arc<WebPushAdapter>>,
    pub upload_dir: Option<PathBuf>,
    pub ews_tx: Option<broadcast::Sender<String>>,
    pub ml_jobs_tx: Option<broadcast::Sender<String>>,
}
