//! PostgreSQL write repositories (`repos/`) and CQRS-lite read queries (`queries/`)
//! for `apps/apiv2` and `apps/worker`. STRICT ISOLATION: zero `axum`, zero `ml-core`, zero `pg-ml`.

pub mod queries;
pub mod repos;
