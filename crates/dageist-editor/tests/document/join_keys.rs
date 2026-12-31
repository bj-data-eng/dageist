//! What the walk reports of a join's keys, including refusal paths and what it cannot tell.
//! The independent Polars plan for these cases is in the engine-fuzz join-key grid.

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    integer_literal, many, named, schema, step,
};
use dageist_catalog::allowed::{Context, Outer};
use dageist_editor::allowed::Ending;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

/// The join's left input.
fn left() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("g", Dtype::String),
        ("f", Dtype::Boolean),
    ])
}

/// The join's right input.
fn right() -> Schema {
    schema([
        ("ra", Dtype::Int64),
        ("rk", Dtype::Int64),
        ("rg", Dtype::String),
        ("rf", Dtype::Boolean),
    ])
}

fn inputs_of(engine: &FixtureEngine, other: Schema) -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame("other", "Other", &engine.frame(other))
        .expect("a first input");
    inputs
}

/// Walks the join; its independent Polars plan lives in the join-key grid.
fn join_of(left: Schema, other: Schema, mut arguments: Value) -> Walk {
    arguments["other"] = json!({ "table": "other" });
    let document = Document::read(
        &document(vec![step("s", "LazyFrame.join", arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    // The one pattern of the keys matches the columns `a` and `b`.
    let engine = FixtureEngine::with_matching(|_, names| {
        Ok(names
            .iter()
            .filter(|name| ["a", "b"].contains(&name.as_str()))
            .cloned()
            .collect())
    });
    let context = engine.context(&request);
    document.steps()[0]
        .walk(
            0,
            &left,
            &inputs_of(&engine, other).facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn keys(left_on: Vec<Value>, right_on: Vec<Value>) -> Value {
    json!({ "left_on": many(left_on), "right_on": many(right_on) })
}

fn first(name: &str) -> Value {
    col_then(name, vec![call("Expr.first", json!({}))])
}

fn item(parameter: &str, at: usize) -> Vec<Segment> {
    vec![Segment::Parameter(parameter.to_owned()), Segment::Item(at)]
}

/// The `Location` and the source of what the walk refuses.
fn refused(walk: &Walk) -> Option<(Vec<Segment>, RefusalSource)> {
    walk.refusal().map(|refusal| {
        (
            refusal.location().path().to_vec(),
            refusal.refusal().source(),
        )
    })
}

#[test]
fn a_join_that_pairs_the_same_two_names_twice_is_refused_at_the_key_that_repeats_them() {
    // `k` and `k.first()` are both named `k`, and so are `rk` and `rk.first()`:
    // the pair of `k` and `rk` is made twice.
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![column_argument("k"), first("k")],
            vec![column_argument("rk"), first("rk")],
        ),
    );
    let (location, source) = refused(&walked).expect("the tables refuse it");
    assert_eq!(location, item("left_on", 1));
    assert!(
        source == RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated),
        "{source:?}"
    );
}

#[test]
fn the_refusal_of_a_repeated_pair_names_both_key_names_of_the_pair() {
    // The case is the left key; the clause names the pair it repeats, the right name included.
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![column_argument("k"), first("k")],
            vec![column_argument("rk"), first("rk")],
        ),
    );
    let refusal = walked.refusal().expect("the pair is repeated").refusal();
    let parts = dageist_catalog::allowed::reason_parts(refusal);
    assert_eq!(parts.detail(), Some("`k` and `rk`"), "{refusal}");
}

#[test]
fn a_name_repeated_on_one_side_only_is_not_refused() {
    // Polars refuses a pair made twice, not a name on one side: `k` twice on the
    // left is paired with `rk` and with `ra`, and `rk` twice on the right with `k`
    // and with `a`.
    for (left_on, right_on) in [
        (
            vec![column_argument("k"), first("k")],
            vec![column_argument("rk"), column_argument("ra")],
        ),
        (
            vec![column_argument("k"), column_argument("a")],
            vec![column_argument("rk"), first("rk")],
        ),
        (
            vec![column_argument("k"), column_argument("k")],
            vec![column_argument("rk"), column_argument("ra")],
        ),
    ] {
        let walked = join_of(left(), right(), keys(left_on, right_on));
        assert_eq!(refused(&walked), None);
    }
}

#[test]
fn a_key_is_named_by_the_column_at_the_root_of_its_expression_whatever_follows_it() {
    // Each expression below is named `k` on the left and `rk` on the right, as Polars
    // names it, so pairing it with the plain column makes the same pair twice.
    let expressions = [
        col_then("k", vec![call("Expr.is_null", json!({}))]),
        col_then("k", vec![call("Expr.sum", json!({}))]),
        col_then(
            "k",
            vec![call("Expr.sub", json!({ "other": column_argument("a") }))],
        ),
    ];
    for (at, expression) in expressions.into_iter().enumerate() {
        let right_expression = renamed(&expression);
        let walked = join_of(
            left(),
            right(),
            keys(
                vec![column_argument("k"), expression],
                vec![column_argument("rk"), right_expression],
            ),
        );
        let (location, source) =
            refused(&walked).unwrap_or_else(|| panic!("expression {at} is refused"));
        assert_eq!(location, item("left_on", 1), "expression {at}");
        assert!(
            source == RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated),
            "expression {at}"
        );
    }
}

/// The same expression read against the other table: `k` is `rk`, `a` is `ra`, `g` is `rg`.
fn renamed(expression: &Value) -> Value {
    let text = expression
        .to_string()
        .replace("\"k\"", "\"rk\"")
        .replace("\"a\"", "\"ra\"")
        .replace("\"g\"", "\"rg\"");
    serde_json::from_str(&text).expect("the same JSON")
}

#[test]
fn a_literal_is_named_literal_and_a_condition_by_its_first_value() {
    // Two literals are both `literal`.
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![integer_literal(1), integer_literal(2)],
            vec![integer_literal(1), integer_literal(2)],
        ),
    );
    assert_eq!(
        refused(&walked).map(|found| found.0),
        Some(item("left_on", 1))
    );

    // A condition takes the name of its first value, the column `a`, not of its
    // `otherwise`, `k`: left of `a` and `a`, paired with `rk` and `rk`.
    let when = |then: Value, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": then })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![
                when(column_argument("a"), column_argument("k")),
                column_argument("a"),
            ],
            vec![column_argument("rk"), column_argument("rk")],
        ),
    );
    assert_eq!(
        refused(&walked).map(|found| found.0),
        Some(item("left_on", 1))
    );
    // Named by `k`, the condition is paired with `rk` and then `a` with `rk`.
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![
                when(column_argument("k"), column_argument("a")),
                column_argument("a"),
            ],
            vec![column_argument("rk"), column_argument("rk")],
        ),
    );
    assert_eq!(refused(&walked), None);
}

#[test]
fn keys_given_as_on_are_paired_with_themselves() {
    let shared = schema([("k", Dtype::Int64), ("a", Dtype::Int64)]);
    let walked = join_of(
        shared.clone(),
        shared.clone(),
        json!({ "on": many(vec![column_argument("k"), first("k")]) }),
    );
    assert_eq!(refused(&walked).map(|found| found.0), Some(item("on", 1)));
    let walked = join_of(
        shared.clone(),
        shared,
        json!({ "on": many(vec![column_argument("k"), column_argument("a")]) }),
    );
    assert_eq!(refused(&walked), None);
}

#[test]
fn on_is_judged_against_the_other_table_too() {
    // A sum of integers is allowed, and a sum of strings is refused: `x` is a
    // integer on the left and a string on the right.
    let left = schema([("x", Dtype::Int64)]);
    let other = schema([("x", Dtype::String)]);
    let walked = join_of(
        left,
        other,
        json!({ "on": many(vec![col_then("x", vec![call("Expr.sum", json!({}))])]) }),
    );
    let (location, source) =
        refused(&walked).expect("the tables refuse it against the other table");
    assert_eq!(
        location,
        vec![
            Segment::Parameter("on".to_owned()),
            Segment::Item(0),
            Segment::Method(0)
        ]
    );
    assert!(matches!(source, RefusalSource::Polars(_)), "{source:?}");
}

#[test]
fn on_a_column_the_other_table_lacks_is_not_known_to_the_tables() {
    // `k` is the left's only. Polars cannot find it on the right; the tables
    // cannot say what a column that is not there is, so they do not call it allowed.
    let walked = join_of(
        left(),
        right(),
        json!({ "on": many(vec![column_argument("k")]) }),
    );
    assert_eq!(refused(&walked), None);
    assert!(walked.not_known().is_some(), "{:?}", walked.not_known());
}

#[test]
fn on_a_column_both_tables_have_is_known_and_allowed() {
    let shared = schema([("k", Dtype::Int64)]);
    let walked = join_of(
        shared.clone(),
        shared,
        json!({ "on": many(vec![column_argument("k")]) }),
    );
    assert_eq!(refused(&walked), None);
    assert_eq!(walked.not_known(), None);
}

#[test]
fn on_is_walked_as_a_left_key_and_as_a_right_key() {
    let shared = schema([("k", Dtype::Int64)]);
    let walked = join_of(
        shared.clone(),
        shared,
        json!({ "on": many(vec![column_argument("k")]) }),
    );
    let contexts: Vec<Option<Context>> = walked
        .expressions()
        .iter()
        .filter(|expression| expression.location().path() == item("on", 0).as_slice())
        .map(|expression| expression.context())
        .collect();
    assert_eq!(
        contexts,
        vec![
            Some(Context::step(Outer::JoinLeft)),
            Some(Context::step(Outer::JoinRight))
        ]
    );
}

fn wide_left() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::Int64),
        ("k", Dtype::Int64),
    ])
}

fn wide_right() -> Schema {
    schema([
        ("p", Dtype::Int64),
        ("z", Dtype::Int64),
        ("w", Dtype::Int64),
        ("rk", Dtype::Int64),
    ])
}

/// A `col` that names several columns, which Polars expands to a key for each.
fn columns(names: &[&str]) -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": names } })),
        vec![],
    )
}

/// An expression whose root the editor has not picked yet.
fn hole() -> Value {
    expression_from(json!({ "hole": null }), vec![])
}

#[test]
fn a_key_that_expands_to_several_shifts_the_pairs_after_it_so_none_is_judged() {
    // Polars expands each side before it pairs the keys: `col("a", "b")` is two keys, so
    // the pairs are (a, p), (b, z), (k, z), (k, w), and none repeats. By index the
    // third key on each side looks like (k, z) twice.
    for expanded in [columns(&["a", "b"]), columns(&["^[ab]$"])] {
        let walked = join_of(
            wide_left(),
            wide_right(),
            keys(
                vec![expanded, column_argument("k"), column_argument("k")],
                vec![
                    column_argument("p"),
                    column_argument("z"),
                    column_argument("z"),
                    column_argument("w"),
                ],
            ),
        );
        assert_eq!(refused(&walked), None);
    }
}

#[test]
fn the_pairs_before_a_key_that_expands_are_judged() {
    // The keys before the first that may expand pair by index, and Polars refuses the
    // pair (k, rk) made twice whatever follows.
    let walked = join_of(
        wide_left(),
        wide_right(),
        keys(
            vec![column_argument("k"), first("k"), columns(&["a", "b"])],
            vec![
                column_argument("rk"),
                first("rk"),
                column_argument("p"),
                column_argument("z"),
            ],
        ),
    );
    assert_eq!(
        refused(&walked).map(|found| found.0),
        Some(item("left_on", 1))
    );
}

#[test]
fn a_key_that_is_not_picked_yet_ends_the_pairs_that_are_judged() {
    // What the hole stands for may expand, so the pairs after it are not known; the
    // pairs before it are.
    let after = join_of(
        wide_left(),
        wide_right(),
        keys(
            vec![hole(), column_argument("k"), column_argument("k")],
            vec![
                column_argument("rk"),
                column_argument("rk"),
                column_argument("rk"),
            ],
        ),
    );
    assert_eq!(refused(&after), None);
    let before = join_of(
        wide_left(),
        wide_right(),
        keys(
            vec![column_argument("k"), first("k"), hole()],
            vec![column_argument("rk"), first("rk"), column_argument("rk")],
        ),
    );
    assert_eq!(
        refused(&before).map(|found| found.0),
        Some(item("left_on", 1))
    );
}

#[test]
fn a_key_refused_for_another_reason_keeps_its_refusal_when_it_repeats_a_pair() {
    // `k.sum() > a` holds an aggregate beside a column, which a join's key may not,
    // and is named `k` as the first key is: it makes the same pair again. The key
    // keeps the refusal that it is not elementwise, which came first.
    let mixed = col_then(
        "k",
        vec![
            call("Expr.sum", json!({})),
            call("Expr.gt", json!({ "other": column_argument("a") })),
        ],
    );
    let walked = join_of(
        wide_left(),
        wide_right(),
        keys(
            vec![column_argument("k"), mixed.clone()],
            vec![
                column_argument("rk"),
                col_then(
                    "rk",
                    vec![
                        call("Expr.sum", json!({})),
                        call("Expr.gt", json!({ "other": column_argument("p") })),
                    ],
                ),
            ],
        ),
    );
    let key = walked
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == item("left_on", 1).as_slice())
        .expect("the second left key is walked");
    match key.ending() {
        Some(Ending::Refused(refusal)) => assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::KeyIsElementwise)
        ),
        other => panic!("the key does not end refused: {other:?}"),
    }
}

fn with_lists() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("f", Dtype::Boolean),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        ("arr", Dtype::Array(Box::new(Dtype::Int64), 2)),
    ])
}

fn is_in(receiver: &str, other: Value) -> Value {
    col_then(
        receiver,
        vec![call("Expr.is_in", json!({ "other": other }))],
    )
}

#[test]
fn a_key_that_tests_membership_in_a_list_is_elementwise_as_polars_takes_it() {
    // Python Polars 2.2.0: `a.is_in(l)` of a column of lists or of arrays broadcasts row by row, so
    // a join may key on it and on what follows it, where a plain column, which is a set, and one
    // list that an aggregate gives, are no key.
    let keyed = |left_on: Value| keys(vec![left_on], vec![column_argument("rf")]);
    let cases = [
        (
            "a list column",
            keyed(is_in("a", column_argument("l"))),
            true,
        ),
        (
            "an array column",
            keyed(is_in("a", column_argument("arr"))),
            true,
        ),
        (
            "a list column and a test of the result",
            keyed(col_then(
                "a",
                vec![
                    call("Expr.is_in", json!({ "other": column_argument("l") })),
                    call("Expr.not_", json!({})),
                ],
            )),
            true,
        ),
        (
            "a plain column",
            keyed(is_in("a", column_argument("a"))),
            false,
        ),
        // Polars folds the values of a literal gathered into a list into a literal, which no
        // aggregate is; a column gathered is an aggregate, which a key may not hold beside one.
        (
            "a literal imploded",
            keyed(is_in(
                "a",
                expression_from(
                    call(
                        "polars.lit",
                        json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
                    ),
                    vec![call("Expr.implode", json!({}))],
                ),
            )),
            true,
        ),
        // What a method made of the literal is not folded: the literal gathered is an aggregate.
        (
            "a literal made by a method, imploded",
            keyed(is_in(
                "a",
                expression_from(
                    call(
                        "polars.lit",
                        json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
                    ),
                    vec![call("Expr.abs", json!({})), call("Expr.implode", json!({}))],
                ),
            )),
            false,
        ),
        (
            "a column imploded",
            keyed(is_in(
                "a",
                col_then("a", vec![call("Expr.implode", json!({}))]),
            )),
            false,
        ),
        ("the first list", keyed(is_in("a", first("l"))), false),
        (
            "a list column of an aggregate",
            keyed(col_then(
                "a",
                vec![
                    call("Expr.sum", json!({})),
                    call("Expr.is_in", json!({ "other": column_argument("l") })),
                ],
            )),
            false,
        ),
    ];
    for (name, arguments, allowed) in cases {
        let walked = join_of(with_lists(), right(), arguments);
        assert_eq!(refused(&walked).is_none(), allowed, "{name}");
    }
}

#[test]
fn a_right_key_that_tests_membership_in_a_list_is_elementwise_as_polars_takes_it() {
    let walked = join_of(
        right(),
        with_lists(),
        keys(
            vec![column_argument("rf")],
            vec![is_in("a", column_argument("l"))],
        ),
    );
    assert_eq!(refused(&walked), None);
}

#[test]
fn a_literal_imploded_twice_beside_a_column_is_no_aggregate_of_a_key_as_polars_takes_it() {
    // Python Polars 2.2.0 folds each gathering of a literal into a literal, so a key that holds one
    // beside a column is judged elementwise, and refused only for what it gives, a list of lists,
    // where it is paired with a column of another dtype.
    let literal = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
        ),
        vec![
            call("Expr.implode", json!({})),
            call("Expr.implode", json!({})),
        ],
    );
    let key = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![col_then(
                "a",
                vec![call("Expr.gt", json!({ "other": column_argument("a") }))],
            )]) }),
        ),
        vec![call("When.then", json!({ "statement": literal }))],
    );
    let walked = join_of(
        with_lists(),
        right(),
        keys(vec![key], vec![column_argument("rf")]),
    );
    let source = refused(&walked).map(|found| found.1);
    assert_ne!(
        source,
        Some(RefusalSource::Rule(Rule::KeyIsElementwise)),
        "the walk takes a literal gathered for an aggregate"
    );
}

/// A key `when(a > a).then(<value>)`, which holds a column and the value beside it.
fn key_that_gives(value: Value) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![col_then(
                "a",
                vec![call("Expr.gt", json!({ "other": column_argument("a") }))],
            )]) }),
        ),
        vec![call("When.then", json!({ "statement": value }))],
    )
}

#[test]
fn the_bound_of_a_dtype_beside_a_column_is_no_aggregate_of_a_key_at_schema_resolution() {
    // Python Polars 2.2.0 resolves `lower_bound` and `upper_bound` to a literal of the dtype at
    // schema resolution and drops the value they follow, so a join may key on one beside a column,
    // where an aggregate that another call gives, as `min_by`, is not elementwise.
    for bound in ["Expr.lower_bound", "Expr.upper_bound"] {
        for follows in [
            col_then("a", vec![call(bound, json!({}))]),
            col_then(
                "a",
                vec![call("Expr.first", json!({})), call(bound, json!({}))],
            ),
        ] {
            let walked = join_of(
                left(),
                right(),
                keys(vec![key_that_gives(follows)], vec![column_argument("rf")]),
            );
            assert_ne!(
                refused(&walked).map(|found| found.1),
                Some(RefusalSource::Rule(Rule::KeyIsElementwise)),
                "{bound} is a literal"
            );
        }
    }
}

#[test]
fn min_by_of_a_column_beside_a_column_is_an_aggregate_of_a_key_as_polars_takes_it() {
    // The control of the bound: what gives a scalar of another column is evaluated, and Polars
    // 2.2.0 refuses an aggregate beside a column in a join's key.
    let by = column_argument("k");
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![key_that_gives(col_then(
                "a",
                vec![call("Expr.min_by", json!({ "by": by }))],
            ))],
            vec![column_argument("rf")],
        ),
    );
    assert_eq!(
        refused(&walked).map(|found| found.1),
        Some(RefusalSource::Rule(Rule::KeyIsElementwise)),
        "min_by of a column is an aggregate beside one"
    );
}

#[test]
fn a_key_that_is_a_sum_is_named_by_the_first_of_its_columns() {
    // Polars names the sum of `k` and `a` `k`, so pairing it with the plain column `k` makes the
    // pair of `k` and `rk` twice, as `k.first()` does.
    let sum = |first: &str, second: &str| {
        expression_from(
            call(
                "polars.sum_horizontal",
                json!({ "exprs": many(vec![column_argument(first), column_argument(second)]) }),
            ),
            vec![],
        )
    };
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![column_argument("k"), sum("k", "a")],
            vec![column_argument("rk"), sum("rk", "ra")],
        ),
    );
    let (location, source) = refused(&walked).expect("the tables refuse it");
    assert_eq!(location, item("left_on", 1));
    assert!(
        source == RefusalSource::Rule(Rule::JoinKeyNamesAreNotRepeated),
        "{source:?}"
    );
    // Named by the second of them it is a key of its own.
    let walked = join_of(
        left(),
        right(),
        keys(
            vec![column_argument("k"), sum("a", "k")],
            vec![column_argument("rk"), sum("ra", "rk")],
        ),
    );
    assert_eq!(refused(&walked), None);
}

#[test]
fn a_key_of_on_is_named_on_each_table_for_what_it_gives_there() {
    // Python Polars 2.2.0: on a left table of `n` and `m` and a right table of `n`, `a`, `b`, `c`,
    // `d` and `e`, `coalesce(nth(5, strict=False), n)` resolves to `n` on the left, where the index
    // is not held, and `e` on the right, and `join(on=[that key, n])` is taken. The walk names each
    // side for what the key gives on that table, and does not refuse the join for a pair of names
    // that the two tables do not make.
    let key = || {
        expression_from(
            call(
                "polars.coalesce",
                json!({
                    "exprs": {
                        "expression": {
                            "root": {
                                "entry": "polars.nth",
                                "arguments": {
                                    "indices": many(vec![json!({ "integer": 5 })]),
                                    "strict": { "boolean": false },
                                },
                            },
                            "methods": [],
                        },
                    },
                    "more_exprs": many(vec![column_argument("n")]),
                }),
            ),
            vec![],
        )
    };
    let left = schema([("n", Dtype::Int64), ("m", Dtype::Int64)]);
    let right = schema([
        ("n", Dtype::Int64),
        ("a", Dtype::Int64),
        ("b", Dtype::Int64),
        ("c", Dtype::Int64),
        ("d", Dtype::Int64),
        ("e", Dtype::Int64),
    ]);
    let walked = join_of(
        left,
        right,
        json!({ "on": many(vec![key(), column_argument("n")]) }),
    );
    let names_on = |side: Outer| -> Option<Vec<String>> {
        walked
            .expressions()
            .iter()
            .find(|expression| {
                expression.location().path() == item("on", 0).as_slice()
                    && expression.context() == Some(Context::step(side))
            })
            .and_then(|expression| expression.names().first().cloned().flatten())
    };
    assert_eq!(names_on(Outer::JoinLeft), Some(vec!["n".to_owned()]));
    assert_eq!(names_on(Outer::JoinRight), Some(vec!["e".to_owned()]));
    assert_eq!(refused(&walked), None);
}

/// `when(f).then(when(f).then(first).otherwise(m)).otherwise(m)`, the first value of a condition
/// being a condition.
fn condition_in_a_condition(first: Value) -> Value {
    let when = |value: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": value })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("m") }),
                ),
            ],
        )
    };
    when(when(first))
}

fn coalesce_of(first: Value) -> Value {
    expression_from(
        call(
            "polars.coalesce",
            json!({ "exprs": first, "more_exprs": many(vec![column_argument("m")]) }),
        ),
        vec![],
    )
}

#[test]
fn a_condition_that_is_the_first_value_of_a_condition_is_named_for_it_on_each_table() {
    // Python Polars 2.2.0:
    // `when(f).then(when(f).then(coalesce(n.fill_null(nth()), m)).otherwise(m)).otherwise(m)`
    // resolves to the name `m`, so that on two tables of `n`, `m` and `f` the join on that key
    // beside `n` is taken. And on a left table of `n`, `m` and `f` and a right table of `n`, `m`,
    // `f`, `a`, `b` and `c`, the key with `n + nth(5, strict=False)` for `n.fill_null(nth())`
    // resolves to `m` on the left and `n` on the right, and the join on that key beside `m` is
    // taken.
    let nothing = |at: i64| {
        expression_from(
            call(
                "polars.nth",
                json!({ "indices": many(vec![json!({ "integer": at })]), "strict": { "boolean": false } }),
            ),
            vec![],
        )
    };
    let filled = expression_from(
        call("polars.col", json!({ "name": { "columns": ["n"] } })),
        vec![call(
            "Expr.fill_null",
            json!({ "value": expression_from(call("polars.nth", json!({ "indices": many(Vec::new()) })), vec![]) }),
        )],
    );
    let both = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    let walked = join_of(
        both.clone(),
        both,
        json!({ "on": many(vec![condition_in_a_condition(coalesce_of(filled)), column_argument("n")]) }),
    );
    assert_eq!(refused(&walked), None);
    let plus_none = expression_from(
        call("polars.col", json!({ "name": { "columns": ["n"] } })),
        vec![call("Expr.add", json!({ "other": nothing(5) }))],
    );
    let left = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    let right = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
        ("a", Dtype::Int64),
        ("b", Dtype::Int64),
        ("c", Dtype::Int64),
    ]);
    let walked = join_of(
        left,
        right,
        json!({ "on": many(vec![condition_in_a_condition(coalesce_of(plus_none)), column_argument("m")]) }),
    );
    let names_on = |side: Outer| -> Option<Vec<String>> {
        walked
            .expressions()
            .iter()
            .find(|expression| {
                expression.location().path() == item("on", 0).as_slice()
                    && expression.context() == Some(Context::step(side))
            })
            .and_then(|expression| expression.names().first().cloned().flatten())
    };
    assert_eq!(names_on(Outer::JoinLeft), Some(vec!["m".to_owned()]));
    assert_eq!(names_on(Outer::JoinRight), Some(vec!["n".to_owned()]));
    assert_eq!(refused(&walked), None);
}

#[test]
fn a_condition_with_no_otherwise_that_is_the_first_value_of_a_condition_is_named_for_it() {
    // Python Polars 2.2.0:
    // `when(f).then(when(f).then(coalesce(n.fill_null(nth()), m))).otherwise(m)` resolves to the
    // name `m`, and the join on that key beside `n` is taken, where the key with
    // `n + nth(5, strict=False)` resolves to `m` on a table of `n`, `m` and `f` and `n` on one that
    // has a sixth column.
    let nothing = |at: i64| {
        expression_from(
            call(
                "polars.nth",
                json!({ "indices": many(vec![json!({ "integer": at })]), "strict": { "boolean": false } }),
            ),
            vec![],
        )
    };
    let key = |first: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": expression_from(
                        call("polars.when", json!({ "predicates": many(vec![column_argument("f")]) })),
                        vec![call("When.then", json!({ "statement": coalesce_of(first) }))],
                    ) }),
                ),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("m") }),
                ),
            ],
        )
    };
    let plus_none = expression_from(
        call("polars.col", json!({ "name": { "columns": ["n"] } })),
        vec![call("Expr.add", json!({ "other": nothing(5) }))],
    );
    let left = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    let right = schema([
        ("n", Dtype::Int64),
        ("m", Dtype::Int64),
        ("f", Dtype::Boolean),
        ("a", Dtype::Int64),
        ("b", Dtype::Int64),
        ("c", Dtype::Int64),
    ]);
    let walked = join_of(
        left,
        right,
        json!({ "on": many(vec![key(plus_none), column_argument("m")]) }),
    );
    let names_on = |side: Outer| -> Option<Vec<String>> {
        walked
            .expressions()
            .iter()
            .find(|expression| {
                expression.location().path() == item("on", 0).as_slice()
                    && expression.context() == Some(Context::step(side))
            })
            .and_then(|expression| expression.names().first().cloned().flatten())
    };
    assert_eq!(names_on(Outer::JoinLeft), Some(vec!["m".to_owned()]));
    assert_eq!(names_on(Outer::JoinRight), Some(vec!["n".to_owned()]));
    assert_eq!(refused(&walked), None);
}

#[test]
fn a_keyword_item_of_a_struct_body_is_an_alias_in_a_join_key() {
    let item = |name: &str| {
        let field = expression_from(
            call(
                "polars.field",
                json!({ "name": { "list": [{ "field": "x" }] } }),
            ),
            Vec::new(),
        );
        col_then(
            "s",
            vec![call(
                "Expr.struct.eval",
                json!({ "named_exprs": named(vec![(name, field)]) }),
            )],
        )
    };
    let structs = |name: &str| schema([(name, Dtype::Struct(vec![Field::new("x", Dtype::Int64)]))]);
    let walk = join_of(
        structs("s"),
        structs("s"),
        keys(vec![item("y")], vec![item("y")]),
    );
    assert_eq!(
        walk.refusal().map(|refusal| refusal.refusal().source()),
        Some(RefusalSource::Rule(Rule::AliasIsNoJoinKey))
    );
}
