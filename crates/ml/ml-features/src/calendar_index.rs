//! Calendar and disaster features from Kalender Aceh, read as of a day.
//!
//! Every question carries the day it is asked on (`asof`), and only rows known by then answer it: a holiday
//! announced last October can be used today for a target next month, a disaster cannot be seen before it struck,
//! and an extended phase not before the extension was decided.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use ml_domain::calendar::{CalendarEvent, CalendarSnapshot, DisasterPhase, DisasterStage, seri};

/// Days over which the run-up to a big day and its aftermath fade.
const RAMP_DAYS: f64 = 14.0;
/// Days either side of a target whose days off are counted.
const LIBUR_WINDOW_DAYS: i64 = 3;
/// Longest time since a disaster struck that still tells days apart.
const MAX_DISASTER_DAYS: i64 = 365;

/// Calendar features of the target day of a forecast, filled per horizon.
pub const TARGET_FEATURES: [&str; 7] = [
    "kal_t_menjelang",
    "kal_t_sesudah",
    "kal_t_beda_menjelang",
    "kal_t_ramadan",
    "kal_t_meugang",
    "kal_t_maulid",
    "kal_t_libur",
];

/// Calendar features of the forecast origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OriginFeatures {
    /// Monday 0 to Sunday 6.
    pub hari_minggu: f64,
    pub hari_ke_idulfitri: f64,
    pub is_ramadan: f64,
    pub hari_ke_natal: f64,
    pub hari_ke_tahun_baru: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Occurrence {
    mulai: NaiveDate,
    selesai: NaiveDate,
    diketahui: NaiveDate,
}

impl Occurrence {
    fn covers(&self, day: NaiveDate) -> bool {
        (self.mulai..=self.selesai).contains(&day)
    }
}

/// The events that concern one commodity in one regency, by role and sorted by first day.
#[derive(Debug, Clone, Default)]
pub struct CalendarView {
    idulfitri: Vec<Occurrence>,
    ramadan: Vec<Occurrence>,
    natal: Vec<Occurrence>,
    tahun_baru: Vec<Occurrence>,
    meugang: Vec<Occurrence>,
    maulid: Vec<Occurrence>,
    libur: Vec<Occurrence>,
    /// First days of Ramadan, Idulfitri and Iduladha.
    besar: Vec<Occurrence>,
}

/// Days until the next known occurrence on or after `day`, at most `cap`; `NaN` when the series is unknown.
fn days_to(list: &[Occurrence], day: NaiveDate, asof: NaiveDate, cap: f64) -> f64 {
    if list.is_empty() {
        return f64::NAN;
    }
    let from = list.partition_point(|o| o.mulai < day);
    list[from..]
        .iter()
        .find(|o| o.diketahui <= asof)
        .map_or(cap, |o| ((o.mulai - day).num_days() as f64).min(cap))
}

fn days_since(list: &[Occurrence], day: NaiveDate, asof: NaiveDate) -> Option<f64> {
    let to = list.partition_point(|o| o.mulai <= day);
    list[..to]
        .iter()
        .rev()
        .find(|o| o.diketahui <= asof)
        .map(|o| (day - o.mulai).num_days() as f64)
}

fn inside(list: &[Occurrence], day: NaiveDate, asof: NaiveDate) -> bool {
    let to = list.partition_point(|o| o.mulai <= day);
    // Occurrences of one series are months apart: the last few starts are enough.
    list[..to]
        .iter()
        .rev()
        .take(4)
        .any(|o| o.diketahui <= asof && o.covers(day))
}

impl CalendarView {
    /// Features of day `day`, asked on `day` itself.
    pub fn origin(&self, day: NaiveDate) -> OriginFeatures {
        let ramadan = if self.ramadan.is_empty() {
            f64::NAN
        } else {
            f64::from(inside(&self.ramadan, day, day))
        };
        OriginFeatures {
            hari_minggu: f64::from(day.weekday().num_days_from_monday()),
            hari_ke_idulfitri: days_to(&self.idulfitri, day, day, 90.0),
            is_ramadan: ramadan,
            hari_ke_natal: days_to(&self.natal, day, day, 45.0),
            hari_ke_tahun_baru: days_to(&self.tahun_baru, day, day, 45.0),
        }
    }

    /// 0 until two weeks before a big day, rising to 1 on it.
    pub fn menjelang(&self, day: NaiveDate, asof: NaiveDate) -> f64 {
        1.0 - days_to(&self.besar, day, asof, RAMP_DAYS) / RAMP_DAYS
    }

    /// 1 on a big day, falling to 0 two weeks after it.
    pub fn sesudah(&self, day: NaiveDate, asof: NaiveDate) -> f64 {
        if self.besar.is_empty() {
            return f64::NAN;
        }
        days_since(&self.besar, day, asof).map_or(0.0, |d| 1.0 - d.min(RAMP_DAYS) / RAMP_DAYS)
    }

    pub fn ramadan(&self, day: NaiveDate, asof: NaiveDate) -> bool {
        inside(&self.ramadan, day, asof)
    }

    fn hari_libur(&self, day: NaiveDate, asof: NaiveDate) -> f64 {
        let dekat = |o: &&Occurrence| {
            (o.mulai - day).num_days() <= LIBUR_WINDOW_DAYS
                && (day - o.selesai).num_days() <= LIBUR_WINDOW_DAYS
        };
        let hari = self
            .libur
            .iter()
            .filter(dekat)
            .filter(|o| o.diketahui <= asof)
            .flat_map(|o| o.mulai.iter_days().take_while(|d| *d <= o.selesai))
            .filter(|d| (*d - day).num_days().abs() <= LIBUR_WINDOW_DAYS);
        hari.collect::<std::collections::BTreeSet<_>>().len() as f64
    }

    /// [`TARGET_FEATURES`] of a forecast made on `origin` for `target`.
    pub fn target(&self, origin: NaiveDate, target: NaiveDate) -> [f64; TARGET_FEATURES.len()] {
        if self.besar.is_empty() {
            return [f64::NAN; TARGET_FEATURES.len()];
        }
        let menjelang = self.menjelang(target, origin);
        [
            menjelang,
            self.sesudah(target, origin),
            menjelang - self.menjelang(origin, origin),
            f64::from(self.ramadan(target, origin)),
            f64::from(inside(&self.meugang, target, origin)),
            f64::from(inside(&self.maulid, target, origin)),
            self.hari_libur(target, origin),
        ]
    }

    /// Whether `day` lies within `days` of a big day, by the calendar as it is known now.
    pub fn near_big_day(&self, day: NaiveDate, days: i64) -> bool {
        self.besar
            .iter()
            .any(|o| (day - o.mulai).num_days().abs() <= days)
    }
}

/// Disaster state of one regency on one day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisasterState {
    pub fase: DisasterStage,
    /// Days since the disaster struck.
    pub hari: f64,
}

#[derive(Debug, Clone, Default)]
pub struct CalendarIndex {
    events: Vec<CalendarEvent>,
    phases: BTreeMap<String, Vec<DisasterPhase>>,
}

impl CalendarIndex {
    pub fn new(snapshot: &CalendarSnapshot) -> Self {
        let mut events = snapshot.events.clone();
        events.sort_by(|a, b| (a.mulai, &a.seri).cmp(&(b.mulai, &b.seri)));
        let mut phases: BTreeMap<String, Vec<DisasterPhase>> = BTreeMap::new();
        for p in &snapshot.phases {
            phases.entry(p.kabupaten.clone()).or_default().push(p.clone());
        }
        Self { events, phases }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    fn concerns(e: &CalendarEvent, kab: &str, codes: &[&str]) -> bool {
        (e.kabupaten.is_empty() || e.kabupaten.iter().any(|k| k == kab))
            && (e.komoditas.is_empty() || e.komoditas.iter().any(|k| codes.contains(&k.as_str())))
    }

    /// Events for a regency and a commodity, given by every code it is known under.
    pub fn view(&self, kab: &str, codes: &[&str]) -> CalendarView {
        let mut v = CalendarView::default();
        for e in self.events.iter().filter(|e| Self::concerns(e, kab, codes)) {
            let o = Occurrence {
                mulai: e.mulai,
                selesai: e.selesai,
                diketahui: e.diketahui,
            };
            match e.seri.as_str() {
                seri::IDULFITRI => v.idulfitri.push(o),
                seri::RAMADAN => v.ramadan.push(o),
                seri::NATAL => v.natal.push(o),
                seri::TAHUN_BARU => v.tahun_baru.push(o),
                seri::KENDURI_MAULID => v.maulid.push(o),
                s if s.starts_with(seri::MEUGANG) => v.meugang.push(o),
                _ => {}
            }
            if matches!(e.seri.as_str(), seri::IDULFITRI | seri::RAMADAN | seri::IDULADHA) {
                v.besar.push(o);
            }
            if e.hari_libur {
                v.libur.push(o);
            }
        }
        v
    }

    /// Phase in force in `kab` on `day` as known on `asof`; the most severe when disasters overlap.
    pub fn disaster(&self, kab: &str, day: NaiveDate, asof: NaiveDate) -> Option<DisasterState> {
        self.phases
            .get(kab)?
            .iter()
            .filter(|p| p.diketahui <= asof && p.mulai <= day && p.selesai.is_none_or(|s| day <= s))
            .max_by_key(|p| p.fase)
            .map(|p| DisasterState {
                fase: p.fase,
                hari: (day - p.bencana_mulai).num_days().clamp(0, MAX_DISASTER_DAYS) as f64,
            })
    }

    /// Whether `day` was an emergency in `kab`, as known on `asof`.
    pub fn emergency(&self, kab: &str, day: NaiveDate, asof: NaiveDate) -> bool {
        self.disaster(kab, day, asof)
            .is_some_and(|d| d.fase == DisasterStage::TanggapDarurat)
    }

    /// Events under way or starting within `days` after `day` that were known on `day`, nearest first.
    pub fn upcoming(&self, kab: &str, codes: &[&str], day: NaiveDate, days: i64) -> Vec<&CalendarEvent> {
        self.events
            .iter()
            .filter(|e| Self::concerns(e, kab, codes) && e.diketahui <= day)
            .filter(|e| e.selesai >= day && (e.mulai - day).num_days() <= days)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn event(seri: &str, mulai: &str, selesai: &str, diketahui: &str) -> CalendarEvent {
        CalendarEvent {
            seri: seri.into(),
            nama: seri.into(),
            kategori: "KEAGAMAAN".into(),
            hari_libur: seri == "IDULFITRI",
            mulai: d(mulai),
            selesai: d(selesai),
            diketahui: d(diketahui),
            kabupaten: vec![],
            komoditas: vec![],
        }
    }

    fn phase(fase: DisasterStage, mulai: &str, selesai: Option<&str>, diketahui: &str) -> DisasterPhase {
        DisasterPhase {
            bencana: "BANJIR".into(),
            bencana_mulai: d("2025-11-27"),
            kabupaten: "1114".into(),
            fase,
            mulai: d(mulai),
            selesai: selesai.map(d),
            diketahui: d(diketahui),
        }
    }

    fn index() -> CalendarIndex {
        let mut meugang = event("MEUGANG_IDULFITRI", "2026-03-19", "2026-03-20", "2025-10-01");
        meugang.komoditas = vec!["DAG-SPI".into()];
        CalendarIndex::new(&CalendarSnapshot {
            events: vec![
                event("IDULFITRI", "2026-03-21", "2026-03-22", "2025-09-19"),
                event("RAMADAN", "2026-02-19", "2026-03-20", "2025-09-19"),
                meugang,
            ],
            phases: vec![
                phase(
                    DisasterStage::TanggapDarurat,
                    "2025-11-27",
                    Some("2025-12-11"),
                    "2025-11-27",
                ),
                phase(
                    DisasterStage::TanggapDarurat,
                    "2025-12-12",
                    Some("2025-12-25"),
                    "2025-12-10",
                ),
                phase(
                    DisasterStage::TransisiPemulihan,
                    "2026-01-30",
                    Some("2026-04-29"),
                    "2026-02-03",
                ),
            ],
            ..CalendarSnapshot::default()
        })
    }

    #[test]
    fn an_announced_holiday_is_known_for_a_later_target() {
        let v = index().view("1171", &["BRS-MED"]);
        let t = v.target(d("2026-03-07"), d("2026-03-21"));
        assert_eq!((t[0], t[2], t[3]), (1.0, 1.0, 0.0), "{t:?}");
        assert_eq!(t[6], 2.0, "dua hari libur di sekitar target");
        let lama = v.target(d("2026-02-26"), d("2026-03-05"));
        assert_eq!((lama[0], lama[3]), (0.0, 1.0));
        // The day before the decree nobody could plan with the date.
        let belum = v.target(d("2025-09-18"), d("2026-03-21"));
        assert_eq!((belum[0], belum[6]), (0.0, 0.0));
    }

    #[test]
    fn a_disaster_is_invisible_before_it_struck() {
        let i = index();
        assert_eq!(i.disaster("1114", d("2025-11-26"), d("2025-11-26")), None);
        // Even for a target day inside the emergency.
        assert_eq!(i.disaster("1114", d("2025-12-01"), d("2025-11-26")), None);
        let s = i.disaster("1114", d("2025-12-01"), d("2025-12-01")).unwrap();
        assert_eq!((s.fase, s.hari), (DisasterStage::TanggapDarurat, 4.0));
        assert_eq!(i.disaster("1171", d("2025-12-01"), d("2025-12-01")), None);
    }

    #[test]
    fn an_extension_and_a_new_phase_count_from_the_day_they_were_decided() {
        let i = index();
        assert!(!i.emergency("1114", d("2025-12-15"), d("2025-12-09")));
        assert!(i.emergency("1114", d("2025-12-15"), d("2025-12-10")));
        assert_eq!(i.disaster("1114", d("2026-02-01"), d("2026-02-01")), None);
        assert!(i.disaster("1114", d("2026-02-03"), d("2026-02-03")).is_some());
    }

    #[test]
    fn events_are_limited_to_their_commodity_and_region() {
        let i = index();
        let daging = i.view("1171", &["DGG-SPI", "DAG-SPI"]);
        let beras = i.view("1171", &["BRS-MED"]);
        let hari = d("2026-03-19");
        assert_eq!(daging.target(d("2026-03-12"), hari)[4], 1.0);
        assert_eq!(beras.target(d("2026-03-12"), hari)[4], 0.0);
        let nama: Vec<&str> = i
            .upcoming("1171", &["DAG-SPI"], d("2026-03-15"), 7)
            .iter()
            .map(|e| e.seri.as_str())
            .collect();
        assert_eq!(nama, ["RAMADAN", "MEUGANG_IDULFITRI", "IDULFITRI"]);
    }

    #[test]
    fn an_empty_calendar_leaves_every_event_feature_missing() {
        let v = CalendarIndex::default().view("1171", &["BRS-MED"]);
        let o = v.origin(d("2026-03-01"));
        assert!(o.hari_ke_idulfitri.is_nan() && o.is_ramadan.is_nan() && o.hari_ke_natal.is_nan());
        assert_eq!(o.hari_minggu, 6.0);
        assert!(
            v.target(d("2026-03-01"), d("2026-03-08"))
                .iter()
                .all(|x| x.is_nan())
        );
    }
}
