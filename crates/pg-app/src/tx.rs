//! Unit of work: one database transaction behind the ports of a context.

use kernel::RepoError;
use pg_shared::audit_tx::{AuditWriteEvent, tulis_audit};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::galat::di;

/// Dropping it without [`PgAppTx::commit`] rolls everything back, the audit row included.
#[derive(Debug)]
pub struct PgAppTx {
    tx: Transaction<'static, Postgres>,
}

impl PgAppTx {
    pub async fn mulai(pool: &PgPool) -> Result<Self, RepoError> {
        Ok(Self {
            tx: pool.begin().await.map_err(di("tx_mulai"))?,
        })
    }

    pub async fn commit(self) -> Result<(), RepoError> {
        self.tx.commit().await.map_err(di("tx_commit"))
    }

    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Append to the hash-chained audit log in this transaction. The chain is locked until the end of the
    /// transaction, so call it last.
    pub async fn audit(&mut self, event: &AuditWriteEvent) -> Result<i64, RepoError> {
        tulis_audit(&mut self.tx, event).await.map_err(di("audit"))
    }
}
