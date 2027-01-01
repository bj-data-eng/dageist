//! The grids of this file hold `Expr.struct.eval`, `Expr.struct.with_fields`, `polars.field` and
//! the scope of a struct body to Polars. They check that the walk and Polars both allow or both
//! refuse the step of each cell, and that they give the same dtype.
//!
//! What the grids cross:
//!
//! - each method after `field("x")` and each function given it, over the dtype of `x`, in `eval`
//!   and `with_fields`;
//! - the struct that the call follows: a column, calls that keep, drop and reduce its values,
//!   literals and structs that expressions make;
//! - the items: fields, literals, columns, `element()` and `len()`, aggregations, calls that change
//!   the number or the order of values, windows and aliases;
//! - the place of the call: the contexts of the tables, windows, `pivot` and the bodies of lists;
//! - `field` outside a struct body, a body of elements in a struct body and a struct body in one;
//! - the engines.
//!
//! The table holds `l`, a `Struct` of `x`, of the dtype that the cell gives, and `y`, a `String`,
//! with three rows, and `ll`, a `List` of the values of `l`. The grids of the receivers and of the
//! contexts ask it without and with a null struct. The guards of the harness hold back
//! each constant body that a group evaluates and each body of `cumulative_eval` that can lose its
//! dtype, as in each grid. What the axes leave out is named on each.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    DataFrame, Engine, IntoColumn, IntoSeries, NamedFrom, Series, StructChunked,
};
use serde_json::{Value, json};

use super::list_bodies::{
    ARCTAN2_OF_A_STRUCT, engines, functions, in_a_context, lists_of, methods, own_inners, question,
};
use super::rolling::ExpressionContext;
use super::shared_lines::a_string_is_no_code;

/// The struct column `l` of the values of `inner` as `x` and of strings as `y`, the column `ll` of
/// lists of its values and the helpers of the world.
fn table_of(inner: &Column, null_row: bool) -> DataFrame {
    let x = World::get()
        .frame()
        .column(&inner.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone()
        .with_name("x".into());
    let y = Series::new("y".into(), [Some("p"), None, Some("r")]);
    let mut structs = StructChunked::from_series("l".into(), 3, [x, y].iter())
        .expect("two fields of three values")
        .into_series();
    if null_row {
        structs = structs
            .zip_with(
                &Series::new("".into(), [true, false, true])
                    .bool()
                    .expect("a mask")
                    .clone(),
                &Series::full_null("l".into(), 3, structs.dtype()),
            )
            .expect("a mask of three rows");
    }
    let lists =
        lists_of(&structs, [Some(&[0, 1, 2]), None, Some(&[2, 2, 0])]).with_name("ll".into());
    let mut table = World::get().of(&[]);
    for series in [structs, lists] {
        table
            .with_column(series.into_column())
            .expect("a column of three rows");
    }
    table
}

fn int_column() -> Column {
    World::get().column("Int64").clone()
}

fn field(names: &[&str]) -> Value {
    let names: Vec<Value> = names.iter().map(|name| json!({ "field": name })).collect();
    expression_from(
        call("polars.field", json!({ "name": { "list": names } })),
        Vec::new(),
    )
}

fn x() -> Value {
    field(&["x"])
}

fn root(value: Value) -> Value {
    expression_from(value, Vec::new())
}

fn bare(entry: &str) -> Value {
    call(entry, json!({}))
}

fn literal(value: i64) -> Value {
    root(call("polars.lit", json!({ "value": { "integer": value } })))
}

fn named_literal(value: i64, name: &str) -> Value {
    then(
        literal(value),
        [call("Expr.alias", json!({ "name": { "string": name } }))],
    )
}

/// `receiver.struct.eval(items)`, or `with_fields` of them.
fn over_the_fields(receiver: Value, call_of: Call, items: Vec<Value>) -> Value {
    then(
        receiver,
        [call(call_of.entry(), json!({ "exprs": many(items) }))],
    )
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Call {
    #[default]
    Eval,
    WithFields,
}

impl Call {
    const fn entry(self) -> &'static str {
        match self {
            Self::Eval => "Expr.struct.eval",
            Self::WithFields => "Expr.struct.with_fields",
        }
    }

    fn axis() -> Choices<Self> {
        Choices::of(
            "call",
            [("eval", Self::Eval), ("with_fields", Self::WithFields)],
        )
    }
}

/// One cell of the grids.
#[derive(Default, Clone)]
struct Point {
    inner: Option<Column>,
    method: Option<&'static Entry>,
    call: Call,
    null_row: bool,
    receiver: Option<Value>,
    items: Vec<Value>,
    place: Place,
    engine: Option<Engine>,
}

/// Where the call of a cell stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Place {
    #[default]
    Select,
    In(ExpressionContext),
    /// In the body of `list.eval` over `ll`, on the elements, which are structs.
    ListEval,
    /// In the body of `list.agg`, ended by `last`.
    ListAgg,
}

/// The case of `point`: the call over the fields of its receiver, at its place.
fn case_of(point: &Point) -> Result<Case, String> {
    let inner = point.inner.clone().unwrap_or_else(int_column);
    let table = table_of(&inner, point.null_row);
    let in_a_list = matches!(point.place, Place::ListEval | Place::ListAgg);
    let pivoted = point.place == Place::In(ExpressionContext::PivotAggregate);
    let receiver = point.receiver.clone().unwrap_or_else(|| column("l"));
    let receiver = if (pivoted || in_a_list) && receiver == column("l") {
        doc::element()
    } else {
        receiver
    };
    let mut held = over_the_fields(receiver, point.call, point.items.clone());
    let select = |held: Value, table: DataFrame| {
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![held]) }),
            table,
            Connections::new(),
        )
    };
    match point.place {
        Place::Select => select(held, table),
        Place::ListEval => select(
            then(
                column("ll"),
                [call("Expr.list.eval", json!({ "expr": held }))],
            ),
            table,
        ),
        Place::ListAgg => {
            held = then(held, [bare("Expr.last")]);
            select(
                then(
                    column("ll"),
                    [call("Expr.list.agg", json!({ "expr": held }))],
                ),
                table,
            )
        }
        Place::In(context) => {
            if pivoted {
                held = then(held, [bare("Expr.first")]);
            }
            in_a_context(context, held, table, None)
        }
    }
}

/// Judges the cell, and holds the dtype that the walk gives in full to what Polars resolves where
/// both allow the step in a `select`.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let judged = question.judge(case_of(point));
    if *judged.outcome() == Outcome::BothAllow
        && point.place == Place::Select
        && let Ok(case) = case_of(point)
        && let Some(difference) = dageist_polars_fuzz::judge::exact_end_dtype_difference(&case)
    {
        return Judged::new(Outcome::DtypeDiffers(difference));
    }
    judged
}

/// The expression of the method `entry` after `field("x")` of the dtype of `inner`, each needed
/// parameter given what the grids give it beside a column of that dtype.
fn method_item(entry: &'static Entry, inner: &Column) -> Result<Value, String> {
    let mut made = axes::call_of(entry, Some(inner))?;
    if entry.id().as_str() == "Expr.over" {
        made["arguments"]["partition_by"] = many(vec![x()]);
    }
    Ok(then(x(), [made]))
}

fn methods_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("struct-body-methods")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(Call::axis(), |point, call| point.call = *call)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut held = point.clone();
            match held
                .method
                .zip(held.inner.as_ref())
                .ok_or_else(|| "no method".to_owned())
                .and_then(|(entry, inner)| method_item(entry, inner))
            {
                Ok(item) => {
                    held.items = vec![item];
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// The function `entry` with `field("x")` as its first expression.
fn function_item(entry: &'static Entry, inner: &Column) -> Result<Value, String> {
    let mut made = axes::call_of(entry, Some(inner))?;
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
        .ok_or("no expression")?;
    made["arguments"][parameter.name()] = match parameter.shape() {
        dageist_catalog::Shape::Many => many(vec![x()]),
        dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => x(),
    };
    Ok(root(made))
}

fn functions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("struct-body-functions")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(functions(), |point, entry| point.method = Some(entry))
        .axis(Call::axis(), |point, call| point.call = *call)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let of_a_struct = point
                .inner
                .as_ref()
                .is_some_and(|inner| matches!(inner.dtype, polars::prelude::DataType::Struct(_)));
            if of_a_struct
                && point
                    .method
                    .is_some_and(|entry| entry.id().as_str() == "polars.arctan2")
            {
                return question.judge(Err(ARCTAN2_OF_A_STRUCT.to_owned()));
            }
            let mut held = point.clone();
            match held
                .method
                .zip(held.inner.as_ref())
                .ok_or_else(|| "no function".to_owned())
                .and_then(|(entry, inner)| function_item(entry, inner))
            {
                Ok(item) => {
                    held.items = vec![item];
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// The structs that a call follows, each written from the column `l` or from literals.
fn receivers() -> Choices<Value> {
    let l = || column("l");
    let after = |method: Value| then(l(), [method]);
    let struct_of =
        |exprs: Vec<Value>| root(call("polars.struct", json!({ "exprs": many(exprs) })));
    let literals = || struct_of(vec![named_literal(1, "x"), named_literal(2, "y")]);
    let n = |name: &str| {
        then(
            column("n"),
            [call("Expr.alias", json!({ "name": { "string": name } }))],
        )
    };
    Choices::of(
        "receiver",
        [
            ("the column", l()),
            ("sorted", after(bare("Expr.sort"))),
            (
                "filtered",
                after(call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![column("f")]) }),
                )),
            ),
            (
                "the head of two",
                after(call("Expr.head", json!({ "n": literal(2) }))),
            ),
            ("the first", after(bare("Expr.first"))),
            ("a literal struct", literals()),
            (
                "a reversed literal struct",
                then(literals(), [bare("Expr.reverse")]),
            ),
            ("a struct of columns", struct_of(vec![n("x"), n("y")])),
            (
                "a struct of a sum",
                struct_of(vec![
                    then(n("x"), [bare("Expr.sum")]),
                    named_literal(2, "y"),
                ]),
            ),
        ],
    )
}

/// `over` of `partition_by`.
fn window_over(partition_by: Value) -> Value {
    call(
        "Expr.over",
        json!({ "partition_by": many(vec![partition_by]) }),
    )
}

/// The items, each alone, over the fields `x` and `y`.
fn items() -> Vec<(&'static str, Value)> {
    let x_then = |method: Value| then(x(), [method]);
    let n = || column("n");
    let added = |other: Value| call("Expr.add", json!({ "other": other }));
    let over = || {
        call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]) }),
        )
    };
    let len = || root(bare("polars.len"));
    vec![
        ("the field", x()),
        ("a field plus one", x_then(added(literal(1)))),
        ("a field plus the other", x_then(added(field(&["x"])))),
        ("several fields", field(&["y", "x"])),
        ("no field", field(&[])),
        ("a missing field", field(&["z"])),
        ("a literal", literal(7)),
        (
            "a list literal",
            root(call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }, { "integer": 3 }] } }),
            )),
        ),
        ("a column", n()),
        ("a column summed", then(n(), [bare("Expr.sum")])),
        ("a column running", then(n(), [bare("Expr.cum_sum")])),
        ("element()", doc::element()),
        ("len()", len()),
        (
            "a range of len()",
            root(call(
                "polars.int_range",
                json!({ "start": literal(0), "end": len() }),
            )),
        ),
        ("a field summed", x_then(bare("Expr.sum"))),
        (
            "a field over its sum",
            x_then(call(
                "Expr.truediv",
                json!({ "other": x_then(bare("Expr.sum")) }),
            )),
        ),
        (
            "a window of a literal summed",
            then(literal(1), [window_over(literal(1)), bare("Expr.sum")]),
        ),
        (
            "a window over a field summed",
            then(literal(1), [window_over(x()), bare("Expr.sum")]),
        ),
        ("a field running", x_then(bare("Expr.cum_sum"))),
        (
            "a field gathered",
            x_then(call("Expr.gather", json!({ "indices": literal(0) }))),
        ),
        ("a field sorted", x_then(bare("Expr.sort"))),
        ("a field reversed", x_then(bare("Expr.reverse"))),
        ("a field ranked", x_then(bare("Expr.rank"))),
        ("a field imploded", x_then(bare("Expr.implode"))),
        (
            "a field's head",
            x_then(call("Expr.head", json!({ "n": literal(1) }))),
        ),
        ("a field with no null", x_then(bare("Expr.drop_nulls"))),
        (
            "a field's sum over a key",
            then(x(), [bare("Expr.sum"), over()]),
        ),
        (
            "a column's sum over a key",
            then(n(), [bare("Expr.sum"), over()]),
        ),
        (
            "an alias of a field",
            x_then(call("Expr.alias", json!({ "name": { "string": "z" } }))),
        ),
        (
            "a condition of the field",
            root(call(
                "polars.when",
                json!({ "predicates": many(vec![x_then(call("Expr.gt", json!({ "other": literal(0) })))]) }),
            ))
            .pipe_then(call("When.then", json!({ "statement": x() }))),
        ),
    ]
}

trait PipeThen {
    fn pipe_then(self, method: Value) -> Value;
}

impl PipeThen for Value {
    fn pipe_then(self, method: Value) -> Value {
        then(self, [method])
    }
}

fn items_axis() -> Choices<Value> {
    Choices::of("item", items())
}

/// The table without and with a null struct.
fn tables() -> Choices<bool> {
    Choices::of(
        "table",
        [("no null struct", false), ("a null struct", true)],
    )
}

/// The contexts of a few kinds that the receivers are crossed with.
fn places() -> Choices<Place> {
    let of = |outer| Place::In(ExpressionContext::Context(Context::step(outer)));
    Choices::of(
        "place",
        [
            ("select", Place::Select),
            ("aggregate", of(Outer::Aggregate)),
            ("group_key", of(Outer::GroupKey)),
            ("sort", of(Outer::Sort)),
            ("join_left", of(Outer::JoinLeft)),
            ("over", Place::In(ExpressionContext::Window)),
            (
                "over that joins",
                Place::In(ExpressionContext::WindowThatJoins),
            ),
            ("pivot", Place::In(ExpressionContext::PivotAggregate)),
            ("list.eval", Place::ListEval),
            ("list.agg", Place::ListAgg),
        ],
    )
}

fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("struct-body-receivers")
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(items_axis(), |point, item| point.items = vec![item.clone()])
        .axis(places(), |point, place| point.place = *place)
        .axis(Call::axis(), |point, call| point.call = *call)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .axis(tables(), |point, null_row| point.null_row = *null_row)
        .judge(|point| {
            let in_a_list = matches!(point.place, Place::ListEval | Place::ListAgg);
            let of_the_column = point.receiver == Some(column("l"));
            if (in_a_list || point.place == Place::In(ExpressionContext::PivotAggregate))
                && !of_the_column
            {
                return question.judge(Err(
                    "a body of a list and a pivot follow the element alone".to_owned(),
                ));
            }
            judged(point, &question)
        })
}

/// The items crossed with every context of the tables, over a column of structs.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("struct-body-contexts")
        .axis(items_axis(), |point, item| point.items = vec![item.clone()])
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.place = Place::In(*context);
        })
        .axis(Call::axis(), |point, call| point.call = *call)
        .axis(tables(), |point, null_row| point.null_row = *null_row)
        .judge(|point| judged(point, &question))
}

/// Forms of the scopes: `field` outside a struct body, bodies of elements and struct bodies in
/// each other, and two items of one name.
fn scopes() -> Vec<(&'static str, Value)> {
    let element_plus_field = || then(doc::element(), [call("Expr.add", json!({ "other": x() }))]);
    let with_body = |receiver: Value, method: &str, parameter: &str, body: Value| {
        let mut arguments = serde_json::Map::new();
        arguments.insert(parameter.to_owned(), body);
        then(receiver, [call(method, Value::Object(arguments))])
    };
    let list = || then(x(), [bare("Expr.implode")]);
    let array = || {
        then(
            list(),
            [call(
                "Expr.list.to_array",
                json!({ "width": { "integer": 3 } }),
            )],
        )
    };
    let item = |items: Vec<Value>| over_the_fields(column("l"), Call::Eval, items);
    let in_an_item = |held: Value| item(vec![held]);
    let nested = |receiver: Value, item: Value| over_the_fields(receiver, Call::Eval, vec![item]);
    let named = |name: &str, held: Value| {
        then(
            held,
            [call("Expr.alias", json!({ "name": { "string": name } }))],
        )
    };
    let made = |name: &str, held: Value| {
        root(call(
            "polars.struct",
            json!({ "exprs": many(vec![named(name, held)]) }),
        ))
    };
    // The field `x` that a struct body inside another reads.
    let inner_field = || {
        then(
            nested(made("x", x()), x()),
            [call(
                "Expr.struct.field",
                json!({ "name": { "field": "x" } }),
            )],
        )
    };
    vec![
        ("field outside", x()),
        ("field of no name outside", field(&[])),
        (
            "field outside after the call",
            then(item(vec![x()]), [call("Expr.add", json!({ "other": x() }))]),
        ),
        (
            "element() in an item outside a body",
            in_an_item(doc::element()),
        ),
        (
            "field in list.eval",
            in_an_item(with_body(
                column("ll"),
                "Expr.list.eval",
                "expr",
                element_plus_field(),
            )),
        ),
        (
            "field in list.eval of a field",
            in_an_item(with_body(
                list(),
                "Expr.list.eval",
                "expr",
                element_plus_field(),
            )),
        ),
        (
            "field in list.agg",
            in_an_item(with_body(
                list(),
                "Expr.list.agg",
                "expr",
                element_plus_field(),
            )),
        ),
        (
            "field in list.filter",
            in_an_item(with_body(
                list(),
                "Expr.list.filter",
                "predicate",
                then(element_plus_field(), [bare("Expr.is_null")]),
            )),
        ),
        (
            "field in arr.eval",
            in_an_item(with_body(
                array(),
                "Expr.arr.eval",
                "expr",
                element_plus_field(),
            )),
        ),
        (
            "field in arr.agg",
            in_an_item(with_body(
                array(),
                "Expr.arr.agg",
                "expr",
                element_plus_field(),
            )),
        ),
        (
            "field in cumulative_eval",
            in_an_item(with_body(
                x(),
                "Expr.cumulative_eval",
                "expr",
                then(element_plus_field(), [bare("Expr.last")]),
            )),
        ),
        (
            "a body of a field's list that reads no field",
            in_an_item(with_body(
                list(),
                "Expr.list.eval",
                "expr",
                then(doc::element(), [bare("Expr.sum")]),
            )),
        ),
        (
            "a struct body in a struct body",
            in_an_item(nested(made("x", x()), x())),
        ),
        (
            "a struct body in a struct body under the same name",
            item(vec![nested(made("x", x()), x())]),
        ),
        (
            "a struct body whose receiver reads a field that the outer struct lacks",
            item(vec![then(
                nested(made("z", x()), field(&["z"])),
                [call("Expr.alias", json!({ "name": { "string": "q" } }))],
            )]),
        ),
        (
            "a struct body that keeps the outer fields",
            in_an_item(nested(column("l"), x())),
        ),
        (
            "a struct body after a literal in cumulative_eval",
            then(
                column("n"),
                [call(
                    "Expr.cumulative_eval",
                    json!({ "expr": then(nested(made("x", literal(1)), x()), [bare("Expr.last")]) }),
                )],
            ),
        ),
        (
            "a struct body of elements in cumulative_eval",
            then(
                column("n"),
                [call(
                    "Expr.cumulative_eval",
                    json!({ "expr": then(nested(made("x", doc::element()), x()), [bare("Expr.last")]), "min_samples": { "integer": 0 } }),
                )],
            ),
        ),
        (
            "a struct body after a literal in list.agg",
            with_body(
                column("ll"),
                "Expr.list.agg",
                "expr",
                nested(made("x", literal(1)), x()),
            ),
        ),
        // The outer body writes the field that the inner struct reads with another dtype, and
        // keeps and drops it.
        (
            "eval writes the read field as a String",
            item(vec![named(
                "x",
                then(
                    inner_field(),
                    [call("Expr.cast", json!({ "dtype": { "dtype": "String" } }))],
                ),
            )]),
        ),
        (
            "eval writes the read field as a Float64",
            item(vec![named(
                "x",
                then(
                    inner_field(),
                    [call(
                        "Expr.cast",
                        json!({ "dtype": { "dtype": "Float64" } }),
                    )],
                ),
            )]),
        ),
        (
            "with_fields writes the read field as a String",
            over_the_fields(
                column("l"),
                Call::WithFields,
                vec![
                    named("x", field(&["y"])),
                    named("z", nested(made("x", x()), x())),
                ],
            ),
        ),
        (
            "with_fields writes the read field, which the inner body adds to itself",
            over_the_fields(
                column("l"),
                Call::WithFields,
                vec![
                    named("x", field(&["y"])),
                    named(
                        "z",
                        nested(
                            made("x", x()),
                            then(x(), [call("Expr.add", json!({ "other": x() }))]),
                        ),
                    ),
                ],
            ),
        ),
        (
            "eval keeps the read field as it is",
            item(vec![x(), named("z", nested(made("x", x()), x()))]),
        ),
        (
            "eval drops the read field",
            item(vec![
                named("y", field(&["y"])),
                named("z", nested(made("x", x()), x())),
            ]),
        ),
        // A struct body whose receiver is made of a field of a struct of one value.
        (
            "a struct body of a field of the first struct",
            over_the_fields(
                then(column("l"), [bare("Expr.first")]),
                Call::WithFields,
                vec![named("q", nested(made("x", x()), x()))],
            ),
        ),
        (
            "a struct body of a field of a literal struct",
            over_the_fields(
                root(call(
                    "polars.struct",
                    json!({ "exprs": many(vec![named_literal(1, "x")]) }),
                )),
                Call::WithFields,
                vec![named("q", nested(made("x", x()), x()))],
            ),
        ),
        (
            "a struct body of an aggregated field of the first struct",
            over_the_fields(
                then(column("l"), [bare("Expr.first")]),
                Call::WithFields,
                vec![named(
                    "q",
                    nested(made("x", then(x(), [bare("Expr.first")])), x()),
                )],
            ),
        ),
        ("two items of one name", item(vec![x(), x()])),
        ("two literals", item(vec![literal(1), literal(2)])),
        ("a name among several", item(vec![field(&["x", "y"]), x()])),
    ]
}

fn scopes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("struct-body-scopes")
        .axis(Choices::of("form", scopes()), |point, form| {
            point.items = vec![form.clone()];
        })
        .axis(places(), |point, place| point.place = *place)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let Some(held) = point.items.first().cloned() else {
                return question.judge(Err("no form".to_owned()));
            };
            let question = point.engine.map_or(question, |engine| question.on(engine));
            let table = table_of(&int_column(), false);
            question.judge(match point.place {
                Place::Select => Case::of_step(
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![held]) }),
                    table,
                    Connections::new(),
                ),
                Place::In(ExpressionContext::PivotAggregate) => {
                    Err("the element of a pivot is the root of its aggregate".to_owned())
                }
                Place::In(context) => in_a_context(context, held, table, None),
                Place::ListEval | Place::ListAgg => {
                    Err("the forms hold their own bodies of lists".to_owned())
                }
            })
        })
}

/// The words of why the walk refuses a call whose count of values the data decide, which Polars
/// takes on the rows of the table.
const THE_DATA_DECIDE: &str = "the data decide how many values the item gives, which is as many as \
     the struct's on these rows alone: the walk refuses a count that it cannot tell, stricter by \
     design (#613)";

/// The words of why the walk cannot tell the dtype of an argument beside a field.
const UNTOLD_ARGUMENT: &str = "the walk tells no dtype of an argument of this call beside a field, \
     so it does not judge the call (#885)";

/// The words of why Polars refuses a window that reads a field.
const WINDOW_OVER_A_FIELD: &str = "Polars finds no column of a window whose function reads a field, \
     and the walk allows the call, which is no rule of its own (#885)";

/// The words of why the walk refuses an item of one value beside a struct of one value for each
/// row in a group, which Polars takes on the rows of the table.
const LOSES_OVER_NO_GROUP: &str = "over no group Polars gives `Null` values in place of the \
     `Struct`, which the cells of a table with rows do not show: `ask.rs` holds it over no row \
     (#613)";

/// The words of why the walk refuses a call in an item of a struct of one value in a group.
const NO_OPERATOR_OF_ONE_VALUE: &str = "the walk takes fields, literals, aggregations and \
     operators alone beside a struct of one value in a group: other calls of one input, which \
     Polars computes, are refused too, stricter by design (#613)";

const WINDOW_OF_AN_UNTOLD_LITERAL: &str = "the walk tells no dtype of a numeric literal that `over` \
     follows, so it does not judge the call (#459)";

const RANGE_OF_THE_ROWS: &str = "`int_range(0, len())` gives a value for each row, which the walk \
     does not tell: stricter by design (#613)";

const KEYS_OF_OTHER_NAMES: &str = "the grid names the columns of the other table otherwise, so the \
     fields of the struct of each side have other names, which the walk does not compare (#885)";

const FIELDS_IN_A_PIVOT: &str = "the streaming engine refuses `field` in the aggregate of a \
     `pivot`, which the in-memory engine runs; the walk allows the call (#885)";

fn walk_refuses(pattern: Pattern, reason: &'static str, words: &'static str) -> Known<Kind> {
    Known::new(Kind::WalkRefusesOnly, pattern, reason).saying(words)
}

fn polars_refuses(pattern: Pattern, reason: &'static str, words: &'static str) -> Known<Kind> {
    Known::new(Kind::PolarsRefusesOnly, pattern, reason).saying(words)
}

fn known_of_methods() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let data = |method: &'static str, words: &'static str| {
        polars_refuses(
            of(&[method]),
            "what Polars refuses depends on the values, which the walk does not read (#613)",
            words,
        )
    };
    vec![
        a_string_is_no_code(of(&["Expr.cat.to"]).is("inner dtype", "String")),
        walk_refuses(
            of(&["Expr.arg_unique"]),
            THE_DATA_DECIDE,
            "rule values-meet-in-count",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&[
                "Expr.add",
                "Expr.clip",
                "Expr.dt.combine",
                "Expr.eq",
                "Expr.floordiv",
                "Expr.ge",
                "Expr.is_between",
                "Expr.list.concat",
                "Expr.mod",
                "Expr.replace",
                "Expr.sub",
                "Expr.truediv",
            ]),
            UNTOLD_ARGUMENT,
        )
        .saying("the dtype of an argument of"),
        polars_refuses(
            of(&["Expr.over"]),
            WINDOW_OVER_A_FIELD,
            "did not find a root column",
        ),
        polars_refuses(
            of(&["Expr.rolling"]),
            "Polars reads no field in `rolling`, and the walk allows the call (#885)",
            "`field` is not allowed in this context",
        ),
        walk_refuses(
            of(&[
                "Expr.cbrt",
                "Expr.ewm_mean",
                "Expr.rolling_mean",
                "Expr.rolling_std",
            ]),
            "the tables record that the rows give another dtype than the schema, which the walk \
             refuses (#607)",
            "the schema says",
        ),
        walk_refuses(
            of(&["Expr.kurtosis"]),
            "the tables record that Polars refuses the call of a `String` at execution, which it \
             does of values that no float is (#607)",
            "conversion from `str` to",
        ),
        Known::new(
            Kind::DtypeDiffers,
            of(&["Expr.dt.base_utc_offset"]),
            "the walk keeps the time unit of the value that the call follows, and the call gives \
             milliseconds, as it does outside a struct body (#607)",
        )
        .saying("Duration(ms)"),
        data("Expr.replace_strict", "incomplete mapping"),
        data("Expr.str.decode", "invalid `hex` encoding"),
        data(
            "Expr.list.to_array",
            "not all elements have the specified width",
        ),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().starts("inner dtype", "Struct("),
            "a document writes no `Struct` dtype for the parameter that the method is given",
        )
        .saying("is not a dtype of a document"),
    ]
}

fn known_of_functions() -> Vec<Known<Kind>> {
    let of =
        |functions: &[&'static str]| Pattern::new().one_of("function", functions.iter().copied());
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&[
                "polars.arctan2",
                "polars.corr",
                "polars.cov",
                "polars.rolling_corr",
                "polars.rolling_cov",
            ]),
            UNTOLD_ARGUMENT,
        )
        .saying("the dtype of an argument of"),
        walk_refuses(
            of(&["polars.corr", "polars.cov"]),
            "the tables record that Polars refuses the call of a `String` at execution (#607)",
            "operation not supported for dtype",
        ),
        Known::new(
            Kind::PolarsPanicked,
            of(&["polars.concat_arr"]),
            "a Polars bug candidate: in an item, `concat_arr` of a time-zone-aware `Datetime` \
             field panics on a table with no row (#292)",
        )
        .saying("children DataTypes of a StructArray"),
        Known::new(
            Kind::Unbuildable,
            of(&["polars.arctan2"]),
            "`arctan2` of a `Struct` ends the process that Polars is asked in (#292)",
        )
        .saying("of a struct ends the process"),
    ]
}

/// The receivers that have not one value for each row of the table.
const OF_OTHER_VALUES: [&str; 6] = [
    "a literal struct",
    "a reversed literal struct",
    "a struct of a sum",
    "filtered",
    "the first",
    "the head of two",
];

const BUT_THE_COLUMN: [&str; 8] = [
    "a literal struct",
    "a reversed literal struct",
    "a struct of a sum",
    "a struct of columns",
    "filtered",
    "sorted",
    "the first",
    "the head of two",
];

/// The items that read the rows of the table around the call.
const OF_THE_ROWS: [&str; 9] = [
    "a column",
    "a column running",
    "a column summed",
    "a column's sum over a key",
    "a field's sum over a key",
    "a range of len()",
    "a window of a literal summed",
    "a window over a field summed",
    "len()",
];

/// The items beside a literal struct that are no fields, literals or elementwise calls on them.
const OF_NO_LITERAL: [&str; 10] = [
    "a condition of the field",
    "a field gathered",
    "a field imploded",
    "a field over its sum",
    "a field ranked",
    "a field reversed",
    "a field running",
    "a field sorted",
    "a field summed",
    "a field with no null",
];

/// The items of one value for each group.
const OF_ONE_VALUE_FOR_EACH_GROUP: [&str; 5] = [
    "a column summed",
    "a field imploded",
    "a field summed",
    "a window of a literal summed",
    "len()",
];

/// The items of fields and literals with a call that the rule of a struct of one value names not.
const OF_NO_OPERATOR: [&str; 7] = [
    "a condition of the field",
    "a field gathered",
    "a field ranked",
    "a field reversed",
    "a field running",
    "a field sorted",
    "a field with no null",
];

const WINDOWS_OF_A_LITERAL: [&str; 2] = [
    "a window of a literal summed",
    "a window over a field summed",
];

/// The places of a struct body that group the rows.
const IN_GROUPS: [&str; 3] = ["aggregate", "over", "over that joins"];

fn known_of_receivers() -> Vec<Known<Kind>> {
    let item = |items: &[&'static str]| Pattern::new().one_of("item", items.iter().copied());
    let literal_structs = || {
        Pattern::new().one_of(
            "receiver",
            ["a literal struct", "a reversed literal struct"],
        )
    };
    let scalar_structs = || Pattern::new().one_of("receiver", ["the first", "a struct of a sum"]);
    vec![
        polars_refuses(
            Pattern::new().is("place", "pivot"),
            FIELDS_IN_A_PIVOT,
            "`field` is not allowed in this context",
        ),
        polars_refuses(
            scalar_structs()
                .one_of("item", ["a field summed", "a field imploded"])
                .one_of("place", ["aggregate", "over", "over that joins"]),
            "the streaming engine refuses an aggregated field beside a struct of one value in a \
             group or a window, which the in-memory engine runs (#885)",
            "`field` is not allowed in this context",
        ),
        polars_refuses(
            item(&["a field's sum over a key"]),
            WINDOW_OVER_A_FIELD,
            "did not find a root column",
        ),
        polars_refuses(
            item(&["a column"]).is("place", "join_left"),
            KEYS_OF_OTHER_NAMES,
            "datatypes of join keys don't match",
        ),
        polars_refuses(
            Pattern::new()
                .is("receiver", "the head of two")
                .is("place", "group_key"),
            "a head of two is as long as a table of two rows alone, so the data decide whether \
             the key is as long as the table (#613)",
            "can't broadcast Series",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            literal_structs(),
            "a field made of a numeric literal without an explicit dtype has no dtype that the \
             walk tells, as a read of it by `struct.field` has none (#459)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("place", ["list.eval", "list.agg"]),
            "the walk tells no name of an item that is the element of a list, so it does not tell \
             the fields that the body gives (#885)",
        )
        .saying_one_of(&[
            "the dtype of the body of",
            "the dtype of the expression before",
        ]),
        walk_refuses(
            item(&["a range of len()"]),
            RANGE_OF_THE_ROWS,
            "rule values-meet-in-count",
        ),
        walk_refuses(
            item(&["a field gathered", "a field with no null"]),
            THE_DATA_DECIDE,
            "rule values-meet-in-count",
        ),
        walk_refuses(
            Pattern::new()
                .one_of("receiver", OF_OTHER_VALUES)
                .one_of("item", OF_THE_ROWS),
            "Polars' engines take the item on these rows, where one of them refuses it or they \
             give other values on others, as of a struct of one value beside a table of several \
             rows: stricter by design (#613)",
            "rule struct-body-meets-the-rows",
        ),
        walk_refuses(
            literal_structs()
                .one_of("item", OF_NO_LITERAL)
                .one_of("place", IN_GROUPS),
            "the item is none that the rule names as safe beside a literal struct, and Polars runs \
             it: stricter by design (#613)",
            "rule literal-struct-in-a-group-takes-literals",
        ),
        walk_refuses(
            Pattern::new()
                .one_of(
                    "receiver",
                    [
                        "a struct of columns",
                        "filtered",
                        "sorted",
                        "the column",
                        "the head of two",
                    ],
                )
                .one_of("item", OF_ONE_VALUE_FOR_EACH_GROUP)
                .one_of("place", ["aggregate", "pivot"]),
            LOSES_OVER_NO_GROUP,
            "rule struct-body-keeps-its-dtype-over-no-group",
        ),
        walk_refuses(
            scalar_structs()
                .one_of("item", OF_NO_OPERATOR)
                .one_of("place", IN_GROUPS),
            NO_OPERATOR_OF_ONE_VALUE,
            "rule struct-of-one-value-takes-operators-in-a-group",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("receiver", ["a struct of columns", "sorted", "the column"])
                .one_of("item", WINDOWS_OF_A_LITERAL)
                .one_of(
                    "place",
                    ["group_key", "over", "over that joins", "select", "sort"],
                ),
            WINDOW_OF_AN_UNTOLD_LITERAL,
        )
        .saying("the dtype of the expression before"),
        walk_refuses(
            Pattern::new()
                .is("receiver", "the column")
                .is("item", "a window of a literal summed")
                .is("place", "pivot"),
            "the tables record that a window in the aggregate of a `pivot` can give another \
             length than its group, which Polars does on other rows (#607)",
            "the length of the window expression did not match",
        ),
        walk_refuses(
            Pattern::new()
                .is("receiver", "filtered")
                .is("place", "sort"),
            "a sort key of a filtered struct gives a number of values that the data decide, which \
             the tables record as refused (#607)",
            "An expression whose length the data or the arguments decide",
        ),
        walk_refuses(
            Pattern::new()
                .is("receiver", "the head of two")
                .is("place", "over"),
            "a head of two is as long as its group where each group has two rows, so the data \
             decide it: stricter by design (#607)",
            "rule window-input-is-not-counted",
        ),
        walk_refuses(
            Pattern::new()
                .is("receiver", "the first")
                .is("place", "join_left"),
            "Polars takes a struct of one value as a join key, which the rule of keys refuses \
             (#607)",
            "rule key-is-elementwise",
        ),
        walk_refuses(
            Pattern::new()
                .is("receiver", "the first")
                .is("place", "join_left"),
            "Polars takes the item beside a struct of one value in a join key, which the tables, \
             measured on a column, record as refused (#607)",
            "all join key expressions must be elementwise",
        ),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .one_of("receiver", BUT_THE_COLUMN)
                .one_of("place", ["pivot", "list.eval", "list.agg"]),
            "a body of a list and a pivot follow the element alone",
        )
        .saying("follow the element alone"),
    ]
}

fn known_of_contexts() -> Vec<Known<Kind>> {
    let item = |name: &'static str| Pattern::new().is("item", name);
    vec![
        polars_refuses(
            Pattern::new().is("context", "pivot aggregate"),
            FIELDS_IN_A_PIVOT,
            "`field` is not allowed in this context",
        ),
        polars_refuses(
            item("a column").starts("context", "join_left"),
            KEYS_OF_OTHER_NAMES,
            "datatypes of join keys don't match",
        ),
        polars_refuses(
            item("a field's sum over a key"),
            WINDOW_OVER_A_FIELD,
            "did not find a root column",
        ),
        walk_refuses(
            Pattern::new()
                .one_of("item", OF_ONE_VALUE_FOR_EACH_GROUP)
                .one_of(
                    "context",
                    [
                        "aggregate",
                        "aggregate > condition.value",
                        "pivot aggregate",
                    ],
                ),
            LOSES_OVER_NO_GROUP,
            "rule struct-body-keeps-its-dtype-over-no-group",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("item", WINDOWS_OF_A_LITERAL),
            WINDOW_OF_AN_UNTOLD_LITERAL,
        )
        .saying("the dtype of the expression before"),
        walk_refuses(
            item("a window of a literal summed").is("context", "pivot aggregate"),
            "the tables record that a window in the aggregate of a `pivot` can give another \
             length than its group, which Polars does on other rows (#607)",
            "the length of the window expression did not match",
        ),
        walk_refuses(
            item("a range of len()"),
            RANGE_OF_THE_ROWS,
            "rule values-meet-in-count",
        ),
        walk_refuses(
            item("a field gathered"),
            THE_DATA_DECIDE,
            "rule values-meet-in-count",
        ),
        walk_refuses(
            item("a field gathered"),
            "an `order_by` of one value in a window, which the tables record as refused (#607)",
            "the order by expression evaluated to a length",
        ),
    ]
}

fn known_of_scopes() -> Vec<Known<Kind>> {
    let form = |name: &'static str| Pattern::new().is("form", name);
    vec![
        walk_refuses(
            form("field of no name outside"),
            "`field([])` gives no column in Polars outside a struct body, which the walk refuses \
             as it does `field` of a name there (#613)",
            "rule field-stands-in-a-struct-body",
        ),
        walk_refuses(
            Pattern::new().starts("form", "field in list."),
            "in a body over elements Polars reads the fields of the struct by the position of the \
             element, which gives values of other rows that the grid does not compare (#613)",
            "rule field-stands-in-no-element-body",
        ),
        walk_refuses(
            form("a struct body after a literal in list.agg"),
            "Polars takes the constant body outside a group, where it gives one value for each \
             element (#611)",
            "rule aggregated-body-is-no-constant",
        ),
        polars_refuses(
            form("eval drops the read field"),
            "Polars types the receiver of a struct body inside another against the struct that \
             the outer one gives, which has no such field: a Polars bug candidate (#292)",
            "field not found: x",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            form("a struct body of a field of a literal struct")
                .one_of("place", ["select", "group_key", "sort"]),
            "a field made of a numeric literal without an explicit dtype has no dtype that the \
             walk tells (#459)",
        )
        .saying("the dtype of the expression before"),
        walk_refuses(
            form("a struct body of a field of a literal struct")
                .one_of("place", ["aggregate", "over", "over that joins"]),
            "Polars holds a field of a literal struct as a literal and runs the inner body, which \
             the walk refuses as it does one of a field of a struct of one value: stricter by \
             design (#613)",
            "rule struct-body-follows-no-field-of-one-value-in-a-group",
        ),
        walk_refuses(
            form("a struct body of an aggregated field of the first struct")
                .one_of("place", ["aggregate", "over", "over that joins"]),
            NO_OPERATOR_OF_ONE_VALUE,
            "rule struct-of-one-value-takes-operators-in-a-group",
        ),
        walk_refuses(
            form("a body of a field's list that reads no field").is("place", "aggregate"),
            LOSES_OVER_NO_GROUP,
            "rule struct-body-keeps-its-dtype-over-no-group",
        ),
        polars_refuses(
            form("a struct body whose receiver reads a field that the outer struct lacks"),
            "Polars types the receiver of a struct body inside another against the struct that \
             the outer one gives, which has no such field: a Polars bug candidate (#292)",
            "field not found: x",
        ),
        polars_refuses(
            form("a struct body that keeps the outer fields").is("place", "join_left"),
            KEYS_OF_OTHER_NAMES,
            "datatypes of join keys don't match",
        ),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "form",
                [
                    "field in cumulative_eval",
                    "a struct body after a literal in cumulative_eval",
                    "a struct body of elements in cumulative_eval",
                    "a struct body after a literal in list.agg",
                ],
            ),
            "the guard of the harness holds the cell back: Polars evaluates a constant body once \
             for each element, and one of `cumulative_eval` once for the column",
        )
        .saying("once for the whole column"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("place", "pivot"),
            "the element of a pivot is the root of its aggregate",
        )
        .saying("the element of a pivot is the root"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("place", ["list.eval", "list.agg"]),
            "the forms hold their own bodies of lists",
        )
        .saying("the forms hold their own bodies of lists"),
    ]
}

#[test]
fn a_method_after_a_field_is_what_polars_says() {
    methods_grid().assert_agree(&known_of_methods(), 1_000);
}

#[test]
fn a_function_of_a_field_is_what_polars_says() {
    functions_grid().assert_agree(&known_of_functions(), 300);
}

#[test]
fn a_struct_body_is_what_polars_says_after_every_struct_in_every_place() {
    receivers_grid().assert_agree(&known_of_receivers(), 1_000);
}

#[test]
fn a_struct_body_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known_of_contexts(), 500);
}

#[test]
fn the_scopes_of_struct_bodies_are_what_polars_says() {
    scopes_grid().assert_agree(&known_of_scopes(), 100);
}
