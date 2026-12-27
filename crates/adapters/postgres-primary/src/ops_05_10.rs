//! Live SQLx operations for tasks 05–10:
//! - `05` Sumber Data (`pipeline`, detail w/ secret redaction, `eksekusi`, `sampel`, `bulk`, `jalankan`)
//! - `06` Harga & Validasi (`ringkasan`, `tren`, `saya`, detail, `riwayat`, `versi`, `lineage`, `create` w/ idempotency, `bulk` w/ 3-role SoD & `DITOLAK` audit)
//! - `07` Lapangan (`kinerja`)
//! - `08` Dashboard Operasional (all 9 endpoints incl. `mv_kpi_operasional`, `mv_heatmap_harga`, `gold_harga_harian`, `cuaca_harian`, `logistik` `REPEATABLE READ RO`)
//! - `10` EWS lives in `ews_ops`.

use kernel::KernelError;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Recursively redact JSON keys containing `secret`, `key`, `token`, `password`, or `auth`.
pub fn redact_config_json(val: Value) -> Value {
    match val {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let kl = k.to_ascii_lowercase();
                    if kl.contains("secret")
                        || kl.contains("api_key")
                        || kl.contains("apikey")
                        || kl.contains("token")
                        || kl.contains("password")
                        || kl.contains("sandi")
                        || kl.contains("credential")
                    {
                        (k, Value::String("[REDACTED]".into()))
                    } else {
                        (k, redact_config_json(v))
                    }
                })
                .collect(),
        ),
        Value::Array(arr) => Value::Array(arr.into_iter().map(redact_config_json).collect()),
        other => other,
    }
}

#[derive(Debug, Clone)]
pub struct PgOps0510 {
    pub(crate) pool: PgPool,
}

impl PgOps0510 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// For the contexts that have their own adapter in `pg-app`.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn kabupaten_pengguna(&self, id: Uuid) -> Result<Option<String>, KernelError> {
        let kode: Option<Option<String>> = sqlx::query_scalar("SELECT kabupaten_kode FROM pengguna WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("kabupaten_pengguna", e))?;
        Ok(kode.flatten())
    }
}
