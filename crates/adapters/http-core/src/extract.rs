//! Strict JSON extractor enforcing payload size limit and maximum nesting depth (anti JSON bomb).

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use serde::de::DeserializeOwned;

use crate::problem::{ApiError, ProblemCode};

pub const MAX_JSON_DEPTH: usize = 16;

/// Validate JSON nesting depth using a lightweight lexical brace/bracket scan.
pub fn validate_json_depth(bytes: &[u8], max_depth: usize) -> Result<(), ApiError> {
    let mut depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;

    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    return Err(ApiError::new(
                        ProblemCode::ValidationFailed,
                        format!("kedalaman JSON melebihi batas maksimum {max_depth}"),
                    ));
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct LimitedJson<T>(pub T);

impl<S, T> FromRequest<S> for LimitedJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state).await.map_err(|_| {
            ApiError::new(ProblemCode::PayloadTooLarge, "ukuran payload melebihi batas")
        })?;
        validate_json_depth(&bytes, MAX_JSON_DEPTH)?;
        let value = serde_json::from_slice::<T>(&bytes).map_err(|e| {
            ApiError::new(
                ProblemCode::ValidationFailed,
                format!("payload JSON tidak valid: {e}"),
            )
        })?;
        Ok(Self(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_json_nesting_bomb_over_16_levels() {
        let ok_json = format!("{}{}", "[".repeat(16), "]".repeat(16));
        assert!(validate_json_depth(ok_json.as_bytes(), MAX_JSON_DEPTH).is_ok());

        let bomb_json = format!("{}{}", "[".repeat(17), "]".repeat(17));
        let err = validate_json_depth(bomb_json.as_bytes(), MAX_JSON_DEPTH).unwrap_err();
        assert_eq!(err.code, ProblemCode::ValidationFailed);

        // Braces inside strings must NOT count toward depth.
        let str_json = format!(r#"{{"s":"{}"}}"#, "{".repeat(30));
        assert!(validate_json_depth(str_json.as_bytes(), MAX_JSON_DEPTH).is_ok());
    }
}
