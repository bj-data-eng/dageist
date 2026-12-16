//! The inputs a document's steps can name.

use crate::support::{fixture_engine, parameter_scalar};
use dageist_engine_contract::InputReads;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    ColumnDescription, InputDescription, InputError, InputKind, Inputs, ListOrigin, RequestContext,
};
use polars::prelude::*;

fn describe(inputs: &Inputs) -> Result<Vec<InputDescription>, QueryError<InputError>> {
    fixture_engine().describe_inputs(
        &RequestContext::within(std::time::Duration::from_secs(3600)),
        inputs,
    )
}

/// A column as its accessors give it.
fn shown(columns: &[ColumnDescription]) -> Vec<(&str, &str)> {
    columns
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect()
}

#[test]
fn inputs_describe_themselves_by_name_kind_and_short_dtype() {
    let when = DataType::Datetime(TimeUnit::Microseconds, None);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "sla",
            "SLA by step",
            &fixture_engine().frame_from_lazy(
                df!("step" => ["Intake"], "days" => [1_i64])
                    .expect("a table")
                    .lazy(),
            ),
        )
        .expect("a table");
    inputs
        .add_frame(
            "events",
            "Events",
            &fixture_engine().frame_from_lazy(
                df!("at" => [0_i64])
                    .expect("a table")
                    .lazy()
                    .with_column(col("at").cast(when.clone())),
            ),
        )
        .expect("a table");
    inputs
        .add_parameter(
            "cutoff",
            parameter_scalar(Scalar::new(DataType::Int64, AnyValue::Int64(1))),
        )
        .expect("a value");
    inputs
        .add_parameter(
            "as_of",
            parameter_scalar(Scalar::new(
                when.clone(),
                AnyValue::Datetime(0, TimeUnit::Microseconds, None),
            )),
        )
        .expect("a value");
    inputs
        .add_list(
            "holidays",
            ListOrigin::Column {
                node: "Calendar".to_owned(),
                column: "date".to_owned(),
            },
            fixture_engine().connected_column_from_native(
                Series::new("holidays".into(), [1_i32])
                    .cast(&DataType::Date)
                    .expect("dates"),
            ),
        )
        .expect("a list");

    let described = describe(&inputs).expect("every table has a schema");
    let summary: Vec<(&str, String)> = described
        .iter()
        .map(|input: &InputDescription| {
            let what = match input.kind() {
                InputKind::Table(columns) => format!("table {:?}", shown(columns)),
                InputKind::Value { dtype, .. } => format!("value {dtype}"),
                InputKind::List { dtype, .. } => format!("list {dtype}"),
            };
            (input.name(), what)
        })
        .collect();
    // In the order of the names, with a dtype as its short name: a time unit
    // is spelled out and not Polars' own `datetime[μs]`.
    assert_eq!(
        summary,
        [
            ("as_of", "value Datetime(us)".to_owned()),
            ("cutoff", "value Int64".to_owned()),
            ("events", r#"table [("at", "Datetime(us)")]"#.to_owned()),
            ("holidays", "list Date".to_owned()),
            (
                "sla",
                r#"table [("step", "String"), ("days", "Int64")]"#.to_owned()
            ),
        ]
    );
}

#[test]
fn a_table_whose_schema_polars_cannot_resolve_is_an_error_not_a_guess() {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "broken",
            "Node",
            &fixture_engine().frame_from_lazy(
                df!("a" => [1_i64])
                    .expect("a table")
                    .lazy()
                    .select([col("missing")]),
            ),
        )
        .expect("a table");
    assert!(describe(&inputs).is_err());
}

#[test]
fn no_inputs_describe_as_none() {
    assert!(
        describe(&Inputs::new())
            .expect("nothing to resolve")
            .is_empty()
    );
}

/// A date as a list of the days since the Unix epoch gives it.
fn dates(days: &[i32]) -> Series {
    Series::new("date".into(), days)
        .cast(&DataType::Date)
        .expect("dates")
}

#[test]
fn a_value_is_written_as_polars_writes_it_and_a_null_value_has_no_string() {
    let mut inputs = Inputs::new();
    inputs
        .add_parameter(
            "as_of",
            // 2026-03-02 is day 20,514 of the epoch.
            parameter_scalar(Scalar::new(DataType::Date, AnyValue::Date(20_514))),
        )
        .expect("a date");
    inputs
        .add_parameter(
            "cutoff",
            parameter_scalar(Scalar::new(DataType::Int64, AnyValue::Int64(1))),
        )
        .expect("a whole number");
    inputs
        .add_parameter(
            "label",
            parameter_scalar(Scalar::new(
                DataType::String,
                AnyValue::StringOwned("late".into()),
            )),
        )
        .expect("text");
    inputs
        .add_parameter(
            "nothing",
            parameter_scalar(Scalar::new(DataType::Int64, AnyValue::Null)),
        )
        .expect("a null");
    let described = describe(&inputs).expect("described");
    let values: Vec<(&str, Option<String>)> = described
        .iter()
        .map(|input| match input.kind() {
            InputKind::Value { value, .. } => (input.name(), value.clone()),
            other => panic!("not a value: {other:?}"),
        })
        .collect();
    assert_eq!(
        values,
        [
            ("as_of", Some("2026-03-02".to_owned())),
            ("cutoff", Some("1".to_owned())),
            ("label", Some("late".to_owned())),
            ("nothing", None),
        ]
    );
}

#[test]
fn a_list_gives_its_first_values_as_strings_and_how_many_more_there_are() {
    let mut inputs = Inputs::new();
    inputs
        .add_list(
            "few",
            ListOrigin::Parameter,
            fixture_engine().connected_column_from_native(dates(&[20_515, 20_517])),
        )
        .expect("a list");
    let many: Vec<i32> = (0..10).map(|day| 20_514 + day).collect();
    inputs
        .add_list(
            "many",
            ListOrigin::Parameter,
            fixture_engine().connected_column_from_native(dates(&many)),
        )
        .expect("a list");
    inputs
        .add_list(
            "gaps",
            ListOrigin::Parameter,
            fixture_engine()
                .connected_column_from_native(Series::new("gaps".into(), [Some(1_i64), None])),
        )
        .expect("a list");
    let lists: Vec<(String, Vec<Option<String>>, usize)> = describe(&inputs)
        .expect("described")
        .iter()
        .map(|input| match input.kind() {
            InputKind::List { values, .. } => (
                input.name().to_owned(),
                values.shown().to_vec(),
                values.more(),
            ),
            other => panic!("not a list: {other:?}"),
        })
        .collect();
    let strings = |cells: &[Option<&str>]| -> Vec<Option<String>> {
        cells.iter().map(|cell| cell.map(str::to_owned)).collect()
    };
    assert_eq!(
        lists,
        [
            (
                "few".to_owned(),
                strings(&[Some("2026-03-03"), Some("2026-03-05")]),
                0
            ),
            ("gaps".to_owned(), strings(&[Some("1"), None]), 0),
            (
                "many".to_owned(),
                strings(&[
                    Some("2026-03-02"),
                    Some("2026-03-03"),
                    Some("2026-03-04"),
                    Some("2026-03-05")
                ]),
                6
            ),
        ]
    );
}
