//! A step said in a few words. Each expected string is the rule of the step
//! editor's summary, worked out by hand: a head is followed by what the step
//! works on.

use dageist_editor::catalog::english;
use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_test_support::corpus::timing_steps;
use serde_json::{Value, json};

use crate::support::{
    call, col_then, column_argument, document, expression_from, integer_literal, many, named, step,
    string_literal,
};

fn summary(step_json: Value) -> String {
    let document =
        Document::read(&document(vec![step_json]), TimeZonePolicy::Validate).expect("a document");
    document.steps()[0].summary(english())
}

fn compare(entry: &str, column: &str, other: Value) -> Value {
    col_then(column, vec![call(entry, json!({ "other": other }))])
}

fn filter(predicates: Vec<Value>) -> String {
    summary(step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(predicates) }),
    ))
}

#[test]
fn the_samples_steps_are_summarised_as_the_editor_summarises_them() {
    let storyboard =
        Document::read(timing_steps(), TimeZonePolicy::Validate).expect("the corpus's steps");
    let summaries: Vec<String> = storyboard
        .steps()
        .iter()
        .map(|step| step.summary(english()))
        .collect();
    assert_eq!(
        summaries,
        [
            "by document_id, timestamp",
            "step_index",
            "resolved_at",
            "received_at",
            "resolved_day",
            "days_open",
            "a_days",
            "step_sla on step_to",
            "sla_status",
            "flag",
            "holiday_count",
            "on step_to",
        ]
    );
}

#[test]
fn a_filter_by_one_comparison_is_that_comparison_with_its_sign() {
    assert_eq!(
        filter(vec![compare(
            "Expr.eq",
            "owner",
            string_literal("Company A")
        )]),
        "owner == \"Company A\""
    );
    assert_eq!(
        filter(vec![compare("Expr.ne", "a", integer_literal(3))]),
        "a ≠ 3"
    );
    assert_eq!(
        filter(vec![compare("Expr.gt", "a", column_argument("b"))]),
        "a > b"
    );
    assert_eq!(
        filter(vec![compare("Expr.ge", "a", integer_literal(-1))]),
        "a ≥ -1"
    );
    assert_eq!(
        filter(vec![compare(
            "Expr.lt",
            "a",
            json!({ "expression": { "root": { "input": "cutoff" }, "methods": [] } })
        )]),
        "a < cutoff"
    );
    assert_eq!(
        filter(vec![compare(
            "Expr.le",
            "a",
            expression_from(
                call("polars.lit", json!({ "value": { "float": 2.0 } })),
                vec![]
            )
        )]),
        "a ≤ 2.0"
    );
}

#[test]
fn a_filter_by_more_says_how_many_must_hold_and_by_no_condition_says_one_is_to_be_picked() {
    let one = || compare("Expr.eq", "a", integer_literal(1));
    assert_eq!(filter(vec![one(), one(), one()]), "all of 3 conditions");
    assert_eq!(filter(vec![]), "condition");
    // A constraint is a column equal to a value; with a predicate it is a second condition.
    let constrained = step(
        "s",
        "LazyFrame.filter",
        json!({
            "predicates": many(vec![one()]),
            "constraints": named(vec![("b", string_literal("x"))]),
        }),
    );
    assert_eq!(summary(constrained), "all of 2 conditions");
    let only = step(
        "s",
        "LazyFrame.filter",
        json!({ "constraints": named(vec![("b", string_literal("x"))]) }),
    );
    assert_eq!(summary(only), "b == \"x\"");
}

#[test]
fn what_is_worked_out_or_not_yet_picked_is_said_so() {
    // A comparison of a worked-out column, an expression, and a hole.
    let worked = col_then("a", vec![call("Expr.is_null", json!({}))]);
    assert_eq!(filter(vec![worked]), "…");
    let shifted = compare(
        "Expr.gt",
        "a",
        col_then("b", vec![call("Expr.is_null", json!({}))]),
    );
    assert_eq!(filter(vec![shifted]), "a > …");
    let hole = json!({ "expression": { "root": { "hole": null }, "methods": [
        call("Expr.eq", json!({ "other": { "expression": { "root": { "hole": null }, "methods": [] } } })),
    ] } });
    assert_eq!(filter(vec![hole]), "column == value");
}

#[test]
fn a_list_of_column_names_is_named_up_to_three_and_otherwise_counted() {
    let select = |names: &[&str]| {
        summary(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(names.iter().map(|name| column_argument(name)).collect()) }),
        ))
    };
    assert_eq!(select(&[]), "no columns");
    assert_eq!(select(&["a"]), "a");
    assert_eq!(select(&["a", "b", "c"]), "a, b, c");
    assert_eq!(select(&["a", "b", "c", "d"]), "4 columns");
    // What is worked out is `…`.
    let worked = step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_argument("a"), col_then("b", vec![call("Expr.sum", json!({}))])]) }),
    );
    assert_eq!(summary(worked), "a, …");
    let sort = |names: &[&str]| {
        summary(step(
            "s",
            "LazyFrame.sort",
            json!({ "by": many(names.iter().map(|name| column_argument(name)).collect()) }),
        ))
    };
    assert_eq!(
        sort(&["document_id", "timestamp"]),
        "by document_id, timestamp"
    );
    assert_eq!(sort(&["a", "b", "c", "d", "e"]), "by 5 columns");
}

#[test]
fn a_rename_shows_up_to_two_renames_and_otherwise_the_names_renamed() {
    let rename = |pairs: &[(&str, &str)]| {
        summary(step(
            "s",
            "LazyFrame.rename",
            json!({ "mapping": { "pairs": pairs
                .iter()
                .map(|(from, to)| json!([{ "columns": [from] }, { "string": to }]))
                .collect::<Vec<_>>() } }),
        ))
    };
    assert_eq!(rename(&[("a", "b")]), "a → b");
    assert_eq!(rename(&[("a", "b"), ("c", "d")]), "a → b, c → d");
    assert_eq!(rename(&[("a", "b"), ("c", "d"), ("e", "f")]), "a, c, e");
    assert_eq!(rename(&[]), "no columns");
}

#[test]
fn a_join_and_a_pivot_say_what_they_match_and_what_they_turn_into_columns() {
    let join = step(
        "s",
        "LazyFrame.join",
        json!({
            "other": { "table": "lookup" },
            "left_on": many(vec![column_argument("a"), column_argument("b")]),
            "right_on": many(vec![column_argument("x"), column_argument("y")]),
        }),
    );
    assert_eq!(summary(join), "lookup on a, b");
    let on = step(
        "s",
        "LazyFrame.join",
        json!({ "other": { "table": "lookup" }, "on": many(vec![column_argument("k")]) }),
    );
    assert_eq!(summary(on), "lookup on k");
    let bare = step(
        "s",
        "LazyFrame.join",
        json!({ "other": { "table": "lookup" } }),
    );
    assert_eq!(summary(bare), "lookup");
    let pivot = step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["step_to"] },
            "on_columns": { "table": "names" },
            "values": { "columns": ["v"] },
        }),
    );
    assert_eq!(summary(pivot), "on step_to");
}

#[test]
fn a_merge_and_an_update_say_their_table_and_their_keys() {
    let merge = |arguments: Value| summary(step("s", "LazyFrame.merge_sorted", arguments));
    assert_eq!(
        merge(json!({
            "other": { "table": "lookup" },
            "key": many(vec![json!({ "columns": ["a"] }), json!({ "columns": ["b"] })]),
        })),
        "lookup by a, b"
    );
    assert_eq!(merge(json!({ "other": { "table": "lookup" } })), "lookup");
    let update = |arguments: Value| summary(step("s", "LazyFrame.update", arguments));
    let keys = |names: &[&str]| {
        many(
            names
                .iter()
                .map(|name| json!({ "columns": [name] }))
                .collect(),
        )
    };
    assert_eq!(
        update(json!({ "other": { "table": "lookup" }, "on": keys(&["a"]) })),
        "lookup on a"
    );
    assert_eq!(
        update(json!({
            "other": { "table": "lookup" },
            "left_on": keys(&["a", "b"]),
            "right_on": keys(&["x", "y"]),
        })),
        "lookup on a, b"
    );
    // With no key the rows are matched by their index, and the table alone says the step.
    assert_eq!(update(json!({ "other": { "table": "lookup" } })), "lookup");
}

#[test]
fn a_concat_and_a_union_name_their_tables_up_to_three_and_otherwise_count_them() {
    let of = |entry: &str, tables: &[&str]| {
        let tables: Vec<Value> = tables.iter().map(|name| json!({ "table": name })).collect();
        summary(step(
            "s",
            entry,
            json!({ "how": { "choice": "diagonal" }, "items": many(tables) }),
        ))
    };
    for entry in ["polars.concat", "polars.union"] {
        assert_eq!(of(entry, &[]), "", "{entry}");
        assert_eq!(of(entry, &["lookup"]), "lookup", "{entry}");
        assert_eq!(of(entry, &["a", "b", "c"]), "a, b, c", "{entry}");
        assert_eq!(of(entry, &["a", "b", "c", "d"]), "4 tables", "{entry}");
    }
}

#[test]
fn a_column_that_is_added_is_named_and_several_are_listed() {
    let added = |names: &[&str]| {
        summary(step(
            "s",
            "LazyFrame.with_columns",
            json!({ "named_exprs": named(names.iter().map(|name| (*name, integer_literal(1))).collect()) }),
        ))
    };
    assert_eq!(added(&["new_column"]), "new_column");
    assert_eq!(added(&["a", "b"]), "a, b");
    assert_eq!(added(&["a", "b", "c", "d"]), "4 columns");
}
#[test]
fn a_literal_with_dtype_is_written_as_python_writes_it() {
    // Worked out by hand: a string is quoted with its quotation marks, backslashes and control
    // characters escaped; a Boolean is `True`, `False` or `None`; an integral float keeps its `.0`.
    let literal =
        |value: Value| expression_from(call("polars.lit", json!({ "value": value })), vec![]);
    let summarised = |value: Value| {
        summary(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![literal(value)]) }),
        ))
    };
    assert_eq!(
        summarised(json!({ "string": "say \"hi\"\n\\ é\t\u{1}" })),
        "\"say \\\"hi\\\"\\n\\\\ é\\t\\x01\""
    );
    assert_eq!(summarised(json!({ "integer": -3 })), "-3");
    assert_eq!(summarised(json!({ "float": 1.0 })), "1.0");
    assert_eq!(summarised(json!({ "float": 1e20 })), "1e+20");
    assert_eq!(summarised(json!({ "boolean": true })), "True");
    assert_eq!(summarised(json!({ "boolean": false })), "False");
    assert_eq!(summarised(json!({ "boolean": null })), "None");
}

#[test]
fn a_name_or_a_value_that_looks_like_a_placeholder_is_written_as_it_is() {
    // The summary of a comparison is filled in one pass: a column called {value} and a string
    // called {field} are not filled again.
    assert_eq!(
        filter(vec![compare(
            "Expr.eq",
            "{value}",
            string_literal("{field}")
        )]),
        "{value} == \"{field}\""
    );
    // The same of a join, whose table and columns are filled together.
    let join = step(
        "s",
        "LazyFrame.join",
        json!({
            "other": { "table": "{fields}" },
            "on": many(vec![column_argument("{table}")]),
        }),
    );
    assert_eq!(summary(join), "{fields} on {table}");
}

#[test]
fn the_names_of_a_list_are_separated_as_the_language_file_says() {
    let file = include_str!("../../src/catalog/en.toml").replacen(
        "separator = \", \"",
        "separator = \" + \"",
        1,
    );
    let words = dageist_editor::catalog::Words::parse(&file).expect("a language file");
    let sort = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("document_id"), column_argument("timestamp")]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    assert_eq!(
        sort.steps()[0].summary(&words),
        "by document_id + timestamp"
    );
}

#[test]
fn a_step_that_groups_is_the_columns_it_groups_by_whether_given_by_position_or_by_name() {
    let by = |keys: Value, named_keys: Value| {
        let text = document(vec![crate::support::grouping(
            "g",
            json!({ "by": keys, "named_by": named_keys }),
            vec![call("LazyGroupBy.len", json!({}))],
        )]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        document.steps()[0].summary(english())
    };
    assert_eq!(
        by(many(vec![column_argument("owner")]), named(vec![])),
        "by owner"
    );
    assert_eq!(
        by(
            many(vec![column_argument("owner"), column_argument("status")]),
            named(vec![("day", column_argument("opened"))])
        ),
        "by owner, status, day"
    );
    // More than three keys are counted and not listed.
    assert_eq!(
        by(
            many(vec![
                column_argument("a"),
                column_argument("b"),
                column_argument("c"),
                column_argument("d")
            ]),
            named(vec![])
        ),
        "by 4 columns"
    );
}

#[test]
fn any_other_step_is_said_by_the_first_thing_it_is_given_that_is_not_a_boolean() {
    // Worked out by hand: the columns of a list, up to three and otherwise counted; the names of
    // pairs; a choice by its word; any other value as Python writes it; a Boolean is passed over.
    let said = |entry: &str, arguments: Value| summary(step("s", entry, arguments));
    let columns = |names: &[&str]| {
        many(
            names
                .iter()
                .map(|name| json!({ "columns": [name] }))
                .collect(),
        )
    };
    assert_eq!(
        said("LazyFrame.drop", json!({ "columns": columns(&["a", "b"]) })),
        "a, b"
    );
    assert_eq!(
        said(
            "LazyFrame.drop",
            json!({ "columns": columns(&["a", "b", "c", "d"]) })
        ),
        "4 columns"
    );
    assert_eq!(
        said(
            "LazyFrame.drop",
            json!({ "strict": { "boolean": false }, "columns": columns(&["a"]) })
        ),
        "a"
    );
    assert_eq!(
        said(
            "LazyFrame.fill_null",
            json!({ "strategy": { "choice": "forward" } })
        ),
        "forward"
    );
    assert_eq!(
        said("LazyFrame.slice", json!({ "offset": { "integer": 5 } })),
        "5"
    );
    assert_eq!(
        said(
            "LazyFrame.cast",
            json!({ "dtypes": { "pairs": [[{ "columns": ["a"] }, { "dtype": "Int64" }]] } })
        ),
        "a"
    );
    assert_eq!(
        said(
            "LazyFrame.cast",
            json!({ "dtypes": { "dtype": "Float64" } })
        ),
        "every column → Float64"
    );
    assert_eq!(said("LazyFrame.reverse", json!({})), "");
}
