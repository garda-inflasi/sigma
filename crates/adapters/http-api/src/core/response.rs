//! Envelope normalization for Next.js BFF compatibility (extracted from `ml_enrich.rs`, ADR-08).
//!
//! Maps symbolic `"code": "OK"|"CREATED"|"ACCEPTED"` to HTTP status strings (`"200"|"201"|"202"`),
//! matching Go `apps/api` and `apps/web/src/lib/bff/api-client.ts`.

use http::StatusCode;
use serde_json::Value;

pub fn normalize_envelope_code(envelope: &mut Value, status: StatusCode) {
    if let Some(obj) = envelope.as_object_mut()
        && let Some(code_val) = obj.get_mut("code")
        && let Some(code_str) = code_val.as_str()
        && matches!(code_str, "OK" | "CREATED" | "ACCEPTED")
    {
        *code_val = Value::String(status.as_u16().to_string());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn normalizes_symbolic_codes_to_numeric_strings() {
        let mut v = json!({ "code": "OK", "data": [] });
        normalize_envelope_code(&mut v, StatusCode::OK);
        assert_eq!(v["code"], "200");

        let mut c = json!({ "code": "CREATED", "data": {} });
        normalize_envelope_code(&mut c, StatusCode::CREATED);
        assert_eq!(c["code"], "201");

        let mut a = json!({ "code": "ACCEPTED", "data": {} });
        normalize_envelope_code(&mut a, StatusCode::ACCEPTED);
        assert_eq!(a["code"], "202");
    }
}
