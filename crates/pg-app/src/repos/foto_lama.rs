//! Photos by age, for the job that removes old ones.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::RepoError;
use lapangan::application::ports::outbound::FotoLama;
use pg_shared::audit_tx::AuditWriteEvent;
use serde_json::json;

use crate::PgAppTx;
use crate::galat::di;
use crate::repos::lapangan::PgLapangan;

#[async_trait]
impl FotoLama for PgLapangan {
    async fn sebelum(
        &self,
        sebelum: DateTime<Utc>,
        setelah: i64,
        batas: i64,
    ) -> Result<Vec<(i64, String)>, RepoError> {
        let baris = sqlx::query!(
            "SELECT l.id, l.lokasi_objek
               FROM lampiran_entri l
               JOIN entri_harga e ON e.id = l.entri_id
              WHERE l.dibuat_pada < $1 AND l.id > $2 AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI', 'DITOLAK')
              ORDER BY l.id LIMIT $3",
            sebelum,
            setelah,
            batas
        )
        .fetch_all(self.pool())
        .await
        .map_err(di("foto_lama"))?;
        Ok(baris.into_iter().map(|b| (b.id, b.lokasi_objek)).collect())
    }

    async fn lupakan(&self, ids: &[i64], sebelum: DateTime<Utc>) -> Result<(), RepoError> {
        let mut tx = PgAppTx::mulai(self.pool()).await?;
        sqlx::query!("DELETE FROM lampiran_entri WHERE id = ANY($1)", ids)
            .execute(tx.conn())
            .await
            .map_err(di("foto_lama_hapus"))?;
        let event = AuditWriteEvent {
            metadata: Some(json!({ "lebih_lama_dari": sebelum.to_rfc3339(), "lampiran": ids })),
            ..AuditWriteEvent::baru(
                None,
                "FOTO_RETENSI",
                "lampiran_entri",
                format!("{} foto", ids.len()),
            )
        };
        tx.audit(&event).await?;
        tx.commit().await
    }
}
