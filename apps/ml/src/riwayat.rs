//! Log of every training run (`ml_training_runs`): what started it, when, and how it ended.
//!
//! `ml_training_cycles` keeps one row per hour, so a repeated run replaces the earlier one and a failed run leaves none.

use chrono::{DateTime, Utc};
use ml_http::control::CycleRequest;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use crate::config::MlConfig;
use crate::worker::{CycleRun, RunMode, WorkerOptions, run_cycle_once};

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pemicu {
    Jadwal,
    Crawler,
    Manual,
}

impl Pemicu {
    pub fn of(request: &CycleRequest) -> Self {
        if request.terjadwal {
            Self::Jadwal
        } else if request.sumber.is_some() {
            Self::Crawler
        } else {
            Self::Manual
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Jadwal => "JADWAL",
            Self::Crawler => "CRAWLER",
            Self::Manual => "MANUAL",
        }
    }
}

/// Outcome columns of one run.
struct Hasil<'a> {
    status: &'a str,
    cycle_id: Option<&'a str>,
    jumlah_seri: i32,
    pesan: &'a str,
    ringkasan: Value,
}

fn hasil(run: &Result<CycleRun, String>) -> Hasil<'_> {
    match run {
        Ok(CycleRun::Completed(o)) => {
            let regresi = &o.summary.model_metrics["regresi"];
            Hasil {
                status: "BERHASIL",
                cycle_id: Some(&o.summary.cycle_id),
                jumlah_seri: i32::try_from(o.forecasts.len()).unwrap_or(i32::MAX),
                pesan: &o.summary.message,
                ringkasan: json!({ "pemenang": regresi["pemenang"], "mape_median": regresi["mape_median"] }),
            }
        }
        Ok(CycleRun::Skipped { reason }) => {
            Hasil { status: "DILEWATI", cycle_id: None, jumlah_seri: 0, pesan: reason, ringkasan: json!({}) }
        }
        Err(e) => Hasil { status: "GAGAL", cycle_id: None, jumlah_seri: 0, pesan: e, ringkasan: json!({}) },
    }
}

async fn simpan(
    url: &str,
    request: &CycleRequest,
    mulai: DateTime<Utc>,
    run: &Result<CycleRun, String>,
) -> Result<(), sqlx::Error> {
    let h = hasil(run);
    // The newest price used, not the day of the run.
    let harga_sampai = match run {
        Ok(CycleRun::Completed(o)) => o.forecasts.iter().map(|f| f.latest_date).max(),
        _ => None,
    };
    let mut conn = PgConnection::connect(url).await?;
    sqlx::query(
        "INSERT INTO ml_training_runs
             (cycle_id, mulai, selesai, status, pemicu, sumber, dataset, harga_sampai, jumlah_seri, pesan, ringkasan)
         VALUES ($1, $2, GREATEST($2, now()), $3, $4, left($5, 32), left($6, 80), $7, $8, left($9, 1000), $10)",
    )
    .bind(h.cycle_id)
    .bind(mulai)
    .bind(h.status)
    .bind(Pemicu::of(request).as_str())
    .bind(&request.sumber)
    .bind(&request.dataset)
    .bind(harga_sampai)
    .bind(h.jumlah_seri)
    .bind(h.pesan)
    .bind(h.ringkasan)
    .execute(&mut conn)
    .await?;
    conn.close().await
}

/// Run one cycle and log it. A log that cannot be written never fails the training.
pub async fn run_cycle_logged(
    cfg: &MlConfig,
    opts: &WorkerOptions,
    request: &CycleRequest,
) -> Result<CycleRun, String> {
    let mulai = Utc::now();
    let run = run_cycle_once(cfg, opts).await;
    if opts.mode == RunMode::Live
        && !cfg.database_url.is_empty()
        && let Err(e) = simpan(cfg.database_url.expose(), request, mulai, &run).await
    {
        tracing::warn!(error = %e, "riwayat pelatihan tidak tersimpan");
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trigger_comes_from_the_request_and_a_caller_cannot_claim_the_schedule() {
        let baca = |s: &str| serde_json::from_str::<CycleRequest>(s).unwrap();
        assert_eq!(Pemicu::of(&baca("{}")), Pemicu::Manual);
        assert_eq!(Pemicu::of(&baca(r#"{"terjadwal":true}"#)), Pemicu::Manual);
        assert_eq!(Pemicu::of(&baca(r#"{"sumber":"SP2KP"}"#)), Pemicu::Crawler);
        assert_eq!(Pemicu::of(&CycleRequest { terjadwal: true, ..CycleRequest::default() }), Pemicu::Jadwal);
    }

    #[test]
    fn a_failed_or_skipped_run_keeps_its_reason() {
        let gagal = Err("kredensial S3/R2 wajib lengkap".to_string());
        assert_eq!((hasil(&gagal).status, hasil(&gagal).pesan), ("GAGAL", "kredensial S3/R2 wajib lengkap"));
        let lewat = Ok(CycleRun::Skipped { reason: "belum ada data".into() });
        assert_eq!((hasil(&lewat).status, hasil(&lewat).cycle_id), ("DILEWATI", None));
    }
}
