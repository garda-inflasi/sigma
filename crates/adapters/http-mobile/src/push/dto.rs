use std::fmt;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, ToSchema)]
pub struct TokenPushReq {
    /// Token dari Firebase Messaging, juga di iOS.
    pub token: String,
    #[schema(example = "android")]
    pub platform: String,
    /// Sama dengan header `X-Device-Id`.
    pub device_id: Uuid,
    /// `TUGAS_BARU`, `TUGAS_TENGGAT`, `HARGA_DITOLAK`, `HARGA_KONFLIK`, `KODE_ETIK_BARU`; kosong berarti semua.
    #[serde(default)]
    #[schema(example = json!(["TUGAS_TENGGAT", "HARGA_DITOLAK"]))]
    pub topik: Vec<String>,
}

impl fmt::Debug for TokenPushReq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenPushReq")
            .field("device_id", &self.device_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PerangkatPushDto {
    /// Simpan untuk `DELETE /v1/devices/push-token/{id}`.
    pub id: Uuid,
}
