use std::cmp::Ordering;

/// What the version check means for the officer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppVersionStatus {
    /// Blocks every other screen. Never touches the queue.
    pub is_update_required: bool,
    /// A newer version that was not postponed yet.
    pub offered_version: Option<String>,
    /// `None` while the app is not in a store.
    pub store_url: Option<String>,
    /// Text of the operator.
    pub message: Option<String>,
}

/// Compares numbers, not text: `1.10.0` is newer than `1.9.0`. Text that is not a version is never newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse(candidate), parse(current)) {
        (Some(candidate), Some(current)) => candidate.cmp(&current) == Ordering::Greater,
        _ => false,
    }
}

/// Build metadata and pre-release labels are ignored; missing parts count as zero.
fn parse(version: &str) -> Option<[u64; 3]> {
    let core = version.trim().split(['-', '+']).next()?;
    let mut parts = [0; 3];
    for (index, part) in core.split('.').enumerate() {
        *parts.get_mut(index)? = part.parse().ok()?;
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        for (candidate, current, expected) in [
            ("1.10.0", "1.9.0", true),
            ("1.9.0", "1.10.0", false),
            ("1.9.0", "1.9.0", false),
            ("2", "1.99.99", true),
            ("1.2.1+7", "1.2.0", true),
            ("", "1.0.0", false),
            ("v2.0", "1.0.0", false),
            ("1.0.0.1", "1.0.0", false),
            ("99999999999999999999999.0.0", "1.0.0", false),
        ] {
            assert_eq!(is_newer(candidate, current), expected, "{candidate} > {current}");
        }
    }
}
