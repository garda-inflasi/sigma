//! Prediction read queries reading exclusively from `app.v_prediksi_live` (`WHERE NOT is_synthetic`).

use kernel::KernelError;
use sqlx::PgPool;

/// Read live (non-synthetic) prediction count via cross-schema contract view `app.v_prediksi_live`.
pub async fn count_live_predictions(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM app.v_prediksi_live")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count app.v_prediksi_live gagal: {e}")))
}
