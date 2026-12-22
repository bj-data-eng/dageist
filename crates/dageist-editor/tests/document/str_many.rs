//! What the walk knows of the `str` methods that match many patterns at once: the rules that
//! refuse what Python or Polars refuse whatever the rows are. The grids of the adapter's harness
//! hold the rules to Polars; these are the walk's own answers to a document, each with the rule it
//! names.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Field, Inputs, RefusalSource, Schema, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_call, document, engine_context, expression_from, integer_literal,
    many, step,
};

fn schema() -> Schema {
    Schema::try_from_columns(vec![
        Field::new("t", Dtype::String),
        Field::new("n", Dtype::Int64),
    ])
    .expect("distinct column names")
}

fn walked(expression: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let inputs = Inputs::new();
    let facts = inputs.facts(context.engine, context.request);
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(0, &schema(), &facts, context.questions())
        .expect("a walk")
}

/// The name of the rule that refuses the expression, `None` where the walk does not refuse it.
fn refused_by(expression: Value) -> Option<String> {
    walked(expression)
        .refusal()
        .map(|refusal| match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        })
}

/// `pl.lit` of a list of strings, where `None` is a null.
fn strings(items: &[Option<&str>]) -> Value {
    let items: Vec<Value> = items
        .iter()
        .map(|item| match item {
            Some(string) => json!({ "string": string }),
            None => json!({ "boolean": null }),
        })
        .collect();
    expression_from(
        call("polars.lit", json!({ "value": { "list": items } })),
        vec![],
    )
}

/// `pl.lit` of a list of strings of the dtype `List(String)`, which is what a list of no string or
/// of nulls alone is without it a list of `Null`, which Polars refuses; `None` is a null.
fn listed(items: &[Option<&str>]) -> Value {
    let mut held = strings(items);
    held["expression"]["root"]["arguments"]["dtype"] = json!({ "dtype": "List(String)" });
    held
}

/// `lit(None, dtype=List(String))`, the null list.
fn null_list() -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({ "value": { "boolean": null }, "dtype": { "dtype": "List(String)" } }),
        ),
        vec![],
    )
}

/// A column of strings imploded into one list, which has the length and the nulls the rows decide.
fn imploded() -> Value {
    expression_from(col_call("t"), vec![call("Expr.implode", json!({}))])
}

fn words(items: &[&str]) -> Value {
    strings(&items.iter().map(|item| Some(*item)).collect::<Vec<_>>())
}

fn on(method: &str, arguments: Value) -> Value {
    expression_from(col_call("t"), vec![call(method, arguments)])
}

fn with_boolean_options(patterns: Value, overlapping: bool, leftmost: bool) -> Value {
    json!({
        "patterns": patterns,
        "overlapping": { "boolean": overlapping },
        "leftmost": { "boolean": leftmost },
    })
}

fn replacing(patterns: Value, with: Value) -> Value {
    on(
        "Expr.str.replace_many",
        json!({ "patterns": patterns, "replace_with": with }),
    )
}

#[test]
fn matches_that_overlap_are_not_asked_for_with_the_match_that_starts_first() {
    for method in ["Expr.str.find_many", "Expr.str.extract_many"] {
        assert_eq!(
            refused_by(on(method, with_boolean_options(words(&["a"]), true, true))).as_deref(),
            Some("overlapping-is-not-leftmost"),
            "{method}"
        );
        for (overlapping, leftmost) in [(true, false), (false, true), (false, false)] {
            assert_eq!(
                refused_by(on(
                    method,
                    with_boolean_options(words(&["a"]), overlapping, leftmost)
                )),
                None,
                "{method} {overlapping} {leftmost}"
            );
        }
    }
}

/// What Python Polars 2.2.0 does with `replace_many(lit(P, dtype=List(String)), lit(R,
/// dtype=List(String)))` on a table of three rows and on one of no rows, in its in-memory and
/// streaming engines (the same in each): the lists are `P` down and `R` across, each a null list,
/// an empty list, `[a]`, `[a, b]`,
/// `[a, null]`, `[null]` and `[a, b, c]`. A cell is `ok`, refused for a length ("can't broadcast"),
/// `len`, or for a null ("should not have nulls"), `null`.
const POLARS: [(&str, [&str; 7]); 7] = [
    ("null list", ["ok", "ok", "ok", "ok", "ok", "ok", "ok"]),
    ("none", ["ok", "ok", "ok", "len", "len", "ok", "len"]),
    ("[a]", ["ok", "len", "ok", "len", "len", "null", "len"]),
    ("[a, b]", ["ok", "len", "ok", "ok", "null", "null", "len"]),
    (
        "[a, null]",
        ["ok", "len", "null", "null", "null", "null", "len"],
    ),
    ("[null]", ["ok", "len", "null", "len", "len", "null", "len"]),
    ("[a, b, c]", ["ok", "len", "ok", "len", "len", "null", "ok"]),
];

/// The lists of `POLARS`, in its order.
fn lists_of_the_table() -> [Value; 7] {
    [
        null_list(),
        listed(&[]),
        listed(&[Some("a")]),
        listed(&[Some("a"), Some("b")]),
        listed(&[Some("a"), None]),
        listed(&[None]),
        listed(&[Some("a"), Some("b"), Some("c")]),
    ]
}

#[test]
fn two_list_literals_are_refused_where_polars_refuses_them_and_for_what_it_coerces_first() {
    let lists = lists_of_the_table();
    for (patterns, (patterns_name, row)) in lists.iter().zip(POLARS) {
        for ((replacements, (replacements_name, _)), said) in lists.iter().zip(POLARS).zip(row) {
            let expected = match said {
                "ok" => None,
                "len" => Some("replacement-list-meets-the-patterns"),
                _ => Some("replacement-lists-hold-no-null"),
            };
            assert_eq!(
                refused_by(replacing(patterns.clone(), replacements.clone())).as_deref(),
                expected,
                "{patterns_name} replaced by {replacements_name}"
            );
        }
    }
}

#[test]
fn what_replaces_a_list_of_strings_is_one_string_or_as_many_as_they_are() {
    let rule = Some("replacement-list-meets-the-patterns");
    assert_eq!(
        refused_by(replacing(words(&["a", "b"]), words(&["1", "2", "3"]))).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(replacing(words(&["a", "b", "c"]), words(&["1", "2"]))).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(replacing(words(&["a", "b"]), words(&["1", "2"]))),
        None
    );
    assert_eq!(
        refused_by(replacing(words(&["a", "b"]), words(&["1"]))),
        None
    );
}

#[test]
fn no_string_replaces_a_list_of_strings_and_an_empty_list_is_replaced_by_none_or_one() {
    // Polars refuses a list of no replacement beside any pattern, since none broadcasts to them,
    // and a list of two beside none, since two do not broadcast to none, but takes none beside
    // none.
    let rule = Some("replacement-list-meets-the-patterns");
    assert_eq!(
        refused_by(replacing(listed(&[Some("a")]), listed(&[]))).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(replacing(listed(&[Some("a"), Some("b")]), listed(&[]))).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(replacing(listed(&[]), listed(&[Some("1"), Some("2")]))).as_deref(),
        rule
    );
    assert_eq!(refused_by(replacing(listed(&[]), listed(&[]))), None);
    assert_eq!(
        refused_by(replacing(listed(&[]), listed(&[Some("1")]))),
        None
    );
}

#[test]
fn a_list_of_strings_that_is_replaced_or_replaces_holds_no_null() {
    let rule = Some("replacement-lists-hold-no-null");
    assert_eq!(
        refused_by(replacing(strings(&[Some("a"), None]), words(&["1", "2"]))).as_deref(),
        rule
    );
    assert_eq!(
        refused_by(replacing(words(&["a", "b"]), strings(&[Some("1"), None]))).as_deref(),
        rule
    );
    // The lengths are met before the nulls: two replacements for three patterns are refused for
    // their number, which Polars says first.
    assert_eq!(
        refused_by(replacing(
            strings(&[Some("a"), None, Some("c")]),
            words(&["1", "2"])
        ))
        .as_deref(),
        Some("replacement-list-meets-the-patterns")
    );
}

#[test]
fn a_null_list_literal_gives_nulls_whatever_the_other_list_holds() {
    for other in [
        listed(&[Some("a"), None]),
        listed(&[None]),
        listed(&[Some("a"), Some("b"), Some("c")]),
        listed(&[]),
        null_list(),
    ] {
        assert_eq!(
            refused_by(replacing(null_list(), other.clone())),
            None,
            "a null list of patterns"
        );
        assert_eq!(
            refused_by(replacing(other, null_list())),
            None,
            "a null list of replacements"
        );
    }
}

/// A list literal taken as its first value: an expression that gives the same list on every table,
/// which is no list literal, so that the rules do not read it (#258).
fn given(list: Value) -> Value {
    let mut held = list;
    held["expression"]["methods"] = json!([call("Expr.first", json!({}))]);
    held
}

#[test]
fn a_list_an_expression_gives_is_left_to_polars_whatever_the_other_list_holds() {
    // An imploded column gives the list the rows decide: its length, whether it is empty or a null
    // list and whether a null stands in it, and Polars accepts every list literal beside some list
    // the rows give: an empty list beside no string, a null among them or one null, a null list
    // beside any, and as many strings as the other list holds. A list literal taken as its first
    // value is the same on every table, which Polars refuses or accepts on every table alike, and
    // the rules read it no more than they read the rows' (#258). The two rules read no pair of
    // which one is an expression.
    let others = [
        words(&["1", "2", "3"]),
        listed(&[Some("a"), None]),
        listed(&[None]),
        listed(&[]),
        null_list(),
    ];
    for other in others {
        for expression in [
            imploded(),
            given(listed(&[Some("a"), None])),
            given(listed(&[])),
            given(null_list()),
        ] {
            assert_eq!(
                refused_by(replacing(expression.clone(), other.clone())),
                None,
                "an expression as the patterns beside {other}"
            );
            assert_eq!(
                refused_by(replacing(other.clone(), expression.clone())),
                None,
                "an expression as the replacements beside {other}"
            );
        }
    }
}

#[test]
fn the_other_methods_take_a_null_among_their_patterns() {
    for (method, arguments) in [
        (
            "Expr.str.contains_any",
            json!({ "patterns": strings(&[Some("a"), None]) }),
        ),
        (
            "Expr.str.find_many",
            json!({ "patterns": strings(&[Some("a"), None]) }),
        ),
        (
            "Expr.str.extract_many",
            json!({ "patterns": strings(&[Some("a"), None]) }),
        ),
    ] {
        assert_eq!(refused_by(on(method, arguments)), None, "{method}");
    }
}

#[test]
fn a_sliced_list_literal_is_no_list_literal_whose_length_is_read() {
    // Three strings truncated to two of them are as many as the two that replace them, which the
    // rule would refuse if it read the three.
    let sliced = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "string": "a" }, { "string": "b" }, { "string": "c" }] } }),
        ),
        vec![call("Expr.list.head", json!({ "n": integer_literal(2) }))],
    );
    assert_ne!(
        refused_by(replacing(sliced, words(&["1", "2"]))).as_deref(),
        Some("replacement-list-meets-the-patterns")
    );
}

#[test]
fn a_list_literal_of_integers_is_refused_for_that_and_not_for_its_length() {
    let integers = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }, { "integer": 3 }] } }),
        ),
        vec![],
    );
    assert_ne!(
        refused_by(replacing(integers, words(&["1", "2"]))).as_deref(),
        Some("replacement-list-meets-the-patterns")
    );
}

#[test]
fn a_string_literal_as_a_list_is_no_list_whose_length_is_read() {
    // A string where a list is wanted is refused for its dtype, and the number of the replacements
    // is no reason: the rule reads list literals only.
    let string = expression_from(
        call("polars.lit", json!({ "value": { "string": "a" } })),
        vec![],
    );
    assert_ne!(
        refused_by(replacing(string, words(&["1", "2"]))).as_deref(),
        Some("replacement-list-meets-the-patterns")
    );
}

#[test]
fn a_numeric_literal_is_no_list_so_a_null_beside_it_is_left_to_the_rule_of_no_list() {
    // A numeric literal without an explicit dtype stands where a list is wanted without its dtype
    // being known: it is no list literal, so the rules of the two lists read no pair that holds
    // it, and the walk says it cannot tell the dtype, which Polars refuses.
    for (patterns, replacements) in [
        (listed(&[Some("a"), None]), integer_literal(1)),
        (integer_literal(1), listed(&[Some("a"), None])),
    ] {
        let walk = walked(replacing(patterns, replacements));
        assert!(walk.refusal().is_none());
        assert!(
            walk.not_known()
                .is_some_and(|words| words.contains("is not known"))
        );
    }
}
