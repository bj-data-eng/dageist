//! What the walk says of the methods that take some of the values they follow, and of the others
//! whose count of values the data or the arguments decide: how many values an expression gives,
//! where each context takes such a count, and what it broadcasts with.
//!
//! The table is the walk tests' own, whose columns are `a` (`Int64`), `b` (`String`), `f`
//! (`Boolean`) and `k` (`Int64`). Every expected value is worked out by hand from what Python
//! Polars 2.2.0 does with three rows of them and from the rules of the catalogue, not read from a
//! run.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Count, Inner, Representative, ResultLength};
use dageist_editor::allowed::{After, Ending};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, Stage, TimeZonePolicy,
};
use serde_json::{Value, json};

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
        ("arr", Dtype::Array(Box::new(Dtype::Int64), 2)),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        (
            "ll",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Int64)))),
        ),
        (
            "arl",
            Dtype::Array(Box::new(Dtype::List(Box::new(Dtype::Int64))), 1),
        ),
    ])
}

/// A table of two columns of a dtype that is no list or array, each the other's dtype: a column of
/// the dtype `Null` and one of a struct, for the cases the table of `source` has no pair for.
fn pairs() -> Schema {
    let record = |name: &str| Dtype::Struct(vec![Field::new(name, Dtype::Int64)]);
    schema([
        ("n1", Dtype::Null),
        ("n2", Dtype::Null),
        ("s1", record("x")),
        ("s2", record("y")),
    ])
}

/// A table another table joins: `rk` holds integers.
fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("ra", Dtype::String), ("rk", Dtype::Int64)])),
        )
        .expect("a first input");
    inputs
}

fn walk_of(entry: &str, arguments: Value) -> Walk {
    walk_over(&source(), entry, arguments)
}

fn walk_over(table: &Schema, entry: &str, arguments: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document.steps()[0]
        .walk(
            0,
            table,
            &inputs().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

/// The walk of a select of `items`.
fn select_of(items: Vec<Value>) -> Walk {
    walk_of("LazyFrame.select", json!({ "exprs": many(items) }))
}

/// The walk of a step that adds `item` to the table.
fn adding(item: Value) -> Walk {
    walk_of(
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![item]) }),
    )
}

/// The `at`th item of the select, or of the step that adds columns.
fn item(walk: &Walk, at: usize) -> &WalkedExpression {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(at)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("no item {at}"))
}

/// What the expression has at its end.
fn last_after(expression: &WalkedExpression) -> After {
    expression
        .insertion_points()
        .last()
        .copied()
        .flatten()
        .expect("an insertion point after the last call")
        .after()
}

fn after(dtype: Representative, result_length: ResultLength) -> After {
    After::Value {
        dtype,
        result_length,
    }
}

fn head(n: i64) -> Value {
    call("Expr.head", json!({ "n": integer_literal(n) }))
}

fn on(name: &str, calls: Vec<Value>) -> Value {
    col_then(name, calls)
}

fn refusal_source(walk: &Walk) -> RefusalSource {
    walk.refusal().expect("a refusal").refusal().source()
}

/// How many values the offer of the last call of the `at`th item says it gives, which the walk
/// asks the tables and then corrects by the counts of what the call follows.
fn offered_result_length(walk: &Walk, at: usize) -> ResultLength {
    item(walk, at)
        .calls()
        .last()
        .expect("a call")
        .verdict()
        .expect("a verdict")
        .allowance()
        .expect("an allowance")
        .result_length()
}

#[test]
fn a_method_that_takes_some_of_the_values_gives_a_count_the_arguments_state() {
    let predicate = json!({ "predicates": many(vec![column_argument("f")]) });
    let cases: Vec<(&str, Vec<Value>, Count)> = vec![
        ("head", vec![head(2)], Count::AtMost(2)),
        (
            "limit",
            vec![call("Expr.limit", json!({ "n": integer_literal(4) }))],
            Count::AtMost(4),
        ),
        (
            "tail",
            vec![call("Expr.tail", json!({ "n": integer_literal(3) }))],
            Count::AtMost(3),
        ),
        (
            "top_k",
            vec![call("Expr.top_k", json!({ "k": integer_literal(2) }))],
            Count::AtMost(2),
        ),
        (
            "bottom_k",
            vec![call("Expr.bottom_k", json!({ "k": integer_literal(1) }))],
            Count::AtMost(1),
        ),
        (
            "slice with a length",
            vec![call(
                "Expr.slice",
                json!({ "offset": integer_literal(1), "length": integer_literal(2) }),
            )],
            Count::AtMost(2),
        ),
        (
            "slice with none",
            vec![call("Expr.slice", json!({ "offset": integer_literal(1) }))],
            Count::NotKnown,
        ),
        (
            "gather_every of the rows",
            vec![call("Expr.gather_every", json!({ "n": { "integer": 2 } }))],
            Count::NotKnown,
        ),
        (
            "gather_every of the first five",
            vec![
                head(5),
                call("Expr.gather_every", json!({ "n": { "integer": 2 } })),
            ],
            Count::AtMost(3),
        ),
        (
            "unique of the rows",
            vec![call("Expr.unique", json!({}))],
            Count::NotKnown,
        ),
        (
            "unique of the first five",
            vec![head(5), call("Expr.unique", json!({}))],
            Count::AtMost(5),
        ),
        ("mode", vec![call("Expr.mode", json!({}))], Count::NotKnown),
        (
            "arg_unique",
            vec![call("Expr.arg_unique", json!({}))],
            Count::NotKnown,
        ),
        (
            "unique_counts",
            vec![call("Expr.unique_counts", json!({}))],
            Count::NotKnown,
        ),
        (
            "filter",
            vec![call("Expr.filter", predicate.clone())],
            Count::NotKnown,
        ),
        (
            "diff that drops",
            vec![call(
                "Expr.diff",
                json!({ "null_behavior": { "choice": "drop" } }),
            )],
            Count::NotKnown,
        ),
        (
            "head of the first five",
            vec![head(5), head(2)],
            Count::AtMost(2),
        ),
        (
            "head of the first two",
            vec![head(2), head(5)],
            Count::AtMost(2),
        ),
        (
            "a method that gives a value for each of them",
            vec![head(2), call("Expr.abs", json!({}))],
            Count::AtMost(2),
        ),
    ];
    for (name, calls, count) in cases {
        let walk = select_of(vec![on("a", calls)]);
        let expression = item(&walk, 0);
        // The indices of the values and the number of the distinct ones are integers of 32 bits.
        let dtype = if matches!(name, "arg_unique" | "unique_counts") {
            Representative::UInt32
        } else {
            Representative::Int64
        };
        assert_eq!(
            last_after(expression),
            after(dtype, ResultLength::Counted),
            "{name}"
        );
        assert_eq!(expression.count(), Some(count), "{name}");
        assert_eq!(expression.ending(), Some(&Ending::Allowed), "{name}");
        assert_eq!(walk.refusal(), None, "{name}");
    }
}

#[test]
fn a_difference_gives_as_many_values_as_the_rows_unless_it_drops_the_first() {
    let walk = select_of(vec![on("a", vec![call("Expr.diff", json!({}))])]);
    assert_eq!(
        last_after(item(&walk, 0)),
        after(Representative::Int64, ResultLength::FrameLength)
    );
    assert_eq!(item(&walk, 0).count(), None);
}

#[test]
fn an_expression_that_goes_on_to_an_aggregate_is_a_scalar_whatever_count_its_first_method_gives() {
    for (name, calls) in [
        ("head", vec![head(2), call("Expr.sum", json!({}))]),
        (
            "filter",
            vec![
                call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![column_argument("f")]) }),
                ),
                call("Expr.max", json!({})),
            ],
        ),
        (
            "unique",
            vec![call("Expr.unique", json!({})), call("Expr.len", json!({}))],
        ),
    ] {
        let walk = select_of(vec![on("a", calls)]);
        assert_eq!(
            last_after(item(&walk, 0)),
            after(
                if name == "unique" {
                    Representative::UInt32
                } else {
                    Representative::Int64
                },
                ResultLength::Scalar
            ),
            "{name}"
        );
        assert_eq!(item(&walk, 0).count(), None, "{name}");
    }
}

#[test]
fn what_a_method_takes_of_a_scalar_is_a_scalar_only_where_it_keeps_the_value() {
    // Python Polars 2.2.0, of the sum of `a`, a scalar: the first `n` of it, or from an offset, or
    // every nth from an offset, or the top `k`, leave the value where the count and the offset
    // leave one, and none where they leave none, which a select refuses beside a column. What is
    // different or most common in a scalar is that value. If a difference drops the first value of
    // a scalar, no value stays.
    let sum = || call("Expr.sum", json!({}));
    let literal = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    let gather_every = |n: i64, offset: i64| {
        call(
            "Expr.gather_every",
            json!({ "n": { "integer": n }, "offset": { "integer": offset } }),
        )
    };
    let cases: Vec<(&str, Value, Representative, ResultLength, Option<Count>)> = vec![
        (
            "head(2)",
            on("a", vec![sum(), head(2)]),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "head()",
            on("a", vec![sum(), call("Expr.head", json!({}))]),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "head(0)",
            on("a", vec![sum(), head(0)]),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "tail(0)",
            on(
                "a",
                vec![sum(), call("Expr.tail", json!({ "n": integer_literal(0) }))],
            ),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "tail(5)",
            on(
                "a",
                vec![sum(), call("Expr.tail", json!({ "n": integer_literal(5) }))],
            ),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "slice(1)",
            on(
                "a",
                vec![
                    sum(),
                    call("Expr.slice", json!({ "offset": integer_literal(1) })),
                ],
            ),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "slice(0)",
            on(
                "a",
                vec![
                    sum(),
                    call("Expr.slice", json!({ "offset": integer_literal(0) })),
                ],
            ),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "top_k(0)",
            on(
                "a",
                vec![
                    sum(),
                    call("Expr.top_k", json!({ "k": integer_literal(0) })),
                ],
            ),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "top_k(1)",
            on(
                "a",
                vec![
                    sum(),
                    call("Expr.top_k", json!({ "k": integer_literal(1) })),
                ],
            ),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "gather_every(1, 1)",
            on("a", vec![sum(), gather_every(1, 1)]),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "gather_every(2)",
            on("a", vec![sum(), gather_every(2, 0)]),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "unique",
            on("a", vec![sum(), call("Expr.unique", json!({}))]),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "mode",
            on("a", vec![sum(), call("Expr.mode", json!({}))]),
            Representative::Int64,
            ResultLength::Scalar,
            None,
        ),
        (
            "arg_unique",
            on("a", vec![sum(), call("Expr.arg_unique", json!({}))]),
            Representative::UInt32,
            ResultLength::Scalar,
            None,
        ),
        (
            "diff that drops",
            on(
                "a",
                vec![
                    sum(),
                    call(
                        "Expr.diff",
                        json!({ "null_behavior": { "choice": "drop" } }),
                    ),
                ],
            ),
            Representative::Int64,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "the head(0) of a literal",
            expression_from(literal(), vec![head(0)]),
            Representative::Int32,
            ResultLength::Counted,
            Some(Count::Exactly(0)),
        ),
        (
            "the tail(3) of a literal",
            expression_from(
                literal(),
                vec![call("Expr.tail", json!({ "n": integer_literal(3) }))],
            ),
            Representative::Int32,
            ResultLength::Scalar,
            None,
        ),
        // The runs of a scalar are one run, a count of exactly one and not a scalar, as Polars
        // takes the run for a column of one row.
        (
            "the runs of a scalar",
            on("a", vec![sum(), call("Expr.rle", json!({}))]),
            Representative::Struct,
            ResultLength::Counted,
            Some(Count::Exactly(1)),
        ),
        (
            "the runs of a literal",
            expression_from(literal(), vec![call("Expr.rle", json!({}))]),
            Representative::Struct,
            ResultLength::Counted,
            Some(Count::Exactly(1)),
        ),
    ];
    for (name, expression, dtype, result_length, count) in cases {
        let walk = select_of(vec![expression]);
        assert_eq!(
            last_after(item(&walk, 0)),
            after(dtype, result_length),
            "{name}"
        );
        assert_eq!(item(&walk, 0).count(), count, "{name}");
    }
}

#[test]
fn a_select_is_refused_a_scalar_that_is_none_beside_the_rows() {
    // The sum of `a`, the first none of it, beside a column: Polars refuses the lengths, and takes
    // the first one of it, which is a scalar.
    for (name, taken, refused) in [("head(0)", head(0), true), ("head(2)", head(2), false)] {
        let walk = select_of(vec![
            on("a", vec![call("Expr.sum", json!({})), taken]),
            column_argument("k"),
        ]);
        assert_eq!(walk.refusal().is_some(), refused, "{name}");
    }
}

#[test]
fn a_window_takes_no_scalar_that_a_method_took_of_a_scalar_but_the_aggregate_of_it() {
    // Polars 2.2.0 refuses these windows with "expressions must have matching group lengths": the
    // value is one of each group, and no value is given to the rows, where `sum().over` and
    // `sum().first().over` are accepted, for an aggregate is a scalar that Polars broadcasts to
    // every row of its group.
    let window = |calls: Vec<Value>| {
        let mut all = vec![call("Expr.sum", json!({}))];
        all.extend(calls);
        all.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("k")]) }),
        ));
        select_of(vec![on("a", all)])
    };
    let search = call(
        "Expr.search_sorted",
        json!({ "element": { "expression": { "root": call("polars.lit", json!({
            "value": { "integer": 2 }, "dtype": { "dtype": "Int64" } })), "methods": [] } } }),
    );
    for (name, calls) in [
        ("head(2)", vec![head(2)]),
        ("unique", vec![call("Expr.unique", json!({}))]),
        (
            "tail(5)",
            vec![call("Expr.tail", json!({ "n": integer_literal(5) }))],
        ),
        ("mode", vec![call("Expr.mode", json!({}))]),
        (
            "top_k(1)",
            vec![call("Expr.top_k", json!({ "k": integer_literal(1) }))],
        ),
        (
            "slice(0)",
            vec![call("Expr.slice", json!({ "offset": integer_literal(0) }))],
        ),
        ("arg_unique", vec![call("Expr.arg_unique", json!({}))]),
        ("unique_counts", vec![call("Expr.unique_counts", json!({}))]),
        (
            "a method of what it took",
            vec![head(2), call("Expr.abs", json!({}))],
        ),
        ("search_sorted(2)", vec![search]),
    ] {
        assert_eq!(
            refusal_source(&window(calls)),
            RefusalSource::Rule(Rule::WindowInputIsNotCounted),
            "{name}"
        );
    }
    assert_eq!(window(Vec::new()).refusal(), None);
    assert_eq!(
        window(vec![head(2), call("Expr.sum", json!({}))]).refusal(),
        None,
        "an aggregate of what it took is one value per group"
    );
    // A window that joins the values of a group takes it.
    let joined = select_of(vec![on(
        "a",
        vec![
            call("Expr.sum", json!({})),
            head(2),
            call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![column_argument("k")]),
                    "mapping_strategy": { "choice": "join" },
                }),
            ),
        ],
    )]);
    assert_eq!(joined.refusal(), None);
}

#[test]
fn the_values_where_a_condition_holds_are_a_count_even_of_a_scalar() {
    // `a.sum().filter(f)` is the sum, once for each row where `f` is true, and `lit(1).filter(f)`
    // too: Polars broadcasts the scalar to the condition, so its count is the condition's.
    let walk = select_of(vec![on(
        "a",
        vec![
            call("Expr.sum", json!({})),
            call(
                "Expr.filter",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
        ],
    )]);
    assert_eq!(
        last_after(item(&walk, 0)),
        after(Representative::Int64, ResultLength::Counted)
    );
    assert_eq!(item(&walk, 0).count(), Some(Count::NotKnown));
}

#[test]
fn a_count_may_be_in_a_select_beside_no_expression_that_is_the_rows() {
    let alone = select_of(vec![on("a", vec![head(2)])]);
    assert_eq!(alone.refusal(), None);
    let with_one = select_of(vec![
        on("a", vec![head(2)]),
        on("a", vec![call("Expr.sum", json!({}))]),
    ]);
    assert_eq!(
        with_one.refusal(),
        None,
        "a scalar is broadcast to each of them"
    );
    let as_many = select_of(vec![on("a", vec![head(2)]), on("k", vec![head(3)])]);
    assert_eq!(
        as_many.refusal(),
        None,
        "two counts that may be the same are not told apart"
    );
}

#[test]
fn a_select_is_refused_items_that_are_not_as_many_as_one_another() {
    let walk = select_of(vec![on("a", vec![head(2)]), column_argument("k")]);
    let refusal = walk.refusal().expect("a refusal");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    assert!(refusal.at_end());
    assert_eq!(
        refusal.location().path().len(),
        2,
        "{:?}",
        refusal.location()
    );
}

#[test]
fn a_step_that_adds_columns_takes_no_count_but_a_scalar() {
    let counted = adding(on("a", vec![head(2)]));
    assert_eq!(
        refusal_source(&counted),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    assert_eq!(
        adding(on("a", vec![call("Expr.sum", json!({}))])).refusal(),
        None
    );
    assert_eq!(
        adding(on("a", vec![call("Expr.abs", json!({}))])).refusal(),
        None
    );
}

#[test]
fn a_count_may_not_end_where_polars_takes_a_scalar_or_the_rows() {
    let counted = || on("f", vec![head(2)]);
    let cases = [
        (
            "a filter's predicate",
            walk_of(
                "LazyFrame.filter",
                json!({ "predicates": many(vec![counted()]) }),
            ),
        ),
        (
            "a sort key",
            walk_of(
                "LazyFrame.sort",
                json!({ "by": many(vec![on("a", vec![head(2)])]) }),
            ),
        ),
    ];
    for (context, walk) in cases {
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| panic!("{context} takes a count"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Polars(Stage::Execution),
            "{context}"
        );
        assert!(refusal.at_end(), "{context}");
        let said = refusal.refusal().reason();
        assert!(
            said.contains("An expression whose length the data or the arguments decide")
                && said.contains("zip node received non-equal length inputs"),
            "{context}: {said}"
        );
    }
}

#[test]
fn a_count_beside_an_aggregate_is_in_a_filter_and_a_sort() {
    let filter = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![on(
            "a",
            vec![head(2), call("Expr.sum", json!({})), call("Expr.gt", json!({ "other": integer_literal(1) }))],
        )]) }),
    );
    assert_eq!(filter.refusal(), None);
}

#[test]
fn a_join_key_that_takes_some_of_the_values_is_not_elementwise() {
    let join = |key: Value| {
        walk_of(
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![key]),
                "right_on": many(vec![column_argument("rk")]),
            }),
        )
    };
    // The first of the values is not elementwise, and nor are the values of a literal.
    let counted = join(on("a", vec![head(2)]));
    assert_eq!(
        refusal_source(&counted),
        RefusalSource::Polars(Stage::SchemaResolution)
    );
    let literal = join(expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![head(2), call("Expr.abs", json!({}))],
    ));
    assert_eq!(
        refusal_source(&literal),
        RefusalSource::Rule(Rule::KeyIsElementwise)
    );
    // The key that is wholly an aggregate is a scalar, whatever it takes the aggregate of.
    assert_eq!(
        join(on("a", vec![head(2), call("Expr.sum", json!({}))])).refusal(),
        None
    );
}

#[test]
fn a_window_takes_no_count_unless_it_joins_the_values_of_a_group_or_explodes_them() {
    let window =
        |arguments: Value| select_of(vec![on("a", vec![head(2), call("Expr.over", arguments)])]);
    let by_group = json!({ "partition_by": many(vec![column_argument("k")]) });
    assert_eq!(
        refusal_source(&window(by_group)),
        RefusalSource::Rule(Rule::WindowInputIsNotCounted)
    );
    let joined = window(json!({
        "partition_by": many(vec![column_argument("k")]),
        "mapping_strategy": { "choice": "join" },
    }));
    assert_eq!(joined.refusal(), None);
    assert_eq!(
        last_after(item(&joined, 0)),
        after(
            Representative::List(Inner::Int64),
            ResultLength::FrameLength
        )
    );
    let exploded = window(json!({
        "partition_by": many(vec![column_argument("k")]),
        "mapping_strategy": { "choice": "explode" },
    }));
    assert_eq!(exploded.refusal(), None);
    assert_eq!(item(&exploded, 0).count(), Some(Count::NotKnown));
}

#[test]
fn a_method_broadcasts_values_as_many_as_one_another_or_one() {
    let sum_with = |other: Value| {
        select_of(vec![on(
            "a",
            vec![call("Expr.add", json!({ "other": other }))],
        )])
    };
    // The rows are no count, and two counts that cannot be the same are not.
    assert_eq!(
        refusal_source(&sum_with(on("a", vec![head(2)]))),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    let counted_with_the_rows = select_of(vec![on(
        "a",
        vec![
            head(2),
            call("Expr.add", json!({ "other": column_argument("k") })),
        ],
    )]);
    assert_eq!(
        refusal_source(&counted_with_the_rows),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    // A scalar broadcasts to the other operand, and the result has the count of that operand.
    let scalar = sum_with(on("a", vec![call("Expr.sum", json!({}))]));
    assert_eq!(scalar.refusal(), None);
    let one_by_counted = select_of(vec![on(
        "a",
        vec![
            call("Expr.sum", json!({})),
            call("Expr.add", json!({ "other": on("a", vec![head(2)]) })),
        ],
    )]);
    assert_eq!(one_by_counted.refusal(), None);
    assert_eq!(
        last_after(item(&one_by_counted, 0)),
        after(Representative::Int64, ResultLength::Counted)
    );
    assert_eq!(item(&one_by_counted, 0).count(), Some(Count::AtMost(2)));
    // Counts that may be the same give the one both fix.
    let both = select_of(vec![on(
        "a",
        vec![
            head(3),
            call("Expr.add", json!({ "other": on("a", vec![head(2)]) })),
        ],
    )]);
    assert_eq!(both.refusal(), None);
    assert_eq!(item(&both, 0).count(), Some(Count::AtMost(2)));
}

#[test]
fn the_values_of_a_condition_are_as_many_as_one_another() {
    let condition = |predicate: Value, then: Value, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": then })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    let counted_predicate = on("f", vec![head(2)]);
    let boolean = |on: bool| {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": on } })),
            Vec::new(),
        )
    };
    // Each of the values is a scalar of a dtype, so the condition gives as many values as the
    // predicate.
    let walk = select_of(vec![condition(
        counted_predicate.clone(),
        boolean(true),
        boolean(false),
    )]);
    assert_eq!(walk.refusal(), None);
    assert_eq!(item(&walk, 0).count(), Some(Count::AtMost(2)));
    // The values are the rows, which the predicate's count is not.
    let walk = select_of(vec![condition(
        counted_predicate,
        column_argument("a"),
        column_argument("k"),
    )]);
    assert_eq!(
        refusal_source(&walk),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    // The case is the condition, so the refusal names the parameter whose values do not broadcast.
    let refusal = walk.refusal().expect("refused").refusal();
    assert_eq!(
        dageist_catalog::allowed::reason_parts(refusal).detail(),
        Some("`statement`")
    );
}

#[test]
fn what_a_method_takes_of_a_scalar_ends_where_a_scalar_does() {
    // The first of a scalar is that value, and the indices of the values that differ in a scalar
    // are the index of that one: a sort key takes a scalar, which a count it is not.
    let literal = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    for method in [call("Expr.arg_unique", json!({})), head(2)] {
        let walk = walk_of(
            "LazyFrame.sort",
            json!({ "by": many(vec![expression_from(literal(), vec![method])]) }),
        );
        assert_eq!(walk.refusal(), None);
    }
}

#[test]
fn a_replacement_is_given_what_it_replaces_by_as_many_as_it_replaces_or_one() {
    let replacing = |new: Value| {
        select_of(vec![on(
            "a",
            vec![call(
                "Expr.replace",
                json!({ "old": column_argument("a"), "new": new }),
            )],
        )])
    };
    assert_eq!(
        refusal_source(&replacing(on("a", vec![head(2)]))),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    assert_eq!(replacing(integer_literal(1)).refusal(), None);
}

#[test]
fn a_replacement_of_a_scalar_is_not_given_a_count_of_more_than_one_to_broadcast_with_it() {
    // Polars broadcasts a scalar `old`, and a scalar that a strict replacement follows, to the
    // values of `new` and of `default`, and does not broadcast those values to the scalar: a count
    // of two values beside one is refused, a count of at most one is not known to be.
    let literal = |value: i64| {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": value } })),
            Vec::new(),
        )
    };
    let replacing = |old: Value, new: Value| {
        select_of(vec![on(
            "a",
            vec![call("Expr.replace", json!({ "old": old, "new": new }))],
        )])
    };
    for (count, refused) in [(2, true), (1, false)] {
        let walk = replacing(literal(1), on("a", vec![head(count)]));
        if refused {
            assert!(walk.refusal().is_some(), "new of {count} is refused");
            assert_eq!(
                refusal_source(&walk),
                RefusalSource::Rule(Rule::ValuesMeetInCount),
                "new of {count}"
            );
        } else {
            assert_eq!(walk.refusal(), None, "new of {count}");
        }
    }
    let strictly = |default: Value| {
        select_of(vec![on(
            "a",
            vec![
                call("Expr.first", json!({})),
                call(
                    "Expr.replace_strict",
                    json!({ "old": on("a", vec![call("Expr.first", json!({}))]), "new": on("a", vec![call("Expr.first", json!({}))]), "default": default }),
                ),
            ],
        )])
    };
    assert!(
        strictly(on("a", vec![head(2)])).refusal().is_some(),
        "default of 2"
    );
    assert_eq!(
        refusal_source(&strictly(on("a", vec![head(2)]))),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
    assert_eq!(strictly(literal(3)).refusal(), None);
}

#[test]
fn a_search_gives_an_index_for_each_value_it_looks_for() {
    // The sorted values of `a` are searched for a scalar, for the rows, and for a count.
    let literal_with_dtype = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": 2 }, "dtype": { "dtype": "Int64" } }),
        ),
        Vec::new(),
    );
    let search = |element: Value| {
        select_of(vec![on(
            "a",
            vec![
                call("Expr.sort", json!({})),
                call("Expr.search_sorted", json!({ "element": element })),
            ],
        )])
    };
    for (name, element, result_length, count) in [
        ("a scalar", literal_with_dtype, ResultLength::Scalar, None),
        (
            "the rows",
            column_argument("k"),
            ResultLength::FrameLength,
            None,
        ),
        (
            "a count",
            on("k", vec![head(2)]),
            ResultLength::Counted,
            Some(Count::AtMost(2)),
        ),
    ] {
        let walk = search(element);
        assert_eq!(walk.refusal(), None, "{name}");
        assert_eq!(
            last_after(item(&walk, 0)),
            after(Representative::UInt32, result_length),
            "{name}"
        );
        assert_eq!(item(&walk, 0).count(), count, "{name}");
    }
}

#[test]
fn is_in_gives_a_value_for_each_value_it_follows_given_a_list_of_each_or_one_imploded() {
    let is_in = |receiver: Vec<Value>, other: Value| {
        select_of(vec![on(
            "a",
            [
                receiver,
                vec![call("Expr.is_in", json!({ "other": other }))],
            ]
            .concat(),
        )])
    };
    let sum = || vec![call("Expr.sum", json!({}))];
    // A collection imploded is one list that holds every value to look in, which each value is
    // broadcast to: a scalar is asked of it, and each of the rows is.
    let imploded = on("k", vec![call("Expr.implode", json!({}))]);
    for (name, receiver, result_length) in [
        ("a scalar", sum(), ResultLength::Scalar),
        ("the rows", Vec::new(), ResultLength::FrameLength),
    ] {
        assert_eq!(
            last_after(item(&is_in(receiver, imploded.clone()), 0)),
            after(Representative::Boolean, result_length),
            "{name} given a collection imploded"
        );
    }
    // A list of each group's values is broadcast row by row, so one value is asked of each.
    let lists = on(
        "a",
        vec![call(
            "Expr.over",
            json!({
                "partition_by": many(vec![column_argument("k")]),
                "mapping_strategy": { "choice": "join" },
            }),
        )],
    );
    assert_eq!(
        last_after(item(&is_in(sum(), lists), 0)),
        after(Representative::Boolean, ResultLength::FrameLength)
    );
}

#[test]
fn is_in_broadcasts_an_array_column_row_by_row_as_it_does_a_list() {
    // Python Polars 2.2.0: the sum of `a` asked of a column of arrays of two is one answer for each
    // row, three of them, and so many as the rows are, where a count is not.
    let is_in = |receiver: Vec<Value>| {
        on(
            "a",
            [
                receiver,
                vec![call(
                    "Expr.is_in",
                    json!({ "other": column_argument("arr") }),
                )],
            ]
            .concat(),
        )
    };
    let sum = || vec![call("Expr.sum", json!({}))];
    let one_asked = select_of(vec![is_in(sum())]);
    assert_eq!(
        last_after(item(&one_asked, 0)),
        after(Representative::Boolean, ResultLength::FrameLength)
    );
    assert_eq!(
        select_of(vec![is_in(sum()), column_argument("k")]).refusal(),
        None
    );
    let beside_a_count = select_of(vec![is_in(sum()), on("k", vec![head(2)])]);
    assert_eq!(
        refusal_source(&beside_a_count),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
}

#[test]
fn a_window_takes_no_value_that_a_method_took_of_a_scalar_by_whatever_broadcasts_it_in() {
    // Python Polars 2.2.0 refuses each of these windows with "expressions must have matching group
    // lengths": the scalar that `head(1)` took of the sum of `k` is an operand of a method, a
    // condition or a fill, and what they give is no more the value of each row of its group than it
    // was.
    let taken = || on("k", vec![call("Expr.sum", json!({})), head(1)]);
    let over = call(
        "Expr.over",
        json!({ "partition_by": many(vec![column_argument("k")]) }),
    );
    let after_the_sum = |method: Value| {
        select_of(vec![on(
            "a",
            vec![call("Expr.sum", json!({})), method, over.clone()],
        )])
    };
    let condition = |predicate: Value, then: Value, otherwise: Value| {
        select_of(vec![expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": then })),
                call("Then.otherwise", json!({ "statement": otherwise })),
                over.clone(),
            ],
        )])
    };
    let a_sum = || on("a", vec![call("Expr.sum", json!({}))]);
    let walks = vec![
        (
            "sum + take",
            after_the_sum(call("Expr.add", json!({ "other": taken() }))),
        ),
        (
            "sum * take",
            after_the_sum(call("Expr.mul", json!({ "other": taken() }))),
        ),
        (
            "sum ** take",
            after_the_sum(call("Expr.pow", json!({ "exponent": taken() }))),
        ),
        (
            "fill_null take",
            after_the_sum(call("Expr.fill_null", json!({ "value": taken() }))),
        ),
        (
            "clip take",
            after_the_sum(call(
                "Expr.clip",
                json!({ "lower_bound": taken(), "upper_bound": taken() }),
            )),
        ),
        (
            "a literal + take",
            select_of(vec![expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.add", json!({ "other": taken() })), over.clone()],
            )]),
        ),
        (
            "a value of a condition",
            condition(
                on(
                    "a",
                    vec![
                        call("Expr.sum", json!({})),
                        call("Expr.gt", json!({ "other": integer_literal(0) })),
                    ],
                ),
                taken(),
                a_sum(),
            ),
        ),
        (
            "a predicate of a condition",
            condition(
                on(
                    "k",
                    vec![
                        call("Expr.sum", json!({})),
                        head(1),
                        call("Expr.gt", json!({ "other": integer_literal(0) })),
                    ],
                ),
                a_sum(),
                a_sum(),
            ),
        ),
    ];
    for (name, walk) in walks {
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| panic!("{name} is refused by the window"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::WindowInputIsNotCounted),
            "{name}: {}",
            refusal.refusal().reason()
        );
    }
    // What has only aggregates as operands is the value of each row of its group.
    for (name, other) in [
        ("sum + sum", a_sum()),
        (
            "sum + the sum of what head took",
            on("k", vec![head(2), call("Expr.sum", json!({}))]),
        ),
        (
            "sum + the first of what head took",
            on("k", vec![head(2), call("Expr.first", json!({}))]),
        ),
    ] {
        let walk = after_the_sum(call("Expr.add", json!({ "other": other })));
        assert_eq!(walk.refusal(), None, "{name}");
    }
}

#[test]
fn a_method_that_is_not_told_how_many_takes_what_python_takes_of_the_rows() {
    // Python's `head`, `tail` and `limit` take 10 values, and `top_k` and `bottom_k` take 5.
    for (entry, count) in [
        ("Expr.head", 10),
        ("Expr.tail", 10),
        ("Expr.limit", 10),
        ("Expr.top_k", 5),
        ("Expr.bottom_k", 5),
    ] {
        let walk = select_of(vec![on("a", vec![call(entry, json!({}))])]);
        assert_eq!(
            item(&walk, 0).count(),
            Some(Count::AtMost(count)),
            "{entry}"
        );
    }
}

#[test]
fn the_least_and_the_greatest_value_a_dtype_holds_are_a_scalar_of_the_dtype() {
    // Python Polars 2.2.0 resolves `lower_bound` and `upper_bound` to a literal of the dtype at
    // schema resolution, which is a scalar whatever the rows are:
    // `pl.select(pl.col("a").upper_bound())` of three rows gives one row.
    for bound in ["lower_bound", "upper_bound"] {
        let walk = select_of(vec![on(
            "a",
            vec![call(&format!("Expr.{bound}"), json!({}))],
        )]);
        assert!(walk.refusal().is_none(), "{bound}");
        assert_eq!(
            last_after(item(&walk, 0)),
            after(Representative::Int64, ResultLength::Scalar),
            "{bound}"
        );
    }
}

/// A numeric literal without an explicit dtype, as the root of an expression.
fn literal_without_dtype(value: Value) -> Value {
    call("polars.lit", json!({ "value": value }))
}

/// A numeric literal without an explicit dtype, as an expression that is an argument.
fn literal_without_dtype_argument(value: Value) -> Value {
    expression_from(literal_without_dtype(value), Vec::new())
}

/// The walk of a select of one expression, whose root is `root` and whose methods are `methods`.
fn walk_of_expression(root: Value, methods: Vec<Value>) -> Walk {
    select_of(vec![expression_from(root, methods)])
}

/// A condition that gives `then` where `f` holds and `otherwise` where it does not.
fn condition(then: Value, otherwise: Value) -> (Value, Vec<Value>) {
    (
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": then })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

fn bound(which: &str) -> Value {
    call(&format!("Expr.{which}"), json!({}))
}

fn refused_by_the_bound_rule(walk: &Walk) -> bool {
    walk.refusal().is_some_and(|refusal| {
        refusal.refusal().source() == RefusalSource::Rule(Rule::BoundNeedsADtype)
    })
}

/// Polars 2.2.0 keeps a numeric literal without an explicit dtype as `dyn int` or `dyn float` at
/// schema resolution of a call that asks for the dtype, and cannot name the least or the greatest
/// value of it: "cannot determine lower bound for dtype `dyn int`", at the schema, in the in-memory
/// and the streaming engine and on a table of no rows. It does the same through the calls that keep
/// the literal dynamic and through a condition whose values are such literals, which the walk's
/// tracker of a literal without an explicit dtype follows: `abs` keeps it open.
#[test]
fn the_bound_of_a_numeric_literal_without_an_explicit_dtype_is_refused_by_its_own_rule() {
    let values = [json!({ "integer": 1 }), json!({ "float": 1.5 })];
    for bound_id in ["lower_bound", "upper_bound"] {
        for value in &values {
            let alone =
                walk_of_expression(literal_without_dtype(value.clone()), vec![bound(bound_id)]);
            assert!(refused_by_the_bound_rule(&alone), "{bound_id} of {value}");
            let kept_dynamic = walk_of_expression(
                literal_without_dtype(value.clone()),
                vec![call("Expr.abs", json!({})), bound(bound_id)],
            );
            assert!(
                refused_by_the_bound_rule(&kept_dynamic),
                "{bound_id} of {value} through abs"
            );
            // A sum of two such literals is open too, which the walk does not follow: it says it
            // cannot tell the dtype before the bound, and does not offer it, where
            // Polars refuses it.
            let summed = walk_of_expression(
                literal_without_dtype(value.clone()),
                vec![
                    call(
                        "Expr.add",
                        json!({ "other": literal_without_dtype_argument(value.clone()) }),
                    ),
                    bound(bound_id),
                ],
            );
            assert!(
                summed.refusal().is_none(),
                "{bound_id} of {value} through a sum"
            );
            assert!(
                summed
                    .not_known()
                    .is_some_and(|reason| reason.contains("is not known")),
                "{bound_id} of {value} through a sum"
            );
            let (root, mut methods) = condition(
                literal_without_dtype_argument(value.clone()),
                literal_without_dtype_argument(value.clone()),
            );
            methods.push(bound(bound_id));
            let of_a_condition = walk_of_expression(root, methods);
            assert!(
                refused_by_the_bound_rule(&of_a_condition),
                "{bound_id} of a condition of {value}"
            );
        }
    }
}

/// What gives the numeric literal a dtype settles it, so that the bound has one to say: a
/// cumulative sum, which Polars makes on the dtype the literal falls back to, a cast, a literal
/// with an explicit dtype, a fill with a value, which is the supertype of the two, and a condition
/// that has a column among its values, which Polars gives the dtype of the column. Python Polars
/// 2.2.0 gives `pl.lit(1).cum_sum().lower_bound()` the dtype `Int32`,
/// `pl.lit(1).cast(pl.Int64).lower_bound()` `Int64`, `pl.lit(1).cum_sum().abs().lower_bound()`
/// `Int32`, `pl.lit(1).fill_null(0).lower_bound()` `Int32` and `pl.lit(1,
/// dtype=pl.Int64).lower_bound()` `Int64`; and a condition of `1` and a column of `Int64` gives
/// `Int64`.
#[test]
fn the_bound_of_a_numeric_literal_that_has_a_dtype_is_no_refusal_of_the_rule() {
    let literal_with_dtype = call(
        "polars.lit",
        json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
    );
    let cases: Vec<(&str, Value, Vec<Value>)> = vec![
        ("typed", literal_with_dtype.clone(), Vec::new()),
        (
            "cast",
            literal_without_dtype(json!({ "integer": 1 })),
            vec![call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } }))],
        ),
        (
            "running sum",
            literal_without_dtype(json!({ "integer": 1 })),
            vec![call("Expr.cum_sum", json!({}))],
        ),
        (
            "running sum, then abs",
            literal_without_dtype(json!({ "integer": 1 })),
            vec![call("Expr.cum_sum", json!({})), call("Expr.abs", json!({}))],
        ),
        (
            "fill with a value",
            literal_without_dtype(json!({ "integer": 1 })),
            vec![call(
                "Expr.fill_null",
                json!({ "value": literal_without_dtype_argument(json!({ "integer": 0 })) }),
            )],
        ),
    ];
    for bound_id in ["lower_bound", "upper_bound"] {
        for (name, root, methods) in &cases {
            let mut methods = methods.clone();
            methods.push(bound(bound_id));
            let walk = walk_of_expression(root.clone(), methods);
            assert!(!refused_by_the_bound_rule(&walk), "{bound_id} of {name}");
        }
        let (root, mut methods) = condition(
            literal_without_dtype_argument(json!({ "integer": 1 })),
            column_argument("a"),
        );
        methods.push(bound(bound_id));
        let walk = walk_of_expression(root, methods);
        assert!(
            !refused_by_the_bound_rule(&walk),
            "{bound_id} of a condition that has a column among its values"
        );
        let of_a_column = select_of(vec![on("a", vec![bound(bound_id)])]);
        assert!(
            !refused_by_the_bound_rule(&of_a_column),
            "{bound_id} of a column"
        );
    }
}

/// A condition that has not come to its `otherwise` is no value to ask the bound of, whatever its
/// values are: the document is refused for its structure, and not for the numeric value it holds.
#[test]
fn a_bound_asked_of_a_condition_that_is_not_ended_is_refused_for_its_structure() {
    for bound_id in ["lower_bound", "upper_bound"] {
        let walk = walk_of_expression(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": literal_without_dtype_argument(json!({ "integer": 1 })) }),
                ),
                bound(bound_id),
            ],
        );
        assert_eq!(
            refusal_source(&walk),
            RefusalSource::Structure,
            "{bound_id}"
        );
    }
}

/// The two methods that are the native explode of the expression.
const COLUMN_EXPLODES: [&str; 2] = ["Expr.explode", "Expr.list.explode"];

/// `explode`, `list.explode` and `arr.explode` give a value for each element of what they follow,
/// which is a count the data decide whether the receiver is the column, a scalar of it or the
/// first rows of it, and whatever Boolean options they are given: a list of two and an empty list
/// give two values and none or, with `empty_as_null`, one null, and a null list gives one null or,
/// without `keep_nulls`, none, so no count the walk could say is more than a count not known.
#[test]
fn the_elements_of_lists_and_arrays_are_a_count_not_known_whatever_they_follow_and_are_given() {
    let explode = |id: &str, arguments: Value| call(id, arguments);
    let booleans = json!({
        "empty_as_null": { "boolean": true },
        "keep_nulls": { "boolean": false },
    });
    let first = || call("Expr.first", json!({}));
    for (id, column) in [
        ("Expr.explode", "l"),
        ("Expr.list.explode", "l"),
        ("Expr.arr.explode", "arr"),
    ] {
        for (what, methods) in [
            ("the column", vec![explode(id, json!({}))]),
            ("with the Booleans", vec![explode(id, booleans.clone())]),
            ("a scalar of it", vec![first(), explode(id, json!({}))]),
            ("its first rows", vec![head(2), explode(id, json!({}))]),
            (
                "its first row, with the Booleans",
                vec![head(1), explode(id, booleans.clone())],
            ),
        ] {
            let walk = select_of(vec![on(column, methods)]);
            assert_eq!(walk.refusal(), None, "{id} of {what}");
            assert_eq!(
                last_after(item(&walk, 0)),
                after(Representative::Int64, ResultLength::Counted),
                "{id} of {what}"
            );
            assert_eq!(
                item(&walk, 0).count(),
                Some(Count::NotKnown),
                "{id} of {what}: the count is the data's, and no bound is said"
            );
        }
    }
}

/// What an explode gives is a count, so it is refused where a scalar or the table's rows are
/// needed, as the values the first rows give are, and taken where an aggregate is made of it.
fn the_elements_of_lists_are_refused_where_the_rows_are_needed_and_taken_as_a_scalar_summed(
    id: &str,
) {
    let exploded = || on("l", vec![call(id, json!({}))]);
    assert_eq!(select_of(vec![exploded()]).refusal(), None);
    // Beside a column of the table, in a select and in a step that adds columns.
    for walk in [
        select_of(vec![exploded(), column_argument("k")]),
        adding(exploded()),
    ] {
        assert_eq!(
            refusal_source(&walk),
            RefusalSource::Rule(Rule::ValuesMeetInCount)
        );
    }
    // Beside a scalar, which broadcasts to each of its values.
    let with_one = select_of(vec![exploded(), on("a", vec![call("Expr.sum", json!({}))])]);
    assert_eq!(with_one.refusal(), None);
    // A window takes it only where it joins the values of a group or explodes them.
    let window = |arguments: Value| {
        select_of(vec![on(
            "l",
            vec![call(id, json!({})), call("Expr.over", arguments)],
        )])
    };
    assert_eq!(
        refusal_source(&window(
            json!({ "partition_by": many(vec![column_argument("k")]) })
        )),
        RefusalSource::Rule(Rule::WindowInputIsNotCounted)
    );
    let joined = window(json!({
        "partition_by": many(vec![column_argument("k")]),
        "mapping_strategy": { "choice": "join" },
    }));
    assert_eq!(joined.refusal(), None);
    assert_eq!(
        last_after(item(&joined, 0)),
        after(
            Representative::List(Inner::Int64),
            ResultLength::FrameLength
        )
    );
    // An aggregate of the elements is a scalar: it broadcasts to the rows, and a key may hold it.
    let summed = select_of(vec![
        on("l", vec![call(id, json!({})), call("Expr.sum", json!({}))]),
        column_argument("k"),
    ]);
    assert_eq!(summed.refusal(), None);
    assert_eq!(
        last_after(item(&summed, 0)),
        after(Representative::Int64, ResultLength::Scalar)
    );
}

/// A join's key that gives the elements of what it follows is not elementwise, as Polars refuses
/// with "all join key expressions must be elementwise", whatever the rows: by the tables where
/// they have a line for the root of the key, and by the rule `key-is-elementwise` where they
/// have none, a list of lists; an aggregate of the elements of a list or an array of an element
/// dtype the tables have is a scalar and is taken.
#[test]
fn a_join_key_that_gives_the_elements_of_what_it_follows_is_not_elementwise() {
    let join = |key: Value| {
        walk_of(
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![key]),
                "right_on": many(vec![column_argument("rk")]),
            }),
        )
    };
    for (id, column, unclassed_column) in [
        ("Expr.explode", "l", "ll"),
        ("Expr.list.explode", "l", "ll"),
        ("Expr.arr.explode", "arr", "arl"),
    ] {
        assert_eq!(
            refusal_source(&join(on(column, vec![call(id, json!({}))]))),
            RefusalSource::Polars(Stage::SchemaResolution),
            "{id} of a column"
        );
        // A column that is no list is given as it is, and a key that holds that stays refused as
        // Polars refuses it, by the rule, for the call is not an elementwise one.
        if id != "Expr.arr.explode" {
            assert_eq!(
                refusal_source(&join(on("a", vec![call(id, json!({}))]))),
                RefusalSource::Rule(Rule::KeyIsElementwise),
                "{id} of a column that is no list"
            );
        }
        // A key whose elements the tables have no class for, a list of lists and an array of
        // lists, has no line of theirs to be read, so the rule refuses it.
        let unclassed = join(on(unclassed_column, vec![call(id, json!({}))]));
        assert_eq!(
            refusal_source(&unclassed),
            RefusalSource::Rule(Rule::KeyIsElementwise),
            "{id} of a column the tables have no class of"
        );
        // What the key gives is not a dtype the walk knows, so it cannot tell whether the sum of
        // it holds, and refuses no part of it (#237): Polars refuses the sum of lists.
        assert_eq!(
            join(on(
                unclassed_column,
                vec![call(id, json!({})), call("Expr.sum", json!({}))]
            ))
            .refusal(),
            None,
            "{id} of a column the tables have no class of, summed: not told"
        );
        assert_eq!(
            join(on(
                column,
                vec![call(id, json!({})), call("Expr.sum", json!({}))]
            ))
            .refusal(),
            None,
            "{id} that goes on to an aggregate"
        );
    }
}

/// `list.explode` is the native explode of the expression, which Polars takes after a list, after
/// an array and after a column that is neither, and the tables measure all three, so the walk takes
/// each, as it takes `struct.json_encode` after a column that is no struct; `arr.explode` is a
/// function of the arrays, which Polars refuses of every other dtype at schema resolution. After a
/// list or an array `list.explode` gives the elements, a count not known; after a column that is no
/// list or array Polars gives the column as it is, whatever the Boolean options, so the walk gives
/// what it follows: as many values, or a scalar, in the shape it has.
fn list_explode_is_taken_after_what_polars_takes_it_after_and_arr_explode_after_arrays_only(
    id: &str,
) {
    let booleans = json!({
        "empty_as_null": { "boolean": true },
        "keep_nulls": { "boolean": false },
    });
    let explode = |arguments: &Value| call(id, arguments.clone());
    for column in ["arr", "l"] {
        for arguments in [json!({}), booleans.clone()] {
            let walk = select_of(vec![on(column, vec![explode(&arguments)])]);
            assert_eq!(walk.refusal(), None, "{id} of {column}");
            assert_eq!(
                last_after(item(&walk, 0)),
                after(Representative::Int64, ResultLength::Counted),
                "{id} of {column}"
            );
            assert_eq!(
                offered_result_length(&walk, 0),
                ResultLength::Counted,
                "the offer of {id} of {column}"
            );
            assert_eq!(
                item(&walk, 0).count(),
                Some(Count::NotKnown),
                "{id} of {column}: a count the data decide"
            );
        }
    }
    for (column, dtype) in [("a", Representative::Int64), ("b", Representative::String)] {
        for arguments in [json!({}), booleans.clone()] {
            let walk = select_of(vec![on(column, vec![explode(&arguments)])]);
            assert_eq!(walk.refusal(), None, "{id} of {column}");
            assert_eq!(
                last_after(item(&walk, 0)),
                after(dtype, ResultLength::FrameLength),
                "{id} of {column} is the column as it is"
            );
            assert_eq!(
                offered_result_length(&walk, 0),
                ResultLength::FrameLength,
                "the offer of {id} of {column}"
            );
            // As many values as the table has rows, so a column is allowed beside it.
            for walk in [
                select_of(vec![
                    on(column, vec![explode(&arguments)]),
                    column_argument("k"),
                ]),
                adding(on(column, vec![explode(&arguments)])),
            ] {
                assert_eq!(walk.refusal(), None, "{id} of {column} beside a column");
            }
        }
    }
    // A scalar of such a column, and a numeric literal, stay scalars, of the dtype they have: an
    // integer literal without an explicit dtype is a 32-bit one.
    let literal = call("polars.lit", json!({ "value": { "integer": 1 } }));
    for (what, dtype, walk) in [
        (
            "a scalar of a column",
            Representative::Int64,
            select_of(vec![on(
                "a",
                vec![call("Expr.first", json!({})), explode(&json!({}))],
            )]),
        ),
        (
            "a literal",
            Representative::Int32,
            select_of(vec![expression_from(literal, vec![explode(&json!({}))])]),
        ),
    ] {
        assert_eq!(walk.refusal(), None, "{id} of {what}");
        assert_eq!(
            last_after(item(&walk, 0)),
            after(dtype, ResultLength::Scalar),
            "{id} of {what}"
        );
    }
    // The list a column is gathered into by `implode` is a list: its elements are a count the data
    // decide, so a column beside them is refused.
    let walk = select_of(vec![
        on(
            "a",
            vec![call("Expr.implode", json!({})), explode(&json!({}))],
        ),
        column_argument("k"),
    ]);
    assert_eq!(
        refusal_source(&walk),
        RefusalSource::Rule(Rule::ValuesMeetInCount),
        "{id} of the list implode gives, beside a column"
    );
    for column in ["a", "l"] {
        let walk = select_of(vec![on(column, vec![call("Expr.arr.explode", json!({}))])]);
        assert_eq!(
            refusal_source(&walk),
            RefusalSource::Polars(Stage::SchemaResolution),
            "arr.explode of {column}"
        );
    }
    let walk = select_of(vec![on("arr", vec![call("Expr.arr.explode", json!({}))])]);
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        last_after(item(&walk, 0)),
        after(Representative::Int64, ResultLength::Counted)
    );
}

/// `list.explode` of a column that is no list or array is the column as it is, so what the column
/// has in the walk stays: a count that is a few of the rows, such as `head(2)`, keeps its count and
/// broadcasts with the values beside it as it does without the explode (Polars 2.2.0 takes the pair
/// `k.head(2).list.explode()` and `a.head(2)` in each engine, refuses `a.head(2)` beside `k` and
/// the explode of it beside `a` as it does without the explode, and takes a count beside one
/// value). No two items of a select write one name, which Polars refuses.
fn list_explode_of_a_count_that_is_no_list_is_that_count_beside_the_values_it_is_broadcast_with(
    id: &str,
) {
    let explode = || call(id, json!({}));
    let scalar = |name: &str| on(name, vec![call("Expr.first", json!({}))]);
    // The columns `a` and `k` of the table the file's tests use, and the pairs of `Null` and of
    // `Struct` columns of a table of their own, where `first` stands for a scalar.
    let tables: [(&str, Schema, Representative, [&str; 2]); 3] = [
        ("integers", source(), Representative::Int64, ["k", "a"]),
        ("nulls", pairs(), Representative::Null, ["n1", "n2"]),
        ("structs", pairs(), Representative::Struct, ["s1", "s2"]),
    ];
    for (what, table, dtype, [followed, beside]) in tables {
        let select = |items: Vec<Value>| {
            walk_over(&table, "LazyFrame.select", json!({ "exprs": many(items) }))
        };
        let two = |name: &str, with_explode: bool| {
            let mut calls = vec![head(2)];
            if with_explode {
                calls.push(explode());
            }
            on(name, calls)
        };
        // As many values as another, which is the count of the head of two of them.
        let walk = select(vec![two(followed, true), two(beside, false)]);
        assert_eq!(
            walk.refusal(),
            None,
            "{what}: the head of two, exploded, beside one"
        );
        assert_eq!(
            item(&walk, 0).count(),
            Some(Count::AtMost(2)),
            "{what}: the head of two, exploded, keeps its count"
        );
        assert_eq!(
            last_after(item(&walk, 0)),
            after(dtype, ResultLength::Counted),
            "{what}: the head of two, exploded, is still a count"
        );
        // Not the rows: refused beside a column, as the head of two is without the explode.
        for with_explode in [false, true] {
            let walk = select(vec![two(followed, with_explode), column_argument(beside)]);
            assert_eq!(
                refusal_source(&walk),
                RefusalSource::Rule(Rule::ValuesMeetInCount),
                "{what}: the head of two beside a column, exploded: {with_explode}"
            );
        }
        let walk = select(vec![column_argument(beside), two(followed, true)]);
        assert_eq!(
            refusal_source(&walk),
            RefusalSource::Rule(Rule::ValuesMeetInCount),
            "{what}: a column beside the head of two, exploded"
        );
        // A scalar broadcasts to every count.
        let walk = select(vec![two(followed, true), scalar(beside)]);
        assert_eq!(
            walk.refusal(),
            None,
            "{what}: the head of two beside a scalar"
        );
    }
    // An aggregate of the other column is a scalar too.
    let walk = select_of(vec![
        on("k", vec![head(2), explode()]),
        on("a", vec![call("Expr.sum", json!({}))]),
    ]);
    assert_eq!(walk.refusal(), None, "the head of two beside a sum");
}

/// After a column the tables have no class for (a list of lists, #237) the walk does not know the
/// dtype of what `list.explode` follows, so it goes blind before the call, says so, and keeps the
/// column's own shape, many values, and gives no count of the item. Beside a column it is taken, as
/// a call after such a column is, where `l.list.explode()`, a count not known, is refused; Polars
/// takes the elements of a list of lists beside a column only where they are as many as the rows,
/// which the data decide, and that is left to the grids' lines for #237.
fn list_explode_after_a_column_of_no_class_goes_blind_and_keeps_the_column_as_it_is(id: &str) {
    let explode = || call(id, json!({}));
    let walk = select_of(vec![on("ll", vec![explode()]), column_argument("k")]);
    assert_eq!(
        walk.refusal(),
        None,
        "a list of lists exploded, beside a column"
    );
    assert!(
        walk.not_known().is_some(),
        "the walk says it cannot tell what follows a column of no class"
    );
    assert_eq!(
        item(&walk, 0).count(),
        None,
        "the walk gives no count of what it cannot tell"
    );
    let walk = select_of(vec![on("l", vec![explode()]), column_argument("k")]);
    assert_eq!(
        refusal_source(&walk),
        RefusalSource::Rule(Rule::ValuesMeetInCount),
        "a list exploded, beside a column"
    );
}

#[test]
fn explode_and_list_explode_the_elements_of_lists_are_refused_where_the_rows_are_needed_and_taken_as_a_scalar_summed()
 {
    for id in COLUMN_EXPLODES {
        the_elements_of_lists_are_refused_where_the_rows_are_needed_and_taken_as_a_scalar_summed(
            id,
        );
    }
}

#[test]
fn explode_and_list_explode_is_taken_after_what_polars_takes_it_after_and_arr_explode_after_arrays_only()
 {
    for id in COLUMN_EXPLODES {
        list_explode_is_taken_after_what_polars_takes_it_after_and_arr_explode_after_arrays_only(
            id,
        );
    }
}

#[test]
fn explode_and_list_explode_of_a_count_that_is_no_list_is_that_count_beside_the_values_it_is_broadcast_with()
 {
    for id in COLUMN_EXPLODES {
        list_explode_of_a_count_that_is_no_list_is_that_count_beside_the_values_it_is_broadcast_with(id);
    }
}

#[test]
fn explode_and_list_explode_after_a_column_of_no_class_goes_blind_and_keeps_the_column_as_it_is() {
    for id in COLUMN_EXPLODES {
        list_explode_after_a_column_of_no_class_goes_blind_and_keeps_the_column_as_it_is(id);
    }
}

fn reshape(dimensions: &[i64]) -> Value {
    let list: Vec<Value> = dimensions
        .iter()
        .map(|dimension| json!({ "integer": dimension }))
        .collect();
    call("Expr.reshape", json!({ "dimensions": { "list": list } }))
}

#[test]
fn reshape_gives_as_many_values_as_its_first_dimension_says_or_as_the_data_decide() {
    // Python Polars 2.2.0 on three rows: `reshape((3, 1))` gives three arrays, `reshape((-1,))`
    // and `reshape((-1, 1))` of a column give the column, `reshape((-1,))` of a column of lists
    // gives their elements, and `reshape((1,))` of a value gives one row that is no scalar.
    let counted_of = |walk: &Walk| item(walk, 0).count();
    let shape =
        |name: &str, dimensions: &[i64]| select_of(vec![on(name, vec![reshape(dimensions)])]);
    assert_eq!(counted_of(&shape("a", &[3, 1])), Some(Count::Exactly(3)));
    assert_eq!(counted_of(&shape("a", &[0, 4])), Some(Count::Exactly(0)));
    for dimensions in [&[-1][..], &[-2], &[-1, 1]] {
        let walk = shape("a", dimensions);
        assert_eq!(walk.refusal(), None, "{dimensions:?}");
        assert_eq!(counted_of(&walk), None, "{dimensions:?}");
    }
    for (name, dimensions) in [("a", &[-1, 2][..]), ("l", &[-1]), ("arr", &[-1, 1])] {
        let walk = shape(name, dimensions);
        assert_eq!(
            counted_of(&walk),
            Some(Count::NotKnown),
            "{name} {dimensions:?}"
        );
    }
    // A value reshaped to one value is a count of one, which a column beside it refuses.
    let of_a_scalar = select_of(vec![on(
        "a",
        vec![call("Expr.sum", json!({})), reshape(&[-1])],
    )]);
    assert_eq!(counted_of(&of_a_scalar), Some(Count::Exactly(1)));
    assert_eq!(
        offered_result_length(&of_a_scalar, 0),
        ResultLength::Counted
    );
}

#[test]
fn reshape_gives_the_inner_dtype_in_an_array_for_each_dimension_after_the_first() {
    let dtype_of = |walk: &Walk| {
        item(walk, 0)
            .calls()
            .last()
            .and_then(|call| call.verdict()?.allowance()?.result()?.dtype().cloned())
    };
    let array = |inner: Dtype, width: usize| Dtype::Array(Box::new(inner), width);
    let walk = select_of(vec![on("arr", vec![reshape(&[-1, 3, 2])])]);
    assert_eq!(walk.refusal(), None);
    assert_eq!(dtype_of(&walk), Some(array(array(Dtype::Int64, 2), 3)));
    let flat = select_of(vec![on("l", vec![reshape(&[-1])])]);
    assert_eq!(dtype_of(&flat), Some(Dtype::Int64));
}

fn hist(arguments: Value) -> Value {
    call("Expr.hist", arguments)
}

#[test]
fn hist_gives_as_many_values_as_its_bins_say_or_as_the_data_decide() {
    // Python Polars 2.2.0 on three rows: `hist()` gives ten values, `hist(bin_count=1)` one that
    // is no scalar, `hist(bins=[0, 2, 4])` two, and `hist(bins=col("k"))` as many as the rows of
    // `k` less one.
    let of = |arguments: Value| select_of(vec![on("a", vec![hist(arguments)])]);
    let counted_of = |walk: &Walk| item(walk, 0).count();
    assert_eq!(counted_of(&of(json!({}))), Some(Count::Exactly(10)));
    let one = of(json!({ "bin_count": { "integer": 1 } }));
    assert_eq!(counted_of(&one), Some(Count::Exactly(1)));
    assert_eq!(offered_result_length(&one, 0), ResultLength::Counted);
    let edges =
        json!({ "bins": { "list": [{ "integer": 0 }, { "integer": 2 }, { "integer": 4 }] } });
    assert_eq!(counted_of(&of(edges)), Some(Count::Exactly(2)));
    let column = of(json!({ "bins": column_argument("k") }));
    assert_eq!(column.refusal(), None);
    assert_eq!(counted_of(&column), Some(Count::NotKnown));
    let of_a_scalar = select_of(vec![on(
        "a",
        vec![
            call("Expr.sum", json!({})),
            hist(json!({ "bin_count": { "integer": 1 } })),
        ],
    )]);
    assert_eq!(counted_of(&of_a_scalar), Some(Count::Exactly(1)));
}

#[test]
fn hist_gives_the_counts_or_the_struct_of_the_fields_its_options_ask_for() {
    let dtype_of = |walk: &Walk| {
        item(walk, 0)
            .calls()
            .last()
            .and_then(|call| call.verdict()?.allowance()?.result()?.dtype().cloned())
    };
    let counts = select_of(vec![on("a", vec![hist(json!({}))])]);
    assert_eq!(dtype_of(&counts), Some(Dtype::UInt32));
    let fields = select_of(vec![on(
        "a",
        vec![hist(json!({ "include_breakpoint": { "boolean": true } }))],
    )]);
    assert_eq!(
        dtype_of(&fields),
        Some(Dtype::Struct(vec![
            Field::new("breakpoint", Dtype::Float64),
            Field::new("count", Dtype::UInt32),
        ]))
    );
}

#[test]
fn bins_of_a_string_or_a_struct_are_refused_whatever_the_receiver() {
    for bins in [column_argument("b"), column_argument("s1")] {
        let walk = walk_over(
            &schema([
                ("a", Dtype::Int64),
                ("b", Dtype::String),
                ("s1", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
            ]),
            "LazyFrame.select",
            json!({ "exprs": many(vec![on("a", vec![hist(json!({ "bins": bins }))])]) }),
        );
        let refusal = walk.refusal().expect("a refusal");
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::HistBinsAreNoStringOrStruct)
        );
    }
}

#[test]
fn a_hist_given_two_refused_arguments_is_refused_for_the_one_python_reads_first() {
    // Python Polars 2.2.0: `hist([1, 2.5], bin_count=-1)` raises the `TypeError` of the list, which
    // it types first, and `hist([None, 2], bin_count=-1)` the `OverflowError` of the count, which
    // it reads before Polars reads the null.
    for (bins, rule) in [
        (
            json!([{ "integer": 1 }, { "float": 2.5 }]),
            Rule::HistBinsIncrease,
        ),
        (
            json!([{ "boolean": null }, { "integer": 2 }]),
            Rule::RangeIsValid,
        ),
    ] {
        let arguments = json!({ "bins": { "list": bins }, "bin_count": { "integer": -1 } });
        let walk = select_of(vec![on("a", vec![hist(arguments)])]);
        let refusal = walk.refusal().expect("a refusal");
        assert_eq!(refusal.refusal().source(), RefusalSource::Rule(rule));
    }
}

/// `item` of `calls` after the column `a`, in a select.
fn item_after(calls: Vec<Value>, allow_empty: bool) -> Walk {
    let mut calls = calls;
    calls.push(call(
        "Expr.item",
        json!({ "allow_empty": { "boolean": allow_empty } }),
    ));
    select_of(vec![on("a", calls)])
}

fn sum() -> Value {
    call("Expr.sum", json!({}))
}

/// The sum of `a` and then the sum again, which are two values.
fn two_sums() -> Vec<Value> {
    vec![
        sum(),
        call(
            "Expr.append",
            json!({ "other": col_then("a", vec![sum()]) }),
        ),
    ]
}

/// The rule that refused the walk, if one did.
fn refused_by(walk: &Walk) -> Option<RefusalSource> {
    walk.refusal().map(|refusal| refusal.refusal().source())
}

#[test]
fn item_is_refused_after_a_count_that_is_known_not_to_be_one() {
    let rule = Some(RefusalSource::Rule(Rule::ItemTakesOneValue));
    // Two sums are 2 values, a sum's first 0 rows are none, and a column's first 0 rows are at
    // most none.
    assert_eq!(refused_by(&item_after(two_sums(), false)), rule);
    assert_eq!(refused_by(&item_after(two_sums(), true)), rule);
    assert_eq!(refused_by(&item_after(vec![sum(), head(0)], false)), rule);
    assert_eq!(refused_by(&item_after(vec![head(0)], false)), rule);
    // `allow_empty` takes none, and the one run of a sum is one value.
    assert_eq!(refused_by(&item_after(vec![sum(), head(0)], true)), None);
    assert_eq!(refused_by(&item_after(vec![head(0)], true)), None);
    let one_run = vec![sum(), call("Expr.rle", json!({}))];
    assert_eq!(refused_by(&item_after(one_run, false)), None);
}

#[test]
fn item_is_left_to_polars_where_the_rows_or_the_data_decide_the_count() {
    // The rows, at most two values, at most one, and a scalar.
    for calls in [
        Vec::new(),
        vec![head(2)],
        vec![head(1)],
        vec![call("Expr.sum", json!({}))],
    ] {
        for allow_empty in [false, true] {
            let walk = item_after(calls.clone(), allow_empty);
            assert_eq!(walk.refusal(), None, "{calls:?} {allow_empty}");
            assert_eq!(
                last_after(item(&walk, 0)),
                after(Representative::Int64, ResultLength::Scalar),
                "{calls:?} {allow_empty}"
            );
        }
    }
}

#[test]
fn the_key_of_interpolate_by_is_as_long_as_the_values_it_follows() {
    let by = |values: Vec<Value>, key: Vec<Value>| {
        let mut calls = values;
        calls.push(call("Expr.interpolate_by", json!({ "by": on("k", key) })));
        select_of(vec![on("a", calls)])
    };
    let first = || vec![call("Expr.first", json!({}))];
    let rule = Some(RefusalSource::Rule(Rule::KeyMatchesTheValues));
    assert_eq!(refused_by(&by(Vec::new(), Vec::new())), None);
    assert_eq!(refused_by(&by(first(), first())), None);
    assert_eq!(refused_by(&by(Vec::new(), first())), rule);
    assert_eq!(refused_by(&by(first(), Vec::new())), rule);
}
