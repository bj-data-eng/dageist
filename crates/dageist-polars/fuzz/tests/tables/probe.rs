//! Running a combination: whether Polars accepts it, and why not.

use std::error::Error;
use std::panic::{AssertUnwindSafe, catch_unwind};

use polars::prelude::{DataFrame, DataType, LazyFrame, PolarsError};

use dageist_catalog::allowed::table::{Outcome, Produces, Reason, ResultLength};
use dageist_catalog::allowed::without_the_measuring_frame;
use dageist_catalog::allowed::{Representative, ResultDtype, dtype_name};
use dageist_engine_contract::BuildError;
use dageist_engine_contract::Stage;
use dageist_polars::polars_types::from_polars_dtype;

use super::sample::{Frames, SAMPLE_ROWS};

/// `text` without the counters in the names that Polars gives its temporary columns:
/// `_POLARS_TMP_PHYS_2512` is `_POLARS_TMP_PHYS_`.
fn without_counters(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("_POLARS_") {
        kept.push_str(&rest[..at]);
        let name = &rest[at..];
        let end = name
            .find(|character: char| !(character.is_ascii_uppercase() || character == '_'))
            .unwrap_or(name.len());
        kept.push_str(&name[..end]);
        let after = &name[end..];
        let digits = after
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(after.len());
        rest = &after[digits..];
    }
    kept.push_str(rest);
    kept
}

/// `text` without the two lengths Polars counts when it says that the arguments of a call have
/// different lengths: `have different lengths (2 != 1)` is `have different lengths`. A pivot's
/// aggregate is evaluated over the values of each group, and which group Polars reports first is
/// not fixed.
fn without_lengths(text: &str) -> String {
    const WORDS: &str = "have different lengths (";
    let mut kept = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(WORDS) {
        let after = &rest[at + WORDS.len()..];
        let Some(close) = after.find(')') else {
            break;
        };
        kept.push_str(&rest[..at + WORDS.len() - 2]);
        rest = &after[close + 1..];
    }
    kept.push_str(rest);
    kept
}

/// Polars' reason, as the tables keep it: its message without the plan and the
/// expression it adds after a blank line, with each run of whitespace a single
/// space, no counter of temporary columns, no lengths of arguments that
/// differ and no `Categorical` or `Enum` value. Nothing in it is an address, a
/// time or a code that the categories of the process decide.
pub(super) fn normalised(message: &str) -> String {
    let head = message.split("\n\n").next().unwrap_or_default();
    without_a_categorical_value(without_lengths(&without_counters(
        &head.split_whitespace().collect::<Vec<_>>().join(" "),
    )))
}

/// `message` without a `Categorical` or an `Enum` value that Polars debugs, as its code and the
/// size of the mapping of the process, which the columns made before it decide.
fn without_a_categorical_value(message: String) -> String {
    if message.contains(": CategoricalOwned(") || message.contains(": EnumOwned(") {
        without_the_measuring_frame(&message).into_owned()
    } else {
        message
    }
}

fn polars_reason(stage: Stage, error: &PolarsError) -> Reason {
    Reason {
        stage,
        text: normalised(&error.to_string()),
    }
}

/// The message a panic carries.
fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    format!("Polars panicked: {}", normalised(&message))
}

/// A call the generator built that the catalogue refuses for a reason of its
/// own, not Polars': a mistake of the generator, not a finding.
#[derive(Debug)]
pub(super) struct GeneratorBug(pub String);

/// What running a plan came to: the schema Polars resolved and the table it
/// gave on rows.
pub(super) struct Measured {
    pub schema: polars::prelude::SchemaRef,
    pub rows: DataFrame,
}

impl Measured {
    /// What the plan gives when it is one column: its dtype, and its result length on the three
    /// rows of the sample.
    pub(super) fn produces(&self) -> Option<Produces> {
        let mut columns = self.schema.iter();
        let (Some((_, dtype)), None) = (columns.next(), columns.next()) else {
            return None;
        };
        Some(Produces {
            result: ResultDtype::of_dtype(from_polars_dtype(dtype)),
            // The sample's tables have three rows. Another number of values than one or those is
            // a count that the data or the arguments decide.
            result_length: match self.rows.height() {
                1 => ResultLength::Scalar,
                SAMPLE_ROWS => ResultLength::FrameLength,
                _ => ResultLength::Counted,
            },
        })
    }
}

/// Builds the plan to run on one of the sample tables.
pub(super) type Plan<'a> = &'a (dyn Fn(&Frames, bool) -> Result<LazyFrame, BuildError> + Sync);

fn built(plan: Plan<'_>, frames: &Frames, empty: bool, stage: Stage) -> Result<LazyFrame, Reason> {
    match plan(frames, empty) {
        Ok(frame) => Ok(frame),
        Err(BuildError::Rejected(error)) => {
            let native = error
                .source()
                .and_then(|source| source.downcast_ref::<PolarsError>())
                .expect("a build backend error retains its Polars source");
            Err(polars_reason(stage, native))
        }
        // A `Datetime` in nanoseconds of parts the rows decide is refused by the catalogue before
        // Polars is asked, because Polars panics on the rows it cannot hold. The table keeps the
        // refusal the engine gives, at schema resolution, where it is given.
        Err(BuildError::NanosecondDatetime(reason)) => Err(Reason {
            stage,
            text: normalised(&reason),
        }),
        Err(other) => std::panic::panic_any(GeneratorBug(other.to_string())),
    }
}

fn run(plan: Plan<'_>, frames: &Frames) -> Result<Measured, Reason> {
    let mut frame = built(plan, frames, false, Stage::SchemaResolution)?;
    let schema = frame
        .collect_schema()
        .map_err(|error| polars_reason(Stage::SchemaResolution, &error))?;
    let rows = frame
        .collect()
        .map_err(|error| polars_reason(Stage::Execution, &error))?;
    let same = |left: &DataType, right: &DataType| {
        left == right
            || Representative::of(&from_polars_dtype(left))
                .is_some_and(|class| Some(class) == Representative::of(&from_polars_dtype(right)))
    };
    if rows.schema().len() != schema.len()
        || rows
            .schema()
            .iter()
            .zip(schema.iter())
            .any(|((_, planned), (_, ran))| !same(planned, ran))
    {
        return Err(Reason {
            stage: Stage::Execution,
            text: format!(
                "the schema says {} and the rows give {}",
                dtypes_of(&schema),
                dtypes_of(rows.schema())
            ),
        });
    }
    built(plan, frames, true, Stage::EmptyExecution)?
        .collect()
        .map_err(|error| polars_reason(Stage::EmptyExecution, &error))?;
    Ok(Measured { schema, rows })
}

fn dtypes_of(schema: &polars::prelude::Schema) -> String {
    schema
        .iter()
        .map(|(_, dtype)| dtype_name(&from_polars_dtype(dtype)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Runs `plan` on the sample tables: its schema, its rows and an empty table.
/// It is allowed only when all three succeed.
pub(super) fn measure(plan: Plan<'_>, frames: &Frames) -> Result<Measured, Reason> {
    let _session = dageist_polars::PolarsSession::start();
    catch_unwind(AssertUnwindSafe(|| run(plan, frames))).unwrap_or_else(|payload| {
        if let Some(bug) = payload.downcast_ref::<GeneratorBug>() {
            panic!("the generator built an invalid call: {}", bug.0);
        }
        Err(Reason {
            stage: Stage::Execution,
            text: panic_text(payload.as_ref()),
        })
    })
}

/// The outcome of a plan that gives one column.
pub(super) fn outcome(plan: Plan<'_>, frames: &Frames) -> Outcome {
    match measure(plan, frames) {
        Ok(measured) => Outcome::Allowed(measured.produces()),
        Err(reason) => Outcome::Refused(reason),
    }
}

#[test]
fn the_lengths_of_arguments_that_differ_are_not_kept_in_a_reason() {
    assert_eq!(
        normalised(
            "lengths don't match: arguments for `ewm_mean_by` have different lengths (0 != 1)\n\nplan"
        ),
        "lengths don't match: arguments for `ewm_mean_by` have different lengths"
    );
    assert_eq!(
        normalised("arguments of `fill_null` have different lengths (2 != 3) and more"),
        "arguments of `fill_null` have different lengths and more"
    );
    assert_eq!(
        normalised("have different lengths (never closed"),
        "have different lengths (never closed"
    );
    assert_eq!(
        normalised(
            "invalid value of 'n' in shift: EnumOwned(2, CategoricalMapping { max_categories: 7, \
             upper_bound: 7 })"
        ),
        "invalid value of 'n' in shift"
    );
}
