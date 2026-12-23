//! Garda Inflasi Rust crawler library surface (exposed for contract & integration tests).

pub mod adapters;
pub mod config;
pub mod control;
mod host_worker;
pub mod ops;
pub mod orchestrator;
pub mod polite_http;
pub mod publish;
pub mod scheduler;
pub mod state;
pub mod storage;

pub use config::CrawlerConfig;
pub use control::{ControlRunExecutor, CrawlerControlState, RunOptions, build_control_router};
pub use ops::{ReadinessState, build_ops_router, run_healthcheck, serve_ops};
pub use orchestrator::CrawlOrchestrator;
pub use polite_http::{PoliteHttpClient, PoliteHttpConfig, RobotsPolicy, parse_robots, validate_outbound_url};
pub use state::CrawlerState;
pub use storage::Zone1ParquetWriter;
