//! Which arguments are what their parameter holds when it is not given. Every expectation is
//! worked out from the defaults in Python Polars' signatures: `sort(descending=False,
//! nulls_last=False, maintain_order=False, multithreaded=True)`, `join(how="inner")`,
//! `Expr.shift(n=1)`, `Expr.over(descending=False, mapping_strategy="group_to_rows")`.

use crate::support::{
    call, col_then, column_argument, document, expression_from, integer_literal, many, named, step,
};
use dageist_editor::document::Document;
use dageist_engine_contract::{Location, Segment, TimeZonePolicy};
use serde_json::{Value as Json, json};

fn read(steps: Vec<Json>) -> Document {
    Document::read(&document(steps), TimeZonePolicy::Validate).expect("a document")
}

/// The `Location`s of the arguments at their defaults in the first step, each as the words of the
/// way from the step: a parameter by its name, a method, an item and so on.
fn defaulted(steps: Vec<Json>) -> Vec<String> {
    let document = read(steps);
    let locations = document.steps()[0].at_default(0);
    locations.iter().map(words).collect()
}

fn words(location: &Location) -> String {
    location
        .path()
        .iter()
        .map(|segment| match segment {
            Segment::Start => "the start".to_owned(),
            Segment::Writer => "the writer".to_owned(),
            Segment::Parameter(name) => name.clone(),
            Segment::Item(at) => format!("item {at}"),
            Segment::Key(at) => format!("key {at}"),
            Segment::Value(at) => format!("value {at}"),
            Segment::Root => "root".to_owned(),
            Segment::Method(at) => format!("method {at}"),
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn boolean(value: bool) -> Json {
    json!({ "boolean": value })
}

/// Whether the argument `arguments` gives the parameter `parameter` of the step `entry` is what
/// the parameter holds when it is not given.
fn is_default(entry: &str, arguments: Json, parameter: &str) -> bool {
    let document = read(vec![step("s", entry, arguments)]);
    dageist_editor::document::is_default(document.steps()[0].call(), parameter)
}

/// A join of `other` on `a` and `b`, with `extra` given besides.
fn join_with(extra: Json) -> Json {
    let mut arguments = json!({
        "other": { "table": "lookup" },
        "left_on": many(vec![column_argument("a")]),
        "right_on": many(vec![column_argument("b")]),
    });
    for (name, value) in extra.as_object().expect("an object") {
        arguments[name] = value.clone();
    }
    arguments
}

#[test]
fn a_boolean_a_choice_and_a_string_are_at_the_default_when_they_equal_it() {
    let join =
        |extra: Json, parameter: &str| is_default("LazyFrame.join", join_with(extra), parameter);
    assert!(join(
        json!({ "allow_parallel": boolean(true) }),
        "allow_parallel"
    ));
    assert!(!join(
        json!({ "allow_parallel": boolean(false) }),
        "allow_parallel"
    ));
    // Polars decides where the default is `None`, which a Boolean left unset is.
    assert!(join(json!({ "coalesce": { "boolean": null } }), "coalesce"));
    assert!(!join(json!({ "coalesce": boolean(true) }), "coalesce"));
    assert!(!join(
        json!({ "nulls_equal": { "boolean": null } }),
        "nulls_equal"
    ));
    assert!(join(json!({ "how": { "choice": "inner" } }), "how"));
    assert!(!join(json!({ "how": { "choice": "left" } }), "how"));
    assert!(join(json!({ "suffix": { "string": "_right" } }), "suffix"));
    assert!(!join(json!({ "suffix": { "string": "_x" } }), "suffix"));
    // A parameter that was not given is not given its default.
    assert!(!join(json!({}), "how"));
    assert!(!join(json!({}), "nothing"));
}

#[test]
fn a_list_and_pairs_are_at_the_default_when_they_are_empty_and_the_default_is_empty() {
    // `select(*exprs)` and `with_columns(**named_exprs)` default to no expression.
    assert!(is_default(
        "LazyFrame.select",
        json!({ "exprs": many(Vec::new()) }),
        "exprs"
    ));
    assert!(!is_default(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_argument("a")]) }),
        "exprs"
    ));
    assert!(is_default(
        "LazyFrame.with_columns",
        json!({ "named_exprs": { "pairs": [] } }),
        "named_exprs"
    ));
    // `rename(mapping)` has none, so an empty mapping is not what it holds without one, and
    // neither is an empty list of keys that `join` leaves to `None`.
    assert!(!is_default(
        "LazyFrame.rename",
        json!({ "mapping": { "pairs": [] } }),
        "mapping"
    ));
    assert!(!is_default(
        "LazyFrame.join",
        join_with(json!({ "left_on": many(Vec::new()) })),
        "left_on"
    ));
}

#[test]
fn a_week_mask_is_at_the_default_when_it_is_monday_to_friday() {
    // `is_business_day(*, week_mask=(True, True, True, True, True, False, False), holidays=())`
    let masked = |days: &[bool]| {
        let mask = many(days.iter().copied().map(boolean).collect());
        defaulted(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then(
                "d",
                vec![call("Expr.dt.is_business_day", json!({ "week_mask": mask }))],
            )]) }),
        )])
    };
    assert_eq!(
        masked(&[true, true, true, true, true, false, false]),
        ["exprs/item 0/method 0/week_mask"]
    );
    assert!(masked(&[true, true, true, true, true, true, false]).is_empty());
    assert!(masked(&[true, true, true, true, true]).is_empty());
    assert!(masked(&[]).is_empty());
}

#[test]
fn a_single_boolean_for_every_key_is_at_the_default_when_it_equals_it() {
    let sort = |descending: Json| {
        is_default(
            "LazyFrame.sort",
            json!({ "by": many(vec![column_argument("a")]), "descending": descending }),
            "descending",
        )
    };
    assert!(sort(boolean(false)));
    assert!(!sort(boolean(true)));
}

#[test]
fn a_step_names_the_arguments_that_are_at_their_default() {
    let sort = step(
        "s",
        "LazyFrame.sort",
        json!({
            "by": many(vec![column_argument("a"), column_argument("b")]),
            "descending": many(vec![boolean(false), boolean(false)]),
            "nulls_last": boolean(true),
            "maintain_order": boolean(false),
            "multithreaded": boolean(true),
        }),
    );
    // `by` is not at a default, `nulls_last` differs from its.
    assert_eq!(
        defaulted(vec![sort]),
        ["descending", "maintain_order", "multithreaded"]
    );
    let join = step(
        "s",
        "LazyFrame.join",
        json!({
            "other": { "table": "lookup" },
            "how": { "choice": "left" },
            "left_on": many(vec![column_argument("a")]),
            "right_on": many(vec![column_argument("b")]),
            "validate": { "choice": "m:m" },
        }),
    );
    assert_eq!(defaulted(vec![join]), ["validate"]);
}

#[test]
fn the_calls_inside_an_expression_name_theirs_at_the_position_of_their_method() {
    let shifted = step(
        "s",
        "LazyFrame.with_columns",
        json!({ "named_exprs": named(vec![(
            "x",
            col_then(
                "a",
                vec![
                    call("Expr.shift", json!({ "n": integer_literal(1) })),
                    call(
                        "Expr.over",
                        json!({
                            "partition_by": many(vec![column_argument("g")]),
                            "descending": boolean(false),
                            "mapping_strategy": { "choice": "join" },
                        }),
                    ),
                ],
            ),
        )]) }),
    );
    // The first argument of `shift` is at its default of 1; `over` keeps `descending` at its
    // default and sets `mapping_strategy` to another word than `group_to_rows`.
    assert_eq!(
        defaulted(vec![shifted]),
        [
            "named_exprs/value 0/method 0/n",
            "named_exprs/value 0/method 1/descending"
        ]
    );
}

#[test]
fn a_list_for_each_item_is_at_the_default_only_when_it_has_a_scalar_for_each_item() {
    // `sort(by=[a, b], descending=[False])` and `descending=[]` are refused, by Python Polars as
    // by the engine, for a list of another length than the keys: they are not the default.
    let sort = |by: Vec<Json>, more_by: Option<Vec<Json>>, descending: Json| {
        let mut arguments = json!({ "by": many(by), "descending": descending });
        if let Some(more) = more_by {
            arguments["more_by"] = many(more);
        }
        defaulted(vec![step("s", "LazyFrame.sort", arguments)])
    };
    let keys = || vec![column_argument("a"), column_argument("b")];
    assert_eq!(
        sort(keys(), None, many(vec![boolean(false), boolean(false)])),
        ["descending"]
    );
    assert!(sort(keys(), None, many(vec![boolean(false)])).is_empty());
    assert!(sort(keys(), None, many(Vec::new())).is_empty());
    assert!(sort(keys(), None, many(vec![boolean(false); 3])).is_empty());
    // The keys are `by` and the items of `more_by` together.
    assert_eq!(
        sort(
            vec![column_argument("a")],
            Some(vec![column_argument("b")]),
            many(vec![boolean(false), boolean(false)])
        ),
        ["descending"]
    );
    assert!(
        sort(
            vec![column_argument("a")],
            Some(vec![column_argument("b")]),
            many(vec![boolean(false)])
        )
        .is_empty()
    );
}

#[test]
fn a_numeric_literal_is_the_default_of_an_expression_only_as_the_count_it_is_the_default_of() {
    // `shift(n=1)` counts rows: an integer is that count. A float, a string and a numeric literal
    // given to any other parameter are not what it holds by default.
    let shifted = |n: Json| {
        defaulted(vec![step(
            "s",
            "LazyFrame.with_columns",
            json!({ "named_exprs": named(vec![(
                "x",
                col_then("a", vec![call("Expr.shift", json!({ "n": n }))]),
            )]) }),
        )])
    };
    let float = expression_from(
        call("polars.lit", json!({ "value": { "float": 1.0 } })),
        Vec::new(),
    );
    assert_eq!(
        shifted(integer_literal(1)),
        ["named_exprs/value 0/method 0/n"]
    );
    assert!(shifted(float).is_empty());
    assert!(shifted(integer_literal(2)).is_empty());
}
