//! Integration wiring test for `WorkerRuntimeState` and `JOB_*_OWNER` filtering.

use worker::state::WorkerRuntimeState;

#[tokio::test]
async fn worker_runtime_state_constructs_with_rust_owner() {
    let state = WorkerRuntimeState::for_testing();
    assert_eq!(state.owner_tag, "rust");
    assert_eq!(state.cache_epoch.current_epoch("apiv2:dash:epoch").await.ok(), Some(0));
}
