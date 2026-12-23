//! What the walk says of the names an expression is written under: `alias` and the methods of
//! `name` follow the name along an expression, and the walk says no name where it cannot tell. The
//! independent Polars plan for these cases is in the `output_names` grid of the engine's harness.

use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::polars::PatternError;
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, engine_context,
    expression_from, fixture_engine, integer_literal, many, schema, step,
};

fn columns() -> Schema {
    schema([
        ("Ab", Dtype::Int64),
        ("k", Dtype::Int64),
        ("s", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        (
            "t",
            Dtype::Struct(vec![
                Field::new("x", Dtype::Int64),
                Field::new("y", Dtype::String),
            ]),
        ),
    ])
}

/// The names that the patterns of these tests match, as a regular expression does.
fn matched(pattern: &str, names: &[String]) -> Result<Vec<String>, PatternError> {
    let matched: &[&str] = match pattern {
        "^Ab$" => &["Ab"],
        "^(Ab|k)$" => &["Ab", "k"],
        "^zzz$" => &[],
        _ => panic!("unexpected pattern: {pattern:?}"),
    };
    Ok(names
        .iter()
        .filter(|name| matched.contains(&name.as_str()))
        .cloned()
        .collect())
}

fn selecting(items: Vec<Value>) -> Walk {
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)))
        .accepting_patterns()
        .matching(matched);
    let context = engine.context(&request);
    document.steps()[0]
        .walk(
            0,
            &columns(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn string(word: &str) -> Value {
    json!({ "string": word })
}

fn alias(name: &str) -> Value {
    call("Expr.alias", json!({ "name": string(name) }))
}

fn prefix(word: &str) -> Value {
    call("Expr.name.prefix", json!({ "prefix": string(word) }))
}

fn suffix(word: &str) -> Value {
    call("Expr.name.suffix", json!({ "suffix": string(word) }))
}

fn without_arguments(entry: &str) -> Value {
    call(entry, json!({}))
}

fn replace(pattern: &str, value: &str, literal: Option<bool>) -> Value {
    let mut arguments = json!({ "pattern": { "pattern": pattern }, "value": string(value) });
    if let Some(literal) = literal {
        arguments["literal"] = json!({ "boolean": literal });
    }
    call("Expr.name.replace", arguments)
}

/// The names the first item of a select is written under at its root and after each method.
fn names_of(methods: Vec<Value>) -> Vec<Option<String>> {
    let walk = selecting(vec![col_then("Ab", methods)]);
    assert_eq!(rule_of(&walk), None);
    first_item(&walk)
        .names()
        .iter()
        .map(|names| names.as_ref().map(|names| names.join(",")))
        .collect()
}

/// The walked expression that is the first item of a select, whose `Location` is the shortest: the
/// expressions it holds as arguments are walked beside it.
fn first_item(walk: &Walk) -> &WalkedExpression {
    walk.expressions()
        .iter()
        .min_by_key(|expression| expression.location().path().len())
        .expect("an expression")
}

fn rule_of(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            RefusalSource::Polars(_) => "polars",
            other => panic!("{other:?}"),
        })
}

fn named(words: &[&str]) -> Vec<Option<String>> {
    words.iter().map(|word| Some((*word).to_owned())).collect()
}

#[test]
fn a_prefix_a_suffix_and_an_alias_change_the_name_in_the_order_they_are_called() {
    assert_eq!(
        names_of(vec![prefix("p_"), suffix("_s")]),
        named(&["Ab", "p_Ab", "p_Ab_s"])
    );
    assert_eq!(
        names_of(vec![alias("w"), prefix("p_")]),
        named(&["Ab", "w", "p_w"])
    );
    assert_eq!(
        names_of(vec![prefix("p_"), alias("w")]),
        named(&["Ab", "p_Ab", "w"])
    );
}

#[test]
fn a_call_that_is_no_name_method_keeps_the_name() {
    assert_eq!(
        names_of(vec![alias("w"), without_arguments("Expr.is_null")]),
        named(&["Ab", "w", "w"])
    );
}

#[test]
fn the_string_of_a_name_is_stripped_and_cased_as_polars_does_it() {
    let strip_prefix =
        |word: &str| call("Expr.name.strip_prefix", json!({ "prefix": string(word) }));
    let strip_suffix =
        |word: &str| call("Expr.name.strip_suffix", json!({ "suffix": string(word) }));
    assert_eq!(names_of(vec![strip_prefix("A")])[1], Some("b".to_owned()));
    assert_eq!(
        names_of(vec![strip_prefix("Abc")])[1],
        Some("Ab".to_owned())
    );
    assert_eq!(names_of(vec![strip_suffix("b")])[1], Some("A".to_owned()));
    assert_eq!(names_of(vec![strip_suffix("Ab")])[1], Some(String::new()));
    // The string is taken off once, where the name holds it more than once.
    assert_eq!(
        names_of(vec![alias("aab"), strip_prefix("a")])[2],
        Some("ab".to_owned())
    );
    assert_eq!(
        names_of(vec![alias("abb"), strip_suffix("b")])[2],
        Some("ab".to_owned())
    );
    assert_eq!(
        names_of(vec![without_arguments("Expr.name.to_lowercase")])[1],
        Some("ab".to_owned())
    );
    assert_eq!(
        names_of(vec![
            alias("ßÄ"),
            without_arguments("Expr.name.to_uppercase")
        ])[2],
        Some("SSÄ".to_owned())
    );
}

#[test]
fn replace_gives_the_name_where_the_pattern_reads_as_the_string_it_is_and_none_where_it_does_not() {
    let after = |call: Value| names_of(vec![call])[1].clone();
    assert_eq!(after(replace("b", "x", None)), Some("Ax".to_owned()));
    assert_eq!(after(replace("", "-", None)), Some("-A-b-".to_owned()));
    // A dollar sign in the value names a group, which the walk does not read, unless the pattern is
    // a literal string.
    assert_eq!(after(replace("A", "$1", None)), None);
    assert_eq!(
        after(replace("A", "$1x", Some(true))),
        Some("$1xb".to_owned())
    );
    // A pattern that is a regular expression is not read here.
    assert_eq!(after(replace("(A)(b)", "$2$1", None)), None);
    assert_eq!(after(replace("(", "x", Some(true))), Some("Ab".to_owned()));
}

#[test]
fn keep_gives_the_name_of_the_first_column_the_expression_reads() {
    assert_eq!(
        names_of(vec![alias("w"), without_arguments("Expr.name.keep")]),
        named(&["Ab", "w", "Ab"])
    );
    let lit_plus_column = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![
            call("Expr.add", json!({ "other": column_argument("k") })),
            without_arguments("Expr.name.keep"),
        ],
    );
    let walk = selecting(vec![lit_plus_column]);
    assert_eq!(rule_of(&walk), None);
    assert_eq!(
        first_item(&walk).names().last(),
        Some(&Some(vec!["k".to_owned()]))
    );
}

#[test]
fn keep_is_refused_of_an_expression_that_reads_no_column() {
    for root in [
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        call("polars.len", json!({})),
        call(
            "polars.int_range",
            json!({ "start": integer_literal(0), "end": integer_literal(3) }),
        ),
    ] {
        let walk = selecting(vec![expression_from(
            root.clone(),
            vec![without_arguments("Expr.name.keep")],
        )]);
        assert_eq!(
            rule_of(&walk),
            Some(Rule::NameKeepNeedsAColumn.name()),
            "{root}"
        );
    }
    // What a later call is given is no part of the expression `keep` finds the column in.
    let before_a_column = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![
            without_arguments("Expr.name.keep"),
            call("Expr.add", json!({ "other": column_argument("k") })),
        ],
    );
    assert_eq!(
        rule_of(&selecting(vec![before_a_column])),
        Some(Rule::NameKeepNeedsAColumn.name())
    );
    // A literal that is aliased is no column either, and one beside a column is.
    let aliased = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![alias("x"), without_arguments("Expr.name.keep")],
    );
    assert_eq!(
        rule_of(&selecting(vec![aliased])),
        Some(Rule::NameKeepNeedsAColumn.name())
    );
}

/// A pivot of the values of `Ab` over those of `k`, whose aggregate is `aggregate`.
fn pivoting(aggregate: Value) -> Walk {
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "values": { "columns": ["Ab"] },
                "aggregate_function": aggregate,
            }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3))).accepting_patterns();
    let context = engine.context(&request);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "on_k",
            "On k",
            &fixture_engine().frame(schema([("k", Dtype::Int64)])),
        )
        .expect("a first input");
    document.steps()[0]
        .walk(
            0,
            &columns(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn keep_reads_element_in_a_pivots_aggregate_as_the_values_it_aggregates() {
    // Polars puts the values of a group in place of `element()`, so `keep` finds a column, before
    // or after an aggregation of them, and whatever the expression has besides.
    for after in [
        vec![without_arguments("Expr.name.keep")],
        vec![
            without_arguments("Expr.first"),
            without_arguments("Expr.name.keep"),
        ],
        vec![
            without_arguments("Expr.name.keep"),
            without_arguments("Expr.first"),
        ],
        vec![
            call("Expr.add", json!({ "other": integer_literal(1) })),
            without_arguments("Expr.first"),
            without_arguments("Expr.name.keep"),
        ],
    ] {
        let walk = pivoting(expression_from(
            call("polars.element", json!({})),
            after.clone(),
        ));
        assert_ne!(
            rule_of(&walk),
            Some(Rule::NameKeepNeedsAColumn.name()),
            "{after:?}"
        );
    }
    // What reads no value of a group is still no column to keep, in the same pivot.
    for root in [
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        call(
            "polars.int_range",
            json!({ "start": integer_literal(0), "end": integer_literal(3) }),
        ),
    ] {
        let walk = pivoting(expression_from(
            root.clone(),
            vec![
                without_arguments("Expr.first"),
                without_arguments("Expr.name.keep"),
            ],
        ));
        assert_eq!(
            rule_of(&walk),
            Some(Rule::NameKeepNeedsAColumn.name()),
            "{root}"
        );
    }
}

#[test]
fn the_names_a_select_writes_are_the_names_the_last_call_gives_them() {
    let walk = selecting(vec![
        col_then("Ab", vec![prefix("p_")]),
        column_argument("k"),
    ]);
    assert_eq!(
        walk.expressions()[0].written_names(),
        Some(&["p_Ab".to_owned()][..])
    );
    assert_eq!(
        walk.expressions()[1].written_names(),
        Some(&["k".to_owned()][..])
    );
}

/// The names of the first item of a select at its root and after each method, as the walk gives
/// them.
fn all_names(root: Value, methods: Vec<Value>) -> Vec<Option<Vec<String>>> {
    let walk = selecting(vec![expression_from(root, methods)]);
    assert_eq!(rule_of(&walk), None);
    first_item(&walk).names().to_vec()
}

fn listed(words: &[&str]) -> Option<Vec<String>> {
    Some(words.iter().map(|word| (*word).to_owned()).collect())
}

#[test]
fn a_function_that_names_several_columns_gives_each_the_name_a_call_gives_it() {
    let two_names = || call("polars.col", json!({ "name": { "columns": ["Ab", "k"] } }));
    let more_names = || {
        call(
            "polars.col",
            json!({
                "name": { "columns": ["Ab"] },
                "more_names": many(vec![json!({ "columns": ["k"] })]),
            }),
        )
    };
    for root in [two_names(), more_names()] {
        assert_eq!(
            all_names(
                root.clone(),
                vec![prefix("p_"), without_arguments("Expr.name.to_uppercase")]
            ),
            vec![
                listed(&["Ab", "k"]),
                listed(&["p_Ab", "p_k"]),
                listed(&["P_AB", "P_K"])
            ]
        );
        // Each keeps the name of its own column, and `alias` writes one name for all of them, which
        // Polars refuses where a step writes two columns of one name.
        assert_eq!(
            all_names(
                root.clone(),
                vec![alias("w"), without_arguments("Expr.name.keep")]
            ),
            vec![
                listed(&["Ab", "k"]),
                listed(&["w", "w"]),
                listed(&["Ab", "k"])
            ]
        );
        assert_eq!(
            all_names(root, vec![replace("b", "x", Some(true))]),
            vec![listed(&["Ab", "k"]), listed(&["Ax", "k"])]
        );
    }
    // A single name in a pair of names is one column.
    assert_eq!(
        all_names(
            call("polars.col", json!({ "name": { "columns": ["Ab"] } })),
            vec![prefix("p_")]
        ),
        vec![listed(&["Ab"]), listed(&["p_Ab"])]
    );
    assert_eq!(
        first_item(&selecting(vec![expression_from(
            two_names(),
            vec![prefix("p_")]
        )]))
        .written_names(),
        None
    );
}

#[test]
fn a_name_written_twice_names_one_column_as_polars_drops_the_repeat() {
    let twice = || call("polars.col", json!({ "name": { "columns": ["Ab", "Ab"] } }));
    assert_eq!(
        all_names(twice(), vec![prefix("p_")]),
        vec![listed(&["Ab"]), listed(&["p_Ab"])]
    );
    let between = call(
        "polars.col",
        json!({ "name": { "columns": ["Ab", "k", "Ab"] } }),
    );
    assert_eq!(
        all_names(between, vec![prefix("p_")]),
        vec![listed(&["Ab", "k"]), listed(&["p_Ab", "p_k"])]
    );
}

/// `col("Ab", "k")`.
fn two_columns_call() -> Value {
    call("polars.col", json!({ "name": { "columns": ["Ab", "k"] } }))
}

/// `col("Ab", "k")`, as an expression.
fn two_columns() -> Value {
    expression_from(two_columns_call(), Vec::new())
}

#[test]
fn keep_names_one_column_of_a_call_that_makes_one_function_of_every_column_it_is_given() {
    // Polars takes the columns of all the inputs of these calls as their inputs, one output.
    for (entry, arguments) in [
        (
            "polars.sum_horizontal",
            json!({ "exprs": many(vec![two_columns()]) }),
        ),
        (
            "polars.max_horizontal",
            json!({ "exprs": many(vec![two_columns()]) }),
        ),
        (
            "polars.struct",
            json!({ "exprs": many(vec![two_columns()]) }),
        ),
        ("polars.coalesce", json!({ "exprs": two_columns() })),
        ("polars.concat_list", json!({ "exprs": two_columns() })),
    ] {
        assert_eq!(
            kept(call(entry, arguments), vec![]),
            Ok(listed(&["Ab"])),
            "{entry}"
        );
    }
}

#[test]
fn a_concatenation_of_lists_makes_one_column_of_the_several_it_follows() {
    // Polars: `col("a", "k").list.concat(col("m"))` is the one column `a`.
    let concat = || {
        call(
            "Expr.list.concat",
            json!({ "other": many(vec![column_argument("Ab")]) }),
        )
    };
    assert_eq!(
        all_names(
            call("polars.col", json!({ "name": { "columns": ["Ab", "k"] } })),
            vec![concat()]
        ),
        vec![listed(&["Ab", "k"]), listed(&["Ab"])]
    );
}

/// `list.concat` of the column `Ab`, which makes one function of every column it is given.
fn concat_of(other: Value) -> Value {
    call("Expr.list.concat", json!({ "other": many(vec![other]) }))
}

#[test]
fn keep_after_a_method_that_makes_one_function_of_its_columns_goes_back_to_the_first() {
    // Polars: `col("a", "k").list.concat(col("m")).name.keep()` writes `a`.
    assert_eq!(
        kept(two_columns_call(), vec![concat_of(column_argument("Ab"))]),
        Ok(listed(&["Ab"]))
    );
    // A receiver that reads no column, given several as its argument:
    // `lit(1).implode().list.concat(col("a", "k")).name.keep()` writes `a`.
    assert_eq!(
        kept(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![without_arguments("Expr.implode"), concat_of(two_columns())]
        ),
        Ok(listed(&["Ab"]))
    );
    // A condition whose value is several columns, then the method.
    assert_eq!(
        kept(
            when_k_is_positive(),
            vec![
                then(two_columns()),
                otherwise(column_argument("Ab")),
                concat_of(column_argument("Ab"))
            ]
        ),
        Ok(listed(&["Ab"]))
    );
}

#[test]
fn keep_names_each_column_of_a_call_that_is_made_again_for_each_column_it_is_given() {
    // An operator is made of each column its input expands into, so each keeps its own.
    assert_eq!(
        kept(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.add", json!({ "other": two_columns() }))]
        ),
        Ok(listed(&["Ab", "k"]))
    );
}

#[test]
fn a_pattern_names_the_columns_it_matches_and_what_follows_them() {
    let names_of = |pattern: &str| {
        all_names(
            call("polars.col", json!({ "name": { "columns": [pattern] } })),
            vec![prefix("p_"), alias("w")],
        )
    };
    assert_eq!(
        names_of("^Ab$"),
        vec![listed(&["Ab"]), listed(&["p_Ab"]), listed(&["w"])]
    );
    assert_eq!(
        names_of("^(Ab|k)$"),
        vec![
            listed(&["Ab", "k"]),
            listed(&["p_Ab", "p_k"]),
            listed(&["w", "w"])
        ]
    );
    // A pattern that matches no name gives no expression, and nothing follows it.
    assert_eq!(names_of("^zzz$"), vec![listed(&[]), None, None]);
}

#[test]
fn the_fields_of_a_struct_unnested_are_the_names_of_the_columns_they_give() {
    let unnest = || without_arguments("Expr.struct.unnest");
    assert_eq!(
        all_names(
            call("polars.col", json!({ "name": { "columns": ["t"] } })),
            vec![unnest(), prefix("p_")]
        ),
        vec![listed(&["t"]), listed(&["x", "y"]), listed(&["p_x", "p_y"])]
    );
    assert_eq!(
        all_names(
            call("polars.col", json!({ "name": { "columns": ["s"] } })),
            vec![unnest()]
        ),
        vec![listed(&["s"]), listed(&["x"])]
    );
    let fields = call(
        "Expr.struct.field",
        json!({ "name": { "field": "y" }, "more_names": many(vec![json!({ "field": "x" })]) }),
    );
    assert_eq!(
        all_names(
            call("polars.col", json!({ "name": { "columns": ["t"] } })),
            vec![fields, suffix("_s")]
        ),
        vec![listed(&["t"]), listed(&["y", "x"]), listed(&["y_s", "x_s"])]
    );
}

/// `when(k > 0)`, a condition that holds a column.
fn when_k_is_positive() -> Value {
    call(
        "polars.when",
        json!({ "predicates": many(vec![col_then(
            "k",
            vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
        )]) }),
    )
}

fn then(value: Value) -> Value {
    call("When.then", json!({ "statement": value }))
}

fn otherwise(value: Value) -> Value {
    call("Then.otherwise", json!({ "statement": value }))
}

fn a_numeric_literal() -> Value {
    integer_literal(1)
}

/// The name `keep` gives the expression it ends, or the refusal of the walk.
fn kept(root: Value, mut methods: Vec<Value>) -> Result<Option<Vec<String>>, Option<&'static str>> {
    methods.push(without_arguments("Expr.name.keep"));
    let walk = selecting(vec![expression_from(root, methods)]);
    match rule_of(&walk) {
        Some(rule) => Err(Some(rule)),
        None => Ok(first_item(&walk).names().last().cloned().flatten()),
    }
}

#[test]
fn keep_takes_the_values_of_a_condition_before_its_predicate_as_polars_finds_the_column() {
    // Polars goes through a condition as its `then`, its `otherwise`, then the predicate.
    let column = |name: &str| column_argument(name);
    let ab = Ok(listed(&["Ab"]));
    let k = Ok(listed(&["k"]));
    assert_eq!(
        kept(
            when_k_is_positive(),
            vec![then(column("Ab")), otherwise(a_numeric_literal())]
        ),
        ab
    );
    assert_eq!(
        kept(
            when_k_is_positive(),
            vec![then(a_numeric_literal()), otherwise(column("Ab"))]
        ),
        ab
    );
    // Where no value reads a column, the predicate's column is the last resort.
    assert_eq!(
        kept(
            when_k_is_positive(),
            vec![then(a_numeric_literal()), otherwise(a_numeric_literal())]
        ),
        k
    );
    // The values of every branch come before the predicates, the last of them first.
    assert_eq!(
        kept(
            when_k_is_positive(),
            vec![
                then(a_numeric_literal()),
                call(
                    "Then.when",
                    json!({ "predicates": many(vec![col_then(
                        "Ab",
                        vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
                    )]) })
                ),
                call(
                    "ChainedWhen.then",
                    json!({ "statement": a_numeric_literal() })
                ),
                call(
                    "ChainedThen.otherwise",
                    json!({ "statement": a_numeric_literal() })
                ),
            ]
        ),
        Ok(listed(&["Ab"]))
    );
}

#[test]
fn keep_takes_the_columns_that_constraints_name() {
    let constraint = |name: &str| json!({ "pairs": [[{ "columns": [name] }, integer_literal(1)]] });
    let when = call("polars.when", json!({ "constraints": constraint("k") }));
    assert_eq!(
        kept(
            when,
            vec![then(a_numeric_literal()), otherwise(a_numeric_literal())]
        ),
        Ok(listed(&["k"]))
    );
    assert_eq!(
        kept(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call(
                "Expr.filter",
                json!({ "constraints": constraint("Ab") })
            )]
        ),
        Ok(listed(&["Ab"]))
    );
}

#[test]
fn keep_takes_the_arguments_of_a_call_in_the_order_of_its_parameters() {
    // `duration` takes its weeks before its days, which is not the order of their words: a document
    // holds the arguments of a call sorted by name, so the days come first there, and the column
    // `keep` goes back to is the weeks' where the declared order decides.
    for arguments in [
        json!({ "weeks": column_argument("Ab"), "days": column_argument("k") }),
        json!({ "days": column_argument("k"), "weeks": column_argument("Ab") }),
    ] {
        assert_eq!(
            kept(call("polars.duration", arguments), vec![]),
            Ok(listed(&["Ab"]))
        );
    }
    // Where only the later of two is a column, it is the one.
    assert_eq!(
        kept(
            call(
                "polars.duration",
                json!({ "weeks": integer_literal(1), "days": column_argument("k") })
            ),
            vec![]
        ),
        Ok(listed(&["k"]))
    );
}

#[test]
fn the_fields_of_a_struct_are_named_by_the_prefix_and_the_suffix_and_a_field_is_read_by_its_new_name()
 {
    let field_of = |name: &str| call("Expr.struct.field", json!({ "name": { "field": name } }));
    let prefixed = |read: &str| {
        selecting(vec![col_then(
            "s",
            vec![
                call("Expr.name.prefix_fields", json!({ "prefix": string("p_") })),
                field_of(read),
            ],
        )])
    };
    assert_eq!(rule_of(&prefixed("p_x")), None);
    assert_eq!(
        rule_of(&prefixed("x")),
        Some(Rule::FieldIsOfTheStruct.name())
    );
    let twice = selecting(vec![col_then(
        "s",
        vec![
            call("Expr.name.prefix_fields", json!({ "prefix": string("p_") })),
            call("Expr.name.suffix_fields", json!({ "suffix": string("_s") })),
            field_of("p_x_s"),
        ],
    )]);
    assert_eq!(rule_of(&twice), None);
}

#[test]
fn the_fields_of_a_column_that_is_no_struct_are_refused_by_polars_tables() {
    let walk = selecting(vec![col_then(
        "Ab",
        vec![call(
            "Expr.name.prefix_fields",
            json!({ "prefix": string("p_") }),
        )],
    )]);
    assert!(walk.refusal().is_some());
}

fn joined_on(key: Value) -> Walk {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("ra", Dtype::Int64)])),
        )
        .expect("a first input");
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![key]),
                "right_on": many(vec![column_argument("ra")]),
            }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    document.steps()[0]
        .walk(
            0,
            &columns(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn alias_is_refused_anywhere_in_a_join_key_and_the_name_methods_are_not() {
    let aliased = joined_on(col_then("Ab", vec![alias("w")]));
    assert_eq!(rule_of(&aliased), Some(Rule::AliasIsNoJoinKey.name()));
    let nested = joined_on(col_then(
        "Ab",
        vec![call(
            "Expr.add",
            json!({ "other": col_then("k", vec![alias("w")]) }),
        )],
    ));
    assert_eq!(rule_of(&nested), Some(Rule::AliasIsNoJoinKey.name()));
    let prefixed = joined_on(col_then("Ab", vec![prefix("p_")]));
    assert_eq!(rule_of(&prefixed), None);
    let upper = joined_on(col_then(
        "Ab",
        vec![without_arguments("Expr.name.to_uppercase")],
    ));
    assert_eq!(rule_of(&upper), None);
}

#[test]
fn a_segment_names_the_location_of_the_refusal() {
    let walk = joined_on(col_then("Ab", vec![alias("w")]));
    let refusal = walk.refusal().expect("a refusal");
    assert!(matches!(
        refusal.location().path().first(),
        Some(Segment::Parameter(parameter)) if parameter == "left_on"
    ));
}
