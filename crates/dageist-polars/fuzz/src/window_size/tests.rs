//! What the guard holds and what it lets through. No test here asks Polars of a window grouping.

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series, TimeUnit, col, df};
use serde_json::{Value, json};

use super::*;
use crate::doc::{
    self, call, choice, column, column_call, document, element, evaluating, expression_from,
    grouping, many, rolled, split, step, then, window_grouping,
};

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
        let read = std::slice::from_ref(parsed);
        (
            windows(read, &[&table]),
            evaluation_windows(read, &[&table]),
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

/// The call of `Expr.rolling` over `i` given `period`, and `offset` and `closed` where given.
fn rolling_call(period: &str, offset: Option<&str>, closed: Option<&str>) -> Value {
    let mut windowed = rolled("i", period);
    if let Some(offset) = offset {
        windowed["arguments"]["offset"] = duration(offset);
    }
    if let Some(closed) = closed {
        windowed["arguments"]["closed"] = choice(closed);
    }
    windowed
}

/// `polars.len()` followed by `methods`, a receiver that reads no column.
fn length_then(methods: Vec<Value>) -> Value {
    expression_from(call("polars.len", json!({})), methods)
}

/// `len().rolling("i", period)`.
fn windowed(period: &str) -> Value {
    length_then(vec![rolled("i", period)])
}

/// The document of a `select` of `items`.
fn selecting(items: Vec<Value>) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )])
}

/// `aggregate` in the `agg` of a `group_by` of `i`.
fn aggregating(aggregate: Value) -> String {
    document(vec![grouping(
        "s",
        json!({ "by": many(vec![column("i")]) }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![aggregate]) }),
        )],
    )])
}

/// `aggregate` in the `agg` of the window grouping `entry` by `i` given `arguments`.
fn in_windows(entry: &str, mut arguments: Value, aggregate: Value) -> String {
    arguments["index_column"] = index();
    document(vec![window_grouping(
        "s",
        entry,
        arguments,
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![aggregate]) }),
        )],
    )])
}

/// The documents that hold `item` where Polars computes windows on groups: in each, a period of no
/// time is one that Polars does not check.
fn on_groups(item: &Value) -> Vec<(&'static str, String)> {
    let having = document(vec![grouping(
        "s",
        json!({ "by": many(vec![column("i")]) }),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![item.clone()]) }),
            ),
            call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![column("i")]) }),
            ),
        ],
    )]);
    let over = then(
        item.clone(),
        [call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("i")]) }),
        )],
    );
    let receiver = then(item.clone(), [rolled("i", "1i")]);
    let mut documents = vec![
        ("agg", aggregating(item.clone())),
        ("having", having),
        ("over", selecting(vec![over])),
        ("the receiver of rolling", selecting(vec![receiver])),
        (
            "the agg of rolling",
            in_windows(
                "LazyFrame.rolling",
                json!({ "period": duration("1i") }),
                item.clone(),
            ),
        ),
        (
            "the agg of group_by_dynamic",
            in_windows(
                "LazyFrame.group_by_dynamic",
                json!({ "every": duration("1i") }),
                item.clone(),
            ),
        ),
    ];
    for (name, entry) in [
        ("join_where", "LazyFrame.join_where"),
        ("pivot", "LazyFrame.pivot"),
    ] {
        documents.push((
            name,
            document(vec![step(
                "s",
                entry,
                json!({ "predicates": many(vec![item.clone()]) }),
            )]),
        ));
    }
    // A body over the elements of a value, a struct body and the keys of a group.
    for entry in [
        "Expr.arr.agg",
        "Expr.arr.eval",
        "Expr.cumulative_eval",
        "Expr.list.agg",
        "Expr.list.eval",
        "Expr.list.filter",
        "Expr.struct.eval",
        "Expr.struct.with_fields",
    ] {
        documents.push((
            entry,
            selecting(vec![length_then(vec![call(
                entry,
                json!({ "expr": item.clone() }),
            )])]),
        ));
    }
    for root in ["polars.element", "polars.field"] {
        documents.push((
            root,
            selecting(vec![
                item.clone(),
                expression_from(call(root, json!({})), Vec::new()),
            ]),
        ));
    }
    documents
}

#[test]
fn a_period_of_no_time_in_the_unit_of_the_index_is_held_back_on_groups() {
    let index_of = |dtype: DataType| indexed(&[0, 1, 2], dtype);
    let datetime = |unit| DataType::Datetime(unit, None);
    // Each period is zero, negative or below one unit of the index, as Polars computes it: `2i` is
    // 2 nanoseconds, and a unit of a calendar is not one of them.
    let cases = [
        (
            index_of(DataType::Int64),
            vec!["0i", "-1i", "0ns", "0d", "-1d", ""],
        ),
        (
            index_of(datetime(TimeUnit::Milliseconds)),
            vec!["0ms", "999us", "1us", "2i", "999999ns", "-1ms"],
        ),
        (
            index_of(datetime(TimeUnit::Microseconds)),
            vec!["0us", "999ns", "2i", "-1us"],
        ),
        (
            index_of(datetime(TimeUnit::Nanoseconds)),
            vec!["0ns", "0i", "-1ns"],
        ),
        (index_of(DataType::Date), vec!["0d", "999ns", "2i", "-1d"]),
    ];
    for (table, periods) in &cases {
        for period in periods {
            for (name, text) in on_groups(&windowed(period)) {
                assert!(held(&text, table), "{period} in {name}");
            }
        }
    }
    // A period of one unit, or more, is asked there. A unit of the other kind is what Polars
    // computes of it: `1d` on an integer is 86400000000000, and `2000i` on a `Datetime` of
    // microseconds is 2 of them.
    let asked = [
        (index_of(DataType::Int64), vec!["1i", "1ns", "1d", "1i1d"]),
        (
            index_of(datetime(TimeUnit::Milliseconds)),
            vec!["1ms", "1d", "1000000i"],
        ),
        (
            index_of(datetime(TimeUnit::Microseconds)),
            vec!["1us", "1mo", "2000i"],
        ),
        (index_of(datetime(TimeUnit::Nanoseconds)), vec!["1ns", "2i"]),
        (index_of(DataType::Date), vec!["1us", "1d"]),
    ];
    for (table, periods) in &asked {
        for period in periods {
            for (name, text) in on_groups(&windowed(period)) {
                // The windows of three rows nest at most twice here, far below the bound.
                assert!(!held(&text, table), "{period} in {name}");
            }
        }
    }
}

#[test]
fn a_period_that_polars_refuses_on_a_whole_table_is_asked_there() {
    let int = indexed(&[0, 1, 2], DataType::Int64);
    let ms = indexed(&[0, 1, 2], DataType::Datetime(TimeUnit::Milliseconds, None));
    for (table, period) in [
        (&int, "0i"),
        (&int, "-1i"),
        (&int, "1d"),
        (&ms, "0ms"),
        (&ms, "-1ms"),
        (&ms, "2i"),
    ] {
        for closed in [None, Some("none")] {
            let item = length_then(vec![rolling_call(period, None, closed)]);
            assert!(!held(&selecting(vec![item]), table), "{period}");
        }
    }
    // A period below one unit passes Polars' check there, and closed on neither side its windows
    // end before they begin.
    for closed in [None, Some("left"), Some("right"), Some("both")] {
        let item = length_then(vec![rolling_call("999us", None, closed)]);
        assert!(!held(&selecting(vec![item]), &ms), "{closed:?}");
    }
    for offset in [None, Some("-1d")] {
        let item = length_then(vec![rolling_call("999us", offset, Some("none"))]);
        assert!(held(&selecting(vec![item]), &ms), "{offset:?}");
    }
    // What Polars refuses there makes no window, however many rows there are: a period that is
    // not positive, a string that is no duration and a unit of the other kind in the `offset`.
    let past = counting(317, DataType::Int64);
    let refused = [
        ("1d", Some("1i")),
        ("0i", None),
        ("-1i", None),
        ("1x", None),
        ("1i", Some("1x")),
        ("1i", Some("1d")),
    ];
    for (period, offset) in refused {
        let item = length_then(vec![rolling_call(period, offset, None)]);
        assert!(!held(&selecting(vec![item]), &past), "{period} {offset:?}");
    }
    let item = length_then(vec![rolling_call("999us", Some("1i"), Some("none"))]);
    assert!(!held(&selecting(vec![item]), &ms));
}

#[test]
fn an_offset_that_takes_a_window_past_the_end_of_int64_is_held_back() {
    let table = indexed(&[0, 1, 2], DataType::Int64);
    let windowed = |period: &str, offset: Option<&str>| {
        selecting(vec![length_then(vec![rolling_call(period, offset, None)])])
    };
    // 2^62 is 4611686018427387904: the offset and the period together stay below it.
    assert!(!held(&windowed("1i", Some("4611686018427387902i")), &table));
    assert!(held(&windowed("1i", Some("4611686018427387903i")), &table));
    assert!(held(&windowed("1i", Some("-4611686018427387903i")), &table));
    assert!(held(&windowed("4611686018427387904i", Some("0i")), &table));
    // With no offset it is the negated period.
    assert!(!held(&windowed("2305843009213693951i", None), &table));
    assert!(held(&windowed("2305843009213693952i", None), &table));
    assert!(held(&windowed("9223372036854775808i", None), &table));
    assert!(held(&windowed("1i", Some("9223372036854775808i")), &table));
    // So is an index near the end.
    let near = indexed(&[0, i64::MAX], DataType::Int64);
    assert!(held(&windowed("1i", None), &near));
}

/// The table of `rows` rows whose column `i` counts them, in `dtype`.
fn counting(rows: i64, dtype: DataType) -> DataFrame {
    indexed(&(0..rows).collect::<Vec<_>>(), dtype)
}

#[test]
fn the_rows_that_the_windows_of_an_expression_hold_are_bounded_nested_and_beside() {
    // A window for each row, of at most the rows: 316 rows are 99,856, 317 are 100,489.
    let one = selecting(vec![windowed("1i")]);
    for dtype in [DataType::Int64, DataType::UInt32, DataType::UInt64] {
        assert!(!held(&one, &counting(316, dtype.clone())), "{dtype}");
        assert!(held(&one, &counting(317, dtype.clone())), "{dtype}");
    }
    // Nested windows multiply: 46 rows are 46^2 + 46^3 = 99,452, 47 are 106,032.
    let nested = selecting(vec![then(windowed("1i"), [rolled("i", "1i")])]);
    assert!(!held(&nested, &counting(46, DataType::Int64)));
    assert!(held(&nested, &counting(47, DataType::Int64)));
    // Windows beside each other add: 223 rows are 2 * 223^2 = 99,458, 224 are 100,352.
    let beside = selecting(vec![windowed("1i"), windowed("2i")]);
    assert!(!held(&beside, &counting(223, DataType::Int64)));
    assert!(held(&beside, &counting(224, DataType::Int64)));
}

#[test]
fn a_pattern_as_the_index_of_an_expression_is_counted_as_windows_over_each_column() {
    // Two columns, `i` and `j`, that count the rows: 223 rows are 2 * 223^2 = 99,458 rows in
    // windows, 224 are 100,352.
    let twice = |rows: i64| {
        let counted: Vec<i64> = (0..rows).collect();
        df!("i" => counted.clone(), "j" => counted).expect("a table")
    };
    let over = |name: &str, period: &str| selecting(vec![length_then(vec![rolled(name, period)])]);
    for name in ["*", "^[ij]$", "^i$"] {
        assert!(!held(&over(name, "1i"), &twice(223)), "{name}");
        assert!(held(&over(name, "1i"), &twice(224)), "{name}");
        // A table of no rows makes no window.
        assert!(!held(&over(name, "1i"), &twice(0)), "{name}");
    }
    // What holds a column back holds back a pattern that can match it: an index near the end of
    // `Int64`, and on groups a `period` below zero.
    let near = df!("i" => [0_i64, 1], "j" => [0_i64, i64::MAX]).expect("a table");
    assert!(held(&over("*", "1i"), &near));
    assert!(held(
        &aggregating(length_then(vec![rolled("*", "-1i")])),
        &twice(3)
    ));
    // The factor is the columns of the widest table that the document reads.
    let narrow = df!("k" => [0_i64]).expect("a table");
    assert!(past_what_is_asked(
        &over("*", "1i"),
        &[&narrow, &twice(224)],
        &[]
    ));
    // Polars expands the expression that holds a pattern, so the factors of two patterns
    // multiply: 111 rows are 4 * 2 * 111^2 = 98,568 rows in windows, 112 are 100,352.
    let beside = selecting(vec![
        length_then(vec![rolled("*", "1i")]),
        length_then(vec![rolled("*", "2i")]),
    ]);
    assert!(!held(&beside, &twice(111)));
    assert!(held(&beside, &twice(112)));
    // The windows of a case count the factor too: 3 rows and 2 columns make 6.
    let (read, _) = fragments(&over("*", "1i"));
    assert_eq!(windows(&read, &[&twice(3)]), Some(6));
    // In a body, which columns a pattern matches is not read.
    let elements = || then(element(), [rolled("i", "1i")]);
    assert!(!held_in_a_body(
        column("l"),
        "Expr.list.eval",
        elements(),
        3
    ));
    for name in ["*", "^i$"] {
        let body = then(element(), [rolled(name, "1i")]);
        assert!(
            held_in_a_body(column("l"), "Expr.list.eval", body, 3),
            "{name}"
        );
    }
    // In a predicate of `join_where` a column can carry the suffix of the other table, so the
    // columns that a pattern matches are ones the guard cannot read.
    let joined = document(vec![step(
        "s",
        "LazyFrame.join_where",
        json!({ "predicates": many(vec![length_then(vec![rolled("*", "1i")])]) }),
    )]);
    assert!(held(&joined, &twice(3)));
}

#[test]
fn an_expression_in_the_aggregates_of_a_window_grouping_is_counted_in_each_window() {
    // `rolling` of the table has a window for each row: 46^3 = 97,336, 47^3 = 103,823.
    let rows = in_windows(
        "LazyFrame.rolling",
        json!({ "period": duration("1i") }),
        windowed("1i"),
    );
    assert!(!held(&rows, &counting(46, DataType::Int64)));
    assert!(held(&rows, &counting(47, DataType::Int64)));
    // `group_by_dynamic` of `i` from 0 to `rows - 1` by `1i` has `rows + 2` windows: 47 of 45 rows
    // squared are 95,175, and 48 of 46 rows squared are 101,568.
    let dynamic = in_windows(
        "LazyFrame.group_by_dynamic",
        json!({ "every": duration("1i") }),
        windowed("1i"),
    );
    assert!(!held(&dynamic, &counting(45, DataType::Int64)));
    assert!(held(&dynamic, &counting(46, DataType::Int64)));
    // Two window groupings cannot be counted.
    let two = document(vec![
        step(
            "s",
            "LazyFrame.rolling",
            json!({ "index_column": index(), "period": duration("1i") }),
        ),
        step(
            "t",
            "LazyFrame.rolling",
            json!({ "index_column": index(), "period": duration("1i") }),
        ),
    ]);
    assert!(held(&two, &three()));
}

#[test]
fn the_rows_of_the_windows_of_an_expression_are_those_of_the_largest_table() {
    // A connected table of 317 rows beside three rows: a call in a key of a join reads either.
    let text = selecting(vec![windowed("1i")]);
    let large = counting(317, DataType::Int64);
    assert!(past_what_is_asked(&text, &[&three(), &large], &[]));
    assert!(!past_what_is_asked(
        &text,
        &[&three(), &counting(316, DataType::Int64)],
        &[]
    ));
}

#[test]
fn an_expression_rolling_that_cannot_be_read_is_held_back() {
    let table = indexed(&[0, 1, 2], DataType::Int64);
    let given =
        |arguments: Value| selecting(vec![length_then(vec![call("Expr.rolling", arguments)])]);
    let index = || json!({ "columns": ["i"] });
    assert!(!held(
        &given(json!({ "index_column": index(), "period": duration("1i") })),
        &table
    ));
    for arguments in [
        json!({ "index_column": index() }),
        json!({ "period": duration("1i") }),
        json!({ "index_column": index(), "period": { "string": "1i" } }),
        json!({ "index_column": index(), "period": duration("1i"), "offset": { "string": "1i" } }),
        json!({ "index_column": column("i"), "period": duration("1i") }),
        json!({ "index_column": { "columns": ["i", "i"] }, "period": duration("1i") }),
    ] {
        assert!(held(&given(arguments.clone()), &table), "{arguments}");
    }
    // A `closed` that cannot be read may be `none`.
    let ms = indexed(&[0, 1], DataType::Datetime(TimeUnit::Milliseconds, None));
    let closed = json!({ "index_column": index(), "period": duration("999us"), "closed": "none" });
    assert!(held(&given(closed), &ms));
    // A call that is no method of an expression is one the guard does not read.
    assert!(held(
        &selecting(vec![expression_from(rolled("i", "1i"), Vec::new())]),
        &table
    ));
    // A document of several steps, one that starts elsewhere and a string that cannot be read.
    let two = document(vec![
        step("s", "LazyFrame.reverse", json!({})),
        step(
            "t",
            "LazyFrame.select",
            json!({ "exprs": many(vec![windowed("1i")]) }),
        ),
    ]);
    assert!(held(&two, &table));
    let mut started: Value = serde_json::from_str(&selecting(vec![windowed("1i")])).expect("JSON");
    started["start"] = call("polars.scan_csv", json!({}));
    assert!(held(&started.to_string(), &table));
    assert!(held("{\"entry\": \"Expr.rolling\"", &table));
}

#[test]
fn what_polars_refuses_of_an_index_is_asked_of_an_expression_rolling() {
    // A dtype the method takes none of, and a column that no table holds, whatever the period is.
    let float = indexed(&[0, 1], DataType::Float64);
    assert!(!held(&aggregating(windowed("0i")), &float));
    let lacking = length_then(vec![rolled("z", "0i")]);
    assert!(!held(&aggregating(lacking.clone()), &three()));
    // In a predicate of `join_where` a column can carry the suffix of the other table, so a name
    // that no table holds is one the guard cannot read.
    let joined = document(vec![step(
        "s",
        "LazyFrame.join_where",
        json!({ "predicates": many(vec![lacking]) }),
    )]);
    assert!(held(&joined, &three()));
    // A table of no rows makes no window.
    let empty = indexed(&[], DataType::Int64);
    assert!(!held(&aggregating(windowed("0i")), &empty));
}

/// A `select` of a `rolling` whose receiver holds `len().rolling("i", period)` in an argument of a
/// method.
fn in_an_argument_of_a_method(period: &str) -> String {
    let added = call("Expr.add", json!({ "other": windowed(period) }));
    let receiver = expression_from(column_call("i"), vec![added, rolled("i", "1i")]);
    selecting(vec![receiver])
}

/// The same in an argument of the root of the receiver.
fn in_an_argument_of_a_root(period: &str) -> String {
    let root = call(
        "polars.sum_horizontal",
        json!({ "exprs": many(vec![windowed(period)]) }),
    );
    selecting(vec![expression_from(root, vec![rolled("i", "1i")])])
}

#[test]
fn a_call_in_an_argument_of_a_receiver_is_on_groups_and_counted_in_each_window() {
    for nested in [in_an_argument_of_a_method, in_an_argument_of_a_root] {
        assert!(held(&nested("-1i"), &counting(3, DataType::Int64)));
        // 46 rows are 46^2 + 46^3 = 99,452 rows in windows, 47 are 106,032.
        assert!(!held(&nested("1i"), &counting(46, DataType::Int64)));
        assert!(held(&nested("1i"), &counting(47, DataType::Int64)));
    }
}

/// The document of one `LazyFrame.rolling` by `i` given `period`, and `offset` and `closed` where
/// given.
fn rolling_step(period: &str, offset: Option<&str>, closed: Option<&str>) -> String {
    let mut arguments = json!({ "index_column": index(), "period": duration(period) });
    if let Some(offset) = offset {
        arguments["offset"] = duration(offset);
    }
    if let Some(closed) = closed {
        arguments["closed"] = choice(closed);
    }
    document(vec![step("s", "LazyFrame.rolling", arguments)])
}

#[test]
fn a_rolling_step_closed_on_neither_side_is_held_back_for_a_period_below_one_unit() {
    let ms = indexed(&[0, 1, 2], DataType::Datetime(TimeUnit::Milliseconds, None));
    let date = indexed(&[0, 1, 2], DataType::Date);
    let none = Some("none");
    // Polars takes a period below one unit, and its windows closed on neither side can end before
    // they begin.
    for offset in [None, Some("-1d")] {
        assert!(
            held(&rolling_step("999us", offset, none), &ms),
            "{offset:?}"
        );
    }
    assert!(held(&rolling_step("999ns", None, none), &date));
    // Closed on a side, no window ends before it begins, and a period of one unit is one.
    for closed in [None, Some("left"), Some("right"), Some("both")] {
        assert!(
            !held(&rolling_step("999us", None, closed), &ms),
            "{closed:?}"
        );
    }
    assert!(!held(&rolling_step("1ms", None, none), &ms));
    // What Polars refuses before it makes a window is asked: a period that is not positive, a
    // string that is no duration and a unit of the other kind.
    for (period, offset) in [
        ("0ms", None),
        ("-999us", None),
        ("2i", Some("1ms")),
        ("999us", Some("1i")),
        ("1x", Some("1ms")),
        ("999us", Some("1x")),
    ] {
        assert!(
            !held(&rolling_step(period, offset, none), &ms),
            "{period} {offset:?}"
        );
    }
    // A `closed` that cannot be read may be `none`, and amounts past an `i64` give no period to
    // compare with the unit.
    let mut unread: Value = serde_json::from_str(&rolling_step("999us", None, None)).expect("JSON");
    unread["steps"][0]["call"]["arguments"]["closed"] = json!("none");
    assert!(held(&unread.to_string(), &ms));
    assert!(held(
        &rolling_step("99999999999999999999ms", None, none),
        &ms
    ));
    assert!(held(
        &rolling_step("1ms", Some("99999999999999999999ms"), none),
        &ms
    ));
}

#[test]
fn a_select_with_a_rolling_expression_is_held_through_the_path_of_a_single_step() {
    let step = |text: String| {
        dageist_editor::document::Document::read(&text, crate::asked_policy())
            .expect("a document")
            .steps()[0]
            .clone()
    };
    let no_table = |_: &str| None;
    let through = |step: &Step, rows: i64| {
        let table = counting(rows, DataType::Int64);
        let held = past_what_is_asked_of_step(step, &table, Connected::tables(&no_table));
        let asked = crate::ask::resolve_schema(step, 0, &table, Connected::tables(&no_table))
            .expect("a step that can be asked")
            .schema;
        (
            held,
            asked
                .err()
                .is_some_and(|refused| refused.reason == crate::doc::WINDOW_NOT_ASKED),
        )
    };
    // Each window of 316 rows holds at most 316 of them: 99,856 rows, and 317 are past.
    let small = step(selecting(vec![windowed("2i")]));
    assert!(groups_by_windows(&small));
    assert_eq!(through(&small, 316), (false, false));
    assert_eq!(through(&small, 317), (true, true));
    // A negative period inside a window is on groups, where Polars does not check it.
    let windowed_over = step(selecting(vec![then(
        windowed("-1i"),
        [call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("i")]) }),
        )],
    )]));
    assert_eq!(through(&windowed_over, 3), (true, true));
}

/// `rows` rows of `i`, which counts them.
fn counted_rows(rows: i64) -> DataFrame {
    df!("i" => (0..rows).collect::<Vec<_>>()).expect("a table")
}

/// `element().rolling(index_column="i", period="1i")`.
fn rolled_elements() -> Value {
    then(element(), [rolled("i", "1i")])
}

/// Whether the guard holds `receiver` followed by `entry` of `body` on `rows` rows.
fn held_in_a_body(receiver: Value, entry: &str, body: Value, rows: i64) -> bool {
    let item = evaluating(receiver, entry, body);
    held(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )]),
        &counted_rows(rows),
    )
}

/// The column `i` as arrays of the width `width`.
fn arrays(width: i64) -> Value {
    then(
        column("i"),
        [call(
            "Expr.list.to_array",
            json!({ "width": doc::integer(width) }),
        )],
    )
}

#[test]
fn a_window_in_a_body_by_an_index_that_no_table_holds_is_held_back() {
    // In a body `''` is the element, over each list of which Polars makes the windows, and no
    // table tells anything of them.
    let over = |index: &str, period: &str| then(element(), [rolled(index, period)]);
    let in_one = |body: Value, table: &DataFrame| {
        let item = evaluating(column("l"), "Expr.list.eval", body);
        held(&selecting(vec![item]), table)
    };
    for period in ["0i", "-1i", "1i"] {
        assert!(in_one(over("", period), &three()), "{period}");
        let inner = evaluating(element(), "Expr.list.eval", over("", period));
        assert!(in_one(inner, &three()), "{period} in two bodies");
    }
    assert!(in_one(over("z", "1i"), &three()));
    let unnamed = df!("" => [0_i64, 1, 2]).expect("a table");
    assert!(in_one(over("", "1i"), &unnamed));
    // Outside a body Polars refuses the call before it makes a window.
    let outside = selecting(vec![then(column("i"), [rolled("", "1i")])]);
    assert!(!held(&outside, &three()));
}

#[test]
fn the_windows_of_a_body_are_counted_over_the_longest_connected_list() {
    // Each of 10 runs of 10 values makes 10 windows of 10 rows, 1,000 in all. A connected list of
    // 50 values makes them 50 cubed, 125,000.
    let item = evaluating(column("l"), "Expr.list.eval", rolled_elements());
    let text = selecting(vec![item]);
    let rows = counted_rows(10);
    assert!(!past_what_is_asked(&text, &[&rows], &[]));
    let list = Series::new("x".into(), (0..50_i64).collect::<Vec<_>>());
    assert!(past_what_is_asked(&text, &[&rows], &[&list]));
}

#[test]
fn a_window_in_a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
    // Each of as many runs as there are pairs makes as many windows of as many rows: 45 pairs of
    // rows cubed are 91,125, and 50 cubed is past.
    let held_on = |first: i64, second: i64| {
        let predicate = evaluating(column("i"), "Expr.list.eval", rolled_elements());
        let text = document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
        )]);
        past_what_is_asked(&text, &[&counted_rows(first), &counted_rows(second)], &[])
    };
    assert!(!held_on(5, 9));
    assert!(held_on(5, 10));
}

#[test]
fn the_windows_of_an_expression_rolling_in_a_body_are_counted_over_its_runs() {
    // Each of `n` runs of at most `n` values makes `n` windows of at most `n` rows: 46 cubed is
    // 97,336 and 47 cubed is past 100,000.
    let lists = |rows| held_in_a_body(column("l"), "Expr.list.eval", rolled_elements(), rows);
    assert!(!lists(46));
    assert!(lists(47));
    // An array of the width 1,000 runs 1,000 times, on the 10 values of 10 rows: 100,000.
    let wide = |width| held_in_a_body(arrays(width), "Expr.arr.eval", rolled_elements(), 10);
    assert!(!wide(1_000));
    assert!(wide(1_001));
    // A body of a list in the body of an array of the width 100: 10 times as many runs.
    let twice = |width| {
        let inner = evaluating(element(), "Expr.list.eval", rolled_elements());
        held_in_a_body(arrays(width), "Expr.arr.eval", inner, 10)
    };
    assert!(!twice(100));
    assert!(twice(101));
}

#[test]
fn a_literal_list_on_a_table_of_no_rows_makes_windows_in_its_body() {
    // One run over 316 values makes 316 windows of at most 316 rows, which are 99,856, and 317
    // are past.
    let held = |values: i64| {
        let items: Vec<Value> = (0..values).map(|item| json!({ "integer": item })).collect();
        let list = expression_from(
            call("polars.lit", json!({ "value": { "list": items } })),
            Vec::new(),
        );
        held_in_a_body(list, "Expr.list.eval", rolled_elements(), 0)
    };
    assert!(!held(316));
    assert!(held(317));
}

#[test]
fn an_expression_rolling_behind_a_receiver_that_the_guard_cannot_count_is_held_back() {
    let unread = || then(column("s"), [split()]);
    assert!(held_in_a_body(
        unread(),
        "Expr.list.eval",
        rolled_elements(),
        1
    ));
    let inner = evaluating(element(), "Expr.list.eval", rolled_elements());
    assert!(held_in_a_body(unread(), "Expr.list.eval", inner, 1));
}
