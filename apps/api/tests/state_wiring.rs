//! Integration wiring test proving `AppState` compiles with `FromRef` without `G1LiveDeps`.

use std::sync::Arc;

use api::state::AppState;
use axum::extract::FromRef;
use kernel::{CacheEpochPort, Clock};

#[tokio::test]
async fn app_state_extracts_required_ports_via_from_ref() {
    let state = AppState::for_testing();
    let _clock: Arc<dyn Clock> = FromRef::from_ref(&state);
    let epoch: Arc<dyn CacheEpochPort> = FromRef::from_ref(&state);
    assert_eq!(epoch.current_epoch("apiv2:dash:epoch").await.ok(), Some(0));
}
