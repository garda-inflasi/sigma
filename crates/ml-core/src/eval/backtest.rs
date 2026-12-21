//! Walk-forward split helper guaranteeing zero temporal leakage.

pub fn walk_forward_split<T: Clone>(series: &[T], holdout: usize) -> (&[T], &[T]) {
    if holdout == 0 || series.len() <= holdout {
        return (series, &[]);
    }
    series.split_at(series.len() - holdout)
}
