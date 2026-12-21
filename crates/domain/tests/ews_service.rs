//! Pure unit tests for `domain::ews::EwsService`.
#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use domain::ews::{
    AlertEws, AlertLevel, AlertStreamBus, AturanEws, EwsAlertTriggered, EwsRepository, EwsService,
    event_visible_to_scope,
};
use kernel::KernelError;

#[derive(Default)]
struct FakeEwsRepo {
    rules: Vec<AturanEws>,
    recorded: Mutex<Vec<AlertEws>>,
}

#[async_trait]
impl EwsRepository for FakeEwsRepo {
    async fn load_active_rules(&self) -> Result<Vec<AturanEws>, KernelError> {
        Ok(self.rules.clone())
    }
    async fn record_alert(&self, alert: &AlertEws) -> Result<(), KernelError> {
        if let Ok(mut g) = self.recorded.lock() {
            g.push(alert.clone());
        }
        Ok(())
    }
}

#[derive(Default)]
struct FakeBus(Mutex<Vec<EwsAlertTriggered>>);

#[async_trait]
impl AlertStreamBus for FakeBus {
    async fn publish(&self, event: &EwsAlertTriggered) -> Result<(), KernelError> {
        if let Ok(mut g) = self.0.lock() {
            g.push(event.clone());
        }
        Ok(())
    }
}

#[tokio::test]
async fn evaluates_thresholds_emits_events_and_filters_scope() {
    let repo = Arc::new(FakeEwsRepo {
        rules: vec![AturanEws {
            id: "R1".into(),
            komoditas_kode: "CBM-KRT".into(),
            ambang_waspada_pct: 5.0,
            ambang_siaga_pct: 10.0,
            ambang_kritis_pct: 20.0,
            aktif: true,
        }],
        recorded: Mutex::new(Vec::new()),
    });
    let bus = Arc::new(FakeBus::default());
    let svc = EwsService::new(repo.clone(), Some(bus.clone()));

    let alerts = svc
        .evaluate_observations(&[
            ("1171".into(), "CBM-KRT".into(), 22.0),
            ("1174".into(), "CBM-KRT".into(), 1.5),
        ])
        .await
        .expect("ok");

    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].level, AlertLevel::Kritis);
    assert_eq!(repo.recorded.lock().expect("ok").len(), 1);

    let events = bus.0.lock().expect("ok");
    assert_eq!(events.len(), 1);
    assert!(event_visible_to_scope(&events[0], false, &["1171".into()]));
    assert!(!event_visible_to_scope(&events[0], false, &["1174".into()]));
}
