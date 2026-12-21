//! Pure staged ML platform crate (`#22`–`#28`).
//! STRICT ISOLATION: zero `axum`, zero `sqlx`, zero `redis`, zero `object_store`,
//! zero `domain`, zero `pg-app`, zero `http-api`.

pub mod data;
pub mod domain;
pub mod eval;
pub mod features;
pub mod models;
pub mod optional;
pub mod pipeline;
pub mod post;
