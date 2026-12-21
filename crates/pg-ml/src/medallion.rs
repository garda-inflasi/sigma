//! Medallion bronze/silver/gold SQL adapter reading web prices strictly via `ml.v_raw_harga`.

use chrono::NaiveDate;
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawHargaRow {
    pub id: i64,
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub pasar_id: String,
    pub tipe: String,
    pub harga: i32,
    pub tanggal: NaiveDate,
}

/// Read validated/published price entries from the cross-schema view `ml.v_raw_harga`
/// (avoids coupling `pg-ml` directly to `pg-app` write tables).
pub async fn read_raw_harga_since(
    pool: &PgPool,
    since: Option<NaiveDate>,
    limit: i64,
) -> Result<Vec<RawHargaRow>, KernelError> {
    let rows = sqlx::query(
        "SELECT id, komoditas_kode, kabupaten_kode, pasar_id, tipe, harga, tanggal
           FROM ml.v_raw_harga
          WHERE ($1::date IS NULL OR tanggal >= $1)
          ORDER BY tanggal ASC, id ASC
          LIMIT $2",
    )
    .bind(since)
    .bind(limit.clamp(1, 50_000))
    .fetch_all(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("query ml.v_raw_harga gagal: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| RawHargaRow {
            id: r.get("id"),
            komoditas_kode: r.get("komoditas_kode"),
            kabupaten_kode: r.get("kabupaten_kode"),
            pasar_id: r.get("pasar_id"),
            tipe: r.get("tipe"),
            harga: r.get("harga"),
            tanggal: r.get("tanggal"),
        })
        .collect())
}
