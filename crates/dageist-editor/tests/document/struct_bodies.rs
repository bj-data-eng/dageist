//! What the walk says of the items of `struct.eval` and `struct.with_fields` and of `field`: the
//! fields that each call gives, and the rules that refuse `field` outside a struct body and in a
//! body of elements, a column, `len()` or a window beside a `Struct` that may not have one value
//! for each row, an item beside a literal `Struct` in a group that is no literal, a `Struct` body
//! that would lose its dtype over no group, one after a field of a `Struct` of one value in a
//! group, `cumulative_eval` after such a field, another number of values and a name given twice.
//!
//! The table holds `s` (a `Struct` of `x`, an `Int64`, and `y`, a `String`), `a` and `k` (`Int64`),
//! `l` (a `List` of `Int64`), `t` (a `Datetime` without a zone), `f` (a `Boolean`) and `u` (a
//! `Struct` of `inner`, a `Struct` of `x`, an `Int64`). Every expected value is worked
//! out by hand from what Python Polars 2.2.0 does with such a table and from the rules of the
//! catalogue, not read from a run.

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from, grouping,
    integer_literal, many, named, schema, step, string_literal,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
    polars::RangeCount,
};
use serde_json::{Value, json};

fn structs(fields: &[(&str, Dtype)]) -> Dtype {
    Dtype::Struct(
        fields
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
}

fn source() -> Schema {
    schema([
        ("s", structs(&[("x", Dtype::Int64), ("y", Dtype::String)])),
        ("a", Dtype::Int64),
        ("k", Dtype::Int64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        ("t", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("f", Dtype::Boolean),
        ("u", structs(&[("inner", structs(&[("x", Dtype::Int64)]))])),
    ])
}

fn walk_of(held: Value) -> Walk {
    walk_of_document(&document(vec![held]))
}

fn walk_of_document(written: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let document = Document::read(written, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

fn selected(item: Value) -> Walk {
    walk_of(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    ))
}

fn aggregated(item: Value) -> Walk {
    walk_of(grouping(
        "g",
        json!({ "by": many(vec![column_argument("k")]) }),
        vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    ))
}

/// `rolling` over windows of one day of `t`, with `item` as its aggregate.
fn rolled(item: Value) -> Walk {
    walk_of(json!({
        "id": "r",
        "call": call(
            "LazyFrame.rolling",
            json!({ "index_column": { "columns": ["t"] }, "period": { "duration": "1d" } }),
        ),
        "methods": [call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    }))
}

/// `expression` over the windows of `Expr.rolling` of one day of `t`.
fn rolling(expression: Value) -> Value {
    then(
        expression,
        vec![call(
            "Expr.rolling",
            json!({ "index_column": { "columns": ["t"] }, "period": { "duration": "1d" } }),
        )],
    )
}

fn struct_of(items: Vec<Value>) -> Value {
    root(call("polars.struct", json!({ "exprs": many(items) })))
}

fn first(expression: Value) -> Value {
    then(expression, vec![bare("Expr.first")])
}

fn field_of(names: &[&str]) -> Value {
    let names: Vec<Value> = names.iter().map(|name| json!({ "field": name })).collect();
    call("polars.field", json!({ "name": { "list": names } }))
}

fn field(name: &str) -> Value {
    expression_from(field_of(&[name]), Vec::new())
}

fn root(root: Value) -> Value {
    expression_from(root, Vec::new())
}

fn then(mut expression: Value, more: Vec<Value>) -> Value {
    expression["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .extend(more);
    expression
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

fn eval(receiver: Value, items: Vec<Value>) -> Value {
    then(
        receiver,
        vec![call("Expr.struct.eval", json!({ "exprs": many(items) }))],
    )
}

fn with_fields(receiver: Value, items: Vec<(&str, Value)>) -> Value {
    then(
        receiver,
        vec![call(
            "Expr.struct.with_fields",
            json!({ "named_exprs": named(items) }),
        )],
    )
}

fn s() -> Value {
    column_argument("s")
}

/// A `Struct` of one literal value `x`, which Polars holds as a literal.
fn literal_struct() -> Value {
    root(call(
        "polars.struct",
        json!({ "exprs": many(vec![then(
            integer_literal(1),
            vec![call("Expr.alias", json!({ "name": { "string": "x" } }))],
        )]) }),
    ))
}

fn over(expression: Value) -> Value {
    then(
        expression,
        vec![call(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("k")]) }),
        )],
    )
}

/// A window of `lit(1)` over `partition_by`, which names no column.
fn window_of(partition_by: Value) -> Value {
    then(
        integer_literal(1),
        vec![call(
            "Expr.over",
            json!({ "partition_by": many(vec![partition_by]) }),
        )],
    )
}

/// The dtype that the walk says the last call of the first item of a select gives.
fn given(walk: &Walk) -> Dtype {
    assert_eq!(walk.refusal(), None);
    assert_eq!(walk.not_known(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .expect("the item")
        .calls()
        .last()
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .expect("a dtype")
        .clone()
}

fn refused_by(walk: &Walk) -> Option<RefusalSource> {
    walk.refusal().map(|refusal| refusal.refusal().source())
}

fn rule(rule: Rule) -> Option<RefusalSource> {
    Some(RefusalSource::Rule(rule))
}

#[test]
fn a_struct_body_gives_the_struct_of_its_items() {
    let int = Dtype::Int64;
    let string = Dtype::String;
    // Each item reads the fields as they came in, so `x` and `y` change places.
    let swapped = with_fields(
        s(),
        vec![("y", field("x")), ("a", field("x")), ("x", field("y"))],
    );
    assert_eq!(
        given(&selected(swapped)),
        structs(&[
            ("x", string.clone()),
            ("y", int.clone()),
            ("a", int.clone())
        ])
    );
    let chosen = eval(s(), vec![field("y"), column_argument("a")]);
    assert_eq!(
        given(&selected(chosen)),
        structs(&[("y", string.clone()), ("a", int.clone())])
    );
    let several = eval(s(), vec![root(field_of(&["y", "x"]))]);
    assert_eq!(
        given(&selected(several)),
        structs(&[("y", string.clone()), ("x", int.clone())])
    );
    let none = eval(s(), vec![root(field_of(&[]))]);
    assert_eq!(given(&selected(none)), structs(&[]));
    // `len()` and a column beside a column of structs have one value for each row.
    let rows = eval(s(), vec![root(bare("polars.len")), column_argument("a")]);
    assert_eq!(
        given(&selected(rows)),
        structs(&[("len", Dtype::UInt32), ("a", int)])
    );
}

#[test]
fn field_outside_a_struct_body_is_refused() {
    for held in [field("x"), root(field_of(&[]))] {
        let walk = selected(held.clone());
        assert_eq!(
            refused_by(&walk),
            rule(Rule::FieldStandsInAStructBody),
            "{held}"
        );
    }
    let walk = selected(eval(s(), vec![field("z")]));
    assert_eq!(refused_by(&walk), rule(Rule::FieldIsOfTheStruct));
}

#[test]
fn field_in_a_body_of_elements_inside_a_struct_body_is_refused() {
    let element_field = || {
        then(
            root(bare("polars.element")),
            vec![call("Expr.add", json!({ "other": field("x") }))],
        )
    };
    let last = || then(element_field(), vec![bare("Expr.last")]);
    let list = |method: &str, parameter: &str, body: Value| {
        let mut arguments = serde_json::Map::new();
        arguments.insert(parameter.to_owned(), body);
        then(
            column_argument("l"),
            vec![call(method, Value::Object(arguments))],
        )
    };
    let array = |method: &str, body: Value| {
        then(
            column_argument("l"),
            vec![
                call("Expr.list.to_array", json!({ "width": { "integer": 2 } })),
                call(method, json!({ "expr": body })),
            ],
        )
    };
    let held = [
        (
            "Expr.list.agg",
            list("Expr.list.agg", "expr", element_field()),
        ),
        (
            "Expr.list.eval",
            list("Expr.list.eval", "expr", element_field()),
        ),
        (
            "Expr.list.filter",
            list(
                "Expr.list.filter",
                "predicate",
                then(element_field(), vec![bare("Expr.is_null")]),
            ),
        ),
        ("Expr.arr.agg", array("Expr.arr.agg", element_field())),
        ("Expr.arr.eval", array("Expr.arr.eval", element_field())),
        (
            "Expr.cumulative_eval",
            list("Expr.cumulative_eval", "expr", last()),
        ),
    ];
    // Each entry that holds a body of elements is asked here.
    let entries: Vec<&str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry
                .body_parameter()
                .is_some_and(|(_, body)| body.is_over_elements())
        })
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(entries.len(), held.len(), "{entries:?}");
    for (entry, body) in held {
        assert!(entries.contains(&entry), "{entry}");
        let walk = selected(eval(s(), vec![body]));
        assert_eq!(
            refused_by(&walk),
            rule(Rule::FieldStandsInNoElementBody),
            "{entry}"
        );
    }
}

#[test]
fn a_column_len_or_window_beside_a_struct_of_other_values_is_refused() {
    let receivers = [
        literal_struct(),
        then(s(), vec![bare("Expr.first")]),
        then(
            s(),
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        ),
    ];
    let items = [
        column_argument("a"),
        then(column_argument("a"), vec![bare("Expr.sum")]),
        root(bare("polars.len")),
        then(window_of(integer_literal(1)), vec![bare("Expr.sum")]),
        then(window_of(field("x")), vec![bare("Expr.sum")]),
    ];
    for receiver in receivers {
        for item in &items {
            let held = eval(receiver.clone(), vec![field("x"), item.clone()]);
            let walk = selected(held.clone());
            assert_eq!(
                refused_by(&walk),
                rule(Rule::StructBodyMeetsTheRows),
                "{held}"
            );
            let path = [
                Segment::Parameter("exprs".to_owned()),
                Segment::Item(0),
                Segment::Method(
                    receiver["expression"]["methods"]
                        .as_array()
                        .map_or(0, Vec::len),
                ),
                Segment::Parameter("exprs".to_owned()),
                Segment::Item(1),
            ];
            let at = walk.refusal().expect("a refusal").location().path();
            assert_eq!(at, path, "{held}");
        }
        // The fields and literals are read.
        let held = eval(receiver.clone(), vec![field("x")]);
        assert_eq!(selected(held.clone()).refusal(), None, "{held}");
    }
}

#[test]
fn an_item_beside_a_literal_struct_in_a_group_is_a_literal() {
    let refused = [
        then(field("x"), vec![bare("Expr.sum")]),
        then(
            field("x"),
            vec![call(
                "Expr.gather",
                json!({ "indices": integer_literal(0) }),
            )],
        ),
        then(field("x"), vec![bare("Expr.cum_sum")]),
        then(integer_literal(1), vec![bare("Expr.sum")]),
    ];
    for item in refused {
        let held = eval(literal_struct(), vec![item]);
        for walk in [aggregated(held.clone()), selected(over(held.clone()))] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::LiteralStructInAGroupTakesLiterals),
                "{held}"
            );
        }
        // No group evaluates it in a `select`.
        assert_ne!(
            refused_by(&selected(held.clone())),
            rule(Rule::LiteralStructInAGroupTakesLiterals),
            "{held}"
        );
    }
    let taken = eval(
        literal_struct(),
        vec![then(
            field("x"),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        )],
    );
    assert_eq!(aggregated(taken.clone()).refusal(), None);
    assert_eq!(selected(over(taken)).refusal(), None);
    // A struct that an aggregation gives is no literal.
    let first = then(s(), vec![bare("Expr.first")]);
    let summed = eval(first, vec![then(field("x"), vec![bare("Expr.sum")])]);
    assert_eq!(aggregated(summed).refusal(), None);
}

#[test]
fn an_item_of_another_number_of_values_and_a_name_given_twice_are_refused() {
    for item in [
        then(
            field("x"),
            vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
        ),
        then(field("x"), vec![bare("Expr.drop_nulls")]),
        then(
            field("x"),
            vec![call(
                "Expr.filter",
                json!({ "predicates": many(vec![then(
                    column_argument("a"),
                    vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
                )]) }),
            )],
        ),
    ] {
        let walk = selected(eval(s(), vec![item.clone()]));
        assert_eq!(refused_by(&walk), rule(Rule::ValuesMeetInCount), "{item}");
    }
    for held in [
        eval(s(), vec![field("x"), field("x")]),
        eval(s(), vec![integer_literal(1), integer_literal(2)]),
        eval(s(), vec![root(field_of(&["x", "y"])), field("x")]),
        with_fields(s(), vec![("z", field("x")), ("z", field("y"))]),
    ] {
        let walk = selected(held.clone());
        assert_eq!(
            refused_by(&walk),
            rule(Rule::FieldNamesFitTheStruct),
            "{held}"
        );
    }
}

#[test]
fn a_struct_body_in_a_body_that_it_leaves_constant_or_of_no_dtype_is_refused() {
    let constant = eval(literal_struct(), vec![field("x")]);
    let in_a_list = then(
        column_argument("l"),
        vec![call("Expr.list.agg", json!({ "expr": constant }))],
    );
    assert_eq!(
        refused_by(&selected(in_a_list)),
        rule(Rule::AggregatedBodyIsNoConstant)
    );
    let of_the_element = then(
        eval(
            root(call(
                "polars.struct",
                json!({ "exprs": many(vec![root(bare("polars.element"))]) }),
            )),
            vec![root(field_of(&[]))],
        ),
        vec![bare("Expr.last")],
    );
    let accumulated = then(
        column_argument("a"),
        vec![call(
            "Expr.cumulative_eval",
            json!({ "expr": of_the_element }),
        )],
    );
    assert_eq!(
        refused_by(&selected(accumulated)),
        rule(Rule::CumulativeEvalBodyKeepsItsDtype)
    );
    // Each call of these bodies but the struct body keeps its dtype. On a column of nulls alone,
    // Polars gives `Null` in place of the planned `Struct`.
    let element = || root(bare("polars.element"));
    let of_elements = || {
        root(call(
            "polars.struct",
            json!({ "exprs": many(vec![element()]) }),
        ))
    };
    let summed = || then(element(), vec![bare("Expr.sum")]);
    for held in [
        eval(of_elements(), vec![summed()]),
        with_fields(of_elements(), vec![("z", summed())]),
    ] {
        let accumulated = then(
            column_argument("a"),
            vec![call(
                "Expr.cumulative_eval",
                json!({ "expr": then(held.clone(), vec![bare("Expr.last")]) }),
            )],
        );
        assert_eq!(
            refused_by(&selected(accumulated)),
            rule(Rule::CumulativeEvalBodyKeepsItsDtype),
            "{held}"
        );
    }
}

#[test]
fn an_item_keeps_the_time_unit_of_what_it_gives() {
    let cast = call(
        "Expr.cast",
        json!({ "dtype": { "dtype": "Datetime(time_unit='us', time_zone=None)" } }),
    );
    let in_milliseconds = call(
        "Expr.dt.cast_time_unit",
        json!({ "time_unit": { "choice": "ms" } }),
    );
    let item = then(field("x"), vec![cast, in_milliseconds]);
    assert_eq!(
        given(&selected(eval(s(), vec![item]))),
        structs(&[("x", Dtype::Datetime(TimeUnit::Milliseconds, None))])
    );
}

#[test]
fn arg_sort_by_of_a_field_needs_an_alias_in_a_struct_body() {
    let sorted = |key: Value| root(call("polars.arg_sort_by", json!({ "exprs": key })));
    let walk = selected(eval(s(), vec![sorted(field("x"))]));
    assert_eq!(refused_by(&walk), rule(Rule::ArgSortByNamesItsFirstKey));
    let named = then(
        field("x"),
        vec![call("Expr.alias", json!({ "name": { "string": "x" } }))],
    );
    assert_eq!(selected(eval(s(), vec![sorted(named)])).refusal(), None);
}

#[test]
fn a_struct_body_that_would_lose_its_dtype_over_no_group_is_refused() {
    let lost = rule(Rule::StructBodyKeepsItsDtypeOverNoGroup);
    // One value for each group beside a struct of one value for each row.
    let scalars = [
        then(field("x"), vec![bare("Expr.sum")]),
        then(field("x"), vec![bare("Expr.first")]),
        root(bare("polars.len")),
        then(column_argument("a"), vec![bare("Expr.sum")]),
    ];
    for item in scalars {
        let held = eval(s(), vec![item]);
        for (context, walk) in [
            ("agg", aggregated(held.clone())),
            ("rolling", rolled(held.clone())),
            ("Expr.rolling", selected(rolling(held.clone()))),
        ] {
            assert_eq!(refused_by(&walk), lost, "{context}: {held}");
        }
        // No group evaluates it in a `select`, and a window of the table evaluates no empty
        // table. The windows of an `Expr.rolling` in it can each be empty.
        assert_eq!(selected(held.clone()).refusal(), None, "{held}");
        assert_eq!(selected(over(held.clone())).refusal(), None, "{held}");
        let in_a_window = selected(over(rolling(held.clone())));
        assert_eq!(refused_by(&in_a_window), lost, "{held}");
    }
    // An aggregation inside an elementwise item leaves one value for each row. Polars keeps the
    // dtype in `agg`, and not where the groups of a `rolling` overlap.
    let shares = eval(
        s(),
        vec![then(
            field("x"),
            vec![call(
                "Expr.truediv",
                json!({ "other": then(field("x"), vec![bare("Expr.sum")]) }),
            )],
        )],
    );
    assert_eq!(aggregated(shares.clone()).refusal(), None);
    assert_eq!(refused_by(&rolled(shares)), lost);
    let sorted = eval(s(), vec![then(field("x"), vec![bare("Expr.sort")])]);
    assert_eq!(aggregated(sorted.clone()).refusal(), None);
    assert_eq!(refused_by(&rolled(sorted)), lost);
    let added = eval(
        s(),
        vec![then(
            field("x"),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        )],
    );
    assert_eq!(rolled(added.clone()).refusal(), None);
    assert_eq!(selected(rolling(added)).refusal(), None);
}

/// `predicate` of `having` in a group by `k`.
fn having(predicate: Value) -> Walk {
    walk_of(grouping(
        "g",
        json!({ "by": many(vec![column_argument("k")]) }),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            call("LazyGroupBy.len", json!({})),
        ],
    ))
}

/// `item` as an aggregate of `group_by_dynamic` over windows of one day of `t`.
fn over_time(item: Value) -> Walk {
    walk_of(json!({
        "id": "d",
        "call": call(
            "LazyFrame.group_by_dynamic",
            json!({ "index_column": { "columns": ["t"] }, "every": { "duration": "1d" } }),
        ),
        "methods": [call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
    }))
}

/// A pivot of the values of `s` over those of `k`, whose aggregate is `aggregate`.
fn pivoted(aggregate: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let mut inputs = Inputs::new();
    inputs
        .add_frame("on_k", "On k", &engine.frame(schema([("k", Dtype::Int64)])))
        .expect("a first input");
    let held = step(
        "p",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["k"] },
            "on_columns": { "table": "on_k" },
            "index": { "columns": ["a"] },
            "values": { "columns": ["s"] },
            "aggregate_function": aggregate,
        }),
    );
    let document =
        Document::read(&document(vec![held]), TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

/// A window, an `Expr.rolling` and a group, each inside each other one that can hold it. A step
/// that groups stands around the others alone, and Polars takes no `Expr.rolling` in the
/// aggregate of a `pivot` or in a body.
#[test]
fn a_window_inside_a_group_loses_the_dtype_over_no_group_as_the_group_does() {
    let lost = rule(Rule::StructBodyKeepsItsDtypeOverNoGroup);
    let window = |held: Value| {
        then(
            held,
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![integer_literal(1)]) }),
            )],
        )
    };
    let summed = || then(field("x"), vec![bare("Expr.sum")]);
    for item in [summed(), root(bare("polars.len"))] {
        let held = eval(s(), vec![item]);
        let of_element = then(
            root(bare("polars.element")),
            vec![call(
                "Expr.struct.eval",
                json!({ "exprs": many(vec![summed()]) }),
            )],
        );
        let kept_groups = |held: Value| {
            then(
                held,
                vec![
                    call("Expr.struct.field", json!({ "name": { "field": "x" } })),
                    bare("Expr.sum"),
                    call("Expr.gt", json!({ "other": integer_literal(0) })),
                ],
            )
        };
        let in_a_group = [
            ("agg", aggregated(window(held.clone()))),
            ("rolling", rolled(window(held.clone()))),
            ("group_by_dynamic", over_time(window(held.clone()))),
            ("having", having(kept_groups(window(held.clone())))),
            (
                "pivot",
                pivoted(then(window(of_element), vec![bare("Expr.first")])),
            ),
            ("Expr.rolling in agg", aggregated(rolling(held.clone()))),
            ("Expr.rolling in rolling", rolled(rolling(held.clone()))),
            (
                "Expr.rolling in group_by_dynamic",
                over_time(rolling(held.clone())),
            ),
            (
                "Expr.rolling in having",
                having(kept_groups(rolling(held.clone()))),
            ),
            (
                "a window of a window in agg",
                aggregated(window(window(held.clone()))),
            ),
        ];
        for (context, walk) in in_a_group {
            assert_eq!(refused_by(&walk), lost, "{context}: {held}");
        }
        for held_by_a_rolling in [
            rolling(window(held.clone())),
            rolling(rolling(held.clone())),
            window(rolling(held.clone())),
            window(rolling(window(held.clone()))),
            window(rolling(rolling(held.clone()))),
            window(window(rolling(held.clone()))),
        ] {
            let walk = selected(held_by_a_rolling.clone());
            assert_eq!(refused_by(&walk), lost, "{held_by_a_rolling}");
        }
        // A window of the table evaluates no empty table, a window in it neither.
        for of_the_table in [window(held.clone()), window(window(held.clone()))] {
            assert_eq!(
                selected(of_the_table.clone()).refusal(),
                None,
                "{of_the_table}"
            );
        }
        // What holds one item of a `select` holds no other one.
        let items = |items: Vec<Value>| {
            walk_of(step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(items) }),
            ))
        };
        let second = items(vec![window(held.clone()), rolling(held.clone())]);
        assert_eq!(refused_by(&second), lost, "{held}");
        let summed_over_time = rolling(then(column_argument("a"), vec![bare("Expr.sum")]));
        let beside = items(vec![summed_over_time, held.clone()]);
        assert_eq!(beside.refusal(), None, "{held}");
    }
    // A body of a list that runs holds at least one list: a struct body in it loses no dtype, in
    // a group, a window or an `Expr.rolling` neither. A window in the body has no group where
    // each list is empty, so there it is refused, in a `select` too.
    let of_elements = then(
        struct_of(vec![root(bare("polars.element"))]),
        vec![call(
            "Expr.struct.eval",
            json!({ "exprs": many(vec![summed()]) }),
        )],
    );
    let listed = |body: Value| {
        then(
            column_argument("l"),
            vec![call("Expr.list.eval", json!({ "expr": body }))],
        )
    };
    let held = listed(of_elements.clone());
    for walk in [
        selected(held.clone()),
        selected(rolling(held.clone())),
        selected(window(rolling(held.clone()))),
        aggregated(held.clone()),
        aggregated(window(held.clone())),
    ] {
        assert_eq!(walk.refusal(), None, "{held}");
    }
    let held = listed(window(of_elements));
    for walk in [
        selected(held.clone()),
        selected(window(held.clone())),
        selected(rolling(held.clone())),
        aggregated(held.clone()),
    ] {
        assert_eq!(refused_by(&walk), lost, "{held}");
    }
}

#[test]
fn a_struct_of_one_value_takes_fields_literals_aggregations_and_operators_in_a_group() {
    let added = |other: Value| call("Expr.add", json!({ "other": other }));
    let summed = || then(field("x"), vec![bare("Expr.sum")]);
    for item in [
        field("x"),
        summed(),
        then(field("x"), vec![added(integer_literal(1))]),
        then(field("x"), vec![added(summed())]),
        then(field("x"), vec![bare("Expr.neg")]),
        then(
            field("x"),
            vec![call(
                "Expr.truncdiv",
                json!({ "other": integer_literal(2) }),
            )],
        ),
        then(
            field("x"),
            vec![call("Expr.xor", json!({ "other": integer_literal(2) }))],
        ),
        integer_literal(1),
    ] {
        let held = eval(first(s()), vec![item]);
        assert_eq!(aggregated(held.clone()).refusal(), None, "{held}");
        assert_eq!(selected(over(held.clone())).refusal(), None, "{held}");
    }
    // A function of several inputs, a call that may give several values, and one of them that an
    // aggregation follows.
    let split = then(
        field("y"),
        vec![call("Expr.str.split", json!({ "by": string_literal("-") }))],
    );
    for item in [
        then(
            field("x"),
            vec![call("Expr.pow", json!({ "exponent": integer_literal(2) }))],
        ),
        then(field("x"), vec![bare("Expr.cum_sum")]),
        then(field("x"), vec![bare("Expr.sort")]),
        then(field("x"), vec![bare("Expr.cum_sum"), bare("Expr.first")]),
        split,
    ] {
        let held = eval(first(s()), vec![item]);
        for walk in [aggregated(held.clone()), selected(over(held.clone()))] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::StructOfOneValueTakesOperatorsInAGroup),
                "{held}"
            );
        }
        // No group evaluates it in a `select`, and a column of structs has a value for each row.
        assert_eq!(selected(held.clone()).refusal(), None, "{held}");
        let of_rows = eval(s(), vec![then(field("x"), vec![bare("Expr.cum_sum")])]);
        assert_eq!(aggregated(of_rows).refusal(), None);
    }
}

#[test]
fn a_struct_body_after_a_field_of_a_struct_of_one_value_is_refused_in_a_group() {
    let inner = |receiver: Value| eval(receiver, vec![field("x")]);
    let outer = |receiver: Value, item: Value| with_fields(receiver, vec![("q", item)]);
    let after_a_field = [
        struct_of(vec![field("x")]),
        struct_of(vec![field("x"), integer_literal(1)]),
        struct_of(vec![then(field("x"), vec![bare("Expr.sort")])]),
    ];
    let panics = rule(Rule::StructBodyFollowsNoFieldOfOneValueInAGroup);
    for receiver in after_a_field {
        for one in [first(s()), literal_struct()] {
            let held = outer(one, inner(receiver.clone()));
            for walk in [aggregated(held.clone()), selected(over(held.clone()))] {
                assert_eq!(refused_by(&walk), panics, "{held}");
            }
        }
        // No group evaluates it in a `select`, and a field of a column of structs is a value
        // for each row.
        let held = outer(first(s()), inner(receiver.clone()));
        assert_eq!(selected(held.clone()).refusal(), None, "{held}");
        let held = outer(s(), inner(receiver));
        assert_eq!(aggregated(held.clone()).refusal(), None, "{held}");
    }
    // An aggregation of a field is planned as one value, so no panic refuses the inner body:
    // the struct that `polars.struct` makes of it is a function of several inputs.
    let held = outer(first(s()), inner(struct_of(vec![first(field("x"))])));
    assert_eq!(
        refused_by(&aggregated(held)),
        rule(Rule::StructOfOneValueTakesOperatorsInAGroup)
    );
    // The item of the inner body reads the rows where the struct is one value.
    let held = outer(
        first(s()),
        eval(struct_of(vec![field("x")]), vec![column_argument("a")]),
    );
    assert_eq!(
        refused_by(&selected(held)),
        rule(Rule::StructBodyMeetsTheRows)
    );
}

/// The walk alone judges this form: Polars computes it wrongly, so no test evaluates it.
#[test]
fn cumulative_eval_after_a_field_of_a_struct_of_one_value_is_refused_in_a_group() {
    let accumulated = |receiver: Value| {
        then(
            receiver,
            vec![call(
                "Expr.cumulative_eval",
                json!({ "expr": then(root(bare("polars.element")), vec![bare("Expr.sum")]) }),
            )],
        )
    };
    let added = || {
        then(
            field("x"),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        )
    };
    let nested = |receiver: Value| {
        eval(
            struct_of(vec![first(field("x"))]),
            vec![accumulated(receiver)],
        )
    };
    for item in [
        accumulated(field("x")),
        accumulated(added()),
        nested(field("x")),
    ] {
        let held = eval(first(s()), vec![item]);
        for walk in [aggregated(held.clone()), selected(over(held.clone()))] {
            assert_eq!(
                refused_by(&walk),
                rule(Rule::CumulativeEvalFollowsNoScalarInAGroup),
                "{held}"
            );
        }
        assert_eq!(selected(held.clone()).refusal(), None, "{held}");
    }
    let of_rows = eval(s(), vec![accumulated(field("x"))]);
    assert_eq!(aggregated(of_rows).refusal(), None);
}

/// A value of the dtype of which the walk tells nothing: a field that `struct.field` reads of a
/// struct of a numeric literal without an explicit dtype.
fn untold() -> Value {
    then(
        struct_of(vec![then(
            integer_literal(1),
            vec![call("Expr.alias", json!({ "name": { "string": "x" } }))],
        )]),
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": "x" } }),
        )],
    )
}

/// A call after an aggregation can give a list of each group in place of one value, so both the
/// rule of operators and the dtype rule read such a struct.
#[test]
fn a_struct_body_after_a_call_that_follows_an_aggregation_satisfies_both_rules() {
    let receivers = [
        then(
            first(s()),
            vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
        ),
        then(first(s()), vec![bare("Expr.drop_nulls")]),
        then(s(), vec![bare("Expr.implode"), bare("Expr.explode")]),
    ];
    for receiver in receivers {
        let summed = eval(
            receiver.clone(),
            vec![then(field("x"), vec![bare("Expr.sum")])],
        );
        assert_eq!(
            refused_by(&aggregated(summed.clone())),
            rule(Rule::StructBodyKeepsItsDtypeOverNoGroup),
            "{summed}"
        );
        let sorted = eval(
            receiver.clone(),
            vec![then(field("x"), vec![bare("Expr.sort")])],
        );
        assert_eq!(
            refused_by(&aggregated(sorted.clone())),
            rule(Rule::StructOfOneValueTakesOperatorsInAGroup),
            "{sorted}"
        );
        for item in [field("x"), integer_literal(1)] {
            let held = eval(receiver.clone(), vec![item]);
            assert_eq!(aggregated(held.clone()).refusal(), None, "{held}");
        }
    }
}

/// Where the walk cannot tell what a call after an aggregation gives, the calls alone say that
/// the struct may be one value, for the items of the body and for a struct body in one of them.
/// Polars panics on these forms, so the walk alone judges them.
#[test]
fn a_struct_body_after_a_field_is_refused_where_the_walk_cannot_tell_the_struct() {
    let inner = || eval(field("inner"), vec![field("x")]);
    let receivers = [
        then(
            first(column_argument("u")),
            vec![call("Expr.sort_by", json!({ "by": many(vec![untold()]) }))],
        ),
        then(
            first(column_argument("u")),
            vec![call("Expr.fill_null", json!({ "value": untold() }))],
        ),
    ];
    for receiver in receivers {
        let held = with_fields(receiver, vec![("q", inner())]);
        for walk in [aggregated(held.clone()), selected(over(held.clone()))] {
            assert!(walk.not_known().is_some(), "{held}");
            assert_eq!(
                refused_by(&walk),
                rule(Rule::StructBodyFollowsNoFieldOfOneValueInAGroup),
                "{held}"
            );
        }
    }
}

/// Where the walk cannot tell what a call gives, the struct may be one value for each row in the
/// walk and not in Polars, and may be a literal.
#[test]
fn a_struct_that_the_walk_cannot_tell_is_read_as_the_calls_leave_it_open() {
    let sorted = then(
        first(s()),
        vec![call("Expr.sort_by", json!({ "by": many(vec![untold()]) }))],
    );
    let of_a_column = eval(sorted, vec![column_argument("a")]);
    assert_eq!(
        refused_by(&selected(of_a_column)),
        rule(Rule::StructBodyMeetsTheRows)
    );
    let filled = then(
        literal_struct(),
        vec![call("Expr.fill_null", json!({ "value": untold() }))],
    );
    let summed = eval(filled, vec![then(field("x"), vec![bare("Expr.sum")])]);
    assert_eq!(
        refused_by(&aggregated(summed)),
        rule(Rule::LiteralStructInAGroupTakesLiterals)
    );
}

/// `first` and `last` of names are one value of each named column, where the walk cannot tell a
/// later call too, so no item reads the rows beside them.
#[test]
fn the_first_or_last_value_of_named_columns_is_one_value_where_the_walk_cannot_tell() {
    let named_value = |function: &str| {
        root(call(
            function,
            json!({ "columns": { "list": [{ "columns": ["s"] }] } }),
        ))
    };
    let sorted = |receiver: Value| {
        then(
            receiver,
            vec![call("Expr.sort_by", json!({ "by": many(vec![untold()]) }))],
        )
    };
    let receivers = [
        sorted(named_value("polars.first")),
        sorted(named_value("polars.last")),
        sorted(then(
            first(s()),
            vec![call(
                "Expr.fill_null",
                json!({ "value": named_value("polars.first") }),
            )],
        )),
        sorted(then(
            first(s()),
            vec![call(
                "Expr.fill_null",
                json!({ "value": named_value("polars.last") }),
            )],
        )),
        // `all` of a name, as the value of a struct.
        sorted(struct_of(vec![then(
            root(call(
                "polars.all",
                json!({ "names": { "list": [{ "columns": ["f"] }] } }),
            )),
            vec![call("Expr.alias", json!({ "name": { "string": "x" } }))],
        )])),
    ];
    for receiver in receivers {
        let held = eval(receiver, vec![column_argument("a")]);
        assert_eq!(
            refused_by(&selected(held.clone())),
            rule(Rule::StructBodyMeetsTheRows),
            "{held}"
        );
    }
    // In a body over elements inside an item, `first` of a name is that column and no element.
    let listed = root(call(
        "polars.lit",
        json!({ "value": { "list": [{ "integer": 1 }] } }),
    ));
    let read = root(call(
        "polars.first",
        json!({ "columns": { "list": [{ "columns": ["a"] }] } }),
    ));
    let item = then(
        listed,
        vec![call("Expr.list.eval", json!({ "expr": read }))],
    );
    let held = eval(first(s()), vec![item]);
    assert_eq!(
        refused_by(&selected(held.clone())),
        rule(Rule::StructBodyMeetsTheRows),
        "{held}"
    );
}

/// The walk takes each value that is one value and reads no column for a literal, which is
/// stricter than Polars: it holds the first value of a field as an aggregated one.
#[test]
fn the_first_value_of_a_field_is_taken_for_a_literal() {
    let receiver = struct_of(vec![first(field("x"))]);
    let held = eval(
        s(),
        vec![eval(
            receiver,
            vec![then(field("x"), vec![bare("Expr.sum")])],
        )],
    );
    assert_eq!(
        refused_by(&selected(over(held))),
        rule(Rule::LiteralStructInAGroupTakesLiterals)
    );
    // The first element of a list too, in the body of that list.
    let of_an_element = then(
        eval(
            struct_of(vec![first(root(bare("polars.element")))]),
            vec![then(field("element"), vec![bare("Expr.sum")])],
        ),
        vec![bare("Expr.last")],
    );
    let in_a_list = then(
        column_argument("l"),
        vec![call("Expr.list.agg", json!({ "expr": of_an_element }))],
    );
    assert_eq!(
        refused_by(&selected(in_a_list)),
        rule(Rule::LiteralStructInAGroupTakesLiterals)
    );
}

/// The operands of the items pair with them in the order of the parameters, whatever order the
/// document writes `exprs` and `named_exprs` in.
#[test]
fn the_items_of_a_struct_body_are_paired_by_their_parameter() {
    let written = |exprs: Value, named_exprs: Value| {
        let held = step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![then(
                s(),
                vec![json!({ "entry": "Expr.struct.with_fields", "arguments": "swapped" })],
            )]) }),
        );
        let arguments = format!("{{\"named_exprs\":{named_exprs},\"exprs\":{exprs}}}");
        walk_of_document(&document(vec![held]).replace("\"swapped\"", &arguments))
    };
    let head = then(
        field("x"),
        vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
    );
    let refused = written(many(vec![field("x")]), named(vec![("z", head)]));
    assert_eq!(refused_by(&refused), rule(Rule::ValuesMeetInCount));
    let at = refused.refusal().expect("a refusal").location().path();
    assert_eq!(
        at.last(),
        Some(&Segment::Value(0)),
        "the refusal names the named item: {at:?}"
    );
    let in_milliseconds = then(
        field("x"),
        vec![
            call(
                "Expr.cast",
                json!({ "dtype": { "dtype": "Datetime(time_unit='us', time_zone=None)" } }),
            ),
            call(
                "Expr.dt.cast_time_unit",
                json!({ "time_unit": { "choice": "ms" } }),
            ),
        ],
    );
    let taken = written(
        many(vec![in_milliseconds]),
        named(vec![("z", integer_literal(1))]),
    );
    assert_eq!(
        given(&taken),
        structs(&[
            ("x", Dtype::Datetime(TimeUnit::Milliseconds, None)),
            ("y", Dtype::String),
            ("z", Dtype::Int32),
        ])
    );
}
