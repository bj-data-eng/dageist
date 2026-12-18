//! What the methods that order values, compare a value with the ones around it, rank it or count
//! what is distinct do in a step, on the document-timing sample, whose `row_days` column holds
//! `0, 2, 2, 0, 2, 2, 1` and whose `timestamp` column orders its seven rows as the rows `3, 0, 6,
//! 4, 1, 2, 5`. The expected cells are worked out by hand from those, and the dtypes are what
//! Python Polars documents for each method.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    integer_literal, many, named, native_dtype, step, working_rows,
};
use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{StepId, TimeZonePolicy};
use polars::prelude::DataType;
use serde_json::{Value, json};

use crate::documents::{documents, inputs};

/// The one-step document that selects `expression` as the column `out`.
pub(crate) fn selecting(expression: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", expression)]) }),
    )])
}

pub(crate) fn report_of(text: &str) -> Report {
    Document::read(text, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs(),
            &working_rows(&documents()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the documents have a schema")
}

/// The dtype of the column `out` that the step gives, which it must give.
pub(crate) fn dtype_of(written: &str) -> DataType {
    let report = report_of(written);
    match report.steps()[0].outcome() {
        Outcome::Valid { schema, .. } => native_dtype(
            schema
                .get("out")
                .unwrap_or_else(|| panic!("no column out in {schema:?}")),
        ),
        other => panic!("{other:?}"),
    }
}

pub(crate) fn cells(written: &str) -> Vec<Option<String>> {
    Document::read(written, TimeZonePolicy::Validate)
        .expect("a document")
        .preview(
            &inputs(),
            &working_rows(&documents()),
            &StepId::new("s").expect("an id"),
            100,
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the rows")
        .rows()
        .iter()
        .map(|row| row[0].clone())
        .collect()
}

pub(crate) fn strings(cells: &[&str]) -> Vec<Option<String>> {
    cells.iter().map(|cell| Some((*cell).to_owned())).collect()
}

/// The column `name` followed by the one method `entry` given `arguments`.
pub(crate) fn method(name: &str, entry: &str, arguments: Value) -> Value {
    col_then(name, vec![call(entry, arguments)])
}

pub(crate) fn boolean(on: bool) -> Value {
    json!({ "boolean": on })
}

pub(crate) fn word(choice: &str) -> Value {
    json!({ "choice": choice })
}

/// `row_days`, with a null where it is 2: `0, null, null, 0, null, null, 1`.
pub(crate) fn with_gaps() -> Value {
    let gap = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "boolean": null }, "dtype": { "dtype": "Int64" } }),
        ),
        vec![],
    );
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![col_then(
                "row_days",
                vec![call("Expr.eq", json!({ "other": integer_literal(2) }))],
            )]) }),
        ),
        vec![
            call("When.then", json!({ "statement": gap })),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("row_days") }),
            ),
        ],
    )
}

/// Follows the expression `root` gives with the methods `then`.
pub(crate) fn after(root: &Value, then: Vec<Value>) -> Value {
    let mut with_methods = root.clone();
    with_methods["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .extend(then);
    with_methods
}

#[test]
fn a_sort_gives_the_values_in_order_and_descending_turns_it_round() {
    let ascending = selecting(method("row_days", "Expr.sort", json!({})));
    assert_eq!(dtype_of(&ascending), DataType::Int64);
    assert_eq!(
        cells(&ascending),
        strings(&["0", "0", "1", "2", "2", "2", "2"])
    );
    let descending = selecting(method(
        "row_days",
        "Expr.sort",
        json!({ "descending": boolean(true) }),
    ));
    assert_eq!(
        cells(&descending),
        strings(&["2", "2", "2", "2", "1", "0", "0"])
    );
}

#[test]
fn a_sort_by_orders_a_column_by_another_and_more_keys_break_its_ties() {
    // The rows by `timestamp` are 3, 0, 6, 4, 1, 2, 5, and `step_to` of them is Intake, Intake,
    // Review, Review, Pending, Complete, Complete.
    let by_time = selecting(method(
        "step_to",
        "Expr.sort_by",
        json!({ "by": many(vec![column_argument("timestamp")]) }),
    ));
    assert_eq!(dtype_of(&by_time), DataType::String);
    assert_eq!(
        cells(&by_time),
        strings(&[
            "Intake", "Intake", "Review", "Review", "Pending", "Complete", "Complete",
        ])
    );
    let latest_first = selecting(method(
        "step_to",
        "Expr.sort_by",
        json!({ "by": many(vec![column_argument("timestamp")]), "descending": boolean(true) }),
    ));
    assert_eq!(
        cells(&latest_first),
        strings(&[
            "Complete", "Complete", "Pending", "Review", "Review", "Intake", "Intake",
        ])
    );
    // The days, then the time within a day: rows 0 and 3 have 0, so 3 is first, then 0, then the
    // one day of row 6, then rows 4, 1, 2 and 5 by time.
    let by_two = selecting(method(
        "document_id",
        "Expr.sort_by",
        json!({ "by": many(vec![column_argument("row_days")]), "more_by": many(vec![column_argument("timestamp")]) }),
    ));
    assert_eq!(
        cells(&by_two),
        strings(&[
            "A-1001", "A-1002", "A-1001", "A-1002", "A-1001", "A-1002", "A-1001",
        ])
    );
}

#[test]
fn a_reverse_gives_the_values_from_the_last() {
    let reversed = selecting(method("row_days", "Expr.reverse", json!({})));
    assert_eq!(dtype_of(&reversed), DataType::Int64);
    assert_eq!(
        cells(&reversed),
        strings(&["1", "2", "2", "0", "2", "2", "0"])
    );
}

#[test]
fn a_difference_is_a_value_less_the_one_n_rows_before_it_and_null_where_there_is_none() {
    let by_one = selecting(method("row_days", "Expr.diff", json!({})));
    assert_eq!(dtype_of(&by_one), DataType::Int64);
    assert_eq!(
        cells(&by_one)
            .iter()
            .map(|cell| cell.as_deref())
            .collect::<Vec<_>>(),
        [
            None,
            Some("2"),
            Some("0"),
            Some("-2"),
            Some("2"),
            Some("0"),
            Some("-1")
        ]
    );
    let by_two = selecting(method(
        "row_days",
        "Expr.diff",
        json!({ "n": integer_literal(2) }),
    ));
    assert_eq!(
        cells(&by_two)
            .iter()
            .map(|cell| cell.as_deref())
            .collect::<Vec<_>>(),
        [
            None,
            None,
            Some("2"),
            Some("-2"),
            Some("0"),
            Some("2"),
            Some("-1")
        ]
    );
}

#[test]
fn a_change_is_the_part_of_the_value_n_rows_before_that_a_value_has_grown_by() {
    // The days plus one are `1, 3, 3, 1, 3, 3, 2`: the second is 2 times the first more, the
    // third the same as the second, and the seventh a third less than the sixth.
    let days_plus_one = after(
        &column_argument("row_days"),
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    let changes = selecting(after(
        &days_plus_one,
        vec![call("Expr.pct_change", json!({}))],
    ));
    assert_eq!(dtype_of(&changes), DataType::Float64);
    let shown = cells(&changes);
    assert_eq!(shown[0], None);
    let found: Vec<f64> = shown[1..]
        .iter()
        .map(|cell| cell.as_deref().expect("a number").parse().expect("a float"))
        .collect();
    let wanted = [2.0, 0.0, -2.0 / 3.0, 2.0, 0.0, -1.0 / 3.0];
    for (found, wanted) in found.iter().zip(wanted) {
        assert!((found - wanted).abs() < 1e-5, "{found} is not {wanted}");
    }
}

#[test]
fn a_rank_is_the_index_in_order_and_the_method_says_how_ties_share_it() {
    // The days are 0 twice, 1 once and 2 four times, so the ranks are 1 and 2, 3, and 4 to 7.
    let ranks = |arguments: Value| selecting(method("row_days", "Expr.rank", arguments));
    let average = ranks(json!({}));
    assert_eq!(dtype_of(&average), DataType::Float64);
    assert_eq!(
        cells(&average),
        strings(&["1.5", "5.5", "5.5", "1.5", "5.5", "5.5", "3.0"])
    );
    let by_method = |method: &str, expected: [&str; 7]| {
        let written = ranks(json!({ "method": word(method) }));
        assert_eq!(dtype_of(&written), DataType::UInt32, "{method}");
        assert_eq!(cells(&written), strings(&expected), "{method}");
    };
    by_method("min", ["1", "4", "4", "1", "4", "4", "3"]);
    by_method("max", ["2", "7", "7", "2", "7", "7", "3"]);
    by_method("dense", ["1", "3", "3", "1", "3", "3", "2"]);
    by_method("ordinal", ["1", "4", "5", "2", "6", "7", "3"]);
    let descending = ranks(json!({ "method": word("dense"), "descending": boolean(true) }));
    assert_eq!(
        cells(&descending),
        strings(&["3", "1", "1", "3", "1", "1", "2"])
    );
    // A random rank of a seed is the same each time it runs. It breaks each tie at random, so every
    // rank is one of those its value shares, and no two rows share a rank.
    let seeded = || {
        ranks(json!({
            "method": word("random"),
            "seed": { "integer": 7 },
        }))
    };
    let first = seeded();
    assert_eq!(dtype_of(&first), DataType::UInt32);
    let ranks = cells(&first);
    assert_eq!(ranks, cells(&seeded()));
    let shared: [&[&str]; 7] = [
        &["1", "2"],
        &["4", "5", "6", "7"],
        &["4", "5", "6", "7"],
        &["1", "2"],
        &["4", "5", "6", "7"],
        &["4", "5", "6", "7"],
        &["3"],
    ];
    for (rank, allowed) in ranks.iter().zip(shared) {
        let rank = rank.as_deref().expect("a rank");
        assert!(allowed.contains(&rank), "{rank} is not one of {allowed:?}");
    }
    let mut sorted = ranks.clone();
    sorted.sort();
    assert_eq!(sorted, strings(&["1", "2", "3", "4", "5", "6", "7"]));
}

#[test]
fn an_arg_sort_gives_the_row_each_index_in_order_is_from() {
    let by_time = selecting(method("timestamp", "Expr.arg_sort", json!({})));
    assert_eq!(dtype_of(&by_time), DataType::UInt32);
    assert_eq!(
        cells(&by_time),
        strings(&["3", "0", "6", "4", "1", "2", "5"])
    );
    let latest = selecting(method(
        "timestamp",
        "Expr.arg_sort",
        json!({ "descending": boolean(true) }),
    ));
    assert_eq!(
        cells(&latest),
        strings(&["5", "2", "1", "4", "6", "0", "3"])
    );
}

#[test]
fn a_run_id_counts_up_each_time_the_value_changes() {
    let runs = selecting(method("row_days", "Expr.rle_id", json!({})));
    assert_eq!(dtype_of(&runs), DataType::UInt32);
    assert_eq!(cells(&runs), strings(&["0", "1", "1", "2", "3", "3", "4"]));
}

#[test]
fn a_count_of_distinct_values_counts_a_null_and_a_count_does_not() {
    let distinct = selecting(method("row_days", "Expr.n_unique", json!({})));
    assert_eq!(dtype_of(&distinct), DataType::UInt32);
    assert_eq!(cells(&distinct), strings(&["3"]));
    let counted = selecting(method("row_days", "Expr.count", json!({})));
    assert_eq!(dtype_of(&counted), DataType::UInt32);
    assert_eq!(cells(&counted), strings(&["7"]));
    // With the gaps there are three distinct values, 0, 1 and the null, and three that are not
    // null.
    let gaps_distinct = selecting(after(&with_gaps(), vec![call("Expr.n_unique", json!({}))]));
    assert_eq!(cells(&gaps_distinct), strings(&["3"]));
    let gaps_counted = selecting(after(&with_gaps(), vec![call("Expr.count", json!({}))]));
    assert_eq!(cells(&gaps_counted), strings(&["3"]));
}

#[test]
fn a_difference_that_drops_the_values_it_has_none_before_gives_as_many_as_the_rows_less_n() {
    // Python's `null_behavior='drop'` leaves out the first `n` values, so a select of seven rows
    // gives six for the difference with the one row before, and five with the two rows before.
    let dropping = |n: i64| {
        selecting(method(
            "row_days",
            "Expr.diff",
            json!({ "n": integer_literal(n), "null_behavior": word("drop") }),
        ))
    };
    assert_eq!(cells(&dropping(1)).len(), 6);
    assert_eq!(cells(&dropping(2)).len(), 5);
    // The first value it keeps is the difference of the second and the first: `2 - 0`.
    assert_eq!(cells(&dropping(1))[0].as_deref(), Some("2"));
    let ignoring = selecting(method(
        "row_days",
        "Expr.diff",
        json!({ "null_behavior": word("ignore") }),
    ));
    assert_eq!(cells(&ignoring).len(), 7);
}
