//! Fail-closed `RouteSpec` registry: single source of truth for router, L9 guard,
//! OpenAPI `x-permission`, and CI coverage tests.

use std::collections::HashSet;

use http::Method;

/// Only these paths may omit `Access::Permission`.
pub const UNGUARDED_ALLOWLIST: &[&str] = &["/admin/v1/auth/login", "/admin/v1/auth/me"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl SpecMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }

    pub fn to_http(self) -> Method {
        match self {
            Self::Get => Method::GET,
            Self::Post => Method::POST,
            Self::Put => Method::PUT,
            Self::Patch => Method::PATCH,
            Self::Delete => Method::DELETE,
        }
    }
}

/// Allowed privileged roles for direct `Access::Role` admin routes.
pub const ALLOWED_ADMIN_ROLES: &[&str] = &["ADMIN_SISTEM"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Login,
    Authenticated,
    Permission(&'static str),
    Role(&'static str),
    PermissionAndRole(&'static str, &'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteSpec {
    pub method: SpecMethod,
    pub path: &'static str,
    pub access: Access,
    pub body_limit_bytes: usize,
    pub timeout_secs: u64,
    pub summary: &'static str,
}

impl RouteSpec {
    pub const fn perm(
        method: SpecMethod,
        path: &'static str,
        permission: &'static str,
        summary: &'static str,
    ) -> Self {
        Self {
            method,
            path,
            access: Access::Permission(permission),
            body_limit_bytes: 64 * 1024,
            timeout_secs: 10,
            summary,
        }
    }

    pub const fn role(
        method: SpecMethod,
        path: &'static str,
        role: &'static str,
        summary: &'static str,
    ) -> Self {
        Self {
            method,
            path,
            access: Access::Role(role),
            body_limit_bytes: 64 * 1024,
            timeout_secs: 10,
            summary,
        }
    }

    pub const fn perm_and_role(
        method: SpecMethod,
        path: &'static str,
        permission: &'static str,
        role: &'static str,
        summary: &'static str,
    ) -> Self {
        Self {
            method,
            path,
            access: Access::PermissionAndRole(permission, role),
            body_limit_bytes: 64 * 1024,
            timeout_secs: 10,
            summary,
        }
    }
}

/// Fail-closed validator executed at startup and in CI tests:
/// - rejects duplicate `(method, path)` pairs
/// - rejects any non-`Permission`/`Role` route outside `UNGUARDED_ALLOWLIST`
/// - rejects unknown permission codes not in `backoffice::ALL_PERMISSIONS`
/// - rejects unknown roles not in `ALLOWED_ADMIN_ROLES`
pub fn validate_route_specs(specs: &[RouteSpec]) -> Result<(), String> {
    let mut seen = HashSet::new();
    for spec in specs {
        let key = (spec.method.as_str(), spec.path);
        if !seen.insert(key) {
            return Err(format!(
                "duplikat RouteSpec: {} {}",
                spec.method.as_str(),
                spec.path
            ));
        }
        match spec.access {
            Access::Permission(code) => {
                if !backoffice::ALL_PERMISSIONS.contains(&code) {
                    return Err(format!(
                        "izin tidak dikenal '{code}' pada RouteSpec {} {}",
                        spec.method.as_str(),
                        spec.path
                    ));
                }
            }
            Access::Role(role) => {
                if !ALLOWED_ADMIN_ROLES.contains(&role) {
                    return Err(format!(
                        "peran tidak diizinkan '{role}' pada RouteSpec {} {}",
                        spec.method.as_str(),
                        spec.path
                    ));
                }
            }
            Access::PermissionAndRole(code, role) => {
                if !backoffice::ALL_PERMISSIONS.contains(&code) {
                    return Err(format!(
                        "izin tidak dikenal '{code}' pada RouteSpec {} {}",
                        spec.method.as_str(),
                        spec.path
                    ));
                }
                if !ALLOWED_ADMIN_ROLES.contains(&role) {
                    return Err(format!(
                        "peran tidak diizinkan '{role}' pada RouteSpec {} {}",
                        spec.method.as_str(),
                        spec.path
                    ));
                }
            }
            Access::Login | Access::Authenticated => {
                if !UNGUARDED_ALLOWLIST.contains(&spec.path) {
                    return Err(format!(
                        "fail-closed: route {} {} tidak berada di UNGUARDED_ALLOWLIST dan wajib memiliki Permission",
                        spec.method.as_str(),
                        spec.path
                    ));
                }
            }
        }
    }
    Ok(())
}
