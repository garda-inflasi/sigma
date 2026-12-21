//! Pure unit tests verifying the unified `siklus` state machine (`ALERT_EWS` & `INFLASI_MTM`).

use std::collections::BTreeMap;

use domain::siklus::{AturanSiklus, KodeSiklus, SinyalSiklus, evaluate_cycle};

fn sample_rules() -> Vec<AturanSiklus> {
    vec![
        AturanSiklus {
            kode: "R-TEKANAN-EWS".into(),
            siklus: KodeSiklus::Tekanan,
            indikator: "ALERT_EWS".into(),
            jenis_ews: Some("ANOMALI_HARGA".into()),
            severity_min: Some("KRITIS".into()),
            jumlah_min: 2,
            ambang: None,
            prioritas: 1,
            aktif: true,
        },
        AturanSiklus {
            kode: "R-TEKANAN-MTM".into(),
            siklus: KodeSiklus::Tekanan,
            indikator: "INFLASI_MTM".into(),
            jenis_ews: None,
            severity_min: None,
            jumlah_min: 1,
            ambang: Some(0.5),
            prioritas: 2,
            aktif: true,
        },
        AturanSiklus {
            kode: "R-SURPLUS-MTM".into(),
            siklus: KodeSiklus::Surplus,
            indikator: "INFLASI_MTM".into(),
            jenis_ews: None,
            severity_min: None,
            jumlah_min: 1,
            ambang: Some(-0.4),
            prioritas: 3,
            aktif: true,
        },
    ]
}

#[test]
fn matches_alert_ews_and_inflasi_mtm_and_reports_missing_mtm_explicitly() {
    let rules = sample_rules();

    // ALERT_EWS below threshold, INFLASI_MTM above threshold -> TEKANAN via INFLASI_MTM
    let out1 = evaluate_cycle(
        &rules,
        &SinyalSiklus {
            alert_counts_by_rule: BTreeMap::from([("R-TEKANAN-EWS".into(), 1)]),
            inflasi_mtm_pct: Some(0.75),
        },
    );
    assert_eq!(out1.siklus, KodeSiklus::Tekanan);
    assert_eq!(out1.matched_rule.as_deref(), Some("R-TEKANAN-MTM"));
    assert!(out1.data_tersedia);

    // Exact threshold boundary -> SURPLUS via INFLASI_MTM
    let out2 = evaluate_cycle(
        &rules,
        &SinyalSiklus {
            alert_counts_by_rule: BTreeMap::new(),
            inflasi_mtm_pct: Some(-0.4),
        },
    );
    assert_eq!(out2.siklus, KodeSiklus::Surplus);
    assert_eq!(out2.matched_rule.as_deref(), Some("R-SURPLUS-MTM"));

    // Missing INFLASI_MTM -> data_tersedia MUST be false (never silent 0.0)
    let out3 = evaluate_cycle(
        &rules,
        &SinyalSiklus {
            alert_counts_by_rule: BTreeMap::new(),
            inflasi_mtm_pct: None,
        },
    );
    assert_eq!(out3.siklus, KodeSiklus::Normal);
    assert!(!out3.data_tersedia);
}

#[test]
fn inactive_rules_are_ignored() {
    let mut rules = sample_rules();
    for r in &mut rules {
        r.aktif = false;
    }
    let out = evaluate_cycle(
        &rules,
        &SinyalSiklus {
            alert_counts_by_rule: BTreeMap::from([("R-TEKANAN-EWS".into(), 99)]),
            inflasi_mtm_pct: Some(5.0),
        },
    );
    assert_eq!(out.siklus, KodeSiklus::Normal);
    assert!(out.data_tersedia);
}
