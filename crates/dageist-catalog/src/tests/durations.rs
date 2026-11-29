use dageist_engine_contract::polars::DurationUse;

use crate::entries;

#[test]
fn only_the_duration_of_a_method_that_reads_a_text_as_one_is_a_duration_string() {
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
    // The signatures of `api/polars/python.txt`: `str | timedelta | Expr` for the length of the
    // period a moment is cut or rounded to, and the amount `offset_by` moves it by.
    assert_eq!(
        named,
        [
            ("Expr.dt.offset_by", "by", DurationUse::Offset),
            ("Expr.dt.round", "every", DurationUse::Round),
            ("Expr.dt.truncate", "every", DurationUse::Cut),
        ]
    );
}
