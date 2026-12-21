//! CSV export safety (formula-injection mitigation per OWASP).

/// Prefix cells starting with `=`, `+`, `-`, `@`, tab, or CR with a single quote so Excel/Sheets
/// never execute user-supplied strings as formulas.
pub fn sanitize_csv_cell(value: &str) -> String {
    if value
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_sanitizer_neutralizes_formula_prefixes() {
        assert_eq!(sanitize_csv_cell("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(sanitize_csv_cell("+628123"), "'+628123");
        assert_eq!(sanitize_csv_cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(sanitize_csv_cell("Budi Santoso"), "Budi Santoso");
    }
}
