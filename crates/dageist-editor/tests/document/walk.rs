//! What the tables of allowed combinations say of a step: the context each
//! expression stands in, what each method follows, and what is refused.
//!
//! Every expected value is worked out by hand from the table below, whose
//! columns are `a` (`Int64`), `b` (`String`), `f` (`Boolean`) and `k`
//! (`Int64`), and from the contexts and the rules of the catalogue, not read
//! from a run.

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    fixture_engine, integer_literal, many, named, schema, step,
};
use dageist_catalog::allowed::{
    Context, Count, Inner, Nested, Outer, Representative, ResultLength,
};
use dageist_editor::allowed::{After, ConditionState, Ending, InsertionPoint, Unknown};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::{
    Dtype, Field, Inputs, ListOrigin, RefusalSource, Rule, Scalar, ScalarValue, Schema, Segment,
    TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
    ])
}

/// A table another table joins: `ra` is a string, `rk` integers.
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
        .add_parameter(
            "cutoff",
            Scalar::new(Dtype::Int64, ScalarValue::Integer(2)).expect("an integer"),
        )
        .expect("a value");
    inputs
        .add_parameter(
            "on",
            Scalar::new(Dtype::Boolean, ScalarValue::Boolean(true)).expect("a Boolean"),
        )
        .expect("a Boolean");
    inputs
        .add_list(
            "holidays",
            ListOrigin::Parameter,
            fixture_engine().column(Dtype::Int64),
        )
        .expect("a list");
    inputs
}

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

fn document_of(entry: &str, arguments: Value) -> Document {
    Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

fn walk_of(entry: &str, arguments: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = document_of(entry, arguments);
    document.steps()[0]
        .walk(
            0,
            &source(),
            &inputs().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

/// The expression of `walk` at the way `path` from the step.
fn expression_at<'a>(walk: &'a Walk, path: &[Segment]) -> &'a WalkedExpression {
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("no expression at {path:?}"))
}

fn after(dtype: Representative, result_length: ResultLength) -> After {
    After::Value {
        dtype,
        result_length,
    }
}

fn at(context: Context, after: After) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(context, after))
}

fn item(name: &str, at: usize) -> Vec<Segment> {
    vec![parameter(name), Segment::Item(at)]
}

#[test]
fn each_method_of_a_select_item_follows_the_value_before_it() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "a",
            vec![
                call("Expr.cum_sum", json!({})),
                call("Expr.is_null", json!({})),
            ],
        )]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    assert_eq!(item.context(), Some(Context::step(Outer::Select)));
    let select = Context::step(Outer::Select);
    // A running sum of integers is integers, one for each row, and a
    // test for a null is a Boolean, one for each row.
    assert_eq!(
        item.insertion_points(),
        vec![
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
            at(
                select,
                after(Representative::Boolean, ResultLength::FrameLength)
            ),
        ]
    );
    assert_eq!(item.calls()[0].follows(), Some(After::Root));
    assert_eq!(
        item.calls()[1].follows(),
        Some(after(Representative::Int64, ResultLength::FrameLength))
    );
    assert_eq!(item.ending(), Some(&Ending::Allowed));
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
}

#[test]
fn an_aggregate_gives_a_scalar_and_what_follows_it_follows_a_scalar() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "a",
            vec![call("Expr.sum", json!({})), call("Expr.is_null", json!({}))],
        )]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    assert_eq!(
        item.insertion_points()[1],
        at(
            Context::step(Outer::Select),
            after(Representative::Int64, ResultLength::Scalar)
        )
    );
}

#[test]
fn a_window_key_is_in_its_own_context_inside_the_item_that_holds_it() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "a",
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![column_argument("k")]) }),
            )],
        )]) }),
    );
    let key = expression_at(
        &walk,
        &[
            parameter("exprs"),
            Segment::Item(0),
            Segment::Method(0),
            parameter("partition_by"),
            Segment::Item(0),
        ],
    );
    let partition = Context::inside(Outer::Select, Nested::PartitionBy);
    assert_eq!(key.context(), Some(partition));
    assert_eq!(
        key.insertion_points(),
        vec![at(
            partition,
            after(Representative::Int64, ResultLength::FrameLength)
        )]
    );
    // Walked before the item that holds it.
    assert_eq!(walk.expressions().len(), 2);
    assert_eq!(walk.expressions()[0].location(), key.location());
}

#[test]
fn a_window_that_joins_gives_a_list() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "a",
            vec![call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![column_argument("k")]),
                    "mapping_strategy": { "choice": "join" },
                }),
            )],
        )]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    assert_eq!(
        item.insertion_points()[1],
        at(
            Context::step(Outer::Select),
            after(
                Representative::List(Inner::Int64),
                ResultLength::FrameLength
            )
        )
    );
}

/// The `InsertionPoint` the walk finds after the window given `arguments`, which follows
/// `a` in a `select`.
fn after_window(arguments: Value) -> Option<InsertionPoint> {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then("a", vec![call("Expr.over", arguments)])]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    item.insertion_points()[1]
}

#[test]
fn a_window_ordered_without_a_partition_gives_the_walk_its_dtype() {
    // Polars gives `a` over an order of `k` and no partition the dtype it gives
    // with one: `Int64`, one for each row, and for a window that joins a list
    // of them. The step editor offers the methods that follow it.
    let select = Context::step(Outer::Select);
    let ordered = || many(vec![column_argument("k")]);
    let cases = [
        (json!({ "order_by": ordered() }), Representative::Int64),
        (
            json!({ "order_by": ordered(), "nulls_last": { "boolean": true } }),
            Representative::Int64,
        ),
        (
            json!({ "order_by": ordered(), "descending": { "boolean": true } }),
            Representative::Int64,
        ),
        (
            json!({
                "order_by": ordered(),
                "descending": { "boolean": true },
                "nulls_last": { "boolean": true },
            }),
            Representative::Int64,
        ),
        (
            json!({ "order_by": ordered(), "mapping_strategy": { "choice": "explode" } }),
            Representative::Int64,
        ),
        (
            json!({ "order_by": ordered(), "mapping_strategy": { "choice": "join" } }),
            Representative::List(Inner::Int64),
        ),
        (
            json!({
                "order_by": ordered(),
                "nulls_last": { "boolean": true },
                "mapping_strategy": { "choice": "join" },
            }),
            Representative::List(Inner::Int64),
        ),
    ];
    for (arguments, dtype) in cases {
        assert_eq!(
            after_window(arguments.clone()),
            at(select, after(dtype, ResultLength::FrameLength)),
            "{arguments}"
        );
    }
}

#[test]
fn a_window_given_neither_partition_by_nor_order_by_gives_the_walk_no_dtype() {
    // Polars refuses a window given neither key, bare or with only Boolean options, a
    // strategy, or `more_exprs`, which extends a `partition_by` it does not have,
    // so there is no dtype to know after it.
    for arguments in [
        json!({}),
        json!({ "nulls_last": { "boolean": true } }),
        json!({ "descending": { "boolean": true } }),
        json!({ "mapping_strategy": { "choice": "join" } }),
        json!({ "more_exprs": many(vec![column_argument("k")]) }),
    ] {
        assert_eq!(after_window(arguments.clone()), None, "{arguments}");
    }
}

#[test]
fn a_condition_follows_where_it_has_come_to_and_gives_the_dtype_of_its_values() {
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("a") })),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("k") }),
            ),
        ],
    );
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![condition]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    let select = Context::step(Outer::Select);
    assert_eq!(
        item.insertion_points(),
        vec![
            at(select, After::Condition(ConditionState::When)),
            at(select, After::Condition(ConditionState::Then)),
            // Integers either way, and a value for each row.
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
        ]
    );
}

#[test]
fn a_column_of_the_other_table_is_read_against_that_table_in_a_right_key() {
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![column_argument("b")]),
            "right_on": many(vec![column_argument("ra")]),
        }),
    );
    let left = expression_at(&walk, &item("left_on", 0));
    let right = expression_at(&walk, &item("right_on", 0));
    assert_eq!(left.context(), Some(Context::step(Outer::JoinLeft)));
    assert_eq!(right.context(), Some(Context::step(Outer::JoinRight)));
    // Both are strings, which the left table's `b` and the other's `ra` are.
    assert_eq!(
        left.insertion_points(),
        vec![at(
            Context::step(Outer::JoinLeft),
            after(Representative::String, ResultLength::FrameLength)
        )]
    );
    assert_eq!(
        right.insertion_points(),
        vec![at(
            Context::step(Outer::JoinRight),
            after(Representative::String, ResultLength::FrameLength)
        )]
    );
    assert_eq!(walk.refusal(), None);
}

#[test]
fn a_column_that_the_table_does_not_have_leaves_what_follows_it_not_known() {
    // `a` is the left table's, not the other's.
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![column_argument("b")]),
            "right_on": many(vec![column_argument("a")]),
        }),
    );
    let right = expression_at(&walk, &item("right_on", 0));
    assert_eq!(right.insertion_points(), vec![None]);
}

#[test]
fn a_column_that_is_not_boolean_is_refused_as_a_filters_predicate_by_a_rule() {
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![column_argument("a")]) }),
    );
    let refusal = walk.refusal().expect("an integer is no predicate");
    assert_eq!(refusal.location().path(), item("predicates", 0).as_slice());
    assert!(refusal.at_end());
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    let predicate = expression_at(&walk, &item("predicates", 0));
    assert!(matches!(predicate.ending(), Some(Ending::Refused(_))));

    let boolean = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![column_argument("f")]) }),
    );
    assert_eq!(boolean.refusal(), None);
    assert_eq!(
        expression_at(&boolean, &item("predicates", 0)).ending(),
        Some(&Ending::Allowed)
    );
}

#[test]
fn a_function_that_names_several_columns_has_no_dtype_and_is_not_known_to_end() {
    // `col("f", "a")` expands to one expression for each column, whatever the
    // first is: Polars refuses it as a predicate though `f` is a Boolean.
    let several = |first: &str, more: Vec<&str>| {
        expression_from(
            call(
                "polars.col",
                json!({
                    "name": { "columns": [first] },
                    "more_names": { "list": more.iter().map(|name| json!({ "columns": [name] })).collect::<Vec<_>>() },
                }),
            ),
            vec![],
        )
    };
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![several("f", vec!["a"])]) }),
    );
    assert_eq!(walk.refusal(), None);
    let predicate = expression_at(&walk, &item("predicates", 0));
    assert_eq!(
        predicate.ending(),
        Some(&Ending::NotKnown(Unknown::TheFunctionsDtype))
    );
    assert_eq!(predicate.insertion_points(), vec![None]);
    // Names given as a list of the first argument are the same.
    let listed = expression_from(
        call("polars.col", json!({ "name": { "columns": ["f", "a"] } })),
        vec![],
    );
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![listed]) }),
    );
    assert_eq!(
        expression_at(&walk, &item("predicates", 0)).ending(),
        Some(&Ending::NotKnown(Unknown::TheFunctionsDtype))
    );
    // Where no Boolean is needed it is still not known: the dtypes may differ.
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![several("k", vec!["a"])]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    let key = expression_at(&walk, &item("left_on", 0));
    assert_eq!(
        key.ending(),
        Some(&Ending::NotKnown(Unknown::TheFunctionsDtype))
    );
    assert_eq!(key.insertion_points(), vec![None]);
    // One name is as before.
    let one = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![several("f", vec![])]) }),
    );
    assert_eq!(
        expression_at(&one, &item("predicates", 0)).ending(),
        Some(&Ending::Allowed)
    );
    // A name written twice is one column, as Polars drops the repeat, in either spelling.
    let repeated = |expression: Value| {
        let walk = walk_of(
            "LazyFrame.filter",
            json!({ "predicates": many(vec![expression]) }),
        );
        expression_at(&walk, &item("predicates", 0))
            .ending()
            .cloned()
    };
    assert_eq!(repeated(several("f", vec!["f"])), Some(Ending::Allowed));
    assert_eq!(
        repeated(expression_from(
            call("polars.col", json!({ "name": { "columns": ["f", "f"] } })),
            vec![]
        )),
        Some(Ending::Allowed)
    );
}

#[test]
fn element_has_no_dtype_where_a_pivot_takes_values_from_several_columns() {
    // The group holds `a` and `b`, an integer and a string: `element().sum()` is
    // refused by Polars for the string, whatever the first column is.
    let pivot = |values: Vec<&str>| {
        walk_of(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["f"] },
                "on_columns": { "table": "other" },
                "values": { "columns": values },
                "aggregate_function": expression_from(
                    call("polars.element", json!({})),
                    vec![call("Expr.sum", json!({}))],
                ),
            }),
        )
    };
    let aggregate =
        |walk: &Walk| expression_at(walk, &[parameter("aggregate_function")]).insertion_points();
    let several = pivot(vec!["a", "b"]);
    assert_eq!(aggregate(&several), vec![None, None]);
    // One column is as before: a group of integers, summed to one.
    let one = pivot(vec!["a"]);
    let insertion_points = aggregate(&one);
    assert!(
        insertion_points.iter().all(Option::is_some),
        "{insertion_points:?}"
    );
}

/// The walk of a pivot of the values of the columns `values` of `source`, whose aggregate is `root`
/// followed by `methods`.
fn pivot_of(source: &Schema, values: &[&str], root: Value, methods: Vec<Value>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    document_of(
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["h"] },
            "on_columns": { "table": "other" },
            "values": { "columns": values },
            "aggregate_function": expression_from(root, methods),
        }),
    )
    .steps()[0]
        .walk(
            0,
            source,
            &inputs().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

/// The dtype that the walk gives for the call `at` of the aggregate of `walk`, the root being the
/// call 0.
fn dtype_in_the_aggregate(walk: &Walk, at: usize) -> Option<Dtype> {
    expression_at(walk, &[parameter("aggregate_function")])
        .calls()
        .get(at)?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

#[test]
fn element_is_of_the_dtype_of_the_one_column_a_pivot_takes_values_from() {
    let zoned = Dtype::Datetime(TimeUnit::Milliseconds, Some("Europe/Berlin".to_owned()));
    let fields = Dtype::Struct(vec![
        Field::new("x", Dtype::Int64),
        Field::new("y", Dtype::String),
    ]);
    let source = schema([("h", Dtype::String), ("t", zoned.clone()), ("s", fields)]);
    let repeat_by = || call("Expr.repeat_by", json!({ "by": integer_literal(1) }));
    let field_y = || call("Expr.struct.field", json!({ "name": { "field": "y" } }));
    let first = || call("Expr.first", json!({}));
    // Polars reads `first()` and `nth(0)` there as `element()`: each is the values of `t`, with
    // their time unit and time zone, and the values of `s`, with their fields. `repeat_by` gives a
    // list of the dtype that it follows, in full.
    for root in [
        call("polars.element", json!({})),
        call("polars.first", json!({})),
        call(
            "polars.nth",
            json!({ "indices": { "list": [{ "integer": 0 }] } }),
        ),
    ] {
        let of_instants = pivot_of(&source, &["t"], root.clone(), vec![repeat_by(), first()]);
        assert_eq!(
            dtype_in_the_aggregate(&of_instants, 1),
            Some(Dtype::List(Box::new(zoned.clone()))),
            "{root}"
        );
        let of_a_field = pivot_of(&source, &["s"], root.clone(), vec![field_y(), first()]);
        assert_eq!(
            dtype_in_the_aggregate(&of_a_field, 1),
            Some(Dtype::String),
            "{root}"
        );
    }
    // Two columns give `element()` no one dtype: the walk names none of its fields.
    let of_both = pivot_of(
        &source,
        &["t", "s"],
        call("polars.element", json!({})),
        vec![field_y(), first()],
    );
    assert_eq!(dtype_in_the_aggregate(&of_both, 1), None);
}

#[test]
fn an_integer_literal_without_an_explicit_dtype_is_the_dtype_polars_gives_it_and_is_no_predicate() {
    // `lit(1)` is an `Int32` by itself, which Polars refuses as a filter predicate at execution.
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![],
        )]) }),
    );
    let refusal = walk.refusal().expect("an integer is no predicate");
    assert!(refusal.at_end());
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
}

#[test]
fn a_literal_without_dtype_is_asked_of_the_tables_as_the_dtype_polars_gives_it() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![
            expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.is_null", json!({}))],
            ),
            expression_from(
                call("polars.lit", json!({ "value": { "float": 1.5 } })),
                vec![call("Expr.is_null", json!({}))],
            ),
        ]) }),
    );
    assert_eq!(walk.not_known(), None);
    let select = Context::step(Outer::Select);
    assert_eq!(
        expression_at(&walk, &item("exprs", 0)).insertion_points(),
        vec![
            at(select, after(Representative::Int32, ResultLength::Scalar)),
            at(select, after(Representative::Boolean, ResultLength::Scalar)),
        ]
    );
    assert_eq!(
        expression_at(&walk, &item("exprs", 1)).insertion_points(),
        vec![
            at(select, after(Representative::Float64, ResultLength::Scalar)),
            at(select, after(Representative::Boolean, ResultLength::Scalar)),
        ]
    );
}

#[test]
fn a_literal_without_dtype_that_ends_a_condition_takes_the_dtype_of_the_values_beside_it() {
    // `when(f).then(a).otherwise(0)`: the numeric literal adapts to the integers `a` holds, so the
    // condition gives `Int64`, as Polars gives it.
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("a") })),
            call("Then.otherwise", json!({ "statement": integer_literal(0) })),
            call("Expr.is_null", json!({})),
        ],
    );
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![condition]) }),
    );
    let select = Context::step(Outer::Select);
    assert_eq!(
        expression_at(&walk, &item("exprs", 0)).insertion_points()[2..],
        [
            at(
                select,
                after(Representative::Int64, ResultLength::FrameLength)
            ),
            at(
                select,
                after(Representative::Boolean, ResultLength::FrameLength)
            ),
        ]
    );
}

#[test]
fn a_window_key_that_holds_a_scalar_beside_a_column_is_not_refused() {
    // Polars accepts the key of a window that is not elementwise, where the
    // window stands in a select, a with_columns or a filter.
    let mixed = || {
        col_then(
            "k",
            vec![call(
                "Expr.sub",
                json!({ "other": col_then("a", vec![call("Expr.sum", json!({}))]) }),
            )],
        )
    };
    let window = |partition: Value| {
        col_then(
            "a",
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![partition]) }),
            )],
        )
    };
    for (entry, parameter) in [
        ("LazyFrame.select", "exprs"),
        ("LazyFrame.with_columns", "exprs"),
    ] {
        let walk = walk_of(entry, json!({ parameter: many(vec![window(mixed())]) }));
        assert_eq!(walk.refusal(), None, "{entry}");
    }
    let boolean = col_then(
        "f",
        vec![call(
            "Expr.over",
            json!({ "partition_by": many(vec![mixed()]) }),
        )],
    );
    let walk = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![boolean]) }),
    );
    assert_eq!(walk.refusal(), None);
}

#[test]
fn a_join_key_that_holds_a_null_beside_a_column_is_not_refused() {
    // Polars allows it: only an aggregate beside a column is not elementwise.
    let key = col_then(
        "k",
        vec![call(
            "Expr.sub",
            json!({ "other": expression_from(
                call("polars.lit", json!({ "value": { "boolean": null } })),
                vec![],
            ) }),
        )],
    );
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![key]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    assert_eq!(walk.refusal(), None);
}

#[test]
fn a_join_key_whose_aggregate_is_compared_with_a_null_is_not_refused() {
    // The comparison is a null, and the aggregate it follows goes with it.
    let key = col_then(
        "k",
        vec![call(
            "Expr.sub",
            json!({ "other": expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![
                    call("Expr.last", json!({})),
                    call(
                        "Expr.eq",
                        json!({ "other": expression_from(
                            call("polars.lit", json!({ "value": { "boolean": null } })),
                            vec![],
                        ) }),
                    ),
                ],
            ) }),
        )],
    );
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![key]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    assert_eq!(walk.refusal(), None);
}

/// The literal null, which a comparison with it folds to a null.
fn null() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        vec![],
    )
}

fn compared(id: &str, other: Value) -> Value {
    call(id, json!({ "other": other }))
}

/// What the walk refuses of a join whose left key is `key`.
fn joined_on(key: Value) -> Option<RefusalSource> {
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![key]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    walk.refusal().map(|refusal| refusal.refusal().source())
}

#[test]
fn a_join_key_with_a_comparison_of_a_column_with_a_null_at_any_depth_is_refused() {
    // Polars folds the comparison into a null, and what has no column is not
    // elementwise: one level down, in an operand, before a method, after a
    // null, and in the predicate of a condition.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let keys = [
        col_then("k", vec![compared("Expr.gt", null())]),
        col_then(
            "k",
            vec![compared(
                "Expr.le",
                col_then("a", vec![compared("Expr.gt", null())]),
            )],
        ),
        col_then(
            "a",
            vec![
                compared("Expr.gt", null()),
                compared("Expr.sub", column_argument("k")),
            ],
        ),
        expression_from(
            call("polars.lit", json!({ "value": { "string": "1d" } })),
            vec![compared(
                "Expr.le",
                expression_from(
                    call("polars.lit", json!({ "value": { "boolean": null } })),
                    vec![compared("Expr.eq", column_argument("f"))],
                ),
            )],
        ),
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![expression_from(
                    call("polars.lit", json!({ "value": { "boolean": null } })),
                    vec![compared("Expr.lt", column_argument("f"))],
                )]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": column_argument("a") }),
            )],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), rule, "key {at}");
    }
}

#[test]
fn a_comparison_of_a_null_after_a_call_that_is_not_a_step_of_the_plan_is_still_with_a_null() {
    // `and_` and `or_` given no operand are the expression they follow, so Polars meets
    // `null > f` as if they were not there and folds it into a null.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let null_root = || call("polars.lit", json!({ "value": { "boolean": null } }));
    for identity in ["Expr.and_", "Expr.or_"] {
        let key = expression_from(
            null_root(),
            vec![
                call(identity, json!({})),
                compared("Expr.gt", column_argument("f")),
            ],
        );
        assert_eq!(joined_on(key), rule, "{identity}");
    }
    // The null a column is compared with is the same null followed by such a call.
    let key = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![col_then(
                "a",
                vec![compared(
                    "Expr.gt",
                    expression_from(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        vec![call("Expr.or_", json!({}))],
                    ),
                )],
            )]) }),
        ),
        vec![call(
            "When.then",
            json!({ "statement": column_argument("k") }),
        )],
    );
    assert_eq!(joined_on(key), rule);
    // Given an operand they are a call of their own, which the rule does not see through.
    let key = expression_from(
        null_root(),
        vec![
            call(
                "Expr.and_",
                json!({ "others": many(vec![column_argument("f")]) }),
            ),
            compared("Expr.gt", column_argument("f")),
        ],
    );
    assert_eq!(joined_on(key), None);
}

#[test]
fn a_null_that_two_nots_undo_is_still_the_null_a_comparison_is_given() {
    // Polars simplifies a not of a not away, so a null that an even number of nots follows is
    // the null again, across calls that are the expression they follow, and a comparison with
    // it folds into a null. An odd number leaves a call that Polars does not fold.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let null_root = || {
        call(
            "polars.lit",
            json!({ "value": { "boolean": null }, "dtype": { "dtype": "UInt32" } }),
        )
    };
    let not = || call("Expr.not_", json!({}));
    let empty_and = || call("Expr.and_", json!({}));
    for methods in [
        vec![not(), not(), compared("Expr.eq", column_argument("f"))],
        vec![
            not(),
            empty_and(),
            not(),
            compared("Expr.eq", column_argument("f")),
        ],
        vec![
            not(),
            not(),
            not(),
            not(),
            compared("Expr.eq", column_argument("f")),
        ],
    ] {
        assert_eq!(
            joined_on(expression_from(null_root(), methods.clone())),
            rule,
            "{methods:?}"
        );
    }
    for methods in [
        vec![not(), compared("Expr.eq", column_argument("f"))],
        vec![
            not(),
            not(),
            not(),
            compared("Expr.eq", column_argument("f")),
        ],
        vec![
            not(),
            call("Expr.abs", json!({})),
            not(),
            compared("Expr.eq", column_argument("f")),
        ],
    ] {
        assert_eq!(
            joined_on(expression_from(null_root(), methods.clone())),
            None,
            "{methods:?}"
        );
    }
    // The null a column is compared with is the same.
    let key = col_then(
        "k",
        vec![compared(
            "Expr.gt",
            expression_from(null_root(), vec![not(), not()]),
        )],
    );
    assert_eq!(joined_on(key), rule);
}

#[test]
fn a_comparison_with_a_null_drops_what_it_follows_where_that_is_a_scalar() {
    // `(k - (k != null)).len() <= null` is a null that Polars folds before it meets the
    // comparison of the column with a null inside the subtraction, so the key is allowed; a
    // comparison with a null after what is not a scalar drops no value, and its column is met.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let in_a_condition = |predicate: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": column_argument("a") }),
            )],
        )
    };
    let inside = |method: &str| {
        col_then(
            "k",
            vec![
                call(
                    method,
                    json!({ "other": col_then("k", vec![compared("Expr.ne", null())]) }),
                ),
                call("Expr.len", json!({})),
                compared("Expr.le", null()),
            ],
        )
    };
    for method in ["Expr.sub", "Expr.add", "Expr.mul"] {
        assert_eq!(joined_on(in_a_condition(inside(method))), None, "{method}");
    }
    let evaluated = col_then(
        "k",
        vec![
            call(
                "Expr.sub",
                json!({ "other": col_then("k", vec![compared("Expr.ne", null())]) }),
            ),
            compared("Expr.le", null()),
        ],
    );
    assert_eq!(joined_on(in_a_condition(evaluated)), rule);
}

#[test]
fn a_join_key_that_compares_nothing_of_a_column_with_a_null_is_not_refused() {
    let keys = [
        // A null, a comparison of two literals, a column with an integer.
        null(),
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![compared(
                "Expr.gt",
                expression_from(
                    call("polars.lit", json!({ "value": { "integer": 2 } })),
                    vec![],
                ),
            )],
        ),
        col_then(
            "a",
            vec![compared(
                "Expr.gt",
                expression_from(
                    call("polars.lit", json!({ "value": { "integer": 1 } })),
                    vec![],
                ),
            )],
        ),
        // A null compared with a null, then taken from a column.
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            vec![
                compared("Expr.eq", null()),
                compared("Expr.sub", column_argument("k")),
            ],
        ),
        // A test for null of a null.
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![expression_from(
                    call("polars.lit", json!({ "value": { "boolean": null } })),
                    vec![call("Expr.is_not_null", json!({}))],
                )]) }),
            ),
            vec![call(
                "When.then",
                json!({ "statement": column_argument("b") }),
            )],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), None, "key {at}");
    }
}

#[test]
fn a_join_key_that_is_wholly_a_scalar_is_not_refused_for_a_null_it_compares() {
    // An aggregate is the whole key, whatever is compared inside it.
    let keys = [
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            vec![compared(
                "Expr.le",
                col_then("b", vec![call("Expr.max", json!({}))]),
            )],
        ),
        col_then(
            "k",
            vec![
                compared("Expr.gt", col_then("a", vec![compared("Expr.eq", null())])),
                call("Expr.first", json!({})),
                compared("Expr.gt", null()),
            ],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), None, "key {at}");
    }
}

/// `lit(true) != null`, which Polars folds into a null.
fn folded() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": true } })),
        vec![compared("Expr.ne", null())],
    )
}

#[test]
fn a_comparison_with_what_an_earlier_one_folded_is_left_to_a_limit() {
    // Polars refuses `null == f` and `f == (true != null)`, and allows
    // `ra.is_not_null() == ((1 == null) != 1)`: what it folds depends on dtypes
    // that the document does not decide, so the rule refuses only a column
    // compared with a null literal itself.
    let keys = [
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            vec![
                compared("Expr.ne", null()),
                compared("Expr.eq", column_argument("f")),
            ],
        ),
        col_then("f", vec![compared("Expr.eq", folded())]),
        col_then(
            "b",
            vec![
                call("Expr.is_not_null", json!({})),
                compared("Expr.eq", folded()),
            ],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), None, "key {at}");
    }
    assert_eq!(joined_on(folded()), None);
}

#[test]
fn an_aggregate_that_a_comparison_folded_by_a_null_reaches_is_not_a_cause() {
    // A comparison with what an earlier one folded is itself a null, and takes
    // the aggregate it follows or is given with it: Polars allows these keys.
    let keys = [
        // `f.first() <= (null != true) > b`
        col_then(
            "f",
            vec![
                call("Expr.first", json!({})),
                compared(
                    "Expr.le",
                    expression_from(
                        call(
                            "polars.lit",
                            json!({ "value": { "boolean": null }, "dtype": { "dtype": "Float32" } }),
                        ),
                        vec![compared(
                            "Expr.ne",
                            expression_from(
                                call("polars.lit", json!({ "value": { "boolean": true } })),
                                vec![],
                            ),
                        )],
                    ),
                ),
                compared("Expr.gt", column_argument("b")),
            ],
        ),
        // `when(k > k).then((1 == null) >= true.first()).otherwise(f)`
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![col_then("k", vec![compared("Expr.gt", column_argument("k"))])]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 1 } })),
                        vec![
                            compared("Expr.eq", null()),
                            compared(
                                "Expr.ge",
                                expression_from(
                                    call("polars.lit", json!({ "value": { "boolean": true } })),
                                    vec![call("Expr.first", json!({}))],
                                ),
                            ),
                        ],
                    ) }),
                ),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("f") }),
                ),
            ],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), None, "key {at}");
    }
    // A column compared with a null is refused still, and an aggregate beside a
    // column where no null reaches it.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    assert_eq!(
        joined_on(col_then("f", vec![compared("Expr.eq", null())])),
        rule
    );
    assert_eq!(
        joined_on(col_then(
            "k",
            vec![compared(
                "Expr.sub",
                col_then("a", vec![call("Expr.sum", json!({}))])
            )]
        )),
        rule
    );
}

#[test]
fn a_subtraction_with_a_null_leaves_an_aggregate_in_a_join_key() {
    // Polars refuses `k != f.len() - null`, `f.len() - null != k` and
    // `k - (f.len() - null)` as not elementwise: a comparison with a null drops
    // the aggregate it follows or is given, and a subtraction with one does not.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let subtracted = || {
        col_then(
            "f",
            vec![call("Expr.len", json!({})), compared("Expr.sub", null())],
        )
    };
    let keys = [
        col_then("k", vec![compared("Expr.ne", subtracted())]),
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["f"] } })),
            vec![
                call("Expr.len", json!({})),
                compared("Expr.sub", null()),
                compared("Expr.ne", column_argument("k")),
            ],
        ),
        col_then("k", vec![compared("Expr.sub", subtracted())]),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), rule, "key {at}");
    }
    // The comparison with a null still drops it.
    let compared_with_a_null = col_then(
        "k",
        vec![compared(
            "Expr.sub",
            col_then(
                "f",
                vec![call("Expr.len", json!({})), compared("Expr.eq", null())],
            ),
        )],
    );
    assert_eq!(joined_on(compared_with_a_null), None);
}

#[test]
fn a_fold_drops_an_aggregate_only_from_a_side_that_is_a_scalar_or_literals() {
    // Polars refuses `(k - a.sum()) > (b.first() == null)` as not elementwise: it
    // folds the comparison, but evaluates the side that holds a column beside the
    // aggregate. It drops a side that is a scalar or literals alone.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let aggregate = || col_then("a", vec![call("Expr.sum", json!({}))]);
    let folds = || {
        col_then(
            "b",
            vec![call("Expr.first", json!({})), compared("Expr.eq", null())],
        )
    };
    let mixed_follows = col_then(
        "k",
        vec![
            compared("Expr.sub", aggregate()),
            compared("Expr.gt", folds()),
        ],
    );
    assert_eq!(joined_on(mixed_follows), rule);
    let mixed_given = col_then(
        "a",
        vec![
            call("Expr.first", json!({})),
            compared(
                "Expr.gt",
                col_then(
                    "k",
                    vec![
                        compared("Expr.sub", aggregate()),
                        compared("Expr.eq", null()),
                    ],
                ),
            ),
        ],
    );
    assert_eq!(joined_on(mixed_given), rule);
    // A scalar on each side is dropped.
    let single = col_then(
        "a",
        vec![call("Expr.first", json!({})), compared("Expr.gt", folds())],
    );
    assert_eq!(joined_on(single), None);
}

#[test]
fn an_aggregate_that_the_first_fold_drops_stays_dropped_for_the_comparisons_after_it() {
    // `a.len() <= null == h <= h`: the first comparison folds into a null and
    // drops the aggregate it follows, which is a scalar, and the comparisons
    // that follow compare a null, so the key is no more refused for the aggregate
    // than `a.len() <= null` is.
    let key = col_then(
        "a",
        vec![
            call("Expr.len", json!({})),
            compared("Expr.le", null()),
            compared("Expr.eq", column_argument("h")),
            compared("Expr.le", column_argument("h")),
        ],
    );
    assert_eq!(joined_on(key), None);
}

/// `when(null != <compared>).then(null).otherwise(a)`.
fn condition_of_a_null_compared_with(compared_with: Value) -> Value {
    let a_null = null();
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(
                call("polars.lit", json!({ "value": { "boolean": null } })),
                vec![compared("Expr.ne", compared_with)],
            )]) }),
        ),
        vec![
            call("When.then", json!({ "statement": a_null })),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("a") }),
            ),
        ],
    )
}

#[test]
fn a_comparison_of_a_null_drops_what_it_is_given_where_that_is_a_scalar() {
    // `null != (f != null).min()` is a null whatever it is given, so the comparison of a column
    // with a null that the aggregate holds is not met: Polars allows these keys, as it allows
    // `null != f.min()`.
    let given = || {
        col_then(
            "f",
            vec![compared("Expr.ne", null()), call("Expr.min", json!({}))],
        )
    };
    let keys = [
        condition_of_a_null_compared_with(given()),
        condition_of_a_null_compared_with(col_then("f", vec![call("Expr.min", json!({}))])),
        col_then(
            "a",
            vec![compared(
                "Expr.eq",
                expression_from(
                    call("polars.lit", json!({ "value": { "boolean": null } })),
                    vec![compared("Expr.ne", given())],
                ),
            )],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), None, "key {at}");
    }
}

#[test]
fn a_comparison_of_a_null_drops_nothing_that_is_more_than_a_scalar() {
    // The value it is given that is a column, or compares one with a null, leaves a null where a
    // column was, which Polars refuses as not elementwise; so is a condition whose predicate
    // compares a column with a null.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let a_null = null();
    let keys = [
        condition_of_a_null_compared_with(col_then("f", vec![compared("Expr.ne", null())])),
        condition_of_a_null_compared_with(column_argument("f")),
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![col_then(
                    "f",
                    vec![compared("Expr.ne", null())],
                )]) }),
            ),
            vec![
                call("When.then", json!({ "statement": a_null })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument("a") }),
                ),
            ],
        ),
    ];
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(joined_on(key), rule, "key {at}");
    }
}

/// `null > h`, a comparison that leaves a null where a column was.
fn a_null_compared_with_a_column_root() -> Vec<Value> {
    vec![compared("Expr.gt", column_argument("h"))]
}

#[test]
fn a_comparison_with_a_null_that_follows_a_scalar_drops_a_null_compared_before_it() {
    // `(null > h).last() >= null`: the comparison with a null follows a scalar, which it drops
    // with what that value holds, so `null > h` is not met and Polars allows the key, as it does
    // with a subtraction after it.
    let key = |methods: Vec<Value>| {
        let mut all = a_null_compared_with_a_column_root();
        all.extend(methods);
        all
    };
    let keys = [
        key(vec![
            call("Expr.last", json!({})),
            compared("Expr.ge", null()),
            compared("Expr.sub", column_argument("k")),
        ]),
        key(vec![
            call("Expr.last", json!({})),
            compared("Expr.ge", null()),
            compared("Expr.add", column_argument("k")),
        ]),
    ];
    for (at, methods) in keys.into_iter().enumerate() {
        let key = expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            methods,
        );
        assert_eq!(joined_on(key), None, "key {at}");
    }
}

#[test]
fn a_comparison_with_a_null_drops_a_null_compared_before_it_only_where_it_follows_a_scalar() {
    // Without the `.last()` the comparison follows `null > h`, which is not a scalar, so
    // no value is dropped, and with the `.last()` but no comparison with a null after it no value
    // drops it either.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let keys = [
        vec![
            compared("Expr.ge", null()),
            compared("Expr.sub", column_argument("k")),
        ],
        vec![
            call("Expr.last", json!({})),
            compared("Expr.sub", column_argument("k")),
        ],
    ];
    for (at, methods) in keys.into_iter().enumerate() {
        let mut all = a_null_compared_with_a_column_root();
        all.extend(methods);
        let key = expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            all,
        );
        assert_eq!(joined_on(key), rule, "key {at}");
    }
}

#[test]
fn a_comparison_given_a_null_drops_the_aggregate_it_follows_after_an_earlier_fold() {
    // `null < true`, `.last()`, `!= null`, `.is_not_null()` and `!= f` is a key
    // Polars allows: the first comparison folds into a null, and the one that is
    // given a null drops the aggregate before it, as the first would have, and what
    // follows is a literal that a column is compared with. Without the comparison
    // with a null the aggregate stays, and Polars refuses the key, as it refuses
    // one that ends at the aggregate beside the column.
    let rule = Some(RefusalSource::Rule(Rule::KeyIsElementwise));
    let key = |dropped: bool, test: &str| {
        let mut methods = vec![
            compared(
                "Expr.lt",
                expression_from(
                    call("polars.lit", json!({ "value": { "boolean": true } })),
                    vec![],
                ),
            ),
            call("Expr.last", json!({})),
        ];
        if dropped {
            methods.push(compared("Expr.ne", null()));
        }
        methods.push(call(test, json!({})));
        methods.push(compared("Expr.ne", column_argument("f")));
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            methods,
        )
    };
    for test in ["Expr.is_not_null", "Expr.is_null"] {
        assert_eq!(joined_on(key(true, test)), None, "{test}");
        assert_eq!(joined_on(key(false, test)), rule, "{test} without the null");
    }
}

#[test]
fn a_column_compared_with_the_null_that_a_dropping_comparison_gives_is_left_to_a_limit() {
    // Polars refuses `null < true`, `.last()`, `!= null`, `!= f` as not
    // elementwise, for a column compared with the null that the fold gave. The
    // walk allows it: the comparison given a null drops the aggregate, and a
    // comparison with what an earlier one folded is left to the limit
    // `a-null-comparison-in-a-key`, which excuses the difference. A later
    // tightening of the rule turns this test, and the kept case of the limit
    // that says the same, over.
    let key = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        vec![
            compared(
                "Expr.lt",
                expression_from(
                    call("polars.lit", json!({ "value": { "boolean": true } })),
                    vec![],
                ),
            ),
            call("Expr.last", json!({})),
            compared("Expr.ne", null()),
            compared("Expr.ne", column_argument("f")),
        ],
    );
    assert_eq!(joined_on(key), None);
}

#[test]
fn a_call_refused_without_the_dtype_of_an_argument_says_so() {
    // `b.sub(1)` takes a string and a numeric literal that is given no dtype, which the walk
    // cannot say the dtype of: the subtraction is refused for any dtype the
    // literal might take, and the reason is Polars' for one of them. `b.sub(a)`
    // is refused with every dtype known.
    let select = |argument: Value| {
        walk_of(
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then("b", vec![compared("Expr.sub", argument)])]) }),
        )
    };
    let literal = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![],
    );
    let blind = select(literal);
    let refusal = blind
        .refusal()
        .expect("a string minus a numeric literal is refused");
    assert!(refusal.argument_unknown());
    let known = select(column_argument("a"));
    let refusal = known.refusal().expect("a string minus a column is refused");
    assert!(!refusal.argument_unknown());
}

#[test]
fn a_comparison_of_an_aggregate_with_a_null_is_no_comparison_of_a_column() {
    // `f.first() == null` is a scalar, and what is compared with it is a column
    // compared with a value that is not null.
    let key = col_then(
        "b",
        vec![compared(
            "Expr.le",
            col_then(
                "a",
                vec![
                    call("Expr.first", json!({})),
                    compared("Expr.eq", null()),
                    compared("Expr.gt", column_argument("f")),
                ],
            ),
        )],
    );
    assert_eq!(joined_on(key), None);
}

#[test]
fn a_condition_whose_values_are_one_expression_has_the_result_length_of_that_expression() {
    // Polars simplifies `when(p).then(1).otherwise(1)` to `1`, and drops the
    // predicate, whatever it gives: the condition is a scalar, so a window that
    // joins after it is not known to give a list.
    let literal = || {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": 1 }, "dtype": { "dtype": "UInt64" } }),
            ),
            vec![],
        )
    };
    let condition = |otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": literal() })),
                call("Then.otherwise", json!({ "statement": otherwise })),
                call(
                    "Expr.over",
                    json!({
                        "partition_by": many(vec![column_argument("k")]),
                        "mapping_strategy": { "choice": "join" },
                    }),
                ),
            ],
        )
    };
    let insertion_points = |otherwise: Value| {
        let walk = walk_of(
            "LazyFrame.select",
            json!({ "exprs": many(vec![condition(otherwise)]) }),
        );
        expression_at(&walk, &item("exprs", 0)).insertion_points()
    };
    // One expression twice: a scalar.
    assert_eq!(insertion_points(literal()).last(), Some(&None));
    // Two values: a value for each row, as the predicate is, and a list.
    let other = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": 2 }, "dtype": { "dtype": "UInt64" } }),
        ),
        vec![],
    );
    let many_values = insertion_points(other);
    assert!(matches!(many_values.last(), Some(Some(_))));
}

#[test]
fn a_condition_with_a_refused_predicate_gives_a_location_that_is_not_known() {
    // The shape of a condition is that of its parts, and a predicate that is
    // refused has none, so a window that joins after it is not known to give a
    // list.
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(
                call("polars.lit", json!({ "value": { "string": "1d" } })),
                vec![call("Expr.dt.month_start", json!({}))],
            )]) }),
        ),
        vec![
            call(
                "When.then",
                json!({ "statement": col_then("f", vec![call("Expr.len", json!({}))]) }),
            ),
            call(
                "Then.otherwise",
                json!({ "statement": col_then("b", vec![call("Expr.len", json!({}))]) }),
            ),
            call(
                "Expr.over",
                json!({
                    "partition_by": many(vec![column_argument("k")]),
                    "mapping_strategy": { "choice": "join" },
                }),
            ),
        ],
    );
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![condition]) }),
    );
    let item = expression_at(&walk, &item("exprs", 0));
    assert_eq!(item.insertion_points().last(), Some(&None));
}

#[test]
fn the_values_of_a_condition_need_be_boolean_in_a_filter_only_where_it_ends_the_predicate() {
    let condition = |methods: Vec<Value>| {
        let mut all = vec![
            call("When.then", json!({ "statement": column_argument("b") })),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("b") }),
            ),
        ];
        all.extend(methods);
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            all,
        )
    };
    // A string is no predicate where the condition is the predicate.
    let ends = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![condition(vec![])]) }),
    );
    let refusal = ends.refusal().expect("a string is no predicate");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    // A test for a null goes on from it, and gives the Boolean.
    let goes_on = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![condition(vec![call("Expr.is_null", json!({}))])]) }),
    );
    assert_eq!(goes_on.refusal(), None);
}

#[test]
fn a_join_key_that_holds_a_scalar_beside_a_column_is_refused_by_a_rule() {
    let key = col_then(
        "k",
        vec![call(
            "Expr.sub",
            json!({ "other": col_then("a", vec![call("Expr.sum", json!({}))]) }),
        )],
    );
    let walk = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![key]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    let refusal = walk.refusal().expect("a key that is not elementwise");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::KeyIsElementwise)
    );
    assert_eq!(refusal.location().path(), item("left_on", 0).as_slice());

    // A key that is wholly a scalar is the whole key.
    let whole = col_then("k", vec![call("Expr.sum", json!({}))]);
    let accepted = walk_of(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![whole]),
            "right_on": many(vec![column_argument("rk")]),
        }),
    );
    assert_eq!(accepted.refusal(), None);
}

#[test]
fn a_call_that_may_not_be_where_it_is_is_the_first_refusal_and_stops_its_expression() {
    // A string has no running sum.
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![col_then(
            "b",
            vec![
                call("Expr.cum_sum", json!({})),
                call("Expr.is_null", json!({})),
            ],
        )]) }),
    );
    let refusal = walk.refusal().expect("refused");
    assert!(!refusal.at_end());
    assert_eq!(
        refusal.location().path(),
        [parameter("exprs"), Segment::Item(0), Segment::Method(0)]
    );
    let item = expression_at(&walk, &item("exprs", 0));
    assert!(item.calls()[1].verdict().is_some_and(|v| !v.is_allowed()));
    // No question is asked after a refused call.
    assert!(item.calls()[2].verdict().is_none());
    assert_eq!(item.insertion_points()[1..], [None, None]);
}

/// The expression argument whose root is the connected input `name` and whose methods are `then`.
fn from_input(name: &str, then: Vec<Value>) -> Value {
    expression_from(json!({ "input": name }), then)
}

#[test]
fn an_expression_whose_root_is_a_connected_value_is_walked_as_a_literal_of_its_dtype() {
    // A connected value is run as a literal of its dtype, so what is true of
    // `lit` of an integer is true of it: it is a scalar, and its null test is a
    // Boolean scalar.
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![from_input(
            "cutoff",
            vec![call("Expr.is_null", json!({}))],
        )]) }),
    );
    assert_eq!(walk.not_known(), None);
    assert_eq!(walk.refusal(), None);
    let walked = expression_at(&walk, &item("exprs", 0));
    let select = Context::step(Outer::Select);
    assert_eq!(walked.calls()[0].follows(), Some(After::Root));
    assert!(walked.calls()[0].verdict().is_some_and(|v| v.is_allowed()));
    assert_eq!(
        walked.insertion_points(),
        vec![
            at(select, after(Representative::Int64, ResultLength::Scalar)),
            at(select, after(Representative::Boolean, ResultLength::Scalar)),
        ]
    );
    assert_eq!(walked.ending(), Some(&Ending::Allowed));
}

#[test]
fn a_connected_list_gives_a_count_of_values_of_its_own() {
    // A list that another table gives is as long as that table, not as long as this one: it is a
    // count of values of its dtype that the data decide, and no more is known of it.
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![from_input("holidays", vec![])]) }),
    );
    assert_eq!(walk.not_known(), None);
    assert_eq!(walk.refusal(), None);
    let walked = expression_at(&walk, &item("exprs", 0));
    assert_eq!(
        walked.insertion_points(),
        vec![at(
            Context::step(Outer::Select),
            after(Representative::Int64, ResultLength::Counted)
        )]
    );
    assert_eq!(walked.count(), Some(Count::NotKnown));
}

/// The step that adds the column `day` from `expression`.
fn adding_day(expression: Value) -> Walk {
    walk_of(
        "LazyFrame.with_columns",
        json!({ "named_exprs": named(vec![("day", expression)]) }),
    )
}

#[test]
fn a_connected_list_is_refused_where_the_rows_of_the_table_are_needed() {
    let walk = adding_day(from_input("holidays", vec![]));
    let refusal = walk.refusal().expect("a connected list is not the rows");
    assert!(refusal.at_end());
    let said = refusal.refusal().reason();
    assert!(
        said.contains("A connected list") && said.contains("a column of another table"),
        "{said}"
    );
    // The same of an expression that goes on from the list and still gives a count of its values.
    let sorted = adding_day(from_input("holidays", vec![call("Expr.sort", json!({}))]));
    let said = sorted.refusal().expect("a refusal").refusal().reason();
    assert!(said.contains("a column of another table"), "{said}");
}

#[test]
fn a_connected_list_is_not_broadcast_with_the_rows_of_the_table() {
    // Two values are not the three rows they would be added to, whatever the lengths are.
    let walk = adding_day(col_then(
        "a",
        vec![call(
            "Expr.add",
            json!({ "other": from_input("holidays", vec![]) }),
        )],
    ));
    assert_eq!(
        walk.refusal().expect("a refusal").refusal().source(),
        RefusalSource::Rule(Rule::ValuesMeetInCount)
    );
}

/// What a refusal says, with its rule where a rule refused.
fn refused_with(walk: &Walk) -> (RefusalSource, String) {
    let refusal = walk.refusal().expect("a refusal").refusal();
    (refusal.source(), refusal.reason().to_owned())
}

/// Whether the words of a refusal say the list is the values of another table.
fn says_another_table(said: &str) -> bool {
    said.contains("A connected list is a column of another table")
}

#[test]
fn a_connected_list_that_is_broadcast_with_the_rows_is_refused_in_words_that_say_whose_values_it_has()
 {
    let holidays = || from_input("holidays", vec![]);
    let select = |items: Vec<Value>| walk_of("LazyFrame.select", json!({ "exprs": many(items) }));
    let cases: Vec<(&str, Walk)> = vec![
        (
            "a column and a list added",
            adding_day(col_then(
                "a",
                vec![call("Expr.add", json!({ "other": holidays() }))],
            )),
        ),
        (
            "a list and a column added",
            adding_day(from_input(
                "holidays",
                vec![call("Expr.add", json!({ "other": column_argument("a") }))],
            )),
        ),
        (
            "a list as the value of a condition on a column",
            adding_day(expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column_argument("f")]) }),
                ),
                vec![call("When.then", json!({ "statement": holidays() }))],
            )),
        ),
        (
            "a list as a bound of a column",
            adding_day(col_then(
                "a",
                vec![call("Expr.clip", json!({ "lower_bound": holidays() }))],
            )),
        ),
        (
            "a list and a column selected",
            select(vec![holidays(), column_argument("a")]),
        ),
        (
            "a column and a list selected",
            select(vec![column_argument("a"), holidays()]),
        ),
    ];
    for (name, walk) in cases {
        let (source, said) = refused_with(&walk);
        assert_eq!(
            source,
            RefusalSource::Rule(Rule::ValuesMeetInCount),
            "{name}"
        );
        assert!(says_another_table(&said), "{name}: {said}");
    }
}

#[test]
fn a_refusal_of_a_connected_list_that_is_not_about_counts_does_not_say_whose_values_it_has() {
    // A list of integers is no predicate: the rule that a filter takes a Boolean says so, and a
    // count has no part in it.
    let predicate = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![from_input("holidays", vec![])]) }),
    );
    let (source, said) = refused_with(&predicate);
    assert_eq!(source, RefusalSource::Rule(Rule::FilterPredicateIsBoolean));
    assert!(!says_another_table(&said), "{said}");
    // The same of a method Polars refuses the dtype of, where the list stands as the receiver.
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![from_input(
            "holidays",
            vec![call("Expr.str.to_uppercase", json!({}))],
        )]) }),
    );
    let (_, said) = refused_with(&walk);
    assert!(!says_another_table(&said), "{said}");
}

#[test]
fn uses_that_take_a_count_of_values_stay_allowed_for_a_connected_list() {
    // The values of a list are looked up, counted or aggregated: none needs as many as the rows.
    let membership = adding_day(col_then(
        "a",
        vec![call(
            "Expr.is_in",
            json!({ "other": from_input("holidays", vec![]) }),
        )],
    ));
    assert_eq!(membership.refusal(), None);
    assert_eq!(membership.not_known(), None);
    let filtered = walk_of(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![col_then(
            "a",
            vec![call("Expr.is_in", json!({ "other": from_input("holidays", vec![]) }))],
        )]) }),
    );
    assert_eq!(filtered.refusal(), None);
    // The length of the list, and an aggregate of it, are scalars: each is added to every row.
    for method in ["Expr.len", "Expr.sum"] {
        let walk = adding_day(from_input("holidays", vec![call(method, json!({}))]));
        assert_eq!(walk.refusal(), None, "{method}");
        let walked = expression_at(&walk, &[parameter("named_exprs"), Segment::Value(0)]);
        assert_eq!(
            walked
                .insertion_points()
                .last()
                .copied()
                .flatten()
                .map(|insertion_point| insertion_point.after()),
            Some(after(
                if method == "Expr.len" {
                    Representative::UInt32
                } else {
                    Representative::Int64
                },
                ResultLength::Scalar
            )),
            "{method}"
        );
    }
}

#[test]
fn a_connected_input_is_held_to_what_a_context_needs_of_the_dtype_it_gives() {
    // A filter's predicate is a Boolean, which a rule decides from the dtype.
    let predicate = |name: &str| {
        walk_of(
            "LazyFrame.filter",
            json!({ "predicates": many(vec![from_input(name, vec![])]) }),
        )
    };
    let boolean = predicate("on");
    assert_eq!(boolean.refusal(), None);
    assert_eq!(
        expression_at(&boolean, &item("predicates", 0)).ending(),
        Some(&Ending::Allowed)
    );
    let integer = predicate("cutoff");
    let refusal = integer.refusal().expect("an integer is no predicate");
    assert!(refusal.at_end());
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
}

#[test]
fn an_input_that_is_not_connected_leaves_what_follows_it_not_known() {
    let walk = walk_of(
        "LazyFrame.select",
        json!({ "exprs": many(vec![from_input(
            "missing",
            vec![call("Expr.is_null", json!({}))],
        )]) }),
    );
    assert_eq!(
        walk.not_known(),
        Some("step \"s\", exprs item 1: no connected input is named \"missing\"")
    );
    let walked = expression_at(&walk, &item("exprs", 0));
    assert_eq!(walked.insertion_points(), vec![None, None]);
}

#[test]
fn and_and_or_given_no_operand_are_refused_after_a_float_as_they_are_with_one() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    // Polars lets them through with none, but a step always gives one, so they are judged with
    // one: after a float no operand suits, and after an integer or a Boolean one does.
    let table = schema([
        ("x", Dtype::Float64),
        ("a", Dtype::Int64),
        ("f", Dtype::Boolean),
    ]);
    for id in ["Expr.and_", "Expr.or_"] {
        let refused = |column: &str| {
            let document = document_of(
                "LazyFrame.select",
                json!({ "exprs": many(vec![col_then(column, vec![call(id, json!({}))])]) }),
            );
            document.steps()[0]
                .walk(
                    0,
                    &table,
                    &inputs().facts(context.engine, context.request),
                    context.questions(),
                )
                .expect("the fixture supplies schema and questions")
                .refusal()
                .is_some()
        };
        assert!(refused("x"), "{id} after a float");
        assert!(!refused("a"), "{id} after an integer");
        assert!(!refused("f"), "{id} after a Boolean");
    }
}
