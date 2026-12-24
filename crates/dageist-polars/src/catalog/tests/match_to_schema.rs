//! `match_to_schema`, built through the catalogue and run on small tables. The expected columns,
//! dtypes and values are what Python Polars 2.2.0 gives of the same calls, recorded here by hand:
//! each test says the call.
//!
//! The table holds `i` `Int32` 1, null, 3; `f` `Float32` 0.5, null, 2.5; `s` `String` "a", null,
//! "b".

use polars::prelude::{DataFrame, DataType, IntoLazy, LazyFrame, df};

use crate::catalog::{Argument, Arguments, BuildError};

use super::build::{choice, columns, floats, integers, names, pairs, run, schema, step};

const ENTRY: &str = "LazyFrame.match_to_schema";

fn table() -> LazyFrame {
    df!(
        "i" => [Some(1_i32), None, Some(3)],
        "f" => [Some(0.5_f32), None, Some(2.5)],
        "s" => [Some("a"), None, Some("b")],
    )
    .expect("a table")
    .lazy()
}

/// The `schema` argument of the pairs of a column and a dtype.
fn wanted(columns_of: &[(&str, DataType)]) -> (&'static str, Argument) {
    let entries = columns_of
        .iter()
        .map(|(name, dtype)| (columns(&[name]), Argument::Dtype(dtype.clone())))
        .collect();
    ("schema", pairs(entries))
}

/// The step of `frame` with `schema` and `options`, each a parameter and its word.
fn matched(
    frame: LazyFrame,
    schema_argument: (&'static str, Argument),
    options: &[(&'static str, &str)],
) -> Result<LazyFrame, BuildError> {
    let mut arguments = Arguments::new().with(schema_argument.0, schema_argument.1);
    for (parameter, word) in options {
        arguments = arguments.with(parameter, choice(word));
    }
    step(ENTRY, frame, &arguments)
}

/// What Polars says of the step at schema resolution, which the step must refuse.
fn refused(frame: LazyFrame) -> String {
    crate::startup::ensure();
    frame
        .clone()
        .collect_schema()
        .expect_err("Polars refuses the step")
        .to_string()
}

fn every_dtype() -> [(&'static str, DataType); 3] {
    [
        ("s", DataType::String),
        ("i", DataType::Int64),
        ("f", DataType::Float64),
    ]
}

/// The table with every option that the schema of [`every_dtype`] needs.
const CASTS: [(&str, &str); 2] = [("integer_cast", "upcast"), ("float_cast", "upcast")];

#[test]
fn match_to_schema_gives_the_columns_of_the_schema_in_its_order_and_dtypes() {
    // `lf.match_to_schema({"s": pl.String, "i": pl.Int64, "f": pl.Float64},
    // integer_cast="upcast", float_cast="upcast")`
    let step = matched(table(), wanted(&every_dtype()), &CASTS).expect("a step");
    assert_eq!(names(step.clone()), ["s", "i", "f"]);
    let types = schema(step.clone());
    assert_eq!(types.get("i"), Some(&DataType::Int64));
    assert_eq!(types.get("f"), Some(&DataType::Float64));
    assert_eq!(types.get("s"), Some(&DataType::String));
    let result = run(step);
    assert_eq!(integers(&result, "i"), [Some(1), None, Some(3)]);
    assert_eq!(floats(&result, "f"), [Some(0.5), None, Some(2.5)]);
}

#[test]
fn match_to_schema_refuses_a_wider_integer_and_float_unless_the_cast_upcasts() {
    // Each of `integer_cast` and `float_cast` is `forbid` unless it is given, and each casts
    // only the columns of its own dtypes.
    let message = refused(matched(table(), wanted(&every_dtype()), &CASTS[1..]).expect("a step"));
    assert!(message.contains("column i"), "{message}");
    let message = refused(matched(table(), wanted(&every_dtype()), &CASTS[..1]).expect("a step"));
    assert!(message.contains("column f"), "{message}");
    let message = refused(
        matched(
            table(),
            wanted(&every_dtype()),
            &[("integer_cast", "forbid"), ("float_cast", "upcast")],
        )
        .expect("a step"),
    );
    assert!(message.contains("column i"), "{message}");
}

#[test]
fn match_to_schema_inserts_a_missing_column_of_nulls_where_missing_columns_says_insert() {
    let schema_argument = || {
        wanted(&[
            ("i", DataType::Int32),
            ("f", DataType::Float32),
            ("s", DataType::String),
            ("n", DataType::Int64),
        ])
    };
    let message = refused(matched(table(), schema_argument(), &[]).expect("a step"));
    assert!(message.contains("missing columns"), "{message}");
    let step =
        matched(table(), schema_argument(), &[("missing_columns", "insert")]).expect("a step");
    assert_eq!(names(step.clone()), ["i", "f", "s", "n"]);
    let result = run(step);
    assert_eq!(result.height(), 3);
    assert_eq!(integers(&result, "n"), [None, None, None]);
}

#[test]
fn match_to_schema_leaves_out_an_extra_column_where_extra_columns_says_ignore() {
    let schema_argument = || wanted(&[("i", DataType::Int32)]);
    let message = refused(matched(table(), schema_argument(), &[]).expect("a step"));
    assert!(message.contains("extra columns"), "{message}");
    let step = matched(table(), schema_argument(), &[("extra_columns", "ignore")]).expect("a step");
    assert_eq!(names(step.clone()), ["i"]);
    assert_eq!(run(step).height(), 3);
}

#[test]
fn match_to_schema_takes_a_name_given_twice_at_its_first_position_with_its_last_dtype() {
    // Python's mapping `{"s": pl.Int8, "i": pl.Int32, "f": pl.Float32, "s": pl.String}` is
    // `{"s": pl.String, "i": pl.Int32, "f": pl.Float32}`.
    let step = matched(
        table(),
        wanted(&[
            ("s", DataType::Int8),
            ("i", DataType::Int32),
            ("f", DataType::Float32),
            ("s", DataType::String),
        ]),
        &[],
    )
    .expect("a step");
    assert_eq!(names(step.clone()), ["s", "i", "f"]);
    assert_eq!(schema(step).get("s"), Some(&DataType::String));
}

#[test]
fn match_to_schema_gives_one_row_where_the_schema_keeps_no_column_and_inserts_one() {
    // `lf.match_to_schema({"n": pl.Int64}, missing_columns="insert", extra_columns="ignore")`
    // gives one row, of a table of three rows and of one of none.
    for frame in [table(), table().limit(0)] {
        let step = matched(
            frame,
            wanted(&[("n", DataType::Int64)]),
            &[("missing_columns", "insert"), ("extra_columns", "ignore")],
        )
        .expect("a step");
        let result: DataFrame = run(step);
        assert_eq!(result.height(), 1);
        assert_eq!(integers(&result, "n"), [None]);
    }
}

#[test]
fn match_to_schema_without_a_schema_names_the_parameter_that_is_missing() {
    let refused = step(ENTRY, table(), &Arguments::new()).map(drop);
    assert!(
        matches!(&refused, Err(BuildError::Missing { parameter }) if parameter == "schema"),
        "{refused:?}"
    );
}
