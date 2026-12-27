//! PostgreSQL adapter of the contexts that have been moved to ports and use cases: one [`PgAppTx`] per unit of
//! work, SQL checked at compile time against `.sqlx/`. STRICT ISOLATION: zero `axum`, zero `ml-core`, zero `pg-ml`.
//!
//! `postgres-primary` keeps the SQL of every context that has not been moved. Both use the same pool, built once
//! in `http-wiring`; a query lives in one of the two, never in both. Neither depends on the other, what they share
//! (the hash-chained audit writer) is in `pg-shared`.
//!
//! After changing a query: `scripts/uji/sqlx.sh siapkan`.

pub mod galat;
pub mod queries;
pub mod repos;
pub mod tx;

pub use galat::{is_gangguan, repo_error};
pub use tx::PgAppTx;
