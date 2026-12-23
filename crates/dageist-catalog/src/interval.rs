//! The interval of a temporal range, as Python reads it.

/// The interval of a temporal range as Python passes it to Polars: its `parse_interval_argument`
/// removes the spaces and makes it lowercase, so that `1 D` is `1d`. The builders, the range
/// question and the walk all read the interval so.
#[must_use]
pub fn range_interval(interval: &str) -> String {
    interval.replace(' ', "").to_lowercase()
}
