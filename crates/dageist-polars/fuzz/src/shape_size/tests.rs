//! What the guard holds and what it lets through. No test here asks Polars of a `reshape` or a
//! `hist`.

use polars::prelude::{DataFrame, df};
use serde_json::{Value, json};

use super::*;
use crate::doc::{
    call, column, column_call, document, element, evaluating, expression_from, integer_literal,
    many, rolled, split, step, then, window_grouping,
};
use crate::{range_size, repeat_size};

/// Three rows: `a` of the integers 1, 2 and 3, and `n` of the edges 0, 2 and 4.
fn three() -> DataFrame {
    df!("a" => [1_i64, 2, 3], "n" => [0_i64, 2, 4]).expect("a table")
}

/// The document of a `select` of `items`.
fn selecting(items: Vec<Value>) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )])
}

/// The column `a` followed by the method `entry` with `arguments`.
fn method_of_a(entry: &str, arguments: Value) -> Value {
    expression_from(column_call("a"), vec![call(entry, arguments)])
}

/// `a.reshape(dimensions)`.
fn reshaping(dimensions: &[i64]) -> Value {
    method_of_a(
        "Expr.reshape",
        json!({ "dimensions": { "list": dimensions.iter().map(|d| json!({ "integer": d })).collect::<Vec<_>>() } }),
    )
}

/// `a.hist(bin_count=count)`.
fn counting(count: i64) -> Value {
    method_of_a("Expr.hist", json!({ "bin_count": { "integer": count } }))
}

fn held(item: Value) -> bool {
    past_what_is_asked(&selecting(vec![item]), &[&three()], &[])
}

#[test]
fn the_rows_of_a_zero_dimension_are_counted_at_each_depth_of_three_rows() {
    // Three rows evaluate the call, so 3,333 rows are 9,999 values and 3,334 are 10,002.
    assert!(!held(reshaping(&[3_333, 0])));
    assert!(held(reshaping(&[3_334, 0])));
    // 100 rows and 100 * 32 sub-arrays are 3,300 values, 100 * 33 are 3,400.
    assert!(!held(reshaping(&[100, 32, 0])));
    assert!(held(reshaping(&[100, 33, 0])));
    // The dimensions after the zero make nothing, however large they are.
    assert!(!held(reshaping(&[100, 0, i64::MAX])));
    assert!(!held(reshaping(&[0, i64::MAX])));
    assert!(held(reshaping(&[1_000_000, 1_000_000, 0])));
    assert!(held(reshaping(&[1 << 32, 1 << 32, 0])));
    assert!(held(reshaping(&[1, 1_000_000, 0])));
}

#[test]
fn a_reshape_that_makes_no_values_of_its_own_is_asked() {
    // With no zero, Polars gives the values it is given, or refuses or panics before it makes an
    // array; one dimension makes no array; and a negative first one is inferred.
    for dimensions in [
        &[1 << 40][..],
        &[1 << 40, 1 << 40],
        &[6_148_914_691_236_517_206, 3],
        &[-1, 1 << 40, 0],
        &[-2, 0],
        &[0],
        &[],
    ] {
        assert!(!held(reshaping(dimensions)), "{dimensions:?}");
    }
    // A dimension that is no integer literal cannot be read.
    assert!(held(method_of_a(
        "Expr.reshape",
        json!({ "dimensions": { "list": [{ "float": 2.0 }] } })
    )));
    // A call with no dimensions is refused where it is built.
    assert!(!held(method_of_a("Expr.reshape", json!({}))));
}

#[test]
fn the_bins_of_a_histogram_are_counted_on_each_row() {
    assert!(!held(counting(3_333)));
    assert!(held(counting(3_334)));
    assert!(held(counting(i64::MAX)));
    assert!(!held(counting(0)));
    // A negative count is refused where the call is built.
    assert!(!held(counting(-1)));
    assert!(!held(method_of_a("Expr.hist", json!({}))));
    // A list of edges makes one bin fewer than it has items.
    let edges = |count: i64| {
        method_of_a(
            "Expr.hist",
            json!({ "bins": { "list": (0..count).map(|at| json!({ "integer": at })).collect::<Vec<_>>() } }),
        )
    };
    assert!(!held(edges(3_334)));
    assert!(held(edges(3_335)));
    // Edges that are a column or an aggregate give no more bins than the tables hold values.
    let of = |bins: Value| method_of_a("Expr.hist", json!({ "bins": bins }));
    assert!(!held(of(column("n"))));
    assert!(!held(of(integer_literal(1))));
    // Edges of an expression that can make a value longer cannot be bounded.
    let ranged = expression_from(
        call(
            "polars.int_range",
            json!({ "start": integer_literal(1_000_000_000) }),
        ),
        Vec::new(),
    );
    assert!(held(of(ranged)));
    // Both given: Polars refuses the call before it makes a bin, and the larger count is taken.
    assert!(held(method_of_a(
        "Expr.hist",
        json!({ "bins": column("n"), "bin_count": { "integer": 5_000 } })
    )));
    // A count that is no integer cannot be read.
    assert!(held(method_of_a(
        "Expr.hist",
        json!({ "bin_count": { "string": "1" } })
    )));
}

#[test]
fn several_calls_a_window_a_join_and_several_columns_count_more() {
    // Two histograms make the bins of both.
    let two = |count: i64| {
        past_what_is_asked(
            &selecting(vec![counting(count), counting(count)]),
            &[&three()],
            &[],
        )
    };
    assert!(!two(1_666));
    assert!(two(1_667));
    // Under a window each of the three rows can be evaluated once for each of them.
    let over = |count: i64| {
        held(expression_from(
            column_call("a"),
            vec![
                call("Expr.hist", json!({ "bin_count": { "integer": count } })),
                call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column("n")]) }),
                ),
            ],
        ))
    };
    assert!(!over(1_111));
    assert!(over(1_112));
    // The expression of a key is evaluated on both tables of a join.
    let joining = |count: i64| {
        let text = document(vec![step(
            "s",
            "LazyFrame.join",
            json!({ "other": { "table": "other" }, "on": { "list": [counting(count)] } }),
        )]);
        past_what_is_asked(&text, &[&three(), &three()], &[])
    };
    assert!(!joining(1_666));
    assert!(joining(1_667));
    // A column that names several columns is expanded over them.
    let every = |count: i64| {
        let items = vec![expression_from(
            call("polars.col", json!({ "name": { "columns": ["a", "n"] } })),
            vec![call(
                "Expr.hist",
                json!({ "bin_count": { "integer": count } }),
            )],
        )];
        past_what_is_asked(&selecting(items), &[&three()], &[])
    };
    assert!(!every(1_666));
    assert!(every(1_667));
}

#[test]
fn a_document_of_several_steps_and_one_that_cannot_be_read_are_held() {
    let selected =
        |id: &str, item: Value| step(id, "LazyFrame.select", json!({ "exprs": many(vec![item]) }));
    let two = |item: Value| document(vec![selected("s", item.clone()), selected("t", item)]);
    assert!(past_what_is_asked(&two(counting(1)), &[&three()], &[]));
    assert!(past_what_is_asked(
        &two(reshaping(&[1, 0])),
        &[&three()],
        &[]
    ));
    // A `reshape` with no zero makes no value of its own, however many steps there are.
    assert!(!past_what_is_asked(
        &two(reshaping(&[-1])),
        &[&three()],
        &[]
    ));
    assert!(past_what_is_asked(
        "{\"steps\": [ reshape",
        &[&three()],
        &[]
    ));
    assert!(!past_what_is_asked("{\"steps\": [ head", &[&three()], &[]));
    // A document with neither call is asked, whatever its size.
    assert!(!held(column("a")));
}

#[test]
fn the_guards_of_the_ranges_and_of_repeat_count_the_rows_that_are_made() {
    let repeating = |count: i64, by: i64| {
        selecting(vec![
            counting(count),
            method_of_a("Expr.repeat_by", json!({ "by": integer_literal(by) })),
        ])
    };
    // Beside 1,000 bins the column is read as 1,000 rows, so 1,000 copies of each are 1,000,000
    // values and 1,001 are more, where three rows would be 3,003.
    assert!(!repeat_size::past_what_is_asked(
        &repeating(1_000, 1_000),
        &[&three()],
        &[]
    ));
    assert!(repeat_size::past_what_is_asked(
        &repeating(1_000, 1_001),
        &[&three()],
        &[]
    ));
    let ranging = |rows: i64| {
        selecting(vec![
            reshaping(&[rows, 0]),
            expression_from(
                call(
                    "polars.int_ranges",
                    json!({ "start": integer_literal(0), "end": integer_literal(100) }),
                ),
                Vec::new(),
            ),
        ])
    };
    // 1,000 rows of 100 values are the most that the ranges are asked to make.
    assert!(!range_size::past_what_is_asked(
        &ranging(1_000),
        &[&three()],
        &[]
    ));
    assert!(range_size::past_what_is_asked(
        &ranging(1_001),
        &[&three()],
        &[]
    ));
}

#[test]
fn a_root_of_every_column_and_an_exclusion_count_the_columns_too() {
    // Polars expands the calls over each column that such a root gives, of which the table of
    // three rows has two: 1,666 bins are 9,996 values and 1,667 are 10,002.
    let roots = |count: i64| {
        let bins = || call("Expr.hist", json!({ "bin_count": { "integer": count } }));
        [
            expression_from(call("polars.all", json!({})), vec![bins()]),
            expression_from(
                call("polars.exclude", json!({ "columns": { "columns": ["n"] } })),
                vec![bins()],
            ),
            expression_from(
                column_call("a"),
                vec![
                    call("Expr.exclude", json!({ "columns": { "columns": ["n"] } })),
                    bins(),
                ],
            ),
        ]
    };
    for item in roots(1_666) {
        assert!(!held(item.clone()), "{item}");
    }
    for item in roots(1_667) {
        assert!(held(item.clone()), "{item}");
    }
}

#[test]
fn a_predicate_of_join_where_is_counted_on_every_pair_of_rows() {
    // Three rows beside three make nine pairs: 1,111 bins on each are 9,999, and one more on each
    // is 10,008.
    let joining = |count: i64| {
        let text = document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![counting(count)]) }),
        )]);
        past_what_is_asked(&text, &[&three(), &three()], &[])
    };
    assert!(!joining(1_111));
    assert!(joining(1_112));
}

#[test]
fn a_shape_in_a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
    // Three rows beside three make nine pairs, so 9 evaluations of 9 runs: 123 bins each are
    // 9,963.
    let joining = |count: i64| {
        let predicate = evaluating(column("a"), "Expr.list.eval", counting(count));
        let text = document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
        )]);
        past_what_is_asked(&text, &[&three(), &three()], &[])
    };
    assert!(!joining(123));
    assert!(joining(124));
}

#[test]
fn a_shape_in_a_dynamic_grouping_is_counted_once_for_each_window() {
    // `i` spans 100, so `every` of 1i makes 103 windows, and the guard counts the call once for
    // each pair of the three rows in each: 10 rows are 9,270 values, and 11 are 10,197.
    let table = df!("i" => [0_i64, 1, 100]).expect("a table");
    let held = |every: &str, rows: i64| {
        let grouping = json!({
            "index_column": { "columns": ["i"] },
            "every": { "duration": every },
        });
        let then = vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![reshaping(&[rows, 0])]) }),
        )];
        let text = document(vec![
            json!({ "id": "s", "call": call("LazyFrame.group_by_dynamic", grouping), "methods": then }),
        ]);
        past_what_is_asked(&text, &[&table], &[])
    };
    assert!(!held("1i", 10));
    assert!(held("1i", 11));
    assert!(held("0i", 1));
}

/// `rows` rows of the column `a`, which counts them.
fn rows_of(rows: i64) -> DataFrame {
    df!("a" => (0..rows).collect::<Vec<_>>()).expect("a table")
}

/// `a.hist(bin_count=bins)` followed by `methods`.
fn binned_then(bins: i64, methods: Vec<Value>) -> Value {
    crate::doc::then(counting(bins), methods)
}

fn held_items(items: Vec<Value>, rows: i64) -> bool {
    past_what_is_asked(&selecting(items), &[&rows_of(rows)], &[])
}

#[test]
fn a_histogram_in_the_receiver_of_nested_windows_of_an_expression_is_counted_in_each() {
    // 81 * 10 * 10 bins of 9 rows, and 100 * 11 * 10 of 10.
    let nested = || vec![binned_then(10, vec![rolled("a", "1i"), rolled("a", "1i")])];
    assert!(!held_items(nested(), 9));
    assert!(held_items(nested(), 10));
}

#[test]
fn the_windows_beside_a_histogram_add_to_its_evaluations() {
    // 100 pairs of 10 rows, in each of two windows: 10,000 values of 50 bins.
    let beside = |bins: i64| {
        let other = expression_from(column_call("a"), vec![rolled("a", "1i")]);
        vec![binned_then(bins, vec![rolled("a", "1i")]), other]
    };
    assert!(!held_items(beside(50), 10));
    assert!(held_items(beside(51), 10));
}

#[test]
fn a_histogram_in_an_expression_rolling_in_a_rolling_step_is_counted_in_both_windows() {
    // 10 rows: 1,000 evaluations of 10 bins each, and of 11 bins.
    let text = |bins: i64| {
        document(vec![window_grouping(
            "s",
            "LazyFrame.rolling",
            json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "1i" } }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![binned_then(bins, vec![rolled("a", "1i")])]) }),
            )],
        )])
    };
    assert!(!past_what_is_asked(&text(10), &[&rows_of(10)], &[]));
    assert!(past_what_is_asked(&text(11), &[&rows_of(10)], &[]));
}

#[test]
fn a_histogram_beside_windows_that_cannot_be_read_is_held_back() {
    let unread = call(
        "Expr.rolling",
        json!({ "index_column": { "columns": ["a"] }, "period": { "string": "1i" } }),
    );
    assert!(held_items(vec![binned_then(1, vec![unread])], 3));
    assert!(!held_items(
        vec![binned_then(1, vec![rolled("a", "1i")])],
        3
    ));
}

/// Five rows: `a` of the integers 1 to 5.
fn five() -> DataFrame {
    df!("a" => [1_i64, 2, 3, 4, 5]).expect("a table")
}

/// Whether the guard holds `receiver.list.eval(body)` on the table of five rows.
fn held_in_a_body(receiver: Value, body: Value) -> bool {
    let item = evaluating(receiver, "Expr.list.eval", body);
    past_what_is_asked(&selecting(vec![item]), &[&five()], &[])
}

/// `element().reshape(dimensions)`.
fn reshaping_elements(dimensions: &[i64]) -> Value {
    then(
        element(),
        [call(
            "Expr.reshape",
            json!({ "dimensions": { "list": dimensions.iter().map(|d| json!({ "integer": d })).collect::<Vec<_>>() } }),
        )],
    )
}

/// `element().hist` given `arguments`.
fn binning_elements(arguments: Value) -> Value {
    then(element(), [call("Expr.hist", arguments)])
}

/// `element().hist(bin_count=count)`.
fn counting_elements(count: i64) -> Value {
    binning_elements(json!({ "bin_count": { "integer": count } }))
}

#[test]
fn the_rows_that_a_shape_in_a_body_makes_are_counted_over_its_runs() {
    // 5 evaluations of at most 5 elements: 25 times 400 are 10,000.
    let shapes: [fn(i64) -> Value; 2] = [counting_elements, |rows| reshaping_elements(&[rows, 0])];
    for shape in shapes {
        let once = |count| held_in_a_body(column("l"), shape(count));
        assert!(!once(400));
        assert!(once(401));
        // A body in a body: 125 times 80.
        let twice = |count| {
            let inner = evaluating(element(), "Expr.list.eval", shape(count));
            held_in_a_body(column("l"), inner)
        };
        assert!(!twice(80));
        assert!(twice(81));
    }
}

#[test]
fn the_bins_of_edges_that_are_an_expression_in_a_body_are_the_values_of_its_receiver() {
    // Lists of at most `5 k` values make as many bins: 5 evaluations of as many runs are 125 times
    // `k` squared, which is 8,000 at 8 and 10,125 at 9.
    let held = |k: i64| {
        let receiver = then(
            column("a"),
            [call("Expr.repeat_by", json!({ "by": integer_literal(k) }))],
        );
        held_in_a_body(receiver, binning_elements(json!({ "bins": element() })))
    };
    assert!(!held(8));
    assert!(held(9));
}

#[test]
fn a_shape_behind_a_receiver_that_the_guard_cannot_count_is_held_back() {
    let unread = || then(column("s"), [split()]);
    assert!(held_in_a_body(unread(), counting_elements(1)));
    let inner = evaluating(element(), "Expr.list.eval", counting_elements(1));
    assert!(held_in_a_body(unread(), inner));
    // Edges that make values longer than the tables hold cannot be read in a body either.
    let edges = binning_elements(json!({ "bins": element_repeated() }));
    assert!(held_in_a_body(column("l"), edges));
}

fn element_repeated() -> Value {
    then(
        element(),
        [call("Expr.repeat_by", json!({ "by": integer_literal(2) }))],
    )
}

#[test]
fn a_histogram_of_edges_that_are_an_expression_in_a_body_makes_a_shape() {
    // The plan of several steps holds back such a step, whose bins the rows before it decide.
    let holds = |item: Value| holds_a_shape(&fragments(&selecting(vec![item])).0);
    let binning = || binning_elements(json!({ "bins": element() }));
    assert!(holds(evaluating(column("l"), "Expr.list.eval", binning())));
    assert!(!holds(method_of_a(
        "Expr.hist",
        json!({ "bins": column("n") })
    )));
}
