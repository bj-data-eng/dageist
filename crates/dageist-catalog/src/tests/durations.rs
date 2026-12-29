use dageist_engine_contract::polars::DurationUse;

use crate::entries;

#[test]
fn only_the_duration_of_a_method_that_parses_a_string_as_one_is_a_duration_string() {
    let mut named: Vec<(&str, &str, DurationUse)> = entries()
        .iter()
        .flat_map(|entry| {
            entry.parameters().iter().filter_map(|parameter| {
                Some((
                    entry.id().as_str(),
                    parameter.name(),
                    parameter.duration_string()?,
                ))
            })
        })
        .collect();
    named.sort_by_key(|(id, _, _)| *id);
    // The signatures of `api/polars/python.txt`: `str | timedelta | Expr` for the duration of the
    // period a `Datetime` is truncated or rounded to, and the amount `offset_by` moves it by, and
    // the `str | timedelta` of the window of each rolling method of `_by` and of the durations of
    // `rolling` and `group_by_dynamic`.
    let windows = [
        "Expr.rolling_max_by",
        "Expr.rolling_mean_by",
        "Expr.rolling_median_by",
        "Expr.rolling_min_by",
        "Expr.rolling_quantile_by",
        "Expr.rolling_rank_by",
        "Expr.rolling_std_by",
        "Expr.rolling_sum_by",
        "Expr.rolling_var_by",
    ];
    let mut expected: Vec<(&str, &str, DurationUse)> = vec![
        ("Expr.dt.offset_by", "by", DurationUse::Offset),
        ("Expr.dt.round", "every", DurationUse::Round),
        ("Expr.dt.truncate", "every", DurationUse::Truncate),
    ];
    expected.extend(
        windows
            .into_iter()
            .map(|id| (id, "window_size", DurationUse::Window)),
    );
    expected.extend(
        ["Expr.ewm_mean_by", "Expr.ewm_sum_by"]
            .into_iter()
            .map(|id| (id, "half_life", DurationUse::HalfLife)),
    );
    expected.extend([
        ("Expr.rolling", "period", DurationUse::RollingPeriod),
        ("Expr.rolling", "offset", DurationUse::RollingOffset),
        (
            "LazyFrame.group_by_dynamic",
            "every",
            DurationUse::DynamicEvery { aligned: true },
        ),
        (
            "LazyFrame.group_by_dynamic",
            "period",
            DurationUse::DynamicPeriod,
        ),
        (
            "LazyFrame.group_by_dynamic",
            "offset",
            DurationUse::DynamicOffset,
        ),
        ("LazyFrame.rolling", "period", DurationUse::RollingPeriod),
        ("LazyFrame.rolling", "offset", DurationUse::RollingOffset),
    ]);
    expected.sort_by_key(|(id, _, _)| *id);
    assert_eq!(named, expected);
}
