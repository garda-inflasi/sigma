//! Decision table of the economic cycle engine. The cases and sentences are those of the original Go engine
//! (`apps/api/internal/siklus/engine/putuskan_test.go`); the web shows the sentences.

use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use domain::siklus::{AturanSiklus, HasilAturan, Indikator, Keputusan, KodeSiklus, SiklusAktif, putuskan};
use KodeSiklus::{Normal, Surplus, Tekanan};

const LONJAKAN: usize = 0;
const KELANGKAAN: usize = 1;
const CUACA: usize = 2;
const OVER_SUPPLY: usize = 3;
const UTILISASI: usize = 4;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 10, 12, 0, 0).single().unwrap_or_default()
}

fn hours_ago(h: i64) -> DateTime<Utc> {
    now() - TimeDelta::hours(h)
}

fn alert(id: i64, siklus: KodeSiklus, jenis: &str, prioritas: i32, pulih_jam: i32) -> AturanSiklus {
    AturanSiklus {
        id,
        kode: jenis.into(),
        siklus,
        indikator: Indikator::AlertEws { jenis: jenis.into(), severity_min: "SIAGA".into(), jumlah_min: 1 },
        prioritas,
        pulih_jam,
    }
}

fn stok(id: i64, prioritas: i32) -> AturanSiklus {
    AturanSiklus {
        id,
        kode: "UTILISASI".into(),
        siklus: Surplus,
        indikator: Indikator::UtilisasiStok { ambang: 90.0 },
        prioritas,
        pulih_jam: 72,
    }
}

fn ukur(aturan: AturanSiklus, nilai: f64) -> HasilAturan {
    HasilAturan { aturan, nilai: Some(nilai), rujukan: Vec::new(), rincian: String::new() }
}

/// The five seeded rules; anything not listed measures zero.
fn semua(nilai: &[(usize, f64)]) -> Vec<HasilAturan> {
    let mut out: Vec<HasilAturan> = [
        alert(1, Tekanan, "LONJAKAN_HARGA", 10, 48),
        alert(2, Tekanan, "KELANGKAAN_STOK", 10, 48),
        alert(3, Tekanan, "ANOMALI_CUACA", 10, 48),
        alert(4, Surplus, "OVER_SUPPLY", 20, 72),
        stok(5, 20),
    ]
    .into_iter()
    .map(|a| ukur(a, 0.0))
    .collect();
    for (i, v) in nilai {
        out[*i].nilai = Some(*v);
    }
    out
}

fn aktif(siklus: KodeSiklus, pulih_sejak: Option<DateTime<Utc>>) -> Option<SiklusAktif> {
    Some(SiklusAktif { siklus, pulih_sejak })
}

fn run(aktif: Option<SiklusAktif>, hasil: &[HasilAturan]) -> Keputusan {
    let k = putuskan(now(), aktif, hasil);
    assert!(!k.alasan.ringkasan.is_empty());
    assert!(!k.ganti || k.pulih_sejak.is_none(), "siklus baru dimulai tanpa penanda pulih");
    k
}

fn switches(k: &Keputusan, to: KodeSiklus, text: &str) {
    assert_eq!((k.siklus, k.ganti, k.alasan.ringkasan.as_str()), (to, true, text));
}

fn stays(k: &Keputusan, siklus: KodeSiklus, pulih: Option<DateTime<Utc>>, text: &str) {
    assert_eq!((k.siklus, k.ganti, k.pulih_sejak, k.alasan.ringkasan.as_str()), (siklus, false, pulih, text));
}

#[test]
fn starts_from_nothing_or_normal() {
    switches(&run(None, &semua(&[])), Normal, "Siklus awal NORMAL: tidak ada aturan yang memicu.");
    switches(&run(None, &semua(&[(LONJAKAN, 2.0)])), Tekanan, "Siklus awal TEKANAN: 2 alert LONJAKAN_HARGA ≥ SIAGA.");
    let normal = aktif(Normal, Some(hours_ago(1)));
    stays(&run(normal, &semua(&[])), Normal, None, "Siklus tetap NORMAL: tidak ada aturan yang memicu.");
    switches(
        &run(normal, &semua(&[(LONJAKAN, 1.0)])),
        Tekanan,
        "Berpindah dari NORMAL ke TEKANAN: 1 alert LONJAKAN_HARGA ≥ SIAGA.",
    );
    switches(
        &run(normal, &semua(&[(UTILISASI, 90.0)])),
        Surplus,
        "Berpindah dari NORMAL ke SURPLUS: utilisasi stok 90% ≥ 90%.",
    );
    assert!(!run(normal, &semua(&[(UTILISASI, 89.99)])).ganti);
    for rule in [KELANGKAAN, CUACA] {
        assert_eq!(run(normal, &semua(&[(rule, 1.0)])).siklus, Tekanan);
    }
    // Nothing to measure is not the same as zero, and never triggers.
    let mut unmeasured = semua(&[]);
    unmeasured[UTILISASI].nilai = None;
    assert!(!run(normal, &unmeasured).ganti);
}

#[test]
fn priority_decides_between_cycles() {
    let normal = aktif(Normal, None);
    let k = run(normal, &semua(&[(LONJAKAN, 3.0), (KELANGKAAN, 1.0), (UTILISASI, 95.0)]));
    switches(
        &k,
        Tekanan,
        "Berpindah dari NORMAL ke TEKANAN: 3 alert LONJAKAN_HARGA ≥ SIAGA; 1 alert KELANGKAAN_STOK ≥ SIAGA. \
         Aturan SURPLUS ikut memicu (utilisasi stok 95% ≥ 90%) tetapi tidak diutamakan karena prioritasnya lebih rendah.",
    );
    assert_eq!((k.alasan.pemicu.len(), k.alasan.ditekan.len()), (2, 1));

    let tie = [ukur(stok(2, 10), 95.0), ukur(alert(9, Tekanan, "LONJAKAN_HARGA", 10, 48), 1.0)];
    assert_eq!(run(normal, &tie).siklus, Tekanan, "prioritas sama: TEKANAN menang");
    let reversed = [ukur(stok(5, 5), 95.0), ukur(alert(1, Tekanan, "LONJAKAN_HARGA", 30, 48), 1.0)];
    assert_eq!(run(normal, &reversed).siklus, Surplus, "operator membalik prioritas");
}

#[test]
fn triggered_cycle_stays_unless_outranked() {
    stays(
        &run(aktif(Tekanan, Some(hours_ago(20))), &semua(&[(LONJAKAN, 1.0), (OVER_SUPPLY, 5.0)])),
        Tekanan,
        None,
        "Siklus tetap TEKANAN: 1 alert LONJAKAN_HARGA ≥ SIAGA. \
         Aturan SURPLUS ikut memicu (5 alert OVER_SUPPLY ≥ SIAGA) tetapi tidak diutamakan karena prioritasnya lebih rendah.",
    );
    switches(
        &run(aktif(Surplus, None), &semua(&[(OVER_SUPPLY, 2.0), (LONJAKAN, 1.0)])),
        Tekanan,
        "Berpindah dari SURPLUS ke TEKANAN: aturan TEKANAN berprioritas lebih tinggi memicu (1 alert LONJAKAN_HARGA ≥ SIAGA). \
         Aturan SURPLUS ikut memicu (2 alert OVER_SUPPLY ≥ SIAGA) tetapi tidak diutamakan karena prioritasnya lebih rendah.",
    );
}

#[test]
fn recovery_time_prevents_flicker() {
    let none = semua(&[]);
    stays(
        &run(aktif(Tekanan, None), &none),
        Tekanan,
        Some(now()),
        "Siklus tetap TEKANAN: tidak ada aturan TEKANAN yang memicu; masa pulih 48 jam, sisa sekitar 48 jam.",
    );
    stays(
        &run(aktif(Tekanan, Some(hours_ago(36))), &none),
        Tekanan,
        Some(hours_ago(36)),
        "Siklus tetap TEKANAN: tidak ada aturan TEKANAN yang memicu; masa pulih 48 jam, sisa sekitar 12 jam.",
    );
    let almost = hours_ago(48) + TimeDelta::microseconds(1);
    assert!(!run(aktif(Tekanan, Some(almost)), &none).ganti);
    switches(
        &run(aktif(Tekanan, Some(hours_ago(48))), &none),
        Normal,
        "Kembali ke NORMAL: tidak ada aturan TEKANAN yang memicu selama 48 jam.",
    );
    assert!(!run(aktif(Surplus, Some(hours_ago(60))), &none).ganti, "SURPLUS pulih 72 jam");
    let future = aktif(Tekanan, Some(now() + TimeDelta::hours(10)));
    assert_eq!(run(future, &none).pulih_sejak, Some(now()), "jam mundur");
    assert_eq!(run(aktif(Tekanan, Some(hours_ago(40))), &semua(&[(CUACA, 1.0)])).pulih_sejak, None);

    // The longest recovery time among the rules of the cycle applies.
    let mixed = [
        ukur(alert(1, Tekanan, "LONJAKAN_HARGA", 10, 24), 0.0),
        ukur(alert(2, Tekanan, "KELANGKAAN_STOK", 10, 72), 0.0),
    ];
    assert!(!run(aktif(Tekanan, Some(hours_ago(71))), &mixed).ganti);
    assert!(run(aktif(Tekanan, Some(hours_ago(72))), &mixed).ganti);
}

#[test]
fn other_cycles_wait_for_recovery_unless_they_rank_higher() {
    let surplus = semua(&[(UTILISASI, 95.0)]);
    stays(
        &run(aktif(Tekanan, Some(hours_ago(10))), &surplus),
        Tekanan,
        Some(hours_ago(10)),
        "Siklus tetap TEKANAN: tidak ada aturan TEKANAN yang memicu; masa pulih 48 jam, sisa sekitar 38 jam. \
         Aturan SURPLUS memicu (utilisasi stok 95% ≥ 90%) dan menunggu masa pulih selesai.",
    );
    switches(
        &run(aktif(Tekanan, Some(hours_ago(48))), &surplus),
        Surplus,
        "Berpindah dari TEKANAN ke SURPLUS: tidak ada aturan TEKANAN yang memicu selama 48 jam, \
         sedangkan aturan SURPLUS memicu (utilisasi stok 95% ≥ 90%).",
    );
    assert_eq!(run(aktif(Surplus, Some(hours_ago(2))), &semua(&[(LONJAKAN, 1.0)])).siklus, Tekanan);

    // A cycle that no rule can justify is released at once.
    let only = |v| [ukur(alert(1, Tekanan, "LONJAKAN_HARGA", 10, 48), v)];
    assert_eq!(run(aktif(Surplus, None), &only(0.0)).siklus, Normal);
    assert_eq!(run(aktif(Surplus, None), &only(2.0)).siklus, Tekanan);
}
