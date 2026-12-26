//! What the guard holds and what it lets through. No test here asks Polars of a window grouping.

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, TimeUnit, col, df};
use serde_json::{Value, json};

use super::*;
use crate::doc::{call, document, step};

/// Three rows: `i` of 0, 1 and 100.
fn three() -> DataFrame {
    df!("i" => [0_i64, 1, 100]).expect("a table")
}

/// The table of `index` cast to `dtype` as the column `i`.
fn indexed(index: &[i64], dtype: DataType) -> DataFrame {
    DataFrame::new(index.len(), vec![Series::new("i".into(), index).into()])
        .and_then(|table| table.lazy().with_column(col("i").cast(dtype)).collect())
        .expect("a table")
}

fn duration(text: &str) -> Value {
    json!({ "duration": text })
}

fn index() -> Value {
    json!({ "columns": ["i"] })
}

/// The document of one `group_by_dynamic` by `i` given `every`, `period` and `offset`.
fn dynamic(every: &str, period: Option<&str>, offset: Option<&str>) -> String {
    let mut arguments = json!({ "index_column": index(), "every": duration(every) });
    if let Some(period) = period {
        arguments["period"] = duration(period);
    }
    if let Some(offset) = offset {
        arguments["offset"] = duration(offset);
    }
    document(vec![step("s", "LazyFrame.group_by_dynamic", arguments)])
}

/// The document of one `rolling` by `i`.
fn rolling(period: &str) -> String {
    document(vec![step(
        "s",
        "LazyFrame.rolling",
        json!({ "index_column": index(), "period": duration(period) }),
    )])
}

fn held(text: &str, table: &DataFrame) -> bool {
    past_what_is_asked(text, &[table], &[])
}

#[test]
fn the_windows_of_a_dynamic_grouping_are_counted_from_the_span_the_period_and_the_offset() {
    // `i` spans 100. (100 + period + |offset|) / every + 2 windows, at most 10,000.
    let table = three();
    assert!(!held(&dynamic("1i", None, None), &table));
    assert!(!held(&dynamic("1i", Some("1i"), Some("9897i")), &table));
    assert!(held(&dynamic("1i", Some("1i"), Some("9898i")), &table));
    assert!(held(&dynamic("1i", Some("1i"), Some("-9898i")), &table));
    // A period of 9,998 with a span of 0 is 10,000 windows, and one more is past.
    let one = df!("i" => [5_i64]).expect("a table");
    assert!(!held(&dynamic("1i", Some("9998i"), None), &one));
    assert!(held(&dynamic("1i", Some("9999i"), None), &one));
    // A `Datetime` of milliseconds: a span of an hour by 1ms is past, by 1s is not.
    let hour = indexed(
        &[0, 3_600_000],
        DataType::Datetime(TimeUnit::Milliseconds, None),
    );
    assert!(held(&dynamic("1ms", None, None), &hour));
    assert!(!held(&dynamic("1s", None, None), &hour));
}

#[test]
fn the_rows_that_the_windows_hold_together_are_bounded() {
    // Each of 40 rows is in up to period / every + 2 = 2,502 windows: 100,080 rows.
    let rows: Vec<i64> = (0..40).collect();
    let table = indexed(&rows, DataType::Int64);
    assert!(!held(&dynamic("1i", Some("2400i"), None), &table));
    assert!(held(&dynamic("1i", Some("2500i"), None), &table));
    // `rolling` holds at most the rows times the rows: 316 rows are 99,856, 317 are 100,489.
    let at: Vec<i64> = (0..316).collect();
    let past: Vec<i64> = (0..317).collect();
    assert!(!held(&rolling("2i"), &indexed(&at, DataType::Int64)));
    assert!(held(&rolling("2i"), &indexed(&past, DataType::Int64)));
}

#[test]
fn an_every_of_zero_or_below_the_time_unit_is_held_back_on_a_table_with_rows() {
    let table = three();
    let ms = indexed(&[0, 1], DataType::Datetime(TimeUnit::Milliseconds, None));
    let date = indexed(&[0, 1], DataType::Date);
    assert!(held(&dynamic("0i", None, None), &table));
    assert!(held(&dynamic("0ns", None, None), &table));
    assert!(held(&dynamic("", None, None), &table));
    assert!(held(&dynamic("1us", None, None), &ms));
    assert!(held(&dynamic("0d", None, None), &date));
    assert!(held(&dynamic("999ns", None, None), &date));
    assert!(!held(&dynamic("1ms", None, None), &ms));
    // Polars reads a `Date` in microseconds, and a table of no rows makes no window.
    let empty = indexed(&[], DataType::Int64);
    assert!(!held(&dynamic("0i", None, None), &empty));
}

#[test]
fn what_polars_refuses_before_it_makes_a_window_is_asked() {
    let table = three();
    let ms = indexed(&[0, 1], DataType::Datetime(TimeUnit::Milliseconds, None));
    let float = indexed(&[0, 1], DataType::Float64);
    let unsigned = indexed(&[0, 1], DataType::UInt32);
    // A negative `every`, a time unit beside an integer and `i` beside a time, a string that is no
    // duration, a dtype the method takes none of and a column that the table lacks.
    assert!(!held(&dynamic("-1i", None, None), &table));
    assert!(!held(&dynamic("1d", None, None), &table));
    assert!(!held(&dynamic("1i", None, None), &ms));
    assert!(!held(&dynamic("1i", Some("1d"), None), &table));
    assert!(!held(&dynamic("1x", None, None), &table));
    assert!(!held(&dynamic("0i", None, None), &float));
    assert!(!held(&dynamic("0i", None, None), &unsigned));
    assert!(held(
        &rolling("2i"),
        &indexed(&(0..317).collect::<Vec<_>>(), DataType::UInt32)
    ));
    let lacking = document(vec![step(
        "s",
        "LazyFrame.group_by_dynamic",
        json!({ "index_column": { "columns": ["z"] }, "every": duration("0i") }),
    )]);
    assert!(!held(&lacking, &table));
}

#[test]
fn an_index_near_the_end_of_int64_and_an_amount_past_it_are_held_back() {
    let near = indexed(&[0, i64::MAX], DataType::Int64);
    let least = indexed(&[i64::MIN, 0], DataType::Int64);
    let far = indexed(&[0, i64::MAX], DataType::UInt64);
    let date = indexed(&[0, 100_000_000], DataType::Date);
    assert!(held(&dynamic("1000000i", None, None), &near));
    assert!(held(&dynamic("1000000i", None, None), &least));
    assert!(held(&rolling("2i"), &near));
    assert!(held(&rolling("2i"), &far));
    assert!(held(&rolling("2d"), &date));
    assert!(held(&dynamic("9223372036854775808i", None, None), &three()));
    assert!(held(
        &dynamic("1i", Some("999999999999999999y"), None),
        &three()
    ));
}

#[test]
fn a_document_of_several_steps_and_an_unread_string_are_held_back() {
    let two = document(vec![
        step("s", "LazyFrame.reverse", json!({})),
        step(
            "t",
            "LazyFrame.rolling",
            json!({ "index_column": index(), "period": duration("1i") }),
        ),
    ]);
    assert!(held(&two, &three()));
    assert!(held("{\"entry\": \"LazyFrame.rolling\"", &three()));
    assert!(!held("{\"entry\": \"Expr.rolling_sum\"", &three()));
    // A document of no window grouping is none of this guard's.
    let select = document(vec![step("s", "LazyFrame.select", json!({}))]);
    assert!(!held(&select, &three()));
}

#[test]
fn the_guards_of_sizes_count_an_expression_once_for_each_window() {
    let found = |every: &str| {
        let text = dynamic(every, None, None);
        let parsed: Value = serde_json::from_str(&text).expect("a document");
        parsed
    };
    let table = three();
    let windows_of = |parsed: &Value| {
        let mut found = Vec::new();
        range_size::calls(parsed, &mut found);
        (
            windows(&found, &[&table]),
            dynamic_windows(&found, &[&table]),
        )
    };
    // (100 + 10) / 10 + 2.
    assert_eq!(windows_of(&found("10i")), (Some(13), Some(13)));
    let rows = json!({ "steps": [{ "call": call(
        "LazyFrame.rolling",
        json!({ "index_column": index(), "period": duration("1i") }),
    ) }] });
    assert_eq!(windows_of(&rows), (Some(3), Some(1)));
}
