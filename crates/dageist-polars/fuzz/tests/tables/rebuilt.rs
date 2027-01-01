//! A sample of the committed lines, rebuilt on Polars' own API and run again:
//! what Polars does now is what the line says.

use dageist_polars::polars_types::polars_example_dtype;

use polars::prelude::{DataType, Expr, NamedFrom, PolarsError, Scalar, Series, col, lit};

use dageist_catalog::allowed::table::{DtypeLine, Outcome, Tables};
use dageist_catalog::allowed::{Representative, dtype_name};
use dageist_engine_contract::Stage;
use dageist_polars::polars_types::from_polars_dtype;

use super::generate::takes_a_value_of_the_column;
use super::oracle::{Seen, see};
use super::sample::Frames;

/// The call of a line of the dtype table made by hand, for the entries listed.
///
/// `Err` is a call that cannot be made: Polars takes `shift`'s `n` and `fill_value` as a scalar,
/// the integer `1` cast to the argument's dtype, and refuses that cast for some dtypes. Where the
/// tables measure the scalar as a value of a column, it is the first value of `b`.
fn by_hand(
    entry: &str,
    parameter: Option<&str>,
    receiver: Representative,
    argument: Representative,
) -> Option<Result<Expr, PolarsError>> {
    let (a, b) = (col("a"), col("b"));
    let scalar = || {
        if parameter.is_some_and(|parameter| {
            takes_a_value_of_the_column(entry, parameter, receiver, argument)
        }) {
            return Ok(col("b").first());
        }
        let value = if matches!(argument, Representative::Categorical | Representative::Enum) {
            Series::new("literal".into(), ["1d"])
        } else {
            Series::new("literal".into(), [1_i64])
        };
        value
            .strict_cast(&polars_example_dtype(argument))
            .and_then(|series| {
                Ok(lit(Scalar::new(
                    series.dtype().clone(),
                    series.get(0)?.into_static(),
                )))
            })
    };
    Some(Ok(match (entry, parameter) {
        ("Expr.cum_count", None) => a.cum_count(false),
        ("Expr.cum_max", None) => a.cum_max(false),
        ("Expr.cum_sum", None) => a.cum_sum(false),
        ("Expr.dt.date", None) => a.dt().date(),
        ("Expr.dt.month_start", None) => a.dt().month_start(),
        ("Expr.dt.time", None) => a.dt().time(),
        ("Expr.dt.total_days", None) => a.dt().total_days(false),
        ("Expr.first", None) => a.first(),
        ("Expr.last", None) => a.last(),
        ("Expr.len", None) => a.len(),
        ("Expr.max", None) => a.max(),
        ("Expr.min", None) => a.min(),
        ("Expr.sum", None) => a.sum(),
        ("Expr.is_null", None) => a.is_null(),
        ("Expr.is_not_null", None) => a.is_not_null(),
        ("Expr.shift", None) => a.shift(lit(1)),
        ("Expr.shift", Some("n")) => match scalar() {
            Ok(one) => a.shift(one),
            Err(error) => return Some(Err(error)),
        },
        ("Expr.shift", Some("fill_value")) => match scalar() {
            Ok(one) => a.shift_and_fill(lit(1), one),
            Err(error) => return Some(Err(error)),
        },
        ("Expr.eq", Some("other")) => a.eq(b),
        ("Expr.ne", Some("other")) => a.neq(b),
        ("Expr.gt", Some("other")) => a.gt(b),
        ("Expr.ge", Some("other")) => a.gt_eq(b),
        ("Expr.lt", Some("other")) => a.lt(b),
        ("Expr.le", Some("other")) => a.lt_eq(b),
        ("Expr.sub", Some("other")) => a - b,
        ("Expr.dt.offset_by", Some("by")) => a.dt().offset_by(b),
        _ => return None,
    }))
}

#[test]
fn a_sample_of_the_dtype_table_is_what_polars_does_when_the_call_is_made_by_hand() {
    // In the order of their text, so that the sample is the same from run to run.
    let mut committed: Vec<DtypeLine> = Tables::committed()
        .dtypes
        .iter()
        .map(
            |((entry, parameter, receiver, argument), outcome)| DtypeLine {
                entry,
                parameter,
                receiver,
                argument,
                outcome: outcome.clone(),
            },
        )
        .collect();
    committed.sort_by_cached_key(DtypeLine::render);
    let mut checked = 0;
    let mut gaps = 0;
    for line in committed.iter().step_by(23) {
        // A root function has no receiver, and no line is rebuilt for it.
        let Some(receiver) = line.receiver else {
            continue;
        };
        let argument = line.argument.unwrap_or(receiver);
        let Some(call) = by_hand(line.entry, line.parameter, receiver, argument) else {
            continue;
        };
        let frames = Frames::new(receiver, argument, &DataType::Int64)
            .measuring(line.entry, receiver, argument);
        let seen = match &call {
            Ok(call) => see(&frames.rows, &frames.empty, |frame| {
                frame.select([call.clone()])
            }),
            Err(_) => Seen::Refused(Stage::SchemaResolution),
        };
        let context = format!(
            "{} on {} with {:?} {}",
            line.entry, receiver, line.parameter, argument
        );
        match (&line.outcome, seen) {
            (Outcome::Allowed(Some(produces)), Seen::Ran(dtype)) => {
                assert_eq!(
                    produces.result.to_string(),
                    dtype_name(&from_polars_dtype(&dtype)),
                    "{context}"
                );
            }
            (Outcome::Refused(reason), Seen::Refused(stage)) => {
                assert_eq!(reason.stage, stage, "{context}: {}", reason.text);
                gaps += usize::from(stage == Stage::Execution);
            }
            // The schema and the rows gave different dtypes: the table calls that a refusal.
            (Outcome::Refused(reason), Seen::Ran(_))
                if reason.text.starts_with("the schema says") => {}
            (outcome, seen) => panic!("{context}: the table says {outcome}, Polars gave {seen:?}"),
        }
        checked += 1;
    }
    assert!(checked > 200, "only {checked} lines were rebuilt");
    assert!(
        gaps > 10,
        "the sample found {gaps} that only the rows refuse"
    );
}
