//! Field work: enumerator performance.

use kernel::KernelError;
use serde_json::Value;

use crate::ops_05_10::PgOps0510;
use crate::ops_secondary::CakupanPeran;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

impl PgOps0510 {
    /// Entries and tasks per enumerator within the scope.
    pub async fn lapangan_kinerja(&self, cakupan: &CakupanPeran) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT jsonb_strip_nulls(to_jsonb(k)) FROM kinerja_petugas k
              WHERE $1 OR k.kabupaten_kode = $2 OR k.petugas_id = $3
              ORDER BY k.total_entri DESC, k.nama_petugas",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("kinerja_petugas", e))
    }
}
