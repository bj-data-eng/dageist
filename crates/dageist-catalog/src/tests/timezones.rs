use crate::{Kind, entries};

#[test]
fn only_the_zone_of_a_call_that_localizes_converts_or_makes_a_datetime_is_a_time_zone() {
    let mut named: Vec<(&str, &str, bool)> = entries()
        .iter()
        .flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .filter(|parameter| parameter.kind() == Kind::TimeZone)
                .map(|parameter| {
                    (
                        entry.id().as_str(),
                        parameter.name(),
                        parameter.takes_no_time_zone(),
                    )
                })
        })
        .collect();
    named.sort_unstable();
    // The signatures of `api/polars/python.txt`: `time_zone: str | None` of `replace_time_zone`,
    // which takes the time zone off with `None`, `time_zone: str` of `convert_time_zone`, which
    // does not, and `time_zone: str | None` of `str.to_datetime`, of `polars.datetime`, of
    // `polars.datetime_range` and of `polars.datetime_ranges`, which make a naive `Datetime` where
    // it is not given.
    assert_eq!(
        named,
        [
            ("Expr.dt.convert_time_zone", "time_zone", false),
            ("Expr.dt.replace_time_zone", "time_zone", true),
            ("Expr.str.to_datetime", "time_zone", true),
            ("polars.datetime", "time_zone", true),
            ("polars.datetime_range", "time_zone", true),
            ("polars.datetime_ranges", "time_zone", true),
        ]
    );
}
