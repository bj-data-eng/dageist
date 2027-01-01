//! The grids of this file hold `Expr.cumulative_eval` and the scope of its body to Polars. They
//! check that the walk and Polars both allow or both refuse the step of each cell, and that they
//! give the same dtype.
//!
//! The body runs on each prefix of the values that the call follows, as on a group, so it gives a
//! scalar. The bodies, the methods and the functions are the axes of the grids of `list_bodies`,
//! and each method and function stands as it is and ended by `last`.
//!
//! What the grids cross:
//!
//! - the inner dtype: the columns of the world, the lists and the structs among them;
//! - the values of the column: with a null, without one and null alone, each asked on a table with
//!   no rows too. On nulls alone no prefix holds a value, so the dtype of the rows of a `select`
//!   shows whether the body keeps its dtype there, and it is held to the planned one where the walk
//!   allows the call and where it refuses it;
//! - `min_samples`: `-1`, `0`, `1`, `2`, the number of rows, one more and the greatest integer a
//!   document writes;
//! - the receiver: the column, calls that keep, drop, reduce and reorder its values, scalars,
//!   literals, connected values and lists, windows and conditions;
//! - the place of the call: a `select`, the aggregate of a grouping, a `having`, a window,
//!   `Expr.rolling`, the time groupings, a `pivot` and a body of a list or of `cumulative_eval`;
//! - a body that reads a column, beside one that reads the element alone, in each context;
//! - the engines.
//!
//! No grid asks Polars where it can read past the end of a buffer, which the guard of the harness
//! holds back: a constant body of `cumulative_eval` outside a `select`, whatever `min_samples` is,
//! `cumulative_eval` after a scalar in a group or a window, and a body that loses its dtype where
//! no prefix is selected, in a group or where a call reads it. The check of the plan holds back a
//! body that reads nothing of the prefix in the plan of its step too, whatever the guard says of
//! it.
//!
//! What the axes leave out is named on each.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::evaluates_a_body_for_each_element;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use polars::lazy::dsl::EvalVariant;
use polars::prelude::{DataFrame, DataType, Engine, IdxCa, NamedFrom, Series, df};
use serde_json::{Value, json};

use super::list_bodies::{
    ARCTAN2_OF_A_STRUCT, body, col_root, element, elements, engines, function_body, functions,
    in_a_context, inners, integer, integers, lists_of, literal, method_body, methods, own_inners,
    question,
};
use super::rolling::ExpressionContext;
use super::shared_lines::a_string_is_no_code;

/// The values that the column `l` of a table holds, of a column of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Held {
    /// A value, a null and another value.
    #[default]
    Mixed,
    /// The same values with no null.
    Values,
    /// Nulls alone.
    Nulls,
}

impl Held {
    const ALL: [(&'static str, Self); 3] = [
        ("a null among values", Self::Mixed),
        ("values", Self::Values),
        ("nulls", Self::Nulls),
    ];
}

/// The values of the column of the world `inner`, named `l`.
fn values_of(inner: &Column) -> Series {
    World::get()
        .frame()
        .column(&inner.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone()
        .with_name("l".into())
}

/// The table of the helpers `k`, `n`, `m` and `f`, the index `i`, the column `l` of values of
/// `inner` and the column `ll` of lists of them.
fn table_of(inner: &Column, held: Held) -> DataFrame {
    let values = values_of(inner);
    let l = match held {
        Held::Mixed => values.clone(),
        Held::Values => values
            .take(&IdxCa::new("".into(), [0_u32, 2, 0]))
            .expect("indices of the three values"),
        Held::Nulls => Series::full_null("l".into(), 3, values.dtype()),
    };
    let lists =
        lists_of(&values, [Some(&[0, 1, 2]), None, Some(&[2, 2, 0])]).with_name("ll".into());
    let mut table = World::get().of(&[]);
    for series in [l, lists, Series::new("i".into(), [0_i64, 1, 2])] {
        table
            .with_column(series.into())
            .expect("a column of three rows");
    }
    table
}

fn held_values() -> Choices<Held> {
    Choices::of("values", Held::ALL)
}

/// The values of the grids of the receivers and the columns, whose bodies keep their dtype.
fn some_and_none_null() -> Choices<Held> {
    held_values().keep_unless(|_, held| {
        (*held == Held::Nulls).then(|| {
            "the grids of the methods, the bodies and `min_samples` cross nulls alone".to_owned()
        })
    })
}

/// `cumulative_eval(held)`, with `min_samples` where it is given.
fn accumulated(held: Value, min_samples: Option<i64>) -> Value {
    let mut arguments = json!({ "expr": held });
    if let Some(samples) = min_samples {
        arguments["min_samples"] = json!({ "integer": samples });
    }
    call("Expr.cumulative_eval", arguments)
}

/// Each `min_samples` that a grid gives, and `None` for none.
const MIN_SAMPLES: [(&str, Option<i64>); 8] = [
    ("not given", None),
    ("-1", Some(-1)),
    ("0", Some(0)),
    ("1", Some(1)),
    ("2", Some(2)),
    ("the rows", Some(3)),
    ("one more than the rows", Some(4)),
    ("the greatest", Some(i64::MAX)),
];

/// The expression that `cumulative_eval` follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Receiver {
    #[default]
    Column,
    Sorted,
    Reversed,
    Shifted,
    Filtered,
    DroppedNulls,
    HeadOfOne,
    HeadOfTwo,
    First,
    Last,
    Max,
    Sum,
    Imploded,
    FirstPlusOne,
    FirstPlusTheColumn,
    CumSumPlusOne,
    HeadOfASum,
    Length,
    Literal,
    ShiftedLiteral,
    SummedLiteral,
    ListLiteral,
    ConnectedValue,
    ConnectedList,
    FirstOverAKey,
    SortedOverAKey,
    ConditionWithOtherwise,
    ConditionOfAggregates,
    RangeOfTheRows,
}

impl Receiver {
    const ALL: [(&'static str, Self); 29] = [
        ("the column", Self::Column),
        ("sorted", Self::Sorted),
        ("reversed", Self::Reversed),
        ("shifted", Self::Shifted),
        ("filtered", Self::Filtered),
        ("its values that are not null", Self::DroppedNulls),
        ("the head of one", Self::HeadOfOne),
        ("the head of two", Self::HeadOfTwo),
        ("the first", Self::First),
        ("the last", Self::Last),
        ("the max", Self::Max),
        ("the sum", Self::Sum),
        ("imploded", Self::Imploded),
        ("the first plus one", Self::FirstPlusOne),
        ("the first plus the column", Self::FirstPlusTheColumn),
        ("the running sum plus one", Self::CumSumPlusOne),
        ("the head of a sum", Self::HeadOfASum),
        ("len()", Self::Length),
        ("a literal", Self::Literal),
        ("a shifted literal", Self::ShiftedLiteral),
        ("a summed literal", Self::SummedLiteral),
        ("a list literal", Self::ListLiteral),
        ("a connected value", Self::ConnectedValue),
        ("a connected list", Self::ConnectedList),
        ("the first over a key", Self::FirstOverAKey),
        ("sorted over a key", Self::SortedOverAKey),
        (
            "a condition with an otherwise",
            Self::ConditionWithOtherwise,
        ),
        ("a condition of aggregates", Self::ConditionOfAggregates),
        ("a range of the rows", Self::RangeOfTheRows),
    ];

    /// The root and the methods of the receiver, which reads the column `l`.
    fn written(self) -> (Value, Vec<Value>) {
        let l = col_root("l");
        let first = || call("Expr.first", json!({}));
        let sum = || call("Expr.sum", json!({}));
        let head = |n: i64| call("Expr.head", json!({ "n": integer(n) }));
        let added = |other: Value| call("Expr.add", json!({ "other": other }));
        let over = || {
            call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("k")]) }),
            )
        };
        let five = || call("polars.lit", json!({ "value": { "integer": 5 } }));
        let condition = |predicate: Value, then: Value, otherwise: Value| {
            (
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
        match self {
            Self::Column => (l, Vec::new()),
            Self::Sorted => (l, vec![call("Expr.sort", json!({}))]),
            Self::Reversed => (l, vec![call("Expr.reverse", json!({}))]),
            Self::Shifted => (l, vec![call("Expr.shift", json!({}))]),
            Self::Filtered => (
                l,
                vec![call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![body(col_root("f"), Vec::new())]) }),
                )],
            ),
            Self::DroppedNulls => (l, vec![call("Expr.drop_nulls", json!({}))]),
            Self::HeadOfOne => (l, vec![head(1)]),
            Self::HeadOfTwo => (l, vec![head(2)]),
            Self::First => (l, vec![first()]),
            Self::Last => (l, vec![call("Expr.last", json!({}))]),
            Self::Max => (l, vec![call("Expr.max", json!({}))]),
            Self::Sum => (l, vec![sum()]),
            Self::Imploded => (l, vec![call("Expr.implode", json!({}))]),
            Self::FirstPlusOne => (l, vec![first(), added(integer(1))]),
            Self::FirstPlusTheColumn => (l, vec![first(), added(column("l"))]),
            Self::CumSumPlusOne => (l, vec![call("Expr.cum_sum", json!({})), added(integer(1))]),
            Self::HeadOfASum => (l, vec![sum(), head(2)]),
            Self::Length => (call("polars.len", json!({})), Vec::new()),
            Self::Literal => (five(), Vec::new()),
            Self::ShiftedLiteral => (five(), vec![call("Expr.shift", json!({}))]),
            Self::SummedLiteral => (five(), vec![sum()]),
            Self::ListLiteral => (
                call(
                    "polars.lit",
                    json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
                ),
                Vec::new(),
            ),
            Self::ConnectedValue => (json!({ "input": "value" }), Vec::new()),
            Self::ConnectedList => (json!({ "input": "series" }), Vec::new()),
            Self::FirstOverAKey => (l, vec![first(), over()]),
            Self::SortedOverAKey => (l, vec![call("Expr.sort", json!({})), over()]),
            Self::ConditionWithOtherwise => {
                condition(body(col_root("f"), Vec::new()), column("l"), column("l"))
            }
            Self::ConditionOfAggregates => condition(
                body(
                    col_root("n"),
                    vec![sum(), call("Expr.gt", json!({ "other": integer(0) }))],
                ),
                body(col_root("l"), vec![first()]),
                body(col_root("l"), vec![first()]),
            ),
            Self::RangeOfTheRows => (
                call(
                    "polars.int_range",
                    json!({
                        "start": integer(0),
                        "end": body(call("polars.len", json!({})), Vec::new()),
                    }),
                ),
                Vec::new(),
            ),
        }
    }
}

fn receivers() -> Choices<Receiver> {
    Choices::of("receiver", Receiver::ALL).leave_out(
        "a condition with no otherwise",
        "a method follows a condition in a document only after `otherwise`",
    )
}

/// Where the call of a cell stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    #[default]
    Select,
    Aggregate,
    Having,
    Window,
    Rolling,
    Dynamic,
    RollingGroups,
    Pivot,
    ListBody,
    CumulativeBody,
}

impl Place {
    const ALL: [(&'static str, Self); 10] = [
        ("select", Self::Select),
        ("agg", Self::Aggregate),
        ("having", Self::Having),
        ("over", Self::Window),
        ("Expr.rolling", Self::Rolling),
        ("agg of group_by_dynamic", Self::Dynamic),
        ("agg of rolling", Self::RollingGroups),
        ("pivot aggregate", Self::Pivot),
        ("a body of list.eval", Self::ListBody),
        ("a body of cumulative_eval", Self::CumulativeBody),
    ];

    /// Whether the receiver is evaluated in a body, where its column is the element.
    fn is_a_body(self) -> bool {
        matches!(self, Self::ListBody | Self::CumulativeBody)
    }
}

fn places() -> Choices<Place> {
    Choices::of("place", Place::ALL)
}

/// What the body of a receivers or a columns cell is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Body {
    #[default]
    Sum,
    Length,
}

fn bodies_of_receivers() -> Choices<Body> {
    Choices::of("body", [("a sum", Body::Sum), ("len()", Body::Length)])
}

impl Body {
    fn written(self) -> Value {
        match self {
            Self::Sum => elements(vec![call("Expr.sum", json!({}))]),
            Self::Length => body(call("polars.len", json!({})), Vec::new()),
        }
    }
}

/// One cell of the grids.
#[derive(Default, Clone)]
struct Point {
    inner: Option<Column>,
    held: Held,
    receiver: Receiver,
    body: Option<Value>,
    min_samples: Option<i64>,
    place: Place,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
    method: Option<&'static Entry>,
    ended: bool,
}

/// The words of why a cell is not asked: the plan of its step evaluates a body of `cumulative_eval`
/// that reads nothing of its prefix, and the call stands outside a `select`.
const CONSTANT_OUTSIDE_A_SELECT: &str = "the plan of the step holds a body of `cumulative_eval` that reads nothing of its prefix, on which Polars can read past the end of a buffer, so outside a `select` it is not asked";

/// `case`, unless `selected` and the plan of its step holds a body of `cumulative_eval`, at any
/// `min_samples` that the grids give, that reads nothing of its prefix. The plan is read and no row
/// is.
fn unless_constant(case: Case, selected: bool) -> Result<Case, String> {
    if selected {
        return Ok(case);
    }
    let variants: Vec<EvalVariant> = MIN_SAMPLES
        .iter()
        .filter_map(|(_, samples)| usize::try_from(samples.unwrap_or(1)).ok())
        .map(|min_samples| EvalVariant::Cumulative { min_samples })
        .collect();
    let constant = case.document.steps().first().is_some_and(|step| {
        let connected = |_: &str| None;
        dageist_polars_fuzz::panics::watch(|| {
            ask::plan_of_step(step, &case.working, Connected::tables(&connected))
                .ok()
                .is_some_and(|frame| {
                    evaluates_a_body_for_each_element(&frame, &variants).unwrap_or(false)
                })
        })
        .unwrap_or(false)
    });
    if constant {
        return Err(CONSTANT_OUTSIDE_A_SELECT.to_owned());
    }
    Ok(case)
}

/// The step `entry` of `arguments` on `table` with `connections`.
fn stepped(
    entry: &str,
    arguments: Value,
    table: DataFrame,
    connections: Connections,
) -> Result<Case, String> {
    Case::of_step(entry, arguments, table, connections)
}

/// The case of `held`, an expression, at `place` on `table`.
fn placed(
    place: Place,
    held: Value,
    table: DataFrame,
    connections: Connections,
) -> Result<Case, String> {
    let selected = |item: Value| {
        stepped(
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
            table.clone(),
            connections.clone(),
        )
    };
    let aggregate = || {
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![held.clone()]) }),
        )]
    };
    let grouped = |entry: &str, arguments: Value| {
        let text = doc::document(vec![doc::window_grouping(
            "s",
            entry,
            arguments,
            aggregate(),
        )]);
        Case::of_document(&text, table.clone(), connections.clone())
    };
    let over = || {
        call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]) }),
        )
    };
    let case = match place {
        Place::Select => return selected(held),
        Place::Aggregate => grouped(
            "LazyFrame.group_by",
            json!({ "by": many(vec![column("k")]) }),
        ),
        Place::Having => {
            let predicate = doc::then(
                held.clone(),
                [
                    call("Expr.last", json!({})),
                    call("Expr.is_not_null", json!({})),
                ],
            );
            let text = doc::document(vec![doc::grouping(
                "s",
                json!({ "by": many(vec![column("k")]) }),
                vec![
                    call(
                        "LazyGroupBy.having",
                        json!({ "predicates": many(vec![predicate]) }),
                    ),
                    call("LazyGroupBy.len", json!({})),
                ],
            )]);
            Case::of_document(&text, table.clone(), connections.clone())
        }
        Place::Window => selected(doc::then(held.clone(), [over()])),
        Place::Rolling => selected(doc::then(
            held.clone(),
            [call(
                "Expr.rolling",
                json!({ "index_column": { "columns": ["i"] }, "period": { "duration": "2i" } }),
            )],
        )),
        Place::Dynamic => grouped(
            "LazyFrame.group_by_dynamic",
            json!({ "index_column": { "columns": ["i"] }, "every": { "duration": "2i" } }),
        ),
        Place::RollingGroups => grouped(
            "LazyFrame.rolling",
            json!({ "index_column": { "columns": ["i"] }, "period": { "duration": "2i" } }),
        ),
        Place::Pivot => stepped(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["l"] },
                "aggregate_function": held.clone(),
            }),
            table.clone(),
            connections
                .clone()
                .table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
        Place::ListBody => selected(body(
            col_root("ll"),
            vec![call("Expr.list.eval", json!({ "expr": held.clone() }))],
        )),
        Place::CumulativeBody => selected(body(
            col_root("l"),
            vec![accumulated(
                doc::then(held.clone(), [call("Expr.last", json!({}))]),
                None,
            )],
        )),
    }?;
    unless_constant(case, false)
}

/// The case of a cell of the receivers: the receiver, `cumulative_eval` and the call that ends a
/// pivot's aggregate, at its place.
fn case_of_receiver(point: &Point) -> Result<Case, String> {
    let inner = point.inner.as_ref().ok_or("no inner dtype")?;
    let table = table_of(inner, point.held);
    let held = point.body.clone().ok_or("no body")?;
    let (root, mut methods) = point.receiver.written();
    // A body and the aggregate of a `pivot` read the values of the column as `element()`.
    let elements_are_read = point.place.is_a_body() || point.place == Place::Pivot;
    let root = if elements_are_read && root == col_root("l") {
        element()
    } else {
        root
    };
    methods.push(accumulated(held, point.min_samples));
    if point.place == Place::Pivot {
        methods.push(call("Expr.first", json!({})));
    }
    let item = expression_from(root, methods);
    let connections = match point.receiver {
        Receiver::ConnectedValue => Connections::new().value("value", 5),
        Receiver::ConnectedList => Connections::new().list(
            "series",
            table
                .column("l")
                .expect("the column")
                .as_materialized_series()
                .clone()
                .with_name("series".into()),
        ),
        _ => Connections::new(),
    };
    placed(point.place, item, table, connections)
}

/// The case of a cell of a body in a context of the tables: the column `l` followed by
/// `cumulative_eval` of the body.
fn case_of(point: &Point) -> Result<Case, String> {
    let inner = point.inner.as_ref().ok_or("no inner dtype")?;
    let table = table_of(inner, point.held);
    let held = point.body.clone().ok_or("no body")?;
    let expression_context = point
        .expression_context
        .unwrap_or_else(super::rolling::select);
    let pivoted = expression_context == ExpressionContext::PivotAggregate;
    let (root, mut methods) = point.receiver.written();
    let root = if pivoted && root == col_root("l") {
        element()
    } else {
        root
    };
    methods.push(accumulated(held, point.min_samples));
    if pivoted {
        methods.push(call("Expr.first", json!({})));
    }
    let case = in_a_context(
        expression_context,
        expression_from(root, methods),
        table,
        None,
    )?;
    unless_constant(case, expression_context == super::rolling::select())
}

/// The words of the walk's side of a cell whose rows do not hold the dtype that Polars plans.
const ROWS_LOSE_WHAT_THE_WALK_REFUSES: &str = "the walk refuses the call";
const ROWS_LOSE_WHAT_THE_WALK_ALLOWS: &str = "the walk allows the call";

/// Judges the case that `built` gives of `point`. In a `select`, the dtype that the walk gives is
/// held to the one that Polars plans, and the dtype of the rows to the planned one, whether the
/// walk allows the call or refuses it.
fn judged_as(
    point: &Point,
    question: &Question,
    built: fn(&Point) -> Result<Case, String>,
) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let judged = question.judge(built(point));
    let selected = point.place == Place::Select
        && point
            .expression_context
            .is_none_or(|context| context == super::rolling::select());
    let walk = match judged.outcome() {
        Outcome::BothAllow => ROWS_LOSE_WHAT_THE_WALK_ALLOWS,
        Outcome::WalkRefusesOnly { .. } => ROWS_LOSE_WHAT_THE_WALK_REFUSES,
        _ => return judged,
    };
    if !selected {
        return judged;
    }
    let Ok(case) = built(point) else {
        return judged;
    };
    if *judged.outcome() == Outcome::BothAllow
        && let Some(difference) = dageist_polars_fuzz::judge::exact_end_dtype_difference(&case)
    {
        return Judged::new(Outcome::DtypeDiffers(difference));
    }
    let engine = point.engine.unwrap_or(Engine::Auto);
    match dageist_polars_fuzz::judge::rows_dtype_difference(&case, engine) {
        Some(difference) => Judged::new(Outcome::DtypeDiffers(format!("{walk}, and {difference}"))),
        None => judged,
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    judged_as(point, question, case_of)
}

/// Whether a method or a function of a cell stands as it is or ended by `last`.
fn ends() -> Choices<bool> {
    Choices::of("ended", [("as it is", false), ("by last", true)])
}

/// `held` ended by `last` where the cell ends it.
fn ending(held: Value, ended: bool) -> Value {
    if ended {
        doc::then(held, [call("Expr.last", json!({}))])
    } else {
        held
    }
}

/// The grid of every method after `element()` of every inner dtype, in a `select`.
fn methods_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("cumulative-eval-methods")
        .axis(inners(), |point, inner| point.inner = Some(inner.clone()))
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(ends(), |point, ended| point.ended = *ended)
        .axis(held_values(), |point, held| point.held = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut held = point.clone();
            match held
                .method
                .zip(held.inner.as_ref())
                .ok_or_else(|| "no method".to_owned())
                .and_then(|(entry, inner)| method_body(entry, inner))
            {
                Ok(body) => {
                    held.body = Some(ending(body, held.ended));
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// The grid of every function given `element()`, of the inner dtypes of the forms, in a `select`.
fn functions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("cumulative-eval-functions")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(functions(), |point, entry| point.method = Some(entry))
        .axis(ends(), |point, ended| point.ended = *ended)
        .axis(held_values(), |point, held| point.held = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let of_a_struct = point
                .inner
                .as_ref()
                .is_some_and(|inner| matches!(inner.dtype, DataType::Struct(_)));
            if of_a_struct
                && point
                    .method
                    .is_some_and(|entry| entry.id().as_str() == "polars.arctan2")
            {
                return Judged::new(Outcome::Unbuildable(ARCTAN2_OF_A_STRUCT.to_owned()));
            }
            let mut held = point.clone();
            match held
                .method
                .zip(held.inner.as_ref())
                .ok_or_else(|| "no function".to_owned())
                .and_then(|(entry, inner)| function_body(entry, inner))
            {
                Ok(body) => {
                    held.body = Some(ending(body, held.ended));
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// `when(predicate).then(statement)`, a null literal otherwise, ended by `last`.
fn of_a_condition(predicate: Value, statement: Value) -> Value {
    body(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        vec![
            call("When.then", json!({ "statement": statement })),
            call(
                "Then.otherwise",
                json!({ "statement": literal(json!({ "boolean": null })) }),
            ),
            call("Expr.last", json!({})),
        ],
    )
}

/// The forms of a body, each by its label.
fn body_forms() -> Vec<(&'static str, Value)> {
    let of = |name: &str| call(name, json!({}));
    let ended = |names: &[&str]| elements(names.iter().map(|name| of(name)).collect());
    let added = |other: Value| call("Expr.add", json!({ "other": other }));
    let root = |name: &str| body(call(name, json!({})), Vec::new());
    let one = || literal(json!({ "integer": 1 }));
    let lit = |then: Vec<Value>| {
        body(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            then,
        )
    };
    let compared = |name: &str, other: Value| call(name, json!({ "other": other }));
    vec![
        ("element()", ended(&[])),
        ("first()", root("polars.first")),
        (
            "nth(0)",
            body(
                call(
                    "polars.nth",
                    json!({ "indices": { "list": [{ "integer": 0 }] } }),
                ),
                Vec::new(),
            ),
        ),
        ("col(\"\")", body(col_root(""), Vec::new())),
        ("the sum", ended(&["Expr.sum"])),
        ("the min", ended(&["Expr.min"])),
        ("the max", ended(&["Expr.max"])),
        ("the mean", ended(&["Expr.mean"])),
        ("the median", ended(&["Expr.median"])),
        ("the standard deviation", ended(&["Expr.std"])),
        ("the count", ended(&["Expr.count"])),
        ("the number of values", ended(&["Expr.len"])),
        ("the null count", ended(&["Expr.null_count"])),
        ("the number of unique values", ended(&["Expr.n_unique"])),
        ("the first", ended(&["Expr.first"])),
        ("the last", ended(&["Expr.last"])),
        ("imploded", ended(&["Expr.implode"])),
        ("len()", root("polars.len")),
        ("the running sum", ended(&["Expr.cum_sum"])),
        (
            "the running sum, last",
            ended(&["Expr.cum_sum", "Expr.last"]),
        ),
        ("sorted", ended(&["Expr.sort"])),
        ("sorted, first", ended(&["Expr.sort", "Expr.first"])),
        (
            "the head",
            elements(vec![call("Expr.head", json!({ "n": integer(1) }))]),
        ),
        (
            "doubled",
            elements(vec![call("Expr.mul", json!({ "other": integer(2) }))]),
        ),
        (
            "doubled, last",
            elements(vec![
                call("Expr.mul", json!({ "other": integer(2) })),
                of("Expr.last"),
            ]),
        ),
        (
            "the number of values that are not null",
            elements(vec![
                call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![ended(&["Expr.is_not_null"])]) }),
                ),
                of("Expr.len"),
            ]),
        ),
        (
            "the first over the element",
            elements(vec![
                of("Expr.first"),
                call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![ended(&[])]) }),
                ),
            ]),
        ),
        (
            "the first over two partitions of the element",
            elements(vec![
                of("Expr.first"),
                call(
                    "Expr.over",
                    json!({
                        "partition_by": many(vec![ended(&[])]),
                        "more_exprs": many(vec![ended(&[])]),
                    }),
                ),
            ]),
        ),
        ("the product", ended(&["Expr.product"])),
        (
            "a condition of the element beside its max",
            of_a_condition(ended(&["Expr.is_null"]), ended(&["Expr.max"])),
        ),
        (
            "a condition of an aggregation over the element",
            of_a_condition(ended(&["Expr.has_nulls"]), ended(&[])),
        ),
        (
            "a condition of a column",
            of_a_condition(
                body(col_root("n"), vec![compared("Expr.gt", integer(1))]),
                ended(&[]),
            ),
        ),
        (
            "fill_nan by the first",
            elements(vec![
                call("Expr.fill_nan", json!({ "value": ended(&["Expr.first"]) })),
                of("Expr.last"),
            ]),
        ),
        (
            "the diff of the imploded elements",
            ended(&["Expr.implode", "Expr.list.diff"]),
        ),
        (
            "a literal sorted by a column",
            body(
                call(
                    "polars.lit",
                    json!({ "value": { "integer": 1 }, "dtype": doc::dtype("Int64") }),
                ),
                vec![call(
                    "Expr.sort_by",
                    json!({ "by": many(vec![column("n")]) }),
                )],
            ),
        ),
        (
            "a condition of aggregates",
            body(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![elements(vec![
                        of("Expr.len"),
                        compared("Expr.gt", one()),
                    ])]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": ended(&["Expr.first"]) })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": ended(&["Expr.last"]) }),
                    ),
                ],
            ),
        ),
        (
            "a body in the body",
            elements(vec![of("Expr.implode"), call("Expr.list.sum", json!({}))]),
        ),
        (
            "list.agg in the body",
            elements(vec![
                of("Expr.implode"),
                call("Expr.list.agg", json!({ "expr": ended(&["Expr.sum"]) })),
            ]),
        ),
        (
            "cumulative_eval in the body",
            elements(vec![
                accumulated(ended(&["Expr.sum"]), None),
                of("Expr.last"),
            ]),
        ),
        (
            "a struct of the last",
            body(
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![ended(&["Expr.last"])]) }),
                ),
                Vec::new(),
            ),
        ),
        (
            "an alias of the sum",
            elements(vec![
                of("Expr.sum"),
                call("Expr.alias", json!({ "name": { "string": "z" } })),
            ]),
        ),
        (
            "a sum plus len()",
            elements(vec![of("Expr.sum"), added(root("polars.len"))]),
        ),
        ("every column", root("polars.all")),
        (
            "every column but k",
            body(
                call("polars.exclude", json!({ "columns": { "columns": ["k"] } })),
                Vec::new(),
            ),
        ),
        ("an integer literal", lit(Vec::new())),
        ("a string literal", literal(json!({ "string": "a" }))),
        ("a null literal", literal(json!({ "boolean": null }))),
        (
            "a list literal",
            literal(json!({ "list": [{ "integer": 1 }, { "integer": 2 }] })),
        ),
        ("the sum of a literal", lit(vec![of("Expr.sum")])),
        ("the first of a literal", lit(vec![of("Expr.first")])),
        (
            "the running sum of a literal, last",
            lit(vec![of("Expr.cum_sum"), of("Expr.last")]),
        ),
        ("a bound of the element", ended(&["Expr.upper_bound"])),
        (
            "a bound of the sum",
            ended(&["Expr.sum", "Expr.lower_bound"]),
        ),
        (
            "a count compared with 0",
            body(
                call("polars.len", json!({})),
                vec![compared("Expr.ge", literal(json!({ "integer": 0 })))],
            ),
        ),
    ]
}

/// The grid of every form of a body, in a `select`.
fn bodies_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (label != "select").then(|| {
            "the grid of the contexts crosses the contexts, with the bodies that keep their dtype \
             where no prefix of a group is selected"
                .to_owned()
        })
    });
    Grid::<Point>::new("cumulative-eval-bodies")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(
            Choices::of("body", body_forms()).leave_out(
                "rolling over the element",
                "the guard of the window sizes cannot count the windows of a `rolling` whose \
                 index is the element, so no cell of it is asked of Polars; a test of \
                 `dageist-editor` holds the rule that refuses it",
            ),
            |point, held| point.body = Some(held.clone()),
        )
        .axis(held_values(), |point, held| point.held = *held)
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The bodies that the grid of `min_samples` crosses.
fn bodies_of_min_samples() -> Vec<(&'static str, Value)> {
    let held = [
        "element()",
        "the sum",
        "the first",
        "len()",
        "imploded",
        "an integer literal",
        "the sum of a literal",
        "a bound of the sum",
        "a count compared with 0",
        "the running sum, last",
        "the product",
        "a literal sorted by a column",
    ];
    body_forms()
        .into_iter()
        .filter(|(label, _)| held.contains(label))
        .collect()
}

/// The grid of `min_samples`, at each side of each of its edges.
fn min_samples_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(label, "select" | "aggregate"))
            .then(|| "the grid of the contexts holds it".to_owned())
    });
    Grid::<Point>::new("cumulative-eval-min-samples")
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(Choices::of("min_samples", MIN_SAMPLES), |point, samples| {
            point.min_samples = *samples
        })
        .axis(
            Choices::of("body", bodies_of_min_samples()),
            |point, held| point.body = Some(held.clone()),
        )
        .axis(held_values(), |point, held| point.held = *held)
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of the calls on lists that give `List(Null)` for lists that are all null, `list.diff`
/// and `list.gather_every` with a step from each list, which the walk takes in a `select` at
/// `min_samples=0` alone.
fn list_diff_grid() -> Verdicts<Outcome> {
    let question = question();
    let lists = own_inners().keep_unless(|_, inner| {
        (!matches!(inner.dtype, DataType::List(_)))
            .then(|| "`list.diff` and `list.gather_every` follow a list".to_owned())
    });
    let diffed = elements(vec![
        call("Expr.list.diff", json!({})),
        call("Expr.last", json!({})),
    ]);
    let gathered = elements(vec![
        call(
            "Expr.list.gather_every",
            json!({ "n": elements(vec![call("Expr.list.len", json!({}))]) }),
        ),
        call("Expr.last", json!({})),
    ]);
    Grid::<Point>::new("cumulative-eval-list-diff")
        .axis(lists, |point, inner| point.inner = Some(inner.clone()))
        .axis(
            Choices::of("min_samples", [("not given", None), ("0", Some(0))]),
            |point, samples| point.min_samples = *samples,
        )
        .axis(
            Choices::of(
                "body",
                [
                    ("the diff", diffed),
                    ("every value by the length of its list", gathered),
                ],
            ),
            |point, held| point.body = Some(held.clone()),
        )
        .axis(held_values(), |point, held| point.held = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

fn known_of_list_diff() -> Vec<Known<Kind>> {
    vec![
        lost_on_nulls(),
        kept_here(),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("body", "the diff")
                .is("min_samples", "0")
                .is("values", "nulls"),
            "`list.diff` of lists that are all null gives `List(Null)` with every prefix run too, \
             which the walk takes in a `select` at `min_samples=0` (#732)",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_ALLOWS),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("body", "every value by the length of its list")
                .is("min_samples", "0")
                .is("values", "nulls"),
            "`list.gather_every` with a step from each list gives `List(Null)` of lists that are \
             all null with every prefix run too, which the walk takes in a `select` at \
             `min_samples=0` (a Polars bug candidate, #292)",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_ALLOWS),
    ]
}

/// The grid of every receiver in every place.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("cumulative-eval-receivers")
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(receivers(), |point, receiver| point.receiver = *receiver)
        .axis(places(), |point, place| point.place = *place)
        .axis(bodies_of_receivers(), |point, held| {
            point.body = Some(held.written())
        })
        .axis(some_and_none_null(), |point, held| point.held = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_as(point, &question, case_of_receiver))
}

/// The bodies that read a column of the table.
fn column_bodies() -> Vec<(&'static str, Value)> {
    let column_of = |name: &str| body(col_root(name), Vec::new());
    let sum = || call("Expr.sum", json!({}));
    let added = |other: Value| call("Expr.add", json!({ "other": other }));
    let read = || elements(vec![sum(), added(column_of("n"))]);
    vec![
        ("a column", column_of("n")),
        ("the sum of a column", body(col_root("n"), vec![sum()])),
        ("the sum plus a column", read()),
        (
            "the number of values where a column holds",
            elements(vec![
                call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![column_of("f")]) }),
                ),
                call("Expr.len", json!({})),
            ]),
        ),
        (
            "a constraint",
            body(
                call(
                    "polars.when",
                    json!({ "constraints": doc::named(vec![("f", literal(json!({ "boolean": true })))]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": elements(vec![sum()]) })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": elements(vec![sum()]) }),
                    ),
                ],
            ),
        ),
        (
            "a column in a body in the body",
            elements(vec![
                call("Expr.implode", json!({})),
                call(
                    "Expr.list.eval",
                    json!({ "expr": elements(vec![added(column_of("n"))]) }),
                ),
                call("Expr.list.sum", json!({})),
            ]),
        ),
        (
            "a column in a cumulative_eval in the body",
            elements(vec![
                accumulated(read(), None),
                call("Expr.last", json!({})),
            ]),
        ),
        (
            "a window over a column",
            elements(vec![
                sum(),
                call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column("n")]) }),
                ),
            ]),
        ),
        (
            "a window over a column, its second partition",
            elements(vec![
                sum(),
                call(
                    "Expr.over",
                    json!({
                        "partition_by": many(vec![elements(Vec::new())]),
                        "more_exprs": many(vec![column("n")]),
                    }),
                ),
                call("Expr.first", json!({})),
            ]),
        ),
        (
            "a window ordered by a column",
            elements(vec![
                sum(),
                call("Expr.over", json!({ "order_by": many(vec![column("n")]) })),
                call("Expr.first", json!({})),
            ]),
        ),
        (
            "two columns",
            body(
                call("polars.col", json!({ "name": { "columns": ["n", "m"] } })),
                Vec::new(),
            ),
        ),
    ]
}

/// The grid of a body that reads a column after every receiver, in the contexts that evaluate a
/// receiver differently.
fn columns_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(
            label,
            "select"
                | "filter"
                | "sort"
                | "aggregate"
                | "having"
                | "window"
                | "window that joins"
                | "pivot_aggregate"
        ))
        .then(|| "the grid of the contexts holds it".to_owned())
    });
    let held_receivers = receivers().keep_unless(|_, receiver| {
        (!matches!(
            receiver,
            Receiver::Column
                | Receiver::HeadOfOne
                | Receiver::HeadOfTwo
                | Receiver::Filtered
                | Receiver::First
                | Receiver::Literal
                | Receiver::ListLiteral
                | Receiver::ConnectedValue
                | Receiver::ConnectedList
                | Receiver::SortedOverAKey
        ))
        .then(|| "the grid of the receivers crosses every receiver".to_owned())
    });
    Grid::<Point>::new("cumulative-eval-columns")
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(Choices::of("body", column_bodies()), |point, held| {
            point.body = Some(held.clone())
        })
        .axis(held_receivers, |point, receiver| point.receiver = *receiver)
        .axis(some_and_none_null(), |point, held| point.held = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let built = |point: &Point| {
                if matches!(
                    point.receiver,
                    Receiver::ConnectedValue | Receiver::ConnectedList
                ) {
                    let mut at = point.clone();
                    at.place = match point.expression_context {
                        Some(ExpressionContext::Context(context))
                            if context == Context::step(Outer::Aggregate) =>
                        {
                            Place::Aggregate
                        }
                        Some(ExpressionContext::Window) => Place::Window,
                        Some(context) if context != super::rolling::select() => {
                            return Err(
                                "a connected input stands in a `select`, an `agg` and a window here"
                                    .to_owned(),
                            );
                        }
                        _ => Place::Select,
                    };
                    case_of_receiver(&at)
                } else {
                    case_of(point)
                }
            };
            judged_as(point, &question, built)
        })
}

/// The bodies that the grid of the contexts crosses.
fn context_bodies() -> Vec<(&'static str, Value)> {
    let held = body_forms();
    let reading = column_bodies();
    held.into_iter()
        .filter(|(label, _)| {
            matches!(
                *label,
                "element()" | "the sum" | "the last" | "len()" | "an integer literal"
            )
        })
        .chain(
            reading
                .into_iter()
                .filter(|(label, _)| matches!(*label, "a column" | "the sum plus a column")),
        )
        .collect()
}

/// The grid of every context, with a body that reads a column and with one that does not.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("cumulative-eval-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(Choices::of("body", context_bodies()), |point, held| {
            point.body = Some(held.clone())
        })
        .axis(
            receivers().keep_unless(|_, receiver| {
                (!matches!(
                    receiver,
                    Receiver::Column
                        | Receiver::First
                        | Receiver::Literal
                        | Receiver::SortedOverAKey
                ))
                .then(|| "the grid of the receivers crosses every receiver".to_owned())
            }),
            |point, receiver| point.receiver = *receiver,
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The forms of a body that are constant, on which a debug build of Polars panics at
/// `min_samples >= 1`.
const CONSTANT_FORMS: [&str; 9] = [
    "a literal sorted by a column",
    "a bound of the element",
    "a bound of the sum",
    "a list literal",
    "a null literal",
    "a string literal",
    "an integer literal",
    "the first of a literal",
    "the sum of a literal",
];

/// The words of a debug build of Polars where it repeats one value over the rows of
/// `cumulative_eval`: the release takes the value, and no index is read.
const INDEX_PAST_ONE_VALUE: &str = "check_bounds_ca(indices, self.len() as IdxSize)";

const CONSTANT_IN_A_DEBUG_BUILD: &str = "at `min_samples >= 1` Polars repeats the one value of a \
     body that reads nothing of the prefix with indices past it, which a debug build asserts on; \
     the release, which the Python release shows, gives the value (#292)";

/// The words of the walk's refusal of a body that can lose its dtype.
const KEEPS_ITS_DTYPE: &str = "rule cumulative-eval-body-keeps-its-dtype";

/// The cells of a column of nulls alone, of which no prefix holds a value, where the rows do not
/// hold the dtype that Polars plans and the walk refuses the call.
fn lost_on_nulls() -> Known<Kind> {
    Known::new(
        Kind::DtypeDiffers,
        Pattern::new().is("values", "nulls"),
        "on nulls alone Polars gives another dtype than it plans, as where it runs the body on no \
         prefix, which the walk refuses (#612)",
    )
    .saying(ROWS_LOSE_WHAT_THE_WALK_REFUSES)
}

/// The cells where Polars gives the planned dtype and the walk refuses the body for the dtype that
/// it can lose.
fn kept_here() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new(),
        "Polars gives the planned dtype here, as where a prefix holds `min_samples` values, and \
         the walk refuses the call whatever the values: stricter by design (#612)",
    )
    .saying(KEEPS_ITS_DTYPE)
}

/// The words of why a cell is not asked where the guard of the harness holds it back.
const HELD_BACK: &str = "the guard of the harness holds the cell back, because Polars can read past \
     the end of a buffer on some of these forms, and that it is right on this one is not asked of \
     it";

fn held_back() -> Known<Kind> {
    Known::new(Kind::Unbuildable, Pattern::new(), HELD_BACK)
        .saying("so a document where a group or a window evaluates one")
}

/// The methods of which the walk tells no dtype of an argument beside an element.
const GIVEN_BESIDE_AN_ELEMENT: [&str; 21] = [
    "Expr.ewm_mean_by",
    "Expr.add",
    "Expr.append",
    "Expr.arr.count_matches",
    "Expr.clip",
    "Expr.dot",
    "Expr.dt.combine",
    "Expr.eq",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.list.concat",
    "Expr.list.count_matches",
    "Expr.mod",
    "Expr.replace",
    "Expr.sub",
    "Expr.truediv",
    "Expr.x_log_y",
];

/// The methods that the tables refuse at execution of a column of the dtype `Null`.
const REFUSED_OF_NULLS: [&str; 17] = [
    "Expr.arg_true",
    "Expr.cbrt",
    "Expr.cum_max",
    "Expr.cum_prod",
    "Expr.cum_sum",
    "Expr.ewm_mean",
    "Expr.ewm_mean_by",
    "Expr.hist",
    "Expr.interpolate_by",
    "Expr.peak_max",
    "Expr.product",
    "Expr.replace_strict",
    "Expr.rolling_kurtosis",
    "Expr.rolling_max",
    "Expr.rolling_rank",
    "Expr.rolling_sum",
    "Expr.rolling_mean",
];

fn known_of_methods() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let data = |method: &'static str, words: &'static str| {
        Known::new(
            Kind::PolarsRefusesOnly,
            of(&[method]),
            "what Polars refuses depends on the values, which the walk does not read",
        )
        .saying(words)
    };
    vec![
        a_string_is_no_code(of(&["Expr.cat.to"]).is("inner dtype", "String")),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.cat.to"])
                .is("inner dtype", "Struct(x: Int64, y: String)")
                .is("values", "nulls"),
            "Polars casts no value of a `Struct` of nulls alone, where the rule refuses a `Struct` \
             whatever it holds: stricter by design (#834)",
        )
        .saying("rule cat-to-takes-codes"),
        lost_on_nulls(),
        kept_here(),
        Known::new(
            Kind::DtypeDiffers,
            of(&[
                "Expr.and_",
                "Expr.cbrt",
                "Expr.ewm_mean",
                "Expr.interpolate",
                "Expr.rolling_mean",
                "Expr.rolling_std",
            ])
            .one_of("values", ["a null among values", "values"]),
            "the call gives another dtype than Polars plans whatever the prefixes, as the tables \
             record, which the walk refuses (#607)",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_REFUSES),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("inner dtype", "Null")
                .one_of("values", ["a null among values", "values"]),
            "a column of the dtype `Null` holds no value, so no prefix holds one, and Polars gives \
             another dtype than it plans, which the walk refuses (#612)",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_REFUSES),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.replace_strict"]).is("values", "nulls"),
            "the tables record that Polars refuses `replace_strict` of a `List`; on nulls alone \
             Polars runs the body on no prefix and takes it: stricter by design (#607)",
        )
        .saying("tables of Polars at SchemaResolution"),
        Known::new(
            Kind::DtypeDiffers,
            of(&["Expr.list.diff"]).one_of("values", ["a null among values", "values"]),
            "`list.diff` of `Decimal` values gives precision 38 with every prefix run too (a \
             Polars bug candidate, #292), which the walk refuses",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_REFUSES),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("values", "nulls"),
            "the tables record that Polars refuses the call where it computes its values; no \
             prefix of nulls alone holds `min_samples` values, so Polars runs the body on none and \
             takes it: stricter by design (#607)",
        )
        .saying("tables of Polars at Execution"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&GIVEN_BESIDE_AN_ELEMENT),
            "the walk tells no dtype of a literal without an explicit dtype beside a nested, \
             temporal, decimal, small or null element, as outside a body (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&["Expr.implode", "Expr.repeat_by"]),
            "a list of lists, arrays or structs has no class, and the walk judges no call of the \
             tables that follows one, such as `last` (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.reverse"]),
            "the walk refuses `reverse` of an `Array` of an inner dtype on which Polars does not \
             implement it, as outside a body: stricter by design (#607)",
        )
        .saying("rule element-dtype-is-implemented"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&[
                "Expr.add",
                "Expr.approx_quantile",
                "Expr.cast",
                "Expr.diff",
                "Expr.floordiv",
                "Expr.mod",
                "Expr.replace_strict",
                "Expr.reverse",
                "Expr.rolling_std",
                "Expr.sub",
                "Expr.to_physical",
                "Expr.truediv",
            ]),
            "the tables did not measure the call on such an inner dtype, so the walk refuses it \
             as outside a body: stricter by design (#607)",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&REFUSED_OF_NULLS).is("inner dtype", "Null"),
            "the tables record that Polars refuses the call where it computes its values; a column \
             of the dtype `Null` has no prefix of one value, so Polars evaluates the body on none \
             and takes it: stricter by design (#607)",
        )
        .saying("tables of Polars at Execution"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&[
                "Expr.cbrt",
                "Expr.ewm_mean",
                "Expr.rolling_mean",
                "Expr.rolling_std",
            ]),
            "the tables record that the rows of the call give another dtype than Polars plans, so \
             the walk refuses it; `cumulative_eval` does not check the dtype of its body: stricter \
             by design (#607)",
        )
        .saying("the schema says"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.kurtosis"]).is("inner dtype", "String"),
            "the tables record that Polars refuses `kurtosis` of a `String` where it reads values \
             that are no numbers; the values of this column parse: decided by the data",
        )
        .saying("conversion from `str`"),
        data("Expr.dt.add_business_days", "is not a business date"),
        data("Expr.dt.strftime", "not supported for Duration type"),
        data("Expr.bin.decode", "invalid `hex` encoding"),
        data("Expr.str.decode", "invalid `hex` encoding"),
        data("Expr.diff", "list lengths differed"),
        data(
            "Expr.list.to_array",
            "not all elements have the specified width",
        ),
        Known::new(
            Kind::DtypeDiffers,
            of(&["Expr.dt.base_utc_offset"]).is("inner dtype", "Datetime(us, UTC)"),
            "the walk gathers the `Duration` in the unit of the `Datetime` that the call follows, \
             where Polars gives milliseconds (#425)",
        )
        .saying("the walk gives"),
        Known::new(
            Kind::PolarsPanicked,
            of(&["Expr.lower_bound"]),
            CONSTANT_IN_A_DEBUG_BUILD,
        )
        .saying(INDEX_PAST_ONE_VALUE),
        Known::new(
            Kind::Unbuildable,
            of(&[
                "Expr.bin.reinterpret",
                "Expr.cast",
                "Expr.cat.to",
                "Expr.str.json_decode",
            ]),
            "the grid gives these methods the dtype of the column, which a document does not write",
        )
        .saying("is not a dtype of a document"),
    ]
}

fn known_of_functions() -> Vec<Known<Kind>> {
    let of =
        |functions: &[&'static str]| Pattern::new().one_of("function", functions.iter().copied());
    vec![
        lost_on_nulls(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("values", "nulls"),
            "the tables record that Polars refuses the call where it computes its values; no \
             prefix of nulls alone holds `min_samples` values, so Polars runs the body on none and \
             takes it: stricter by design (#607)",
        )
        .saying("tables of Polars at Execution"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["polars.time_ranges"]).is("values", "nulls"),
            "the walk refuses a `Struct` as the bound of a time range whatever the values: \
             stricter by design (#607)",
        )
        .saying("rule time-range-bound-is-no-struct"),
        Known::new(
            Kind::PolarsRefusesOnly,
            of(&["polars.sum_horizontal"])
                .is("inner dtype", "Struct(x: Int64, y: String)")
                .is("values", "nulls"),
            "on nulls alone Polars runs the body on no prefix and refuses to fill a `Struct` with \
             a strategy there, which depends on the values",
        )
        .saying("fill null strategy not yet supported"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&[
                "polars.concat_arr",
                "polars.concat_list",
                "polars.cum_sum_horizontal",
                "polars.list",
            ]),
            "a list of lists, arrays or structs has no class, and the walk judges no call of the \
             tables that follows one, such as `last` (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&[
                "polars.arctan2",
                "polars.corr",
                "polars.cov",
                "polars.rolling_corr",
                "polars.rolling_cov",
            ]),
            "the walk tells no dtype of a literal without an explicit dtype beside the element, as \
             outside a body (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["polars.corr", "polars.cov"]).is("inner dtype", "String"),
            "the tables record that Polars refuses the call of a `String` where it computes; the \
             values of this column parse: decided by the data",
        )
        .saying("operation not supported for dtype `str`"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["polars.concat_str"]).is("inner dtype", "Struct(x: Int64, y: String)"),
            "the tables record that Polars refuses the cast of a struct to a `String` where it \
             reads values; the walk refuses it as outside a body: stricter by design (#607)",
        )
        .saying("conversion from"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["polars.sum_horizontal"]).is("inner dtype", "List(Int64)"),
            "the tables record that Polars fills a `List` with no strategy of `sum_horizontal` \
             where it reads values: stricter by design (#607)",
        )
        .saying("fill null strategy not yet supported"),
        Known::new(
            Kind::Unbuildable,
            of(&[
                "polars.date_range",
                "polars.date_ranges",
                "polars.datetime_range",
                "polars.datetime_ranges",
                "polars.int_range",
                "polars.int_ranges",
                "polars.ones",
                "polars.zeros",
            ]),
            "the guard of the sizes cannot count what a range or a repeat of the element of a \
             prefix makes",
        )
        .saying("or have a size the guard cannot read"),
        Known::new(
            Kind::Unbuildable,
            of(&["polars.arctan2"]).is("inner dtype", "Struct(x: Int64, y: String)"),
            "`arctan2` of a `Struct` ends the process Polars is asked in (#292)",
        )
        .saying(ARCTAN2_OF_A_STRUCT),
    ]
}

fn known_of_bodies() -> Vec<Known<Kind>> {
    vec![
        lost_on_nulls(),
        kept_here(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("body", "the diff of the imploded elements")
                .is("values", "nulls"),
            "the tables record that Polars refuses the difference of the dtype where it computes \
             it; no prefix of nulls alone holds `min_samples` values, so Polars runs the body on \
             none and takes it: stricter by design (#607)",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("body", "doubled, last")
                .is("inner dtype", "List(Int64)"),
            "the walk tells no dtype of an integer literal without an explicit dtype beside a list \
             element, as outside a body (#227)",
        )
        .saying("the dtype of an argument of `Expr.mul`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("body", "a body in the body").one_of(
                "inner dtype",
                ["List(Int64)", "Struct(x: Int64, y: String)"],
            ),
            "a list of lists and a list of structs have no class, and the walk judges no call of \
             the tables that follows one, such as `list.sum` (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("values", "nulls")
                .one_of("body", ["the running sum, last", "a body in the body"]),
            "the tables record that Polars refuses the sum of the dtype where it computes it; no \
             prefix of nulls alone holds `min_samples` values, so Polars evaluates the body on \
             none and takes it: stricter by design (#607)",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("body", CONSTANT_FORMS),
            CONSTANT_IN_A_DEBUG_BUILD,
        )
        .saying(INDEX_PAST_ONE_VALUE),
    ]
}

fn known_of_min_samples() -> Vec<Known<Kind>> {
    let constant = || {
        Pattern::new().one_of(
            "body",
            [
                "a bound of the sum",
                "a literal sorted by a column",
                "an integer literal",
                "the sum of a literal",
            ],
        )
    };
    vec![
        kept_here(),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().one_of("body", ["the product", "the running sum, last"]),
            "no prefix holds `min_samples` values, so Polars runs the body on none and gives \
             `Null` values in place of the planned dtype, which the walk refuses (#612)",
        )
        .saying(ROWS_LOSE_WHAT_THE_WALK_REFUSES),
        Known::new(
            Kind::WalkRefusesOnly,
            constant().is("min_samples", "0"),
            "at `min_samples=0` Polars gives one value of a constant body for the whole column, \
             and on groups it can read past the end of a buffer: refused by design (#612)",
        )
        .saying("rule aggregated-body-is-no-constant"),
        Known::new(
            Kind::PolarsPanicked,
            constant().one_of("min_samples", ["not given", "1", "2"]),
            CONSTANT_IN_A_DEBUG_BUILD,
        )
        .saying(INDEX_PAST_ONE_VALUE),
        held_back(),
    ]
}

fn known_of_receivers() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("place", "a body of cumulative_eval")
                .is("receiver", "the running sum plus one"),
            "the receiver stands in the body of the outer `cumulative_eval`, which takes no \
             `cum_sum`, whatever the values: stricter by design (#612)",
        )
        .saying(KEEPS_ITS_DTYPE),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("place", "over")
                .one_of("receiver", ["a range of the rows", "the head of two"]),
            "the walk refuses a count of values before `over`, whatever the data make of it, as \
             after any call: stricter by design (#607)",
        )
        .saying("rule window-input-is-not-counted"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("place", "over")
                .is("receiver", "its values that are not null")
                .is("values", "a null among values"),
            "how many values `drop_nulls` keeps of a group depends on the data",
        )
        .saying("matching group lengths"),
        held_back(),
    ]
}

fn known_of_columns() -> Vec<Known<Kind>> {
    let shorter = |receiver: &'static str| {
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", receiver)
                .one_of("context", ["select", "sort"]),
            "in a `select`, a column of the body is read at the last row of each prefix, and Polars \
             refuses a receiver of another number of values than the table, which the walk leaves \
             to it (#612)",
        )
        .saying("does not match the input of length")
    };
    vec![
        shorter("the head of two"),
        shorter("a connected list"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("body", "two columns")
                .is("context", "sort"),
            "in a sort, Polars expands a body of two columns into two keys; a body gives one \
             column: stricter by design (#612)",
        )
        .saying("rule body-gives-one-column"),
        held_back(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("receiver", ["a connected list", "a connected value"]),
            "the cases of a connected input stand in a `select`, an `agg` and a window",
        )
        .saying("a connected input stands in"),
    ]
}

fn known_of_contexts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "join_left")
                .one_of("receiver", ["a literal", "the first"]),
            "Polars takes `cumulative_eval` of a scalar as a join key, which the tables, measured \
             on a column, record as refused: stricter by design (#607)",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("body", "an integer literal")
                .is("context", "select"),
            CONSTANT_IN_A_DEBUG_BUILD,
        )
        .saying(INDEX_PAST_ONE_VALUE),
        held_back(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("body", "an integer literal"),
            "the plan of the step holds a constant body, which is not asked outside a `select`",
        )
        .saying("reads nothing of its prefix"),
    ]
}

#[test]
fn a_method_after_the_element_of_a_prefix_is_what_polars_says() {
    methods_grid().assert_agree(&known_of_methods(), 1_000);
}

#[test]
fn a_function_of_the_element_of_a_prefix_is_what_polars_says() {
    functions_grid().assert_agree(&known_of_functions(), 300);
}

#[test]
fn every_form_of_a_body_of_cumulative_eval_is_what_polars_says() {
    bodies_grid().assert_agree(&known_of_bodies(), 1_000);
}

#[test]
fn list_diff_in_a_body_of_cumulative_eval_is_what_polars_says() {
    list_diff_grid().assert_agree(&known_of_list_diff(), 30);
}

#[test]
fn min_samples_of_cumulative_eval_is_what_polars_says() {
    min_samples_grid().assert_agree(&known_of_min_samples(), 500);
}

#[test]
fn cumulative_eval_is_what_polars_says_after_every_receiver_in_every_place() {
    receivers_grid().assert_agree(&known_of_receivers(), 1_000);
}

#[test]
fn a_column_in_a_body_of_cumulative_eval_is_what_polars_says() {
    columns_grid().assert_agree(&known_of_columns(), 1_000);
}

#[test]
fn a_body_of_cumulative_eval_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known_of_contexts(), 1_000);
}
