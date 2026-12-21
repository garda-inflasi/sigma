//! Pure unit tests for CQRS-lite `read_models` (CSV formula sanitization & `model_registry` candidate validation).
#![allow(clippy::expect_used)]

use domain::read_models::kpi::sanitize_csv_cell;
use domain::read_models::prediksi::ModelRegistryCandidate;
use domain::read_models::spasial::haversine_km;
use kernel::KernelError;

#[test]
fn sanitizes_csv_formula_injection_and_quotes() {
    assert_eq!(sanitize_csv_cell("=SUM(A1:A2)"), "'=SUM(A1:A2)");
    assert_eq!(sanitize_csv_cell("+cmd|' /C calc'!A0"), "'+cmd|' /C calc'!A0");
    assert_eq!(sanitize_csv_cell("normal, \"quoted\""), "\"normal, \"\"quoted\"\"\"");
    assert_eq!(sanitize_csv_cell("Banda Aceh"), "Banda Aceh");
}

#[test]
fn validates_model_registry_candidate_and_rejects_negative_mape() {
    let ok = ModelRegistryCandidate::build("CBM-KRT", "v2-test", 4.2, 0.1, "holt-winters")
        .expect("valid");
    assert_eq!(ok.kode, "MDL-CBM-KRT-v2-test");
    assert_eq!(ok.mape, 4.2);

    let bad = ModelRegistryCandidate::build("CBM-KRT", "v2-test", -1.0, 0.0, "naive");
    assert!(matches!(bad, Err(KernelError::Validation(_))));

    let dist = haversine_km(5.5483, 95.3238, 5.5483, 95.3238);
    assert!(dist < 1e-6);
}
