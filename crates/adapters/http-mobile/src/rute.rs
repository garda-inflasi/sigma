//! Routes of this crate, declared together with their policy so that the stack, the gate and the OpenAPI document
//! all read the same list.

use axum::Router;
use axum::routing::MethodRouter;
use http::Method;
use http_core::{ApiError, ProblemCode, RoutePolicy};

#[derive(Debug, Default)]
pub struct Daftar {
    pub router: Router,
    pub kebijakan: Vec<(Method, RoutePolicy)>,
}

impl Daftar {
    pub fn rute(mut self, metode: Method, kebijakan: RoutePolicy, handler: MethodRouter) -> Self {
        self.router = self.router.route(&kebijakan.path_template, handler);
        self.kebijakan.push((metode, kebijakan));
        self
    }

    pub fn gabung(mut self, lain: Self) -> Self {
        self.router = self.router.merge(lain.router);
        self.kebijakan.extend(lain.kebijakan);
        self
    }
}

/// Signed-in route that needs one of the permissions in `izin`, separated by `|`.
pub fn berizin(path: &str, izin: &str) -> RoutePolicy {
    RoutePolicy {
        required_permission: Some(izin.into()),
        ..RoutePolicy::bearer(path)
    }
}

/// Use cases a handler needs. Without a database they are missing, and the route answers `503`.
#[derive(Debug, Clone)]
pub struct Siap<T>(Option<T>);

impl<T> Siap<T> {
    pub fn baru(uc: Option<T>) -> Self {
        Self(uc)
    }

    pub fn ambil(&self) -> Result<&T, ApiError> {
        self.0
            .as_ref()
            .ok_or_else(|| ApiError::new(ProblemCode::ServiceUnavailable, "basis data belum dirakit"))
    }
}
