//! A pivot's aggregate that gives one value per group and is then sorted, run on rows where a
//! group holds several rows.
//!
//! Polars 2.1.0 evaluated `sort` of one value per group as it does the values of a group: it took
//! the indices of the group's rows from that value, and a debug build stopped with a failed bounds
//! check in `Column::take_slice_unchecked` where a release build took them unchecked. Polars 2.2.0
//! makes the sort of one value per group no change (pola-rs/polars#30327). These tests run the
//! aggregates that tripped the check through `Document::run_on` and `Document::rows`, under
//! `catch_unwind` so that a panic is a failure that says which, on a table whose groups hold two
//! and four rows.
//!
//! The expected cells are what Python Polars 2.2.0 gives for `LazyFrame.pivot` with the same
//! aggregate, worked out by hand from the table: the groups of `k` are the rows `0, 1, 3, 4` and
//! `2, 5`, which `h` splits into `x` for the first group and `y` for the second, so the other two
//! cells are null.

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, fixture_engine, many,
    native_dtype, native_rows, step, working_rows,
};
use std::panic::{AssertUnwindSafe, catch_unwind};

use dageist_editor::document::{Document, Outcome};
use dageist_engine_contract::{Inputs, Resolution, StepId, StepRows, TimeZonePolicy};
use polars::prelude::{
    AnyValue, DataFrame, DataType, IntoLazy, NamedFrom, Series, SortMultipleOptions, df,
};
use serde_json::{Value, json};

/// A cell of the pivot, as the expectation says it.
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Integer(i64),
    Float(f64),
    String(String),
    Null,
}

/// The table: two groups of `k`, split by `h`, with a column for each dtype the aggregates take.
fn working(values: &str) -> DataFrame {
    let arrays = Series::new(
        "w".into(),
        [
            [1.0_f64, 1.0],
            [2.0, 4.0],
            [9.0, 9.0],
            [4.0, 6.0],
            [10.0, 10.0],
            [5.0, 5.0],
        ]
        .map(|pair| Series::new("".into(), pair)),
    )
    .cast(&DataType::Array(Box::new(DataType::Float64), 2))
    .expect("arrays of two floats");
    let arrays = if values == "d" {
        arrays
            .cast(&DataType::Array(Box::new(DataType::Decimal(10, 2)), 2))
            .expect("arrays of two decimals")
            .with_name("d".into())
    } else {
        arrays
    };
    let mut frame = df!(
        "k" => [1_i64, 1, 2, 1, 1, 2],
        "h" => ["x", "x", "y", "x", "x", "y"],
        "n" => [1_i64, 2, 3, 4, 5, 6],
        "s" => ["p", "q", "r", "s", "t", "u"],
    )
    .expect("the table");
    frame
        .with_column(polars::prelude::Column::from(arrays))
        .expect("a column of the rows");
    frame
}

fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "on_h",
            "Values of h",
            &fixture_engine().frame_from_lazy(df!("h" => ["x", "y"]).expect("the values").lazy()),
        )
        .expect("an input");
    inputs
}

/// The pivot of `values` whose aggregate has `element` as its root, followed by the methods
/// `methods`.
fn pivot(values: &str, methods: Vec<Value>, maintain_order: bool) -> String {
    document(vec![step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["h"] },
            "on_columns": { "table": "on_h" },
            "index": { "columns": ["k"] },
            "values": { "columns": [values] },
            "aggregate_function": expression_from(call("polars.element", json!({})), methods),
            "maintain_order": { "boolean": maintain_order },
        }),
    )])
}

fn method(entry: &str) -> Value {
    call(entry, json!({}))
}

/// The cells of the rows, by row and then by column, in the order of `k`.
fn cells_of(rows: &DataFrame) -> Vec<Vec<Cell>> {
    let rows = rows
        .sort(["k"], SortMultipleOptions::default())
        .expect("the rows sort by k");
    (0..rows.height())
        .map(|row| {
            rows.columns()
                .iter()
                .map(|column| match column.get(row).expect("a cell") {
                    AnyValue::Int64(integer) => Cell::Integer(integer),
                    AnyValue::UInt32(integer) => Cell::Integer(i64::from(integer)),
                    AnyValue::Float64(float) => Cell::Float(float),
                    AnyValue::String(string) => Cell::String(string.to_owned()),
                    AnyValue::Null => Cell::Null,
                    other => panic!("a cell of a dtype no expectation names: {other:?}"),
                })
                .collect()
        })
        .collect()
}

fn same(found: &[Vec<Cell>], expected: &[Vec<Cell>]) -> bool {
    found.len() == expected.len()
        && found.iter().zip(expected).all(|(found, expected)| {
            found.len() == expected.len()
                && found.iter().zip(expected).all(|pair| match pair {
                    (Cell::Float(found), Cell::Float(expected)) => (found - expected).abs() < 1e-9,
                    (found, expected) => found == expected,
                })
        })
}

/// Runs the document on the rows as the editor does, and says what happened, so that a panic
/// of Polars is a failure that is told.
fn ran(text: &str, frame: &DataFrame) -> Result<Vec<Vec<Cell>>, String> {
    let document = Document::read(text, TimeZonePolicy::Validate)
        .map_err(|error| format!("unreadable: {error}"))?;
    let id = StepId::new("s").expect("an identifier");
    catch_unwind(AssertUnwindSafe(|| {
        let report = document
            .run_on(
                &inputs(),
                &working_rows(frame),
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .map_err(|error| format!("no schema: {error}"))?;
        match (report.steps()[0].outcome(), report.steps()[0].rows()) {
            (Outcome::Valid { .. }, StepRows::Counted(_)) => {}
            (outcome, rows) => return Err(format!("not run: {outcome:?} {rows:?}")),
        }
        document
            .rows(
                &inputs(),
                &working_rows(frame),
                &id,
                100,
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .map(|rows| cells_of(native_rows(&rows)))
            .map_err(|error| format!("no rows: {error}"))
    }))
    .unwrap_or_else(|payload| {
        Err(format!(
            "Polars panicked: {}",
            payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("with no message")
        ))
    })
}

fn integer_literal(k: i64, x: i64, y: i64) -> Vec<Cell> {
    vec![Cell::Integer(k), Cell::Integer(x), Cell::Integer(y)]
}

#[test]
fn a_sum_of_the_group_sorted_in_a_pivot_gives_the_sum_of_each_group() {
    for maintain_order in [false, true] {
        let text = pivot(
            "n",
            vec![method("Expr.sum"), method("Expr.sort")],
            maintain_order,
        );
        assert_eq!(
            ran(&text, &working("n")),
            Ok(vec![integer_literal(1, 12, 0), integer_literal(2, 0, 9)]),
            "maintain_order {maintain_order}"
        );
    }
}

#[test]
fn every_aggregate_of_the_group_sorted_in_a_pivot_gives_one_value_per_group() {
    // The integers `n` of the group `x` are 1, 2, 4 and 5, those of `y` are 3 and 6, and a group
    // that holds no row gives a null, or a count of 0.
    let aggregates = [
        ("Expr.first", Cell::Integer(1), Cell::Integer(3), Cell::Null),
        ("Expr.last", Cell::Integer(5), Cell::Integer(6), Cell::Null),
        ("Expr.max", Cell::Integer(5), Cell::Integer(6), Cell::Null),
        (
            "Expr.n_unique",
            Cell::Integer(4),
            Cell::Integer(2),
            Cell::Integer(0),
        ),
        (
            "Expr.len",
            Cell::Integer(4),
            Cell::Integer(2),
            Cell::Integer(0),
        ),
    ];
    for (entry, x, y, none) in aggregates {
        let text = pivot("n", vec![method(entry), method("Expr.sort")], true);
        assert_eq!(
            ran(&text, &working("n")),
            Ok(vec![
                vec![Cell::Integer(1), x, none.clone()],
                vec![Cell::Integer(2), none, y],
            ]),
            "{entry}"
        );
    }
}

#[test]
fn the_largest_string_of_the_group_sorted_in_a_pivot_is_the_string_of_each_group() {
    let text = pivot("s", vec![method("Expr.max"), method("Expr.sort")], true);
    assert_eq!(
        ran(&text, &working("s")),
        Ok(vec![
            vec![Cell::Integer(1), Cell::String("t".to_owned()), Cell::Null],
            vec![Cell::Integer(2), Cell::Null, Cell::String("u".to_owned())],
        ])
    );
}

#[test]
fn the_skew_of_the_means_of_arrays_sorted_in_a_pivot_is_the_skew_of_each_group() {
    // The means of the arrays of the group `x` are 1, 3, 5 and 10, whose skew is
    // m3 / m2^1.5 with m2 = 11.1875 and m3 = 21.65625, 0.5787402450; the two of the group `y`
    // are 9 and 5, which are as far from their mean on either side.
    let methods = || {
        vec![
            method("Expr.arr.mean"),
            method("Expr.skew"),
            method("Expr.sort"),
        ]
    };
    for (values, maintain_order) in [("w", false), ("w", true), ("d", true)] {
        let expected = vec![
            vec![
                Cell::Integer(1),
                Cell::Float(0.578_740_245_002_337),
                Cell::Null,
            ],
            vec![Cell::Integer(2), Cell::Null, Cell::Float(0.0)],
        ];
        let found = ran(&pivot(values, methods(), maintain_order), &working(values));
        assert!(
            found.as_ref().is_ok_and(|found| same(found, &expected)),
            "{values} maintain_order {maintain_order}: {found:?}"
        );
    }
}

#[test]
fn the_sum_of_the_means_of_arrays_sorted_in_a_pivot_is_the_sum_of_each_group() {
    let methods = vec![
        method("Expr.arr.mean"),
        method("Expr.sum"),
        method("Expr.sort"),
    ];
    let found = ran(&pivot("w", methods, true), &working("w"));
    let expected = vec![
        vec![Cell::Integer(1), Cell::Float(19.0), Cell::Float(0.0)],
        vec![Cell::Integer(2), Cell::Float(0.0), Cell::Float(14.0)],
    ];
    assert!(
        found.as_ref().is_ok_and(|found| same(found, &expected)),
        "{found:?}"
    );
}

/// A select of the step's table cannot read `element()`, so the report gives no dtype after a
/// root that is `element()`, nor after the methods that follow it.
#[test]
fn the_report_gives_no_dtype_for_an_expression_of_element_in_a_pivot() {
    let text = pivot("n", vec![method("Expr.sum")], false);
    let report = Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs(),
            &working_rows(&working("n")),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema");
    let [aggregate] = report.steps()[0].expressions() else {
        panic!("one expression: {:?}", report.steps()[0].expressions());
    };
    assert!(matches!(aggregate.root(), Resolution::NoContext));
    assert!(matches!(aggregate.methods(), [Resolution::NoContext]));
}

/// The root and each method of a part of an aggregate that reads the values, whatever its root is,
/// have the dtypes Polars gives them over those values.
#[test]
fn the_report_gives_the_dtypes_of_the_values_to_a_part_that_reads_them() {
    let dtypes = |values: &str, root: Value, methods: Vec<Value>| {
        let text = document(vec![step(
            "s",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["h"] },
                "on_columns": { "table": "on_h" },
                "index": { "columns": ["k"] },
                "values": { "columns": [values] },
                "aggregate_function": expression_from(root, methods),
            }),
        )]);
        let report = Document::read(&text, TimeZonePolicy::Validate)
            .expect("a document")
            .run_on(
                &inputs(),
                &working_rows(&working(values)),
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .expect("the table has a schema");
        let aggregate = report.steps()[0]
            .expressions()
            .last()
            .expect("an expression")
            .clone();
        std::iter::once(aggregate.root())
            .chain(aggregate.methods())
            .map(|resolution| match resolution {
                Resolution::Dtype(dtype) => native_dtype(dtype),
                other => panic!("not one dtype: {other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let summed = call(
        "Expr.add",
        json!({ "other": expression_from(
            call("polars.element", json!({})),
            vec![method("Expr.sum")],
        ) }),
    );
    let one = call("polars.lit", json!({ "value": { "integer": 1 } }));
    assert_eq!(
        dtypes("n", one, vec![summed]),
        [DataType::Int32, DataType::Int64]
    );
    // `first()` is the element in the body, and no column of the table: the values of `s` are
    // strings, where the first column of the table is `k`, of integers.
    assert_eq!(
        dtypes(
            "s",
            call("polars.first", json!({})),
            vec![method("Expr.max")]
        ),
        [DataType::String, DataType::String]
    );
}

#[test]
fn a_rule_of_a_receiver_is_asked_of_each_dtype_of_a_part_of_a_pivots_aggregate() {
    // `struct(element())` is a struct of integers for the values of `n` and one of strings for
    // those of `s`, and `rolling_mean` takes no `Struct`.
    let text = document(vec![step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["h"] },
            "on_columns": { "table": "on_h" },
            "index": { "columns": ["k"] },
            "values": { "columns": ["n", "s"] },
            "aggregate_function": expression_from(
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![expression_from(call("polars.element", json!({})), Vec::new())]) }),
                ),
                vec![call("Expr.rolling_mean", json!({ "window_size": { "integer": 2 } }))],
            ),
        }),
    )]);
    let refusal = ran(&text, &working("n")).expect_err("a refusal");
    assert!(refusal.contains("do not take a `Struct`"), "{refusal}");
}
