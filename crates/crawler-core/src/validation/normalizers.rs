//! Pure numeric, text alias, and unit normalization helpers (zero regex crate dependency).

use serde_json::Value;

/// Normalize display unit strings like `"Rp/Kg"` or `"Kg"` into lowercase unit tokens.
pub fn normalize_price_unit(raw_unit: &str) -> String {
    let trimmed = raw_unit.trim().to_lowercase();
    trimmed.strip_prefix("rp/").unwrap_or(&trimmed).to_string()
}

fn is_thousands_grouped(text: &str, sep: char, allow_decimal_dot: bool) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    let (int_part, frac_part) = if allow_decimal_dot {
        match body.split_once('.') {
            Some((i, f)) => {
                if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                    return false;
                }
                (i, Some(f))
            }
            None => (body, None),
        }
    } else {
        (body, None)
    };
    let _ = frac_part;
    let parts: Vec<&str> = int_part.split(sep).collect();
    if parts.len() < 2 {
        return false;
    }
    let first_ok = (1..=3).contains(&parts[0].len()) && parts[0].bytes().all(|b| b.is_ascii_digit());
    let rest_ok = parts[1..]
        .iter()
        .all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()));
    first_ok && rest_ok
}

fn is_id_decimal(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    let Some((int_part, frac_part)) = body.split_once(',') else {
        return false;
    };
    if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if int_part.contains('.') {
        is_thousands_grouped(int_part, '.', false)
    } else {
        !int_part.is_empty() && int_part.bytes().all(|b| b.is_ascii_digit())
    }
}

/// Parse PIHPS/BPS/spreadsheet numbers supporting Indonesian (`1.234,50`) and US (`1,234.50`) formats.
pub fn parse_decimal_str(raw: &str) -> Option<f64> {
    let mut text = raw.trim().to_string();
    if text.is_empty() || matches!(text.as_str(), "-" | "--" | "N/A" | "na" | "null" | "None") {
        return None;
    }
    let lower = text.to_lowercase();
    if let Some(after) = lower.strip_prefix("rp.") {
        text = after.trim().to_string();
    } else if let Some(after) = lower.strip_prefix("rp") {
        text = after.trim().to_string();
    }
    text = text.replace([' ', '\u{00a0}'], "");

    let normalized = if is_thousands_grouped(&text, ',', true) {
        text.replace(',', "")
    } else if is_thousands_grouped(&text, '.', false) {
        text.replace('.', "")
    } else if is_id_decimal(&text) {
        text.replace('.', "").replace(',', ".")
    } else {
        text
    };

    let v = normalized.parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}

/// Parse a JSON scalar (`Number` or `String`) into a finite `f64`.
pub fn parse_decimal(raw: &Value) -> Option<f64> {
    match raw {
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()),
        Value::String(s) => parse_decimal_str(s),
    }
}
