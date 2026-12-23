//! Reads Kalender Aceh for a cycle: approved events and the phases of approved disasters, with the calendar version
//! and a hash of exactly what was read.

use std::sync::Mutex;

use ml_domain::calendar::{CalendarEvent, CalendarSnapshot, CalendarSource, DisasterPhase, DisasterStage};
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::artifact_store::sha256_hex;

/// Last snapshot this process read, for a cycle in which the calendar cannot be read.
static LAST_GOOD: Mutex<Option<CalendarSnapshot>> = Mutex::new(None);

/// What to read besides approved rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarScope {
    /// Approved rows only: every live cycle.
    #[default]
    Approved,
    /// Also drafts of disasters. Only for the read-only evaluation, which must judge a treatment before anybody
    /// approves the data behind it.
    WithDraftDisasters,
}

async fn read(pool: &PgPool, scope: CalendarScope) -> Result<CalendarSnapshot, sqlx::Error> {
    let drafts = scope == CalendarScope::WithDraftDisasters;
    // One snapshot of the database, so the version belongs to the rows.
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let versi: i64 = sqlx::query_scalar("SELECT versi FROM public.kalender_versi WHERE id = 1")
        .fetch_one(&mut *tx)
        .await?;
    let events = sqlx::query(
        r#"
        SELECT p.seri_kode, p.nama, p.kategori, p.hari_libur, p.tanggal_mulai, p.tanggal_selesai, p.diketahui_pada,
               ARRAY(SELECT w.kabupaten_kode::text FROM public.kalender_peristiwa_wilayah w
                      WHERE w.peristiwa_id = p.id ORDER BY 1) AS kabupaten,
               ARRAY(SELECT k.komoditas_kode::text FROM public.kalender_peristiwa_komoditas k
                      WHERE k.peristiwa_id = p.id ORDER BY 1) AS komoditas
          FROM public.kalender_peristiwa p
         WHERE p.status = 'DISETUJUI' AND p.kategori <> 'BENCANA' AND p.tanggal_selesai IS NOT NULL
         ORDER BY p.tanggal_mulai, p.seri_kode, p.kode
        "#,
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|r| {
        Ok(CalendarEvent {
            seri: r.try_get("seri_kode")?,
            nama: r.try_get("nama")?,
            kategori: r.try_get("kategori")?,
            hari_libur: r.try_get("hari_libur")?,
            mulai: r.try_get("tanggal_mulai")?,
            selesai: r.try_get("tanggal_selesai")?,
            diketahui: r.try_get("diketahui_pada")?,
            kabupaten: r.try_get("kabupaten")?,
            komoditas: r.try_get("komoditas")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let phases = sqlx::query(
        r#"
        SELECT p.seri_kode, p.tanggal_mulai AS bencana_mulai, f.kabupaten_kode, f.fase, f.mulai, f.selesai,
               GREATEST(f.diketahui_pada, p.diketahui_pada) AS diketahui_pada
          FROM public.kalender_bencana_fase f JOIN public.kalender_peristiwa p ON p.id = f.bencana_id
         WHERE p.status = 'DISETUJUI' OR ($1 AND p.status IN ('DRAF', 'DIAJUKAN'))
         ORDER BY p.tanggal_mulai, p.seri_kode, f.kabupaten_kode, f.mulai
        "#,
    )
    .bind(drafts)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .filter_map(|r| {
        let row = || -> Result<Option<DisasterPhase>, sqlx::Error> {
            let fase: String = r.try_get("fase")?;
            Ok(match DisasterStage::parse(&fase) {
                Some(fase) => Some(DisasterPhase {
                    bencana: r.try_get("seri_kode")?,
                    bencana_mulai: r.try_get("bencana_mulai")?,
                    kabupaten: r.try_get("kabupaten_kode")?,
                    fase,
                    mulai: r.try_get("mulai")?,
                    selesai: r.try_get("selesai")?,
                    diketahui: r.try_get("diketahui_pada")?,
                }),
                None => None,
            })
        };
        row().transpose()
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    tx.commit().await?;
    let hash = serde_json::to_vec(&(&events, &phases))
        .ok()
        .map(|b| sha256_hex(&b));
    let peringatan = events
        .is_empty()
        .then(|| "Kalender Aceh kosong; fitur hari besar tidak dipakai pada siklus ini".to_string());
    Ok(CalendarSnapshot {
        events,
        phases,
        versi: Some(versi),
        hash,
        sumber: CalendarSource::Basisdata,
        peringatan,
    })
}

/// The snapshot to use when reading failed: the last good one, else an empty one. Both say so.
fn fallback(last: Option<CalendarSnapshot>, alasan: &str) -> CalendarSnapshot {
    match last {
        Some(s) => CalendarSnapshot {
            peringatan: Some(format!(
                "Kalender Aceh tidak terbaca ({alasan}); dipakai salinan terakhir versi {}",
                s.versi.unwrap_or_default()
            )),
            sumber: CalendarSource::SalinanTerakhir,
            ..s
        },
        None => CalendarSnapshot {
            peringatan: Some(format!(
                "Kalender Aceh tidak terbaca ({alasan}) dan belum ada salinan; fitur hari besar tidak dipakai"
            )),
            ..CalendarSnapshot::default()
        },
    }
}

/// Loads the calendar once for a cycle. Never fails: an unreadable calendar falls back to the last good copy of
/// this process and carries a warning.
pub async fn load_calendar(pool: &PgPool, scope: CalendarScope) -> CalendarSnapshot {
    match read(pool, scope).await {
        Ok(s) => {
            if scope == CalendarScope::Approved
                && let Ok(mut last) = LAST_GOOD.lock()
            {
                *last = Some(s.clone());
            }
            s
        }
        Err(e) => {
            tracing::warn!(error = %e, "Kalender Aceh tidak terbaca");
            let last = LAST_GOOD.lock().ok().and_then(|l| l.clone());
            fallback(last, "basis data gagal dibaca")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_calendar_uses_the_last_copy_and_says_so() {
        let baik = CalendarSnapshot {
            versi: Some(7),
            hash: Some("abc".into()),
            sumber: CalendarSource::Basisdata,
            ..CalendarSnapshot::default()
        };
        let s = fallback(Some(baik), "uji");
        assert_eq!(
            (s.versi, s.hash.as_deref(), s.sumber),
            (Some(7), Some("abc"), CalendarSource::SalinanTerakhir)
        );
        assert!(s.peringatan.unwrap().contains("versi 7"));
        let kosong = fallback(None, "uji");
        assert_eq!((kosong.versi, kosong.sumber), (None, CalendarSource::Kosong));
        assert!(kosong.peringatan.is_some());
    }

    #[tokio::test]
    async fn a_dead_database_does_not_fail_the_cycle() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(200))
            .connect_lazy("postgres://x:x@127.0.0.1:1/x")
            .unwrap();
        let s = load_calendar(&pool, CalendarScope::Approved).await;
        assert!(s.peringatan.is_some() && s.events.is_empty());
    }
}
