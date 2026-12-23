//! The columns that a selection takes, as the walk works them out from a schema and the names that
//! the engine says a pattern matches.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::PatternError;
use dageist_engine_contract::{
    Dtype, EngineError, Field, RefusalSource, Rule, Schema, TimeZonePolicy,
};
use serde_json::{Value, json};

use super::support::*;

/// A table of a key `k`, two integers `b` and `a` in this order and a Boolean `c`.
fn table() -> Schema {
    schema([
        ("k", Dtype::String),
        ("b", Dtype::Int64),
        ("a", Dtype::Int64),
        ("c", Dtype::Boolean),
    ])
}

/// The names that the patterns of the tests match, as a regular expression does.
fn matching(pattern: &str, names: &[String]) -> Result<Vec<String>, PatternError> {
    let matched: &[&str] = match pattern {
        "^[ab]$" => &["a", "b"],
        "^z$" => &[],
        "^k$" => &["k"],
        "^($" => return Err(PatternError::new("unclosed group".to_owned())),
        _ => panic!("unexpected pattern: {pattern:?}"),
    };
    Ok(names
        .iter()
        .filter(|name| matched.contains(&name.as_str()))
        .cloned()
        .collect())
}

fn read(steps: Vec<Value>) -> Document {
    Document::read(&document(steps), TimeZonePolicy::Validate).expect("a document")
}

fn walk_with(engine: &FixtureEngine, document: &Document) -> Result<Walk, EngineError> {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0].walk(
        0,
        &table(),
        &dageist_engine_contract::Inputs::new().facts(context.engine, context.request),
        context.questions(),
    )
}

fn walked(step: Value) -> Walk {
    walk_with(&FixtureEngine::with_matching(matching), &read(vec![step]))
        .expect("the fixture answers every question")
}

/// The names the walk gives the columns of the expression at `parameter` item 0 after its last
/// call.
fn names_after_last(walk: &Walk, path: &str) -> Option<Vec<String>> {
    walk.expressions()
        .iter()
        .find(|walked| walked.location().to_string().ends_with(path))
        .unwrap_or_else(|| panic!("no expression at {path}"))
        .names()
        .last()
        .cloned()
        .flatten()
}

fn col(names: &[&str]) -> Value {
    let more: Vec<Value> = names[1..]
        .iter()
        .map(|name| json!({ "columns": [name] }))
        .collect();
    let mut arguments = json!({ "name": { "columns": [names[0]] } });
    if !more.is_empty() {
        arguments["more_names"] = many(more);
    }
    expression_from(call("polars.col", arguments), Vec::new())
}

fn select(expression: Value) -> Value {
    step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )
}

fn names(names: &[&str]) -> Option<Vec<String>> {
    Some(names.iter().map(|name| (*name).to_owned()).collect())
}

#[test]
fn a_wildcard_and_a_pattern_give_the_columns_they_match_in_the_order_of_the_table() {
    for (selected, expected) in [
        (col(&["*"]), &["k", "b", "a", "c"][..]),
        (col(&["^[ab]$"]), &["b", "a"]),
        (col(&["c", "^[ab]$"]), &["b", "a", "c"]),
        (col(&["a", "b"]), &["a", "b"]),
        (col(&["^z$"]), &[]),
    ] {
        let walk = walked(select(selected.clone()));
        assert!(walk.refusal().is_none(), "{selected}");
        assert_eq!(
            names_after_last(&walk, "exprs item 1"),
            names(expected),
            "{selected}"
        );
    }
}

#[test]
fn agg_leaves_the_keys_out_of_a_wildcard_and_a_pattern_and_not_out_of_a_name() {
    let grouped = |selected: Value| {
        grouping(
            "s",
            json!({ "by": many(vec![col(&["k"])]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![selected]) }),
            )],
        )
    };
    for (selected, expected) in [
        (col(&["*"]), &["b", "a", "c"][..]),
        (col(&["^k$"]), &[]),
        (col(&["k", "^[ab]$"]), &["k", "b", "a"]),
    ] {
        let walk = walked(grouped(selected.clone()));
        assert_eq!(
            names_after_last(&walk, "aggs item 1"),
            names(expected),
            "{selected}"
        );
    }
}

#[test]
fn an_agg_that_names_a_key_again_is_refused_and_one_that_leaves_it_out_is_not() {
    let grouped = |selected: Value| {
        grouping(
            "s",
            json!({ "by": many(vec![col(&["k"])]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![selected]) }),
            )],
        )
    };
    let refused = walked(grouped(col(&["b", "k"])));
    let refusal = refused.refusal().expect("a key written twice");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::GroupedNamesAreDistinct)
    );
    assert!(walked(grouped(col(&["*"]))).refusal().is_none());
}

#[test]
fn a_pattern_polars_cannot_compile_is_refused_in_its_words() {
    let walk = walked(select(col(&["^($"])));
    let refusal = walk.refusal().expect("an invalid pattern");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::PatternIsValid)
    );
    assert!(refusal.refusal().reason().contains("unclosed group"));
}

#[test]
fn an_engine_that_fails_to_say_what_a_pattern_matches_fails_the_walk() {
    let document = read(vec![select(col(&["^[ab]$"]))]);
    let failed = walk_with(&FixtureEngine::with_failing_matching(), &document);
    assert!(matches!(failed, Err(error) if error.is_cancelled()));
}

#[test]
fn unique_is_refused_where_every_key_is_a_selection_of_no_column() {
    let unique = |keys: Vec<Value>| step("s", "LazyFrame.unique", json!({ "subset": many(keys) }));
    let nth = || {
        expression_from(
            call("polars.nth", json!({ "indices": many(Vec::new()) })),
            Vec::new(),
        )
    };
    let all = || expression_from(call("polars.all", json!({})), Vec::new());
    for keys in [
        vec![nth()],
        vec![col(&["^z$"])],
        vec![nth(), col(&["^z$"])],
        vec![excluded(col(&["a"]), &["a"])],
        vec![excluded(all(), &["*"])],
    ] {
        let walk = walked(unique(keys.clone()));
        let refusal = walk.refusal().unwrap_or_else(|| panic!("{keys:?}"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::UniqueKeysAreNotEmpty)
        );
    }
    for keys in [
        vec![col(&["a"])],
        vec![nth(), col(&["a"])],
        vec![excluded(col(&["a", "b"]), &["a"])],
    ] {
        assert!(walked(unique(keys.clone())).refusal().is_none(), "{keys:?}");
    }
}

fn excluded(mut expression: Value, names: &[&str]) -> Value {
    let mut arguments = json!({ "columns": { "columns": [names[0]] } });
    if names.len() > 1 {
        arguments["more_columns"] = many(
            names[1..]
                .iter()
                .map(|name| json!({ "columns": [name] }))
                .collect(),
        );
    }
    expression["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .push(call("Expr.exclude", arguments));
    expression
}

fn root(entry: &str, arguments: Value) -> Value {
    expression_from(call(entry, arguments), Vec::new())
}

#[test]
fn exclude_takes_the_columns_of_the_selection_but_the_named_ones_in_the_order_of_the_table() {
    for (selected, expected) in [
        (excluded(col(&["c", "b"]), &["zz"]), &["b", "c"][..]),
        (excluded(col(&["*"]), &["a", "^k$"]), &["b", "c"]),
        (excluded(col(&["^[ab]$"]), &["b"]), &["a"]),
        (
            root("polars.exclude", json!({ "columns": { "columns": ["b"] } })),
            &["k", "a", "c"],
        ),
        (excluded(root("polars.all", json!({})), &["*"]), &[]),
        (excluded(root("polars.first", json!({})), &["zz"]), &["k"]),
    ] {
        let walk = walked(select(selected.clone()));
        assert!(walk.refusal().is_none(), "{selected}");
        assert_eq!(
            names_after_last(&walk, "exprs item 1"),
            names(expected),
            "{selected}"
        );
    }
}

#[test]
fn exclude_is_refused_after_any_expression_that_is_no_selection() {
    let abs = |mut expression: Value| {
        expression["expression"]["methods"]
            .as_array_mut()
            .expect("methods")
            .push(call("Expr.abs", json!({})));
        expression
    };
    for expression in [
        excluded(root("polars.len", json!({})), &["a"]),
        excluded(abs(col(&["b"])), &["a"]),
        excluded(
            root(
                "polars.all",
                json!({ "names": many(vec![json!({ "columns": ["c"] })]) }),
            ),
            &["a"],
        ),
        abs(excluded(abs(excluded(col(&["b"]), &["a"])), &["a"])),
    ] {
        let walk = walked(select(expression.clone()));
        let refusal = walk.refusal().unwrap_or_else(|| panic!("{expression}"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::ExcludeFollowsASelection),
            "{expression}"
        );
    }
}

#[test]
fn all_of_names_reads_each_named_column_and_refuses_one_that_all_refuses() {
    let all = |name: &str| {
        root(
            "polars.all",
            json!({ "names": many(vec![json!({ "columns": [name] })]) }),
        )
    };
    let walk = walked(select(all("c")));
    assert!(walk.refusal().is_none());
    assert_eq!(names_after_last(&walk, "exprs item 1"), names(&["c"]));
    // Polars casts an integer to a `Boolean` and refuses a `String`.
    assert!(walked(select(all("b"))).refusal().is_none());
    assert!(walked(select(all("k"))).refusal().is_some());
    // What it gives is a `Boolean`, which a predicate takes, though the column is an integer.
    let filter = step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![all("b")]) }),
    );
    assert!(walked(filter).refusal().is_none());
}

/// The walk of a select of one item over a table of one column `s`, a struct of an integer `x`
/// and a string `y`.
fn walked_over_a_struct(item: Value) -> Walk {
    let engine = fixture_engine();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let held = schema([(
        "s",
        Dtype::Struct(vec![
            Field::new("x", Dtype::Int64),
            Field::new("y", Dtype::String),
        ]),
    )]);
    read(vec![select(item)]).steps()[0]
        .walk(
            0,
            &held,
            &dageist_engine_contract::Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture answers every question")
}

/// The field of the struct `s` at `index`.
fn field_at(index: i64) -> Value {
    let mut expression = col(&["s"]);
    expression["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .push(call(
            "Expr.struct.__getitem__",
            json!({ "item": { "integer": index } }),
        ));
    expression
}

#[test]
fn a_field_by_its_index_is_named_from_either_end_of_the_struct() {
    for (index, field) in [(0, "x"), (-2, "x"), (1, "y"), (-1, "y")] {
        let walk = walked_over_a_struct(field_at(index));
        assert!(walk.refusal().is_none(), "{index}");
        assert_eq!(
            names_after_last(&walk, "exprs item 1"),
            names(&[field]),
            "{index}"
        );
    }
}

#[test]
fn a_field_by_an_index_past_either_end_of_the_struct_is_refused() {
    for index in [2, -3, i64::MAX, i64::MIN] {
        let walk = walked_over_a_struct(field_at(index));
        let refusal = walk.refusal().unwrap_or_else(|| panic!("{index}"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::FieldIndexIsInTheStruct),
            "{index}"
        );
        assert!(
            refusal
                .refusal()
                .reason()
                .contains(&format!("cannot get the {index}-th column")),
            "{index}: {}",
            refusal.refusal().reason()
        );
    }
}

#[test]
fn a_wildcard_and_a_pattern_that_exclude_is_given_leave_each_key_of_the_group() {
    let grouped = |selected: Value| {
        grouping(
            "s",
            json!({ "by": many(vec![col(&["k"])]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![selected]) }),
            )],
        )
    };
    let first = || expression_from(call("polars.first", json!({})), Vec::new());
    for (selected, expected) in [
        (excluded(col(&["k", "b"]), &["*"]), &["k"][..]),
        (excluded(col(&["k", "b"]), &["^k$"]), &["k", "b"]),
        (excluded(first(), &["*"]), &["k"]),
        (excluded(col(&["k", "b"]), &["k"]), &["b"]),
    ] {
        let walk = walked(grouped(selected.clone()));
        assert_eq!(
            names_after_last(&walk, "aggs item 1"),
            names(expected),
            "{selected}"
        );
        // The key that stays is written twice, which the step refuses.
        let refused = walk.refusal().map(|refusal| refusal.refusal().source());
        let twice = expected
            .contains(&"k")
            .then_some(RefusalSource::Rule(Rule::GroupedNamesAreDistinct));
        assert_eq!(refused, twice, "{selected}");
    }
}

/// The step that groups by `key` and aggregates `selected`.
fn aggregated_by(key: Value, selected: Value) -> Value {
    grouping(
        "s",
        json!({ "by": many(vec![key]) }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![selected]) }),
        )],
    )
}

#[test]
fn what_exclude_leaves_out_by_a_wildcard_or_a_pattern_is_not_known_beside_an_unnamed_key() {
    // The walk reads no regular expression of `name.replace`, so it does not know what the key is
    // named, and `*` and a pattern match no key.
    let key = || {
        let mut key = col(&["k"]);
        key["expression"]["methods"]
            .as_array_mut()
            .expect("methods")
            .push(call(
                "Expr.name.replace",
                json!({ "pattern": { "pattern": "k+" }, "value": { "string": "k" } }),
            ));
        key
    };
    let engine = FixtureEngine::with_matching(matching).accepting_patterns();
    let walked = |selected: Value| {
        let document = read(vec![aggregated_by(key(), selected)]);
        walk_with(&engine, &document).expect("the fixture answers every question")
    };
    for excluded_name in ["*", "^k$"] {
        let selected = excluded(col(&["a", "b"]), &[excluded_name]);
        let walk = walked(selected);
        assert!(walk.refusal().is_none(), "{excluded_name}");
        assert_eq!(
            names_after_last(&walk, "aggs item 1"),
            None,
            "{excluded_name}"
        );
        assert!(walk.not_known().is_some(), "{excluded_name}");
    }
    // A name written out matches the key or not by itself.
    let walk = walked(excluded(col(&["a", "b"]), &["a"]));
    assert_eq!(names_after_last(&walk, "aggs item 1"), names(&["b"]));
}

#[test]
fn a_window_in_agg_leaves_each_key_beside_what_exclude_is_given() {
    let mut windowed = col(&["a"]);
    windowed["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![excluded(col(&["k", "b"]), &["*"])]) }),
        ));
    let walk = walked(aggregated_by(col(&["k"]), windowed));
    assert_eq!(
        names_after_last(&walk, "partition_by item 1"),
        names(&["k"])
    );
}
