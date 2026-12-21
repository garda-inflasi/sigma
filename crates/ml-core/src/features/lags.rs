//! Price lag features (`lag_1`, `lag_7`, rolling percentage change).

pub fn lag_return(values: &[f64], lag: usize) -> Option<f64> {
    if values.len() <= lag || lag == 0 {
        return None;
    }
    let cur = *values.last()?;
    let prev = values[values.len() - 1 - lag];
    if !cur.is_finite() || !prev.is_finite() || prev <= 0.0 {
        return None;
    }
    Some((cur - prev) / prev)
}
