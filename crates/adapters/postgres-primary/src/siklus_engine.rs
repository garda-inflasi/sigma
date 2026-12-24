//! Measures the active `aturan_siklus` rules and stores the cycle they lead to.
//!
//! The only writer of `siklus_ekonomi`: the scheduled job, the outbox consumer, and the manual HTTP
//! evaluation all call [`evaluate`]. Runs for one region wait for each other on an advisory lock.

use chrono::{DateTime, TimeDelta, Utc};
use ::domain::siklus::{AturanSiklus, HasilAturan, Indikator, KodeSiklus, SiklusAktif, format_angka, putuskan};
use kernel::KernelError;
use serde_json::Value;
use sqlx::{PgConnection, Row};

/// Region of the scheduled evaluation: the province of Aceh.
pub(crate) const DEFAULT_WILAYAH: &str = "11";

/// Alerts written by the ML bridge do not count: only operational data may change the official cycle.
const ML_ALERT_SOURCE: &str = "Pipeline ML";

#[derive(Debug, Clone)]
pub(crate) struct Evaluation {
    pub sebelumnya: Option<KodeSiklus>,
    /// `None` when the run was skipped and no cycle is active.
    pub siklus: Option<KodeSiklus>,
    pub berubah: bool,
    pub alasan: Value,
    pub ringkasan: String,
}

fn db(ctx: &'static str) -> impl Fn(sqlx::Error) -> KernelError {
    move |e| {
        tracing::error!(context = ctx, error = %e, "evaluasi siklus gagal");
        KernelError::Internal(format!("evaluasi siklus gagal ({ctx})"))
    }
}

/// Run one evaluation inside the caller's transaction.
///
/// A rule that cannot be measured fails the whole run: "unknown" must never read as "not triggered",
/// which could release a cycle that is still going on. Without active rules nothing changes.
pub(crate) async fn evaluate(conn: &mut PgConnection, wilayah: &str) -> Result<Evaluation, KernelError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('garda.siklus.evaluasi.' || $1, 0))")
        .bind(wilayah)
        .execute(&mut *conn)
        .await
        .map_err(db("kunci"))?;

    let current = sqlx::query(
        "SELECT id, siklus::text AS siklus, mulai_pada, pulih_sejak FROM siklus_ekonomi
          WHERE wilayah_kode = $1 AND akhir_pada IS NULL
          ORDER BY mulai_pada DESC LIMIT 1 FOR UPDATE",
    )
    .bind(wilayah)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db("siklus_aktif"))?
    .map(|r| {
        let aktif = SiklusAktif {
            siklus: KodeSiklus::from_db_str(r.get("siklus")),
            pulih_sejak: r.get("pulih_sejak"),
        };
        (r.get::<i64, _>("id"), r.get::<DateTime<Utc>, _>("mulai_pada"), aktif)
    });
    let sebelumnya = current.map(|(_, _, a)| a.siklus);
    let skipped = |ringkasan: String| Evaluation {
        sebelumnya,
        siklus: sebelumnya,
        berubah: false,
        alasan: serde_json::json!({ "ringkasan": ringkasan, "pemicu": [], "ditekan": [] }),
        ringkasan,
    };

    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM provinsi WHERE kode = $1)")
        .bind(wilayah)
        .fetch_one(&mut *conn)
        .await
        .map_err(db("wilayah"))?;
    if !known {
        return Ok(skipped(format!("Evaluasi dilewati: wilayah {wilayah} belum ada di master provinsi.")));
    }
    let rules = load_rules(conn).await?;
    if rules.is_empty() {
        return Ok(skipped(
            "Evaluasi dilewati: tidak ada aturan penentuan siklus yang aktif; siklus tidak diubah.".into(),
        ));
    }

    // One clock for all instances, and for every row written below.
    let now: DateTime<Utc> =
        sqlx::query_scalar("SELECT clock_timestamp()").fetch_one(&mut *conn).await.map_err(db("jam"))?;
    let mut results = Vec::with_capacity(rules.len());
    for rule in rules {
        results.push(measure(conn, wilayah, rule, now).await?);
    }

    let decision = putuskan(now, current.map(|(_, _, a)| a), &results);
    let alasan = serde_json::to_value(&decision.alasan)
        .map_err(|e| KernelError::Internal(format!("alasan siklus tidak dapat disusun: {e}")))?;

    if decision.ganti {
        let mut at = now;
        if let Some((id, started, _)) = current {
            // `chk_siklus_ekonomi_rentang` needs the end to be after the start.
            at = at.max(started + TimeDelta::microseconds(1));
            sqlx::query("UPDATE siklus_ekonomi SET akhir_pada = $2, pulih_sejak = NULL WHERE id = $1")
                .bind(id)
                .bind(at)
                .execute(&mut *conn)
                .await
                .map_err(db("tutup"))?;
        }
        sqlx::query(
            "INSERT INTO siklus_ekonomi (wilayah_kode, siklus, mulai_pada, otomatis, alasan, penilaian, dinilai_pada)
             VALUES ($1, $2::siklus, $3, true, $4, $4, $3)",
        )
        .bind(wilayah)
        .bind(decision.siklus.as_db_str())
        .bind(at)
        .bind(&alasan)
        .execute(&mut *conn)
        .await
        .map_err(db("buka"))?;
    } else if let Some((id, ..)) = current {
        // `alasan` stays the reason the cycle started; what holds it now goes beside it.
        sqlx::query("UPDATE siklus_ekonomi SET pulih_sejak = $2, penilaian = $3, dinilai_pada = $4 WHERE id = $1")
            .bind(id)
            .bind(decision.pulih_sejak)
            .bind(&alasan)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(db("penilaian"))?;
    }

    Ok(Evaluation {
        sebelumnya,
        siklus: Some(decision.siklus),
        berubah: decision.ganti,
        alasan,
        ringkasan: decision.alasan.ringkasan,
    })
}

async fn load_rules(conn: &mut PgConnection) -> Result<Vec<AturanSiklus>, KernelError> {
    let rows = sqlx::query(
        "SELECT id, kode, siklus::text AS siklus, indikator, jenis_ews::text AS jenis_ews,
                severity_min::text AS severity_min, jumlah_min, ambang, prioritas, pulih_jam
           FROM aturan_siklus WHERE aktif",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db("aturan"))?;

    rows.into_iter()
        .map(|r| {
            let kode: String = r.get("kode");
            let indikator: String = r.get("indikator");
            let indikator = match (
                indikator.as_str(),
                r.get::<Option<String>, _>("jenis_ews"),
                r.get::<Option<String>, _>("severity_min"),
                r.get::<Option<i32>, _>("jumlah_min"),
                r.get::<Option<f64>, _>("ambang"),
            ) {
                ("ALERT_EWS", Some(jenis), Some(severity_min), Some(jumlah_min), _) => {
                    Indikator::AlertEws { jenis, severity_min, jumlah_min }
                }
                ("UTILISASI_STOK", _, _, _, Some(ambang)) => Indikator::UtilisasiStok { ambang },
                _ => {
                    return Err(KernelError::Internal(format!(
                        "aturan siklus {kode}: indikator {indikator} tidak didukung atau parameternya kosong"
                    )));
                }
            };
            Ok(AturanSiklus {
                id: r.get("id"),
                kode,
                siklus: KodeSiklus::from_db_str(r.get("siklus")),
                indikator,
                prioritas: r.get("prioritas"),
                pulih_jam: r.get("pulih_jam"),
            })
        })
        .collect()
}

async fn measure(
    conn: &mut PgConnection,
    wilayah: &str,
    aturan: AturanSiklus,
    now: DateTime<Utc>,
) -> Result<HasilAturan, KernelError> {
    match &aturan.indikator {
        Indikator::AlertEws { jenis, severity_min, .. } => {
            // The window count covers all matches; only five codes are kept as examples.
            let rows = sqlx::query(
                "SELECT count(*) OVER () AS jumlah, COALESCE(a.kode, a.id::text) AS rujukan
                   FROM ews_alert a JOIN kabupaten k ON k.kode = a.kabupaten_kode
                  WHERE k.provinsi_kode = $1 AND a.jenis = $2::jenis_ews AND a.status <> 'SELESAI'::status_ews
                    AND a.severity >= $3::severity AND a.sumber <> $4
                  ORDER BY a.severity DESC, a.dibuat_pada DESC, a.id DESC LIMIT 5",
            )
            .bind(wilayah)
            .bind(jenis)
            .bind(severity_min)
            .bind(ML_ALERT_SOURCE)
            .fetch_all(&mut *conn)
            .await
            .map_err(db("ukur_alert"))?;
            let jumlah = rows.first().map_or(0, |r| r.get::<i64, _>("jumlah"));
            let rujukan = rows.iter().map(|r| r.get("rujukan")).collect();
            Ok(HasilAturan { aturan, nilai: Some(jumlah as f64), rujukan, rincian: String::new() })
        }
        Indikator::UtilisasiStok { .. } => {
            // Same definition as the dashboard KPI: sound lots in operational facilities.
            let row = sqlx::query(
                "WITH fasilitas AS (
                     SELECT c.id, c.kapasitas_ton
                       FROM cold_storage c JOIN kabupaten k ON k.kode = c.kabupaten_kode
                      WHERE k.provinsi_kode = $1 AND c.status = 'OPERASIONAL'
                 )
                 SELECT (SELECT COALESCE(SUM(kapasitas_ton), 0)::float8 FROM fasilitas) AS kapasitas,
                        (SELECT COALESCE(SUM(s.volume_ton), 0)::float8
                           FROM stok_cold_storage s JOIN fasilitas f ON f.id = s.cold_storage_id
                          WHERE s.status <> 'HABIS' AND s.masuk_pada <= $2 AND s.kedaluwarsa_pada > $2) AS terisi",
            )
            .bind(wilayah)
            .bind(now)
            .fetch_one(&mut *conn)
            .await
            .map_err(db("ukur_stok"))?;
            let (kapasitas, terisi): (f64, f64) = (row.get("kapasitas"), row.get("terisi"));
            let (nilai, rincian) = if kapasitas > 0.0 {
                // Multiply first: 450 of 500 tons must be exactly 90%.
                let rincian = format!("{} dari {} ton", format_angka(terisi), format_angka(kapasitas));
                (Some(100.0 * terisi / kapasitas), rincian)
            } else {
                (None, "tidak ada fasilitas cold storage operasional".into())
            };
            Ok(HasilAturan { aturan, nilai, rujukan: Vec::new(), rincian })
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Runs in one transaction that is rolled back, so it leaves nothing behind.
    #[tokio::test]
    async fn stored_cycle_follows_alerts_stock_and_recovery_time_pg() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("SKIP: TEST_DATABASE_URL not set");
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let run = async |tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, sql: &'static str| {
            sqlx::query(sql).execute(&mut **tx).await.unwrap();
        };
        run(&mut tx, "UPDATE ews_alert SET status = 'SELESAI'").await;
        run(&mut tx, "UPDATE stok_cold_storage SET status = 'HABIS'").await;
        run(&mut tx, "DELETE FROM siklus_ekonomi WHERE wilayah_kode = '11'").await;

        let first = evaluate(&mut tx, "11").await.unwrap();
        assert_eq!((first.sebelumnya, first.siklus, first.berubah), (None, Some(KodeSiklus::Normal), true));

        // An alert of the ML bridge does not count, the same alert from the rule engine does.
        run(
            &mut tx,
            "UPDATE ews_alert SET status = 'BARU', penutupan = NULL, jenis = 'LONJAKAN_HARGA', severity = 'KRITIS', sumber = 'Pipeline ML'
              WHERE id = (SELECT a.id FROM ews_alert a JOIN kabupaten k ON k.kode = a.kabupaten_kode
                           WHERE k.provinsi_kode = '11' ORDER BY a.id LIMIT 1)",
        )
        .await;
        assert!(!evaluate(&mut tx, "11").await.unwrap().berubah);
        run(&mut tx, "UPDATE ews_alert SET sumber = 'Rule engine EWS' WHERE status = 'BARU'").await;
        let pressure = evaluate(&mut tx, "11").await.unwrap();
        assert_eq!(pressure.siklus, Some(KodeSiklus::Tekanan));
        assert_eq!(pressure.ringkasan, "Berpindah dari NORMAL ke TEKANAN: 1 alert LONJAKAN_HARGA ≥ SIAGA.");
        assert_eq!(pressure.alasan["pemicu"][0]["rujukan"].as_array().map(Vec::len), Some(1));

        // More alerts while the cycle goes on: the current assessment follows, the opening reason does not.
        run(
            &mut tx,
            "UPDATE ews_alert SET status = 'BARU', penutupan = NULL, jenis = 'ANOMALI_CUACA', severity = 'KRITIS', sumber = 'Rule engine EWS'
              WHERE id = (SELECT a.id FROM ews_alert a JOIN kabupaten k ON k.kode = a.kabupaten_kode
                           WHERE k.provinsi_kode = '11' AND a.status = 'SELESAI' ORDER BY a.id LIMIT 1)",
        )
        .await;
        assert!(!evaluate(&mut tx, "11").await.unwrap().berubah);
        let (awal, kini, dinilai): (i32, i32, bool) = sqlx::query_as(
            "SELECT jsonb_array_length(alasan->'pemicu'), jsonb_array_length(penilaian->'pemicu'), dinilai_pada > mulai_pada
               FROM siklus_ekonomi WHERE wilayah_kode = '11' AND akhir_pada IS NULL",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((awal, kini, dinilai), (1, 2, true));

        // Full storage alone means surplus, but only after the recovery time of TEKANAN.
        run(&mut tx, "UPDATE ews_alert SET status = 'SELESAI'").await;
        run(
            &mut tx,
            "UPDATE stok_cold_storage s SET status = 'AKTIF', masuk_pada = now() - interval '1 day',
                    kedaluwarsa_pada = now() + interval '9 days',
                    volume_ton = (SELECT sum(kapasitas_ton) FROM cold_storage WHERE status = 'OPERASIONAL')
              WHERE s.id = (SELECT x.id FROM stok_cold_storage x JOIN cold_storage c ON c.id = x.cold_storage_id
                             WHERE c.status = 'OPERASIONAL' ORDER BY x.id LIMIT 1)",
        )
        .await;
        let waiting = evaluate(&mut tx, "11").await.unwrap();
        assert!(!waiting.berubah && waiting.ringkasan.contains("menunggu masa pulih selesai"), "{}", waiting.ringkasan);
        run(&mut tx, "UPDATE siklus_ekonomi SET pulih_sejak = now() - interval '49 hours' WHERE akhir_pada IS NULL").await;
        assert_eq!(evaluate(&mut tx, "11").await.unwrap().siklus, Some(KodeSiklus::Surplus));

        // Without rules or without the region nothing is concluded.
        run(&mut tx, "UPDATE aturan_siklus SET aktif = false").await;
        let skipped = evaluate(&mut tx, "11").await.unwrap();
        assert_eq!((skipped.siklus, skipped.berubah), (Some(KodeSiklus::Surplus), false));
        assert!(!evaluate(&mut tx, "99").await.unwrap().berubah);

        let history: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT siklus::text, otomatis, akhir_pada IS NULL FROM siklus_ekonomi WHERE wilayah_kode = '11' ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        let expected = [("NORMAL", false), ("TEKANAN", false), ("SURPLUS", true)];
        assert_eq!(history, expected.map(|(s, active)| (s.to_string(), true, active)));
        tx.rollback().await.unwrap();
    }
}
