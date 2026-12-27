//! Shared 9-layer HTTP foundation for `http-api` and `http-admin`.

pub mod client_ip;
pub mod data_env;
pub mod extract;
pub mod headers;
pub mod metrics;
pub mod problem;
pub mod redact;
pub mod routes;
pub mod stack;

pub use client_ip::{Cidr, ClientIp};
pub use data_env::{DATA_ENV_HEADER, DataEnv};
pub use extract::{LimitedJson, MAX_JSON_DEPTH, validate_json_depth};
pub use headers::{SECURITY_HEADERS, apply_security_headers};
pub use metrics::{HasilItem, LATENCY_BUCKETS_SECS, RedMetrics};
pub use problem::{
    ApiError, INTERNAL_ERROR_DETAIL, ProblemBody, ProblemCode, V1CompatEnvelope, coded_error, internal_error,
    map_kernel_error, rate_limited_response, sisa_detik,
};
pub use redact::{is_sensitive_field, is_sensitive_header, redact_json_value};
pub use routes::{AuthMode, RateScope, RoutePolicy, RouteTable};
pub use stack::{
    AuthSource, BearerAuthFn, LAYER_ORDER, LayerProbe, PeriksaAwalFn, RateLimitFn, SISA_HEADER, StackConfig,
    TulisGalatFn, UserLimitFn, build_9layer_stack,
};
