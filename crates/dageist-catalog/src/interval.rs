//! The duration strings that Python rewrites before it passes them to Polars: the interval of a
//! temporal range and the `offset` of a `rolling` that is given none.

/// The interval of a temporal range as Python passes it to Polars: its `parse_interval_argument`
/// removes the spaces and makes it lowercase, so that `1 D` is `1d`. The builders, the range
/// question and the walk all read the interval so.
#[must_use]
pub fn range_interval(interval: &str) -> String {
    interval.replace(' ', "").to_lowercase()
}

/// The duration string that Python's `negate_duration_string` gives, which `rolling` takes as its
/// `offset` where it is given none: `duration` without its leading `-`, or with one before it.
#[must_use]
pub fn negated_duration(duration: &str) -> String {
    duration
        .strip_prefix('-')
        .map_or_else(|| format!("-{duration}"), str::to_owned)
}
