//! What the guard holds and what it lets through. No test here asks Polars for a list of
//! `repeat_by`.

use polars::prelude::{DataFrame, DataType, NamedFrom, Series, df};
use serde_json::{Value, json};

use super::*;
use crate::doc::{
    call, column, column_call, document, element, evaluating, expression_from, integer_literal,
    many, rolled, split, step, string_literal, then, window_grouping,
};

/// Three rows: `a` of the integers 1, 2 and 3, `n` of the counts 1, 0 and 2, and `s` of strings of
/// 1, 2 and 10 characters.
fn three() -> DataFrame {
    df!(
        "a" => [1_i64, 2, 3],
        "n" => [1_i64, 0, 2],
        "s" => ["x", "yy", "zzzzzzzzzz"]
    )
    .expect("a table")
}

/// The expression `root` followed by `repeat_by` of `by` and then by `after`.
fn repeated(root: Value, by: Value, after: Vec<Value>) -> Value {
    let mut methods = vec![call("Expr.repeat_by", json!({ "by": by }))];
    methods.extend(after);
    expression_from(root, methods)
}

/// The document of a `select` of `items`.
fn selecting(items: Vec<Value>) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )])
}

fn held_on(table: &DataFrame, root: Value, by: Value) -> bool {
    past_what_is_asked(
        &selecting(vec![repeated(root, by, Vec::new())]),
        &[table],
        &[],
    )
}

/// Whether the guard holds `root.repeat_by(by)` on the table of three rows.
fn held(root: Value, by: Value) -> bool {
    held_on(&three(), root, by)
}

fn literal_of(value: Value, dtype: &str) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({ "value": value, "dtype": crate::doc::dtype(dtype) }),
        ),
        Vec::new(),
    )
}

#[test]
fn a_count_is_held_from_just_past_a_million_values_of_three_rows() {
    // Three rows of one value each: 333,333 a row makes 999,999 values, and one more a row makes
    // 1,000,002.
    assert!(!held(column_call("a"), integer_literal(333_333)));
    assert!(held(column_call("a"), integer_literal(333_334)));
    // A count that is no expression is one the guard cannot read.
    assert!(held(column_call("a"), json!({ "integer": 1 })));
    // The last count that a `UInt32` holds makes billions, which Polars would ask for.
    assert!(held(column_call("a"), integer_literal(i64::from(u32::MAX))));
    assert!(held(
        column_call("a"),
        literal_of(json!({ "integer": 400_000 }), "Int64")
    ));
}

#[test]
fn a_count_that_polars_refuses_or_reads_as_none_makes_no_value() {
    for by in [
        integer_literal(-1),
        integer_literal(i64::from(u32::MAX) + 1),
        integer_literal(i64::MAX),
        literal_of(json!({ "boolean": null }), "Int64"),
        literal_of(json!({ "integer": 5_000_000 }), "Time"),
    ] {
        // A `Time` of 5,000,000 nanoseconds is a count of as many, which is held, not refused.
        let time = by.to_string().contains("Time");
        assert_eq!(held(column_call("a"), by.clone()), time, "{by}");
    }
    // A float, a string and a Boolean are read as Polars casts them.
    assert!(!held(
        column_call("a"),
        literal_of(json!({ "float": 2.5 }), "Float64")
    ));
    assert!(held(
        column_call("a"),
        literal_of(json!({ "float": 4.0e5 }), "Float64")
    ));
    assert!(held(column_call("a"), string_literal("400000")));
    assert!(!held(column_call("a"), string_literal("2")));
    assert!(!held(
        column_call("a"),
        literal_of(json!({ "boolean": true }), "Boolean")
    ));
}

#[test]
fn a_column_of_counts_is_read_from_every_table() {
    let by = column("n");
    assert!(!held(column_call("a"), by.clone()));
    let large = df!("a" => [1_i64, 2, 3], "n" => [1_i64, 0, 400_000]).expect("a table");
    assert!(held_on(&large, column_call("a"), by.clone()));
    // A column whose every value a `UInt32` holds not is refused by Polars whatever the rows.
    let past = df!("a" => [1_i64, 2, 3], "n" => [1_i64 << 40, 1 << 41, 1 << 42]).expect("a table");
    assert!(!held_on(&past, column_call("a"), by.clone()));
    // One value among them that it holds is read as the most it holds.
    let mixed = df!("a" => [1_i64, 2, 3], "n" => [1_i64, 1 << 40, 2]).expect("a table");
    assert!(held_on(&mixed, column_call("a"), by.clone()));
    // A date is its days: 19,000 on three rows is 57,000 values, 400,000 days is more.
    let days = |day: i32| {
        DataFrame::new(
            1,
            vec![
                Series::new("a".into(), [1_i64]).into(),
                Series::new("n".into(), [day])
                    .cast(&DataType::Date)
                    .expect("a date")
                    .into(),
            ],
        )
        .expect("a table")
    };
    assert!(!held_on(&days(19_000), column_call("a"), by.clone()));
    assert!(held_on(&days(1_000_001), column_call("a"), by.clone()));
    // A column that no table holds, a calculation and a condition are counts the guard cannot
    // read.
    assert!(held(column_call("a"), column("missing")));
    let product = expression_from(
        column_call("n"),
        vec![call("Expr.mul", json!({ "other": integer_literal(2) }))],
    );
    assert!(held(column_call("a"), product));
    // A sum is read as the greatest value once for each row: 2 three times here, and 400,000
    // three times there.
    let sum = expression_from(column_call("n"), vec![call("Expr.sum", json!({}))]);
    assert!(!held(column_call("a"), sum.clone()));
    assert!(held_on(&large, column_call("a"), sum));
    // A subset of a column is read as the column.
    let head = expression_from(column_call("n"), vec![call("Expr.head", json!({}))]);
    assert!(!held(column_call("a"), head));
}

#[test]
fn the_key_of_a_join_is_counted_on_both_tables() {
    // A join evaluates its key on each of its two tables of three rows: 166,666 a row makes
    // 999,996 values on the two, and one more a row makes 1,000,002.
    for entry in ["LazyFrame.join", "LazyFrame.join_asof"] {
        let joining = |count: i64| {
            let key = repeated(column_call("a"), integer_literal(count), Vec::new());
            document(vec![step(
                "s",
                entry,
                json!({ "other": { "table": "other" }, "on": { "list": [key] } }),
            )])
        };
        let tables = [&three(), &three()];
        assert!(
            !past_what_is_asked(&joining(166_666), &tables, &[]),
            "{entry}"
        );
        assert!(
            past_what_is_asked(&joining(166_667), &tables, &[]),
            "{entry}"
        );
    }
}

#[test]
fn a_key_of_left_on_and_right_on_is_counted_on_both_tables_at_a_count_of_one() {
    // The counts of the calls are multiplied, not added, so a count of 1 on each side counts the
    // pair once: strings of 166,666 characters on three rows of each side make 999,996, and of one
    // character more 1,000,002.
    for entry in ["LazyFrame.join", "LazyFrame.join_asof"] {
        let joining = |length: usize| {
            let key = repeated(column_call("s"), integer_literal(1), Vec::new());
            let document = document(vec![step(
                "s",
                entry,
                json!({
                    "other": { "table": "other" },
                    "left_on": { "list": [key.clone()] },
                    "right_on": { "list": [key] },
                }),
            )]);
            let strings = vec!["x".repeat(length); 3];
            let table = df!("s" => strings).expect("a table");
            past_what_is_asked(&document, &[&table, &table], &[])
        };
        assert!(!joining(166_666), "{entry}");
        assert!(joining(166_667), "{entry}");
    }
}

#[test]
fn a_fill_of_a_frame_step_is_counted_for_each_column() {
    // 20,000 copies of a value of the column `a` on three rows are 60,000 values, and of its three
    // columns 180,000; of the column `s`, of 10 characters, 600,000 and 1,800,000.
    for (entry, parameter) in [
        ("LazyFrame.fill_null", "value"),
        ("LazyFrame.shift", "fill_value"),
    ] {
        let fill = repeated(column_call("s"), integer_literal(20_000), Vec::new());
        let document = document(vec![step("s", entry, json!({ parameter: fill }))]);
        assert!(past_what_is_asked(&document, &[&three()], &[]), "{entry}");
    }
    assert!(!held(column_call("s"), integer_literal(20_000)));
}

#[test]
fn the_size_of_a_value_multiplies_the_count() {
    // 40,000 copies of a string of 10 characters on three rows are 1,200,000 characters.
    assert!(held(column_call("s"), integer_literal(40_000)));
    assert!(!held(column_call("a"), integer_literal(40_000)));
    // A list of 5 elements is 5 values.
    let list = DataFrame::new(
        1,
        vec![Series::new("l".into(), [Series::new("".into(), [1_i64, 2, 3, 4, 5])]).into()],
    )
    .expect("a table");
    // The five elements can each evaluate the call, so 40,000 copies are 1,000,000 values.
    assert!(!held_on(&list, column_call("l"), integer_literal(40_000)));
    assert!(held_on(&list, column_call("l"), integer_literal(40_001)));
    // A string literal is its characters.
    let written = expression_from(
        call("polars.lit", json!({ "value": { "string": "abcde" } })),
        Vec::new(),
    );
    let root = written["expression"]["root"].clone();
    assert!(!held(root.clone(), integer_literal(66_666)));
    assert!(held(root, integer_literal(66_667)));
}

#[test]
fn a_value_that_is_no_column_and_no_literal_is_bounded_by_the_document_or_not_at_all() {
    // The sum of a column is no larger than every value of the tables and the document together.
    let sum = expression_from(column_call("a"), vec![call("Expr.sum", json!({}))]);
    let after = |first: &str| {
        expression_from(
            column_call("a"),
            vec![
                call(first, json!({})),
                call("Expr.repeat_by", json!({ "by": integer_literal(3) })),
            ],
        )
    };
    let text = selecting(vec![after("Expr.sum")]);
    assert!(!past_what_is_asked(&text, &[&three()], &[]));
    // One whose document makes a value longer has no bound.
    let padded = selecting(vec![after("Expr.str.pad_start")]);
    assert!(past_what_is_asked(&padded, &[&three()], &[]));
    assert!(!past_what_is_asked(
        &selecting(vec![repeated(
            sum["expression"]["root"].clone(),
            integer_literal(3),
            Vec::new()
        )]),
        &[&three()],
        &[]
    ));
}

#[test]
fn the_counts_of_several_calls_multiply_and_a_window_counts_more_evaluations() {
    // 100 times 100 copies on three rows are 30,000 values, 1,000 times 1,000 are 3,000,000.
    let twice = |count: i64| {
        selecting(vec![repeated(
            column_call("a"),
            integer_literal(count),
            vec![call(
                "Expr.repeat_by",
                json!({ "by": integer_literal(count) }),
            )],
        )])
    };
    assert!(!past_what_is_asked(&twice(100), &[&three()], &[]));
    assert!(past_what_is_asked(&twice(1_000), &[&three()], &[]));
    // Under a window each of the three rows can be evaluated once for each of them.
    let over = selecting(vec![repeated(
        column_call("a"),
        integer_literal(120_000),
        vec![call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("n")]) }),
        )],
    )]);
    assert!(past_what_is_asked(&over, &[&three()], &[]));
    assert!(!held(column_call("a"), integer_literal(120_000)));
}

#[test]
fn a_document_of_several_steps_and_one_that_cannot_be_read_are_held() {
    let one = repeated(column_call("a"), integer_literal(1), Vec::new());
    let selected = |id: &str| {
        step(
            id,
            "LazyFrame.select",
            json!({ "exprs": many(vec![one.clone()]) }),
        )
    };
    let two = document(vec![selected("s"), selected("t")]);
    assert!(past_what_is_asked(&two, &[&three()], &[]));
    assert!(past_what_is_asked(
        "{\"steps\": [ repeat_by",
        &[&three()],
        &[]
    ));
    assert!(!past_what_is_asked("{\"steps\": [ head", &[&three()], &[]));
    // A document with no call of it is asked, whatever its size.
    let other = selecting(vec![column("a")]);
    assert!(!past_what_is_asked(&other, &[&three()], &[]));
}

#[test]
fn a_predicate_of_join_where_is_counted_on_every_pair_of_rows() {
    // Three rows beside three make nine pairs: 111,111 copies of one value on each are 999,999,
    // and one more on each is 1,000,008.
    let joining = |count: i64| {
        let predicate = repeated(column_call("a"), integer_literal(count), Vec::new());
        document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
        )])
    };
    let tables = [&three(), &three()];
    assert!(!past_what_is_asked(&joining(111_111), &tables, &[]));
    assert!(past_what_is_asked(&joining(111_112), &tables, &[]));
}

#[test]
fn a_repeat_in_a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
    // Three rows beside three make nine pairs, so 9 evaluations of 9 runs: 12,345 copies each are
    // 999,945.
    let joining = |count: i64| {
        let predicate = over_the_elements(column("a"), times(count));
        let text = document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
        )]);
        past_what_is_asked(&text, &[&three(), &three()], &[])
    };
    assert!(!joining(12_345));
    assert!(joining(12_346));
}

#[test]
fn a_repeat_in_a_dynamic_grouping_is_counted_once_for_each_window() {
    // `i` spans 100, so `every` of 1i makes 103 windows, and the guard counts the call once for
    // each pair of the three rows in each: 1,078 copies are 999,306, and 1,079 are 1,000,233.
    let table = df!("i" => [0_i64, 1, 100]).expect("a table");
    let held = |every: &str, count: i64| {
        let one = call("polars.lit", json!({ "value": { "integer": 1 } }));
        let item = repeated(one, integer_literal(count), Vec::new());
        let grouping = json!({
            "index_column": { "columns": ["i"] },
            "every": { "duration": every },
        });
        let then = vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))];
        let text = document(vec![
            json!({ "id": "s", "call": call("LazyFrame.group_by_dynamic", grouping), "methods": then }),
        ]);
        past_what_is_asked(&text, &[&table], &[])
    };
    assert!(!held("1i", 1_078));
    assert!(held("1i", 1_079));
    assert!(held("0i", 1));
}

/// `rows` rows of the column `a`, which counts them.
fn counting(rows: i64) -> DataFrame {
    df!("a" => (0..rows).collect::<Vec<_>>()).expect("a table")
}

/// `a.repeat_by(lit(by))` followed by `methods`.
fn windowed(by: i64, methods: Vec<Value>) -> Value {
    repeated(column_call("a"), integer_literal(by), methods)
}

fn held_items(items: Vec<Value>, rows: i64) -> bool {
    past_what_is_asked(&selecting(items), &[&counting(rows)], &[])
}

#[test]
fn a_repeat_in_the_receiver_of_nested_windows_of_an_expression_is_counted_in_each() {
    // 81 * 10 * 1,000 values of 9 rows, and 100 * 11 * 1,000 of 10.
    let nested = || vec![windowed(1_000, vec![rolled("a", "1i"), rolled("a", "1i")])];
    assert!(!held_items(nested(), 9));
    assert!(held_items(nested(), 10));
}

#[test]
fn the_windows_beside_a_repeat_add_to_its_evaluations() {
    // 100 pairs of 10 rows, in each of two windows: 1,000,000 values of 5,000 a row.
    let beside = |by: i64| {
        let other = expression_from(column_call("a"), vec![rolled("a", "1i")]);
        vec![windowed(by, vec![rolled("a", "1i")]), other]
    };
    assert!(!held_items(beside(5_000), 10));
    assert!(held_items(beside(5_001), 10));
}

#[test]
fn a_repeat_in_an_expression_rolling_in_a_rolling_step_is_counted_in_both_windows() {
    // 10 rows: 1,000 evaluations of 1,000 values each, and 11 rows are 1,331.
    let text = document(vec![window_grouping(
        "s",
        "LazyFrame.rolling",
        json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "1i" } }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![windowed(1_000, vec![rolled("a", "1i")])]) }),
        )],
    )]);
    assert!(!past_what_is_asked(&text, &[&counting(10)], &[]));
    assert!(past_what_is_asked(&text, &[&counting(11)], &[]));
}

#[test]
fn a_repeat_beside_windows_that_cannot_be_read_is_held_back() {
    let unread = call(
        "Expr.rolling",
        json!({ "index_column": { "columns": ["a"] }, "period": { "string": "1i" } }),
    );
    assert!(held_items(vec![windowed(1, vec![unread])], 3));
    assert!(!held_items(vec![windowed(1, vec![rolled("a", "1i")])], 3));
}

/// Five rows: `a` of the integers 1 to 5.
fn five() -> DataFrame {
    df!("a" => [1_i64, 2, 3, 4, 5]).expect("a table")
}

/// `lit("x").repeat_by(by)`.
fn of_x(by: Value) -> Value {
    let root = call("polars.lit", json!({ "value": { "string": "x" } }));
    repeated(root, by, Vec::new())
}

/// `lit("x").repeat_by(by)` of an integer.
fn times(by: i64) -> Value {
    of_x(integer_literal(by))
}

/// Whether the guard holds the item on the table of five rows.
fn held_of_five(item: Value) -> bool {
    past_what_is_asked(&selecting(vec![item]), &[&five()], &[])
}

fn over_the_elements(receiver: Value, body: Value) -> Value {
    evaluating(receiver, "Expr.list.eval", body)
}

/// `a.repeat_by(by)`.
fn lists_of(by: i64) -> Value {
    repeated(column_call("a"), integer_literal(by), Vec::new())
}

#[test]
fn a_repeat_in_a_body_is_counted_over_its_runs() {
    // 5 evaluations of at most 5 elements: 25 times 40,000 values are a million.
    let once = |count| held_of_five(over_the_elements(column("l"), times(count)));
    assert!(!once(40_000));
    assert!(once(40_001));
    // A body in a body: 125 times 8,000.
    let twice = |count| {
        let inner = over_the_elements(element(), times(count));
        held_of_five(over_the_elements(column("l"), inner))
    };
    assert!(!twice(8_000));
    assert!(twice(8_001));
    // A receiver of lists 10 long: 5 evaluations, 50 elements, and the counts 10 and `count`
    // multiplied, 2,500 times 400.
    let made = |count| held_of_five(over_the_elements(lists_of(10), times(count)));
    assert!(!made(400));
    assert!(made(401));
}

#[test]
fn a_repeat_in_no_body_is_not_counted_over_the_runs_of_one_beside_it() {
    // Five evaluations: 200,000 are a million, whatever body the document holds elsewhere.
    let beside = |count| {
        let body = over_the_elements(column("l"), element());
        past_what_is_asked(&selecting(vec![times(count), body]), &[&five()], &[])
    };
    assert!(!beside(200_000));
    assert!(beside(200_001));
}

#[test]
fn the_runs_of_a_repeat_are_those_of_the_kind_of_its_body() {
    // An array of the width 40 runs 40 times for each of 5 rows.
    let to_array = || {
        then(
            column("l"),
            [call(
                "Expr.list.to_array",
                json!({ "width": crate::doc::integer(40) }),
            )],
        )
    };
    let arrays = |count| held_of_five(evaluating(to_array(), "Expr.arr.eval", times(count)));
    assert!(!arrays(5_000));
    assert!(arrays(5_001));
    // A cumulative evaluation of 4 values runs 10 times.
    let four = df!("a" => [1_i64, 2, 3, 4]).expect("a table");
    let cumulative = |count| {
        let item = evaluating(column("a"), "Expr.cumulative_eval", times(count));
        past_what_is_asked(&selecting(vec![item]), &[&four], &[])
    };
    assert!(!cumulative(25_000));
    assert!(cumulative(25_001));
}

#[test]
fn a_repeat_behind_a_receiver_that_the_guard_cannot_count_is_held_back() {
    let unread = || then(column("s"), [split()]);
    assert!(held_of_five(over_the_elements(unread(), times(1))));
    let inner = over_the_elements(element(), times(1));
    assert!(held_of_five(over_the_elements(unread(), inner)));
    // The count itself is unread.
    assert!(held_of_five(over_the_elements(
        column("l"),
        of_x(element())
    )));
}

#[test]
fn the_length_that_counts_a_repeat_in_a_body_is_that_of_its_receiver() {
    // Each list of the receiver holds at most 5 times `k` values: 5 evaluations of as many runs,
    // the counts `k` and `len()` multiplied, are 125 times `k` cubed, which is a million at 20.
    let held = |k: i64| {
        let length = expression_from(call("polars.len", json!({})), Vec::new());
        held_of_five(over_the_elements(lists_of(k), of_x(length)))
    };
    assert!(!held(20));
    assert!(held(21));
}

#[test]
fn a_repeat_in_a_body_of_a_document_of_several_steps_is_held_back() {
    let first = step(
        "a",
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![column("a")]) }),
    );
    let second = step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![over_the_elements(column("l"), times(1))]) }),
    );
    assert!(past_what_is_asked(
        &document(vec![first, second]),
        &[&five()],
        &[]
    ));
}
