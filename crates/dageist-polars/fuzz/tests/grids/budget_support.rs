//! What the grids of the budget of values a call may make share: the dates and moments they type
//! in, the document of a step, what the walk says of it, and a run of it on a table.
//!
//! A count over the budget is never asked of Polars, so a grid sizes every cell first, and judges
//! one over it from its count.

use dageist_editor::document::{Document, Report, Walk};
use dageist_engine_contract::limits::Limit;
use dageist_engine_contract::{Inputs, RefusalSource, StepRows};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::doc::{
    call, chain, column_then as field_then, document, many, step, whole,
};
use dageist_polars_fuzz::{fixture_engine, with_engine};
use polars::prelude::DataFrame;
use serde_json::{Value, json};

/// The rule that refuses a call that makes more than the budget.
pub(super) const RULE: &str = "values-fit-the-budget";

/// The days from 1970-01-01 to a date.
pub(super) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let of_day = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_day - 719_468
}

/// The date of a number of days from 1970-01-01.
pub(super) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let of_year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let year = of_year + era * 400;
    let of_day = of_era - (365 * of_year + of_year / 4 - of_year / 100);
    let shifted_month = (5 * of_day + 2) / 153;
    let day = of_day - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub(super) fn typed_date(days: i64) -> Value {
    let (year, month, day) = civil_from_days(days);
    chain(
        call(
            "polars.date",
            json!({ "year": whole(year), "month": whole(month), "day": whole(day) }),
        ),
        vec![],
    )
}

/// A moment of a number of microseconds past 1970, made of its parts.
pub(super) fn typed_moment_us(microseconds: i64) -> Value {
    let days = microseconds.div_euclid(86_400_000_000);
    let of_day = microseconds.rem_euclid(86_400_000_000);
    let (year, month, day) = civil_from_days(days);
    chain(
        call(
            "polars.datetime",
            json!({
                "year": whole(year),
                "month": whole(month),
                "day": whole(day),
                "hour": whole(of_day / 3_600_000_000),
                "minute": whole(of_day / 60_000_000 % 60),
                "second": whole(of_day / 1_000_000 % 60),
                "microsecond": whole(of_day % 1_000_000),
            }),
        ),
        vec![],
    )
}

/// A moment of a number of milliseconds past 1970, made of its parts.
pub(super) fn typed_moment(milliseconds: i64) -> Value {
    typed_moment_us(milliseconds * 1_000)
}

/// A time of day of a number of microseconds past midnight, made of its parts.
pub(super) fn typed_time(microseconds: u64) -> Value {
    let microseconds = i64::try_from(microseconds).expect("a time of day");
    chain(
        call(
            "polars.time",
            json!({
                "hour": whole(microseconds / 3_600_000_000),
                "minute": whole(microseconds / 60_000_000 % 60),
                "second": whole(microseconds / 1_000_000 % 60),
                "microsecond": whole(microseconds % 1_000_000),
            }),
        ),
        vec![],
    )
}

/// The first value of a column.
pub(super) fn first_of(column: &str) -> Value {
    field_then(column, vec![call("Expr.first", json!({}))])
}

/// An interval typed in.
pub(super) fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

pub(super) fn whole_count(count: u64) -> Result<i64, String> {
    i64::try_from(count).map_err(|_| "a count no whole number holds".to_owned())
}

/// The document of the one step `select(expression)`.
pub(super) fn document_of(expression: &Value) -> Document {
    document_with(
        "LazyFrame.select",
        &json!({ "exprs": many(vec![expression.clone()]) }),
    )
}

/// The document of the one step `entry` given `arguments`.
pub(super) fn document_with(entry: &str, arguments: &Value) -> Document {
    Document::read(
        &document(vec![step("s", entry, arguments.clone())]),
        dageist_polars_fuzz::asked_policy(),
    )
    .expect("a document")
}

/// What the walk says of the step, and never what Polars does: a count over the budget must not
/// reach it.
pub(super) fn walked(document: &Document, table: &DataFrame, inputs: &Inputs) -> Walk {
    with_engine(|context| {
        document.steps()[0]
            .walk(
                0,
                &from_polars_schema(table.schema()),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the engine answers the walk's questions")
    })
}

/// The rule the walk refused by, or the words it refused in.
pub(super) fn rule_of(walk: &Walk) -> Option<String> {
    walk.refusal()
        .map(|refusal| match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}: {}", refusal.refusal().reason()),
        })
}

/// What the engine reports of the document run on the rows of `table`, or what Polars panicked
/// with.
pub(super) fn ran(
    document: &Document,
    table: &DataFrame,
    inputs: &Inputs,
) -> Result<Report, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_engine(|context| {
            document.run_on(
                inputs,
                &fixture_engine().working_rows_from_native(table.clone()),
                context,
            )
        })
        .expect("the table has a schema")
    }))
    .map_err(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .unwrap_or_default()
    })
}

/// What a run of the first step came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Came {
    /// The step ran on the rows and kept this many.
    Rows(usize),
    /// The engine refused the run for passing a limit of one call, which Polars was not asked to
    /// make: the limit and the count it passed.
    Limit(Limit, u64),
    /// The step ran and failed for another reason, or the walk refused it, in these words.
    Else(String),
}

pub(super) fn came(report: &Report) -> Came {
    let step = &report.steps()[0];
    if let Some(refusal) = step.walk().refusal() {
        return Came::Else(format!(
            "the walk refuses it: {}",
            refusal.refusal().reason()
        ));
    }
    match step.rows() {
        StepRows::Counted(rows) => Came::Rows(rows.kept()),
        StepRows::Failed(error) => match error.limit() {
            Some(exceeded) => Came::Limit(exceeded.limit(), exceeded.requested()),
            None => Came::Else(format!("the run failed: {error}")),
        },
        other => Came::Else(format!("{other:?}")),
    }
}
