//! Kalender Aceh from a database with the reference seeds: the origin features must equal the tables that used to be
//! written in the code, and drafts must stay out of live cycles. Needs `TEST_DATABASE_URL`; skipped without it.

use chrono::{Datelike, NaiveDate};
use ml_data::calendar::{CalendarScope, load_calendar};
use ml_domain::calendar::CalendarSource;
use ml_features::calendar_index::CalendarIndex;

/// First days in the removed tables, 2024 to 2027.
const RAMADAN: [&str; 4] = ["2024-03-12", "2025-03-01", "2026-02-19", "2027-02-08"];
const IDULFITRI: [&str; 4] = ["2024-04-10", "2025-03-31", "2026-03-21", "2027-03-10"];

fn d(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

async fn pool() -> Option<sqlx::PgPool> {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return None;
    };
    Some(sqlx::PgPool::connect(&url).await.unwrap())
}

#[tokio::test]
async fn origin_features_equal_the_removed_tables() {
    let Some(pool) = pool().await else { return };
    let snapshot = load_calendar(&pool, CalendarScope::Approved).await;
    assert_eq!(
        (snapshot.sumber, &snapshot.peringatan),
        (CalendarSource::Basisdata, &None)
    );
    assert!(snapshot.versi.is_some() && snapshot.hash.as_ref().is_some_and(|h| h.len() == 64));
    let view = CalendarIndex::new(&snapshot).view("1171", &["BRS-MED"]);
    for day in d("2024-02-01").iter_days().take_while(|x| *x < d("2027-03-10")) {
        let f = view.origin(day);
        let next = IDULFITRI.iter().map(|s| d(s)).find(|x| *x >= day).unwrap();
        assert_eq!(
            f.hari_ke_idulfitri,
            ((next - day).num_days() as f64).min(90.0),
            "Idulfitri {day}"
        );
        let puasa = RAMADAN
            .iter()
            .zip(IDULFITRI)
            .any(|(a, b)| (d(a)..d(b)).contains(&day));
        assert_eq!(f.is_ramadan, f64::from(puasa), "Ramadan {day}");
        let year_end = NaiveDate::from_ymd_opt(day.year(), 12, 25).unwrap();
        if day <= year_end {
            assert_eq!(
                f.hari_ke_natal,
                ((year_end - day).num_days() as f64).min(45.0),
                "Natal {day}"
            );
        }
    }
}

#[tokio::test]
async fn drafts_only_reach_the_evaluation() {
    let Some(pool) = pool().await else { return };
    let live = load_calendar(&pool, CalendarScope::Approved).await;
    let evaluation = load_calendar(&pool, CalendarScope::WithDraftDisasters).await;
    // The disaster of November 2025 is seeded as a draft until its decrees are verified.
    assert!(live.phases.is_empty());
    assert!(!evaluation.phases.is_empty());
    assert_eq!(live.events, evaluation.events);
    assert_ne!(live.hash, evaluation.hash);
}
