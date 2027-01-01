//! The grids of this file hold `Expr.arr.eval`, `Expr.arr.agg` and the scope of their bodies to
//! Polars. They check that the walk and Polars both allow or both refuse the step of each cell, and
//! that they give the same dtype, and they hold the planned height that the catalogue gives of each
//! call to what Polars plans.
//!
//! The body runs on the elements of each sub-array, as a body of `list.eval` runs on those of each
//! sub-list, so the bodies, the methods, the functions and the constant forms are the axes of the
//! grids of `list_bodies`. An `Array` differs in that each sub-array holds as many elements as its
//! width: `arr.eval` gives an `Array` of that width, a count of that many values stands beside the
//! elements, and Polars takes a body of `arr.eval` without `as_list` only where the height that it
//! plans for it is that of a column.
//!
//! What the grids cross:
//!
//! - the inner dtype: the columns of the world, as for the lists;
//! - the arrays of the table: of width 3 with a null element and a null array, of width 3 with
//!   none, null arrays alone, of width 0 and of width 1, each asked on a table with no rows too;
//! - the receiver: the column, the calls that keep its arrays and the ones that take some of them,
//!   arrays made of columns and literals, a condition, a connected column of arrays and a column of
//!   lists, which the methods of the `arr` namespace do not take;
//! - the entry: `arr.eval`, `arr.eval` with `as_list` and `arr.agg`;
//! - the body: the forms of the bodies of lists, every catalogued method after `element()`, every
//!   catalogued function given `element()`, and counts of values written beside the elements;
//! - the context and the engines, as for the lists;
//! - for the planned heights: every catalogued method, function and condition, each expression that
//!   it is given of each height.
//!
//! No grid asks a constant body of an array method outside a `select`, and there the check of the
//! plan holds back a body that the plan of the step evaluates by element, whatever the guard of the
//! harness says of it: Polars panics on such a body.
//!
//! What the axes leave out is named on each.

use dageist_catalog::{Applies, Entry, Height, Kind as ParameterKind, Shape, planned_height};
use dageist_editor::document::Document;
use dageist_engine_contract::{TimeZonePolicy, Value as CallValue};
use dageist_fuzz::grid::{self, Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::evaluates_a_body_for_each_element;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::world::{Column, World};
use polars::lazy::dsl::EvalVariant;
use polars::prelude::{DataFrame, DataType, Engine, NamedFrom, Series};
use serde_json::{Value, json};

use super::list_bodies::{
    ARCTAN2_OF_A_STRUCT, GIVEN_A_LITERAL, INNERS_A_LITERAL_IS_NOT_TOLD_BESIDE, KEEP_THE_DTYPE,
    NEAR_FORMS_THE_GUARD_HOLDS, NESTED_INNERS, UNITS_NO_CLASS_SAYS, bodies, body, body_axis,
    col_root, column_bodies, constant_forms, constant_labels, context_bodies, element, elements,
    engines, function_body, functions, in_a_context, inners, inners_of_lists_and_arrays, integer,
    integers, lists_of, method_body, methods, own_inners, question,
};
use super::rolling::ExpressionContext;
use super::shared_lines::a_string_is_no_code;

/// The arrays that the column `l` of a table holds, made of the three values of a column of the
/// world: a value, a null and another value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Arrays {
    /// Width 3, with a null element and a null array.
    #[default]
    Mixed,
    /// Width 3, with no null array.
    Elements,
    /// Width 3, null arrays alone.
    Nulls,
    /// Width 0, with a null array.
    Empty,
    /// Width 1, with a null array.
    One,
}

impl Arrays {
    const ALL: [(&'static str, Self); 5] = [
        ("mixed of width 3", Self::Mixed),
        ("elements of width 3", Self::Elements),
        ("null arrays", Self::Nulls),
        ("width 0", Self::Empty),
        ("width 1", Self::One),
    ];

    /// The width and the indices of the values of each of the three rows, a null array as none.
    fn rows(self) -> (usize, [Option<&'static [u32]>; 3]) {
        match self {
            Self::Mixed => (3, [Some(&[0, 1, 2]), None, Some(&[2, 2, 0])]),
            Self::Elements => (3, [Some(&[0, 2, 0]), Some(&[2, 2, 2]), Some(&[2, 0, 0])]),
            Self::Nulls => (3, [None, None, None]),
            Self::Empty => (0, [Some(&[]), None, Some(&[])]),
            Self::One => (1, [Some(&[0]), Some(&[1]), None]),
        }
    }
}

/// The table of the helpers `k`, `n`, `m` and `f` and the column `l` of arrays of `inner`.
pub(super) fn table_of(inner: &Column, arrays: Arrays) -> DataFrame {
    let world = World::get();
    let values = world
        .frame()
        .column(&inner.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone();
    let (width, rows) = arrays.rows();
    let held: Series = lists_of(&values, rows)
        .cast(&DataType::Array(Box::new(values.dtype().clone()), width))
        .expect("arrays of the values");
    let mut table = world.of(&[]);
    table
        .with_column(held.into())
        .expect("a column of three rows");
    table
}

/// `table` and the column `o`: a `List` of values of `inner` for each row, one of them null.
fn with_a_column_of_lists(mut table: DataFrame, inner: &Column) -> DataFrame {
    let values = World::get()
        .frame()
        .column(&inner.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone();
    let lists = lists_of(&values, [Some(&[0, 2]), Some(&[2]), None]).with_name("o".into());
    table
        .with_column(lists.into())
        .expect("a column of three rows");
    table
}

fn shapes() -> Choices<Arrays> {
    Choices::of("arrays", Arrays::ALL)
}

/// The arrays of the grids of the methods and the functions: one of each width.
fn widths() -> Choices<Arrays> {
    shapes().keep_unless(|_, arrays| {
        (!matches!(arrays, Arrays::Mixed | Arrays::Empty | Arrays::One)).then(|| {
            "the grid of the bodies crosses null arrays alone and arrays with no null array"
                .to_owned()
        })
    })
}

fn eval(held: Value) -> Value {
    call("Expr.arr.eval", json!({ "expr": held }))
}

fn listed(held: Value) -> Value {
    call(
        "Expr.arr.eval",
        json!({ "expr": held, "as_list": { "boolean": true } }),
    )
}

fn agg(held: Value) -> Value {
    call("Expr.arr.agg", json!({ "expr": held }))
}

/// The method that holds the body of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Holder {
    #[default]
    Eval,
    AsList,
    Agg,
}

impl Holder {
    fn call(self, held: Value) -> Value {
        match self {
            Self::Eval => eval(held),
            Self::AsList => listed(held),
            Self::Agg => agg(held),
        }
    }

    /// The calls that say whether what the method gives holds a value, which a predicate takes.
    fn held(self) -> Vec<Value> {
        let length = match self {
            Self::Eval => "Expr.arr.len",
            Self::AsList | Self::Agg => "Expr.list.len",
        };
        vec![
            call(length, json!({})),
            call("Expr.gt", json!({ "other": integer(0) })),
        ]
    }
}

fn holders() -> Choices<Holder> {
    Choices::of(
        "entry",
        [
            ("arr.eval", Holder::Eval),
            ("arr.eval as_list", Holder::AsList),
            ("arr.agg", Holder::Agg),
        ],
    )
}

/// The expression that an array method of a cell follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Receiver {
    #[default]
    Column,
    Sorted,
    Reversed,
    Shifted,
    Filtered,
    HeadOfOne,
    HeadOfTwo,
    First,
    Windowed,
    ReversedSubArrays,
    ShiftedSubArrays,
    AfterABody,
    ArrayOfAColumn,
    ArrayOfTwoColumns,
    ArrayOfAFirstValue,
    ArrayOfALiteral,
    ConditionWithOtherwise,
    ConnectedColumn,
    /// A column of lists, which the methods of the `arr` namespace do not take.
    ListColumn,
    /// A list of arrays that a call makes, which the methods of the `arr` namespace do not take.
    Repeated,
}

impl Receiver {
    const ALL: [(&'static str, Self); 20] = [
        ("the column", Self::Column),
        ("sorted", Self::Sorted),
        ("reversed", Self::Reversed),
        ("shifted", Self::Shifted),
        ("filtered", Self::Filtered),
        ("the head of one", Self::HeadOfOne),
        ("the head of two", Self::HeadOfTwo),
        ("the first", Self::First),
        ("a window", Self::Windowed),
        ("its sub-arrays reversed", Self::ReversedSubArrays),
        ("its sub-arrays shifted", Self::ShiftedSubArrays),
        ("after a body", Self::AfterABody),
        ("an array of a column", Self::ArrayOfAColumn),
        ("an array of two columns", Self::ArrayOfTwoColumns),
        ("an array of a first value", Self::ArrayOfAFirstValue),
        ("an array of a literal", Self::ArrayOfALiteral),
        (
            "a condition with an otherwise",
            Self::ConditionWithOtherwise,
        ),
        ("a connected column of arrays", Self::ConnectedColumn),
        ("a column of lists", Self::ListColumn),
        ("repeated in a list", Self::Repeated),
    ];

    /// The root and the methods of the receiver.
    fn written(self) -> (Value, Vec<Value>) {
        let l = col_root("l");
        let n = || body(col_root("n"), Vec::new());
        let arrayed = |held: Value| call("polars.concat_arr", json!({ "exprs": held }));
        let condition = || {
            call(
                "polars.when",
                json!({ "predicates": many(vec![body(col_root("f"), Vec::new())]) }),
            )
        };
        let then_l = || call("When.then", json!({ "statement": column("l") }));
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
            Self::HeadOfOne => (l, vec![call("Expr.head", json!({ "n": integer(1) }))]),
            Self::HeadOfTwo => (l, vec![call("Expr.head", json!({ "n": integer(2) }))]),
            Self::First => (l, vec![call("Expr.first", json!({}))]),
            Self::Windowed => (
                l,
                vec![call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column("k")]) }),
                )],
            ),
            Self::ReversedSubArrays => (l, vec![call("Expr.arr.reverse", json!({}))]),
            Self::ShiftedSubArrays => (l, vec![call("Expr.arr.shift", json!({}))]),
            Self::AfterABody => (l, vec![eval(elements(Vec::new()))]),
            Self::ArrayOfAColumn => (arrayed(n()), Vec::new()),
            Self::ArrayOfTwoColumns => (
                call(
                    "polars.concat_arr",
                    json!({ "exprs": n(), "more_exprs": many(vec![body(col_root("m"), Vec::new())]) }),
                ),
                Vec::new(),
            ),
            Self::ArrayOfAFirstValue => (
                arrayed(body(col_root("n"), vec![call("Expr.first", json!({}))])),
                Vec::new(),
            ),
            Self::ArrayOfALiteral => (
                call(
                    "polars.lit",
                    json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
                ),
                vec![call(
                    "Expr.list.to_array",
                    json!({ "width": { "integer": 2 } }),
                )],
            ),
            Self::ConditionWithOtherwise => (
                condition(),
                vec![
                    then_l(),
                    call("Then.otherwise", json!({ "statement": column("l") })),
                ],
            ),
            Self::ConnectedColumn => (json!({ "input": "series" }), Vec::new()),
            Self::ListColumn => (col_root("o"), Vec::new()),
            Self::Repeated => (l, vec![call("Expr.repeat_by", json!({ "by": integer(2) }))]),
        }
    }
}

fn receivers() -> Choices<Receiver> {
    Choices::of("receiver", Receiver::ALL).leave_out(
        "a condition with no otherwise",
        "a method follows a condition in a document only after `otherwise`",
    )
}

/// The receivers the grids of the bodies and of the contexts cross.
fn own_receivers() -> Choices<Receiver> {
    receivers().keep_unless(|_, receiver| {
        (!matches!(
            receiver,
            Receiver::Column
                | Receiver::First
                | Receiver::ArrayOfALiteral
                | Receiver::Windowed
                | Receiver::ListColumn
                | Receiver::Repeated
        ))
        .then(|| "the grid of the column in a body crosses every receiver".to_owned())
    })
}

/// What a call after the method of the body gives of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum After {
    #[default]
    Nothing,
    /// Whether a sub-array or sub-list holds a value, which a predicate takes.
    Held,
}

fn afters() -> Choices<After> {
    Choices::of(
        "after",
        [
            ("nothing", After::Nothing),
            ("whether it holds", After::Held),
        ],
    )
}

/// One cell of the grids.
#[derive(Default, Clone)]
struct Point {
    inner: Option<Column>,
    arrays: Arrays,
    receiver: Receiver,
    body: Option<Value>,
    after: After,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
    method: Option<&'static Entry>,
    holder: Holder,
}

/// The words of why a cell is not asked: the plan of its step evaluates a body by element, and the
/// step stands outside a `select`.
const BY_ELEMENT_OUTSIDE_A_SELECT: &str = "the plan of the step evaluates a body once for each element, on which Polars panics, so outside a `select` it is not asked";

/// `case`, unless its context is no `select` and the plan of its step evaluates a body of an array
/// method once for each element. The plan is read and no row is.
fn unless_by_element(case: Case, context: ExpressionContext) -> Result<Case, String> {
    if context == super::rolling::select() {
        return Ok(case);
    }
    let variants = [
        EvalVariant::ArrayAgg,
        EvalVariant::Array { as_list: false },
        EvalVariant::Array { as_list: true },
    ];
    let by_element = case.document.steps().first().is_some_and(|step| {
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
    if by_element {
        return Err(BY_ELEMENT_OUTSIDE_A_SELECT.to_owned());
    }
    Ok(case)
}

/// The case of a cell: the expression of the receiver, the method with its body and what follows,
/// in its context. In a pivot's aggregate the receiver is `element()`, the values of `l`.
fn case_of(point: &Point) -> Result<Case, String> {
    let inner = point.inner.as_ref().ok_or("no inner dtype")?;
    let table = table_of(inner, point.arrays);
    let expression_context = point
        .expression_context
        .unwrap_or_else(super::rolling::select);
    let held = point.body.clone().ok_or("no body")?;
    let pivoted = expression_context == ExpressionContext::PivotAggregate;
    let (root, mut methods) = point.receiver.written();
    // The aggregate of a `pivot` reads the values of its groups as `element()`.
    let root = if pivoted && root == col_root("l") {
        element()
    } else {
        root
    };
    methods.push(point.holder.call(held));
    if point.after == After::Held {
        methods.extend(point.holder.held());
    }
    if pivoted {
        methods.push(call("Expr.first", json!({})));
    }
    let table = if point.receiver == Receiver::ListColumn {
        with_a_column_of_lists(table, inner)
    } else {
        table
    };
    let list = (point.receiver == Receiver::ConnectedColumn).then(|| {
        table
            .column("l")
            .expect("the arrays")
            .as_materialized_series()
            .clone()
            .with_name("series".into())
    });
    let case = in_a_context(
        expression_context,
        expression_from(root, methods),
        table,
        list,
    )?;
    unless_by_element(case, expression_context)
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let judged = question.judge(case_of(point));
    let held = point
        .expression_context
        .is_none_or(|context| context == super::rolling::select());
    if held
        && *judged.outcome() == Outcome::BothAllow
        && let Ok(case) = case_of(point)
        && let Some(difference) = dageist_polars_fuzz::judge::exact_end_dtype_difference(&case)
    {
        return Judged::new(Outcome::DtypeDiffers(difference));
    }
    judged
}

/// What a grid of the planned heights says of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HeightKind {
    /// The catalogue gives the height that Polars plans.
    Same,
    /// It gives another height.
    Differs,
    /// Polars refuses the body for another reason than its height, on every inner dtype.
    Refused,
}

impl grid::Kind for HeightKind {
    const ALL: &'static [Self] = &[Self::Same, Self::Differs, Self::Refused];

    fn words(self) -> &'static str {
        match self {
            Self::Same => "the same height",
            Self::Differs => "the height differs",
            Self::Refused => "Polars refuses",
        }
    }

    fn is_agreed(self) -> bool {
        self != Self::Differs
    }

    fn is_judged(self) -> bool {
        self != Self::Refused
    }
}

/// A verdict of a height, with what the catalogue and Polars each give where they differ.
#[derive(Clone)]
struct HeightOutcome(HeightKind, String);

impl grid::Outcome for HeightOutcome {
    type Kind = HeightKind;

    fn kind(&self) -> HeightKind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// What a schema resolution says of a body of `arr.eval`: whether it takes it, refuses it by its
/// height, or refuses it for another reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    Taken,
    NotAColumn,
    Other,
}

/// The dtypes that a probe gives the elements: the dtype of each column of the world.
fn probed_inners() -> Vec<DataType> {
    let mut inners: Vec<DataType> = World::get()
        .frame()
        .columns()
        .iter()
        .map(|column| column.dtype().clone())
        .collect();
    inners.dedup();
    inners
}

/// The select of `l.arr.eval(held)`.
fn evaluating_step(held: Value) -> Option<Document> {
    let text = doc::document(vec![doc::step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(col_root("l"), vec![eval(held)])]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate).ok()
}

/// What schema resolution says of `held` as the body of `arr.eval` after arrays of width 3 of
/// `inner`. No row is read.
fn probe(held: Value, inner: &DataType) -> Probe {
    let Some(document) = evaluating_step(held) else {
        return Probe::Other;
    };
    let mut table = World::get().of(&[]);
    let arrays = Series::full_null(
        "l".into(),
        table.height(),
        &DataType::Array(Box::new(inner.clone()), 3),
    );
    table
        .with_column(arrays.into())
        .expect("a column of as many rows");
    let connected = |_: &str| None;
    let step = &document.steps()[0];
    let resolved = dageist_polars_fuzz::panics::watch(|| {
        ask::schema_of(step, 0, &table, Connected::tables(&connected))
    });
    match resolved {
        Ok(Some(Ok(_))) => Probe::Taken,
        Ok(Some(Err(refused))) if refused.reason.contains("non-length preserving") => {
            Probe::NotAColumn
        }
        _ => Probe::Other,
    }
}

fn aliased(held: Value, name: &str) -> Value {
    doc::then(
        held,
        [call("Expr.alias", json!({ "name": { "string": name } }))],
    )
}

fn structured(items: Vec<Value>) -> Value {
    body(
        call("polars.struct", json!({ "exprs": many(items) })),
        Vec::new(),
    )
}

/// The height that Polars plans for `held`, told by what it takes: `held` alone is taken where it
/// is that of a column. A struct of the element and `held` is taken where `held` is not of an
/// unknown height, and a struct of the element and a struct of the head of the element and `held`
/// where `held` is then a range. `None` where Polars refuses a probe for another reason.
fn polars_height(held: &Value, inner: &DataType) -> Option<Height> {
    match probe(held.clone(), inner) {
        Probe::Taken => return Some(Height::Column),
        Probe::Other => return None,
        Probe::NotAColumn => {}
    }
    let of_the_element = aliased(elements(Vec::new()), "_element");
    let beside = structured(vec![of_the_element.clone(), aliased(held.clone(), "_held")]);
    match probe(beside, inner) {
        Probe::Taken => {}
        Probe::NotAColumn => return Some(Height::Unknown),
        Probe::Other => return None,
    }
    let head = aliased(elements(vec![head_of_one()]), "_head");
    let within = structured(vec![head, aliased(held.clone(), "_held")]);
    let around = structured(vec![of_the_element, aliased(within, "_within")]);
    match probe(around, inner) {
        Probe::Taken => Some(Height::Range),
        Probe::NotAColumn => Some(Height::Scalar),
        Probe::Other => None,
    }
}

fn head_of_one() -> Value {
    call("Expr.head", json!({ "n": integer(1) }))
}

/// The verdict of the body `held`: the catalogue's height beside what Polars plans, on the first
/// inner dtype on which Polars takes it for its dtypes.
fn height_of(held: &Value) -> HeightOutcome {
    let Some(document) = evaluating_step(held.clone()) else {
        return HeightOutcome(HeightKind::Refused, String::new());
    };
    let Some(CallValue::List(items)) = document.steps()[0].call().argument("exprs") else {
        return HeightOutcome(HeightKind::Refused, String::new());
    };
    let Some(CallValue::Expression(expression)) = items.first() else {
        return HeightOutcome(HeightKind::Refused, String::new());
    };
    let Some(CallValue::Expression(written)) = expression.methods()[0].argument("expr") else {
        return HeightOutcome(HeightKind::Refused, String::new());
    };
    let given = planned_height(written, &|_| false);
    for inner in probed_inners() {
        if let Some(planned) = polars_height(held, &inner) {
            return if planned == given {
                HeightOutcome(HeightKind::Same, String::new())
            } else {
                HeightOutcome(
                    HeightKind::Differs,
                    format!("the catalogue gives {given:?}, Polars plans {planned:?}"),
                )
            };
        }
    }
    HeightOutcome(HeightKind::Refused, String::new())
}

/// The arguments that an expression parameter is given to see its height in the call's.
#[derive(Debug, Clone, Copy)]
enum HeightArgument {
    Element,
    First,
    Head,
    ListLiteral,
    Range,
}

impl HeightArgument {
    const ALL: [(&'static str, Self); 5] = [
        ("element", Self::Element),
        ("first", Self::First),
        ("head", Self::Head),
        ("list literal", Self::ListLiteral),
        ("range", Self::Range),
    ];

    fn expression(self) -> Value {
        match self {
            Self::Element => elements(Vec::new()),
            Self::First => elements(vec![call("Expr.first", json!({}))]),
            Self::Head => elements(vec![head_of_one()]),
            Self::ListLiteral => body(
                call(
                    "polars.lit",
                    json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
                ),
                Vec::new(),
            ),
            Self::Range => body(
                call(
                    "polars.int_range",
                    json!({ "start": integer(0), "end": integer(3) }),
                ),
                Vec::new(),
            ),
        }
    }
}

/// Gives the arguments of `made`, a call of `id`, that [`axes::call_of`] fills with a value of no
/// dtype that the call takes one of its own, and `over` the key that it needs.
fn fill_of_its_dtype(id: &str, made: &mut Value) {
    let date = |day: i64| {
        body(
            call(
                "polars.date",
                json!({ "year": integer(2020), "month": integer(1), "day": integer(day) }),
            ),
            Vec::new(),
        )
    };
    let datetime = |day: i64| {
        body(
            call(
                "polars.datetime",
                json!({ "year": integer(2020), "month": integer(1), "day": integer(day) }),
            ),
            Vec::new(),
        )
    };
    let time = |hour: i64| {
        body(
            call("polars.time", json!({ "hour": integer(hour) })),
            Vec::new(),
        )
    };
    let arguments = &mut made["arguments"];
    match id {
        "Expr.over" => arguments["partition_by"] = many(vec![elements(Vec::new())]),
        "polars.date_range" | "polars.date_ranges" => {
            arguments["start"] = date(1);
            arguments["end"] = date(3);
        }
        "polars.datetime_range" | "polars.datetime_ranges" => {
            arguments["start"] = datetime(1);
            arguments["end"] = datetime(3);
        }
        "polars.time_range" | "polars.time_ranges" => {
            arguments["start"] = time(1);
            arguments["end"] = time(3);
        }
        "Expr.str.strptime" => arguments["dtype"] = json!({ "dtype": "Date" }),
        "Expr.bin_intervals" => {
            arguments["intervals"] = json!({ "integer": 2 });
            arguments["labels"] = json!({ "boolean": false });
        }
        "Expr.bin_quantiles" => {
            arguments["quantiles"] = json!({ "integer": 2 });
            arguments["labels"] = json!({ "boolean": false });
        }
        "Expr.bin_ranks" => {
            arguments["ranks"] = json!({ "integer": 2 });
            arguments["labels"] = json!({ "boolean": false });
        }
        "polars.format" => {
            arguments["f_string"] = json!({ "string": "{}" });
            arguments["args"] = many(vec![elements(Vec::new())]);
        }
        _ => {}
    }
}

/// Each call of `applies` with its needed arguments, and then with each expression parameter
/// given each of the arguments that show its height, and each choice and Boolean set.
fn height_calls(applies: Applies) -> Vec<(String, Value)> {
    let mut calls = Vec::new();
    let held: Vec<&'static Entry> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == applies)
        .collect();
    for entry in held {
        let id = entry.id().as_str();
        let Ok(mut made) = axes::call_of(entry, None) else {
            continue;
        };
        fill_of_its_dtype(id, &mut made);
        calls.push((id.to_owned(), made.clone()));
        for parameter in entry.parameters() {
            if !parameter.offered() || parameter.body().is_some() {
                continue;
            }
            let name = parameter.name();
            let given: Vec<(String, Value)> = match parameter.kind() {
                ParameterKind::Expression(_) => HeightArgument::ALL
                    .iter()
                    .map(|(label, argument)| {
                        let held = argument.expression();
                        let value = match parameter.shape() {
                            Shape::Many => many(vec![held]),
                            Shape::One | Shape::PerItem(_) => held,
                        };
                        (format!("{name}={label}"), value)
                    })
                    .collect(),
                ParameterKind::Choice(words) => words
                    .iter()
                    .map(|word| (format!("{name}={word}"), json!({ "choice": word })))
                    .collect(),
                ParameterKind::Boolean => [true, false]
                    .iter()
                    .map(|set| (format!("{name}={set}"), json!({ "boolean": set })))
                    .collect(),
                _ => Vec::new(),
            };
            for (label, value) in given {
                let mut changed = made.clone();
                changed["arguments"][name] = value;
                calls.push((format!("{id} {label}"), changed));
            }
        }
    }
    calls
}

/// The calls of [`height_calls`] as an axis.
fn height_axis(applies: Applies) -> Choices<Value> {
    let calls = height_calls(applies);
    let mut axis = Choices::new("call");
    for (label, call) in calls {
        axis = axis.with(label, call);
    }
    axis.leave_out(
        "a call whose needed parameter no grid gives a value of",
        "a path, a table or pairs, which no method of an expression takes of the elements",
    )
}

/// The value that the method of a cell follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Followed {
    #[default]
    Element,
    First,
    Head,
}

impl Followed {
    const ALL: [(&'static str, Self); 3] = [
        ("the element", Self::Element),
        ("its first", Self::First),
        ("its head", Self::Head),
    ];

    fn methods(self) -> Vec<Value> {
        match self {
            Self::Element => Vec::new(),
            Self::First => vec![call("Expr.first", json!({}))],
            Self::Head => vec![head_of_one()],
        }
    }
}

#[derive(Default, Clone)]
struct HeightPoint {
    call: Value,
    followed: Followed,
}

/// The grid of the planned height of each method of an expression, after an element of each
/// height.
fn heights_grid() -> Verdicts<HeightOutcome> {
    Grid::<HeightPoint>::new("array-body-heights")
        .axis(height_axis(Applies::Expression), |point, call| {
            point.call = call.clone();
        })
        .axis(Choices::of("followed", Followed::ALL), |point, followed| {
            point.followed = *followed
        })
        .judge(|point| {
            let mut methods = point.followed.methods();
            methods.push(point.call.clone());
            Judged::new(height_of(&elements(methods))).second_judge(parity::unwired())
        })
}

/// The grid of the planned height of each function.
fn function_heights_grid() -> Verdicts<HeightOutcome> {
    Grid::<HeightPoint>::new("array-body-function-heights")
        .axis(height_axis(Applies::Function), |point, call| {
            point.call = call.clone();
        })
        .judge(|point| {
            let held = body(point.call.clone(), Vec::new());
            Judged::new(height_of(&held)).second_judge(parity::unwired())
        })
}

/// A condition with one expression under test, which stands in one of its positions, and another,
/// `other`, in every other one.
type Condition = fn(tested: Value, other: Value) -> Value;

/// The condition of the root `when` and the methods `chain`.
fn conditioned(when: Value, chain: Vec<Value>) -> Value {
    body(when, chain)
}

fn holds(value: Value) -> Value {
    doc::then(value, [call("Expr.is_not_null", json!({}))])
}

fn when(id: &str, predicate: Value) -> Value {
    call(id, json!({ "predicates": many(vec![holds(predicate)]) }))
}

/// `when` with the constraint that the column `k` equals `value`.
fn constrained(id: &str, value: Value) -> Value {
    call(
        id,
        json!({ "predicates": many(Vec::new()), "constraints": doc::named(vec![("k", value)]) }),
    )
}

fn then(id: &str, statement: Value) -> Value {
    call(id, json!({ "statement": statement }))
}

/// Each condition call of the catalogue with the expression under test in each of its positions: a
/// predicate, a statement or the value of a constraint.
const CONDITIONS: [(&str, Condition); 14] = [
    ("when(*).then", |tested, other| {
        conditioned(when("polars.when", tested), vec![then("When.then", other)])
    }),
    ("when.then(*)", |tested, other| {
        conditioned(when("polars.when", other), vec![then("When.then", tested)])
    }),
    ("when(*).then.otherwise", |tested, other| {
        conditioned(
            when("polars.when", tested),
            vec![
                then("When.then", other.clone()),
                then("Then.otherwise", other),
            ],
        )
    }),
    ("when.then.otherwise(*)", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![then("When.then", other), then("Then.otherwise", tested)],
        )
    }),
    ("when(k=*).then", |tested, other| {
        conditioned(
            constrained("polars.when", tested),
            vec![then("When.then", other)],
        )
    }),
    ("when.then.when(*).then", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", tested),
                then("ChainedWhen.then", other),
            ],
        )
    }),
    ("when.then.when(k=*).then", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                constrained("Then.when", tested),
                then("ChainedWhen.then", other),
            ],
        )
    }),
    ("when.then.when.then(*)", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", other),
                then("ChainedWhen.then", tested),
            ],
        )
    }),
    ("when.then.when.then.otherwise(*)", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", other.clone()),
                then("ChainedWhen.then", other),
                then("ChainedThen.otherwise", tested),
            ],
        )
    }),
    ("when.then(*).when.then.otherwise", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", tested),
                when("Then.when", other.clone()),
                then("ChainedWhen.then", other.clone()),
                then("ChainedThen.otherwise", other),
            ],
        )
    }),
    ("when.then.when.then.when(*).then", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", other.clone()),
                then("ChainedWhen.then", other.clone()),
                when("ChainedThen.when", tested),
                then("ChainedWhen.then", other),
            ],
        )
    }),
    ("when.then.when.then.when(k=*).then", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", other.clone()),
                then("ChainedWhen.then", other.clone()),
                constrained("ChainedThen.when", tested),
                then("ChainedWhen.then", other),
            ],
        )
    }),
    ("when.then.when.then.when.then(*)", |tested, other| {
        conditioned(
            when("polars.when", other.clone()),
            vec![
                then("When.then", other.clone()),
                when("Then.when", other.clone()),
                then("ChainedWhen.then", other.clone()),
                when("ChainedThen.when", other),
                then("ChainedWhen.then", tested),
            ],
        )
    }),
    (
        "when.then.when.then.when.then.otherwise(*)",
        |tested, other| {
            conditioned(
                when("polars.when", other.clone()),
                vec![
                    then("When.then", other.clone()),
                    when("Then.when", other.clone()),
                    then("ChainedWhen.then", other.clone()),
                    when("ChainedThen.when", other.clone()),
                    then("ChainedWhen.then", other),
                    then("ChainedThen.otherwise", tested),
                ],
            )
        },
    ),
];

#[derive(Default, Clone)]
struct ConditionPoint {
    condition: Option<Condition>,
    tested: Value,
    other: Value,
}

/// The grid of the planned height of each condition, the expression under test of each height in
/// each position beside one of the height of a column or of a scalar.
fn condition_heights_grid() -> Verdicts<HeightOutcome> {
    Grid::<ConditionPoint>::new("array-body-condition-heights")
        .axis(Choices::of("condition", CONDITIONS), |point, condition| {
            point.condition = Some(*condition)
        })
        .axis(
            Choices::of(
                "tested",
                HeightArgument::ALL.map(|(label, argument)| (label, argument.expression())),
            ),
            |point, tested| point.tested = tested.clone(),
        )
        .axis(
            Choices::of(
                "beside",
                [HeightArgument::Element, HeightArgument::First].map(|argument| {
                    let label = match argument {
                        HeightArgument::Element => "the element",
                        _ => "its first",
                    };
                    (label, argument.expression())
                }),
            ),
            |point, other| point.other = other.clone(),
        )
        .judge(|point| {
            let outcome = match point.condition {
                Some(condition) => height_of(&condition(point.tested.clone(), point.other.clone())),
                None => HeightOutcome(HeightKind::Refused, String::new()),
            };
            Judged::new(outcome).second_judge(parity::unwired())
        })
}

#[test]
fn the_catalogue_gives_the_height_that_polars_plans_for_each_condition() {
    condition_heights_grid().assert_agree(&[], 100);
}

#[test]
fn the_catalogue_gives_the_height_that_polars_plans_for_each_method() {
    heights_grid().assert_agree(&known_of_heights(), 1_000);
}

#[test]
fn the_catalogue_gives_the_height_that_polars_plans_for_each_function() {
    function_heights_grid().assert_agree(&known_of_function_heights(), 100);
}

fn known_of_heights() -> Vec<Known<HeightKind>> {
    Vec::new()
}

/// `nth` of no index, as the grid calls it, selects no column. Polars then takes the body for the
/// element that the call follows, and the catalogue gives the height of a column of the table: the
/// walk judges no call that is given what selects no column.
fn known_of_function_heights() -> Vec<Known<HeightKind>> {
    vec![Known::new(
        HeightKind::Differs,
        Pattern::new().one_of(
            "call",
            [
                "polars.nth",
                "polars.nth strict=true",
                "polars.nth strict=false",
            ],
        ),
        "`nth` of no index selects no column, and Polars plans the body as that of the element, \
         where the catalogue gives the height of a column of the table; the walk judges no call of \
         what selects no column",
    )]
}

/// The grid of every method after `element()` of every inner dtype, in a `select`.
fn methods_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("array-body-methods")
        .axis(inners(), |point, inner| point.inner = Some(inner.clone()))
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(widths(), |point, arrays| point.arrays = *arrays)
        .axis(holders(), |point, holder| point.holder = *holder)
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
                    held.body = Some(body);
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// The grid of every function given `element()`, of the inner dtypes of the forms, in a `select`.
fn functions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("array-body-functions")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(functions(), |point, entry| point.method = Some(entry))
        .axis(widths(), |point, arrays| point.arrays = *arrays)
        .axis(holders(), |point, holder| point.holder = *holder)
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
                    held.body = Some(body);
                    judged(&held, &question)
                }
                Err(reason) => question.judge(Err(reason)),
            }
        })
}

/// The grid of every form of a body, over the arrays of each form of the table.
fn bodies_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("array-body-bodies")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(
            body_axis("body", bodies()).leave_out(
                "rolling over the element",
                "the guard of the window sizes cannot count the windows of a `rolling` whose \
                 index is the element, so no cell of it is asked of Polars; a test of \
                 `dageist-editor` holds the rule that refuses it",
            ),
            |point, held| point.body = Some(held.clone()),
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = *receiver
        })
        .axis(shapes(), |point, arrays| point.arrays = *arrays)
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, with a body that reads a column and with one that does not.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("array-body-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(body_axis("body", context_bodies()), |point, held| {
            point.body = Some(held.clone())
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = *receiver
        })
        .axis(afters(), |point, after| point.after = *after)
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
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
                | "group_key"
                | "aggregate"
                | "having"
                | "select > over.partition_by"
                | "window"
                | "window that joins"
        ))
        .then(|| "the grid of the contexts holds it".to_owned())
    });
    Grid::<Point>::new("array-body-columns")
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(body_axis("body", column_bodies()), |point, held| {
            point.body = Some(held.clone())
        })
        .axis(receivers(), |point, receiver| point.receiver = *receiver)
        .axis(
            shapes().keep_unless(|_, arrays| {
                (!matches!(arrays, Arrays::Mixed | Arrays::Elements))
                    .then(|| "the grid of the bodies crosses the widths".to_owned())
            }),
            |point, arrays| point.arrays = *arrays,
        )
        .axis(afters(), |point, after| point.after = *after)
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The bodies that write a count of `made` values beside the elements, each by its label.
fn counted_bodies(made: i64) -> Vec<(&'static str, Value)> {
    let range = |end: Value| {
        body(
            call(
                "polars.int_range",
                json!({ "start": integer(0), "end": end }),
            ),
            Vec::new(),
        )
    };
    let counted = || range(integer(made));
    let added = |other: Value| elements(vec![call("Expr.add", json!({ "other": other }))]);
    let repeated = body(
        call(
            "polars.repeat",
            json!({ "value": integer(1), "n": integer(made) }),
        ),
        Vec::new(),
    );
    let listed: Vec<Value> = (0..made).map(|value| json!({ "integer": value })).collect();
    let exploded = body(
        call("polars.lit", json!({ "value": { "list": listed } })),
        vec![call(
            "Expr.explode",
            json!({ "empty_as_null": { "boolean": false } }),
        )],
    );
    vec![
        ("a range alone", counted()),
        ("a range beside", added(counted())),
        ("a repeat beside", added(repeated)),
        ("an exploded list literal beside", added(exploded)),
        (
            "a connected list beside",
            added(json!({ "expression": { "root": { "input": "series" }, "methods": [] } })),
        ),
        (
            "a range of a column beside",
            added(range(body(col_root("n"), Vec::new()))),
        ),
        (
            "a range of the length beside",
            added(range(body(call("polars.len", json!({})), Vec::new()))),
        ),
        (
            "the head beside",
            added(elements(vec![call(
                "Expr.head",
                json!({ "n": integer(made) }),
            )])),
        ),
        (
            "gathered by a range",
            elements(vec![call("Expr.gather", json!({ "indices": counted() }))]),
        ),
        (
            "sorted by a range",
            elements(vec![call(
                "Expr.sort_by",
                json!({ "by": many(vec![counted()]) }),
            )]),
        ),
        (
            "a range where the element is above 1",
            body(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![elements(vec![call("Expr.gt", json!({ "other": integer(1) }))])]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": counted() })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": elements(Vec::new()) }),
                    ),
                ],
            ),
        ),
    ]
}

/// The counts that the bodies write, from none to one more than the widest array.
const COUNTS: [(&str, i64); 5] = [("0", 0), ("1", 1), ("2", 2), ("3", 3), ("4", 4)];

/// The cell of a count: the count and the form of the body that writes it.
#[derive(Default, Clone)]
struct CountPoint {
    point: Point,
    made: i64,
    form: Option<&'static str>,
}

/// The grid of a count of values beside the elements, which Polars takes where it is the width.
fn counts_grid() -> Verdicts<Outcome> {
    let question = question();
    let forms = Choices::of(
        "count form",
        counted_bodies(2)
            .into_iter()
            .map(|(label, _)| (label, label)),
    );
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(label, "select" | "aggregate"))
            .then(|| "the grid of the contexts holds it".to_owned())
    });
    Grid::<CountPoint>::new("array-body-counts")
        .axis(Choices::of("count", COUNTS), |point, made| {
            point.made = *made
        })
        .axis(forms, |point, form| point.form = Some(*form))
        .axis(integers(), |point, inner| {
            point.point.inner = Some(inner.clone())
        })
        .axis(
            shapes().keep_unless(|_, arrays| {
                matches!(arrays, Arrays::Nulls | Arrays::Mixed)
                    .then(|| "the grid of the bodies crosses null arrays".to_owned())
            }),
            |point, arrays| point.point.arrays = *arrays,
        )
        .axis(contexts, |point, context| {
            point.point.expression_context = Some(*context)
        })
        .axis(holders(), |point, holder| point.point.holder = *holder)
        .axis(engines(), |point, engine| {
            point.point.engine = Some(*engine)
        })
        .judge(|point| {
            let asked = point
                .point
                .engine
                .map_or(question, |engine| question.on(engine));
            let case = || {
                let inner = point.point.inner.as_ref().ok_or("no inner dtype")?;
                let context = point.point.expression_context.ok_or("no context")?;
                let held = counted_bodies(point.made)
                    .into_iter()
                    .find_map(|(label, held)| (Some(label) == point.form).then_some(held))
                    .ok_or("no form")?;
                let table = table_of(inner, point.point.arrays);
                let listed: Vec<i64> = (0..point.made).collect();
                let series = (point.form == Some("a connected list beside"))
                    .then(|| Series::new("series".into(), listed));
                let expression =
                    expression_from(col_root("l"), vec![point.point.holder.call(held)]);
                let case = in_a_context(context, expression, table, series)?;
                unless_by_element(case, context)
            };
            asked.judge(case())
        })
}

/// Where the body of a constant form stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    /// The body of the method.
    #[default]
    Alone,
    /// The body of the method, in a function beside itself.
    InAFunction,
    /// The body of the method in the body of `arr.eval` with `as_list`, over the elements imploded
    /// and made an array again.
    InABody,
}

impl Place {
    const ALL: [(&'static str, Self); 3] = [
        ("alone", Self::Alone),
        ("in a function", Self::InAFunction),
        ("in a body in the body", Self::InABody),
    ];

    fn call(self, holder: Holder, width: usize, held: Value) -> Value {
        match self {
            Self::Alone => holder.call(held),
            Self::InAFunction => holder.call(body(
                call(
                    "polars.coalesce",
                    json!({ "exprs": held.clone(), "more_exprs": many(vec![held]) }),
                ),
                Vec::new(),
            )),
            Self::InABody => listed(elements(vec![
                call("Expr.implode", json!({})),
                call(
                    "Expr.list.to_array",
                    json!({ "width": { "integer": width } }),
                ),
                holder.call(held),
            ])),
        }
    }
}

/// One cell of the grid of the constant bodies.
#[derive(Default, Clone)]
struct ConstantPoint {
    point: Point,
    form: Option<(bool, Value)>,
    place: Place,
}

/// The grid of the constant bodies and the ones near them: each form of
/// [`constant_forms`] in the body of each method. A form that the rule takes for a constant is
/// asked of Polars in a `select` alone, and one outside a `select` whose plan evaluates a body by
/// element is held back too.
fn constants_grid() -> Verdicts<Outcome> {
    let question = question();
    let inners = World::get().columns("inner dtype").keep_unless(|label, _| {
        (!matches!(label, "Int64" | "Int8" | "UInt64")).then(|| {
            "the literals of the forms are out of the range of some integer dtypes and not of \
             others"
                .to_owned()
        })
    });
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(label, "select" | "aggregate" | "window"))
            .then(|| "the grid of the contexts holds it".to_owned())
    });
    Grid::<ConstantPoint>::new("array-body-constants")
        .axis(Choices::of("form", constant_forms()), |point, form| {
            point.form = Some(form.clone());
        })
        .axis(Choices::of("place", Place::ALL), |point, place| {
            point.place = *place;
        })
        .axis(contexts, |point, context| {
            point.point.expression_context = Some(*context);
        })
        .axis(inners, |point, inner| {
            point.point.inner = Some(inner.clone());
        })
        .axis(
            shapes().keep_unless(|_, arrays| {
                (!matches!(arrays, Arrays::Mixed | Arrays::Empty))
                    .then(|| "the grid of the bodies crosses the other arrays".to_owned())
            }),
            |point, arrays| point.point.arrays = *arrays,
        )
        .axis(holders(), |point, holder| point.point.holder = *holder)
        .axis(engines(), |point, engine| {
            point.point.engine = Some(*engine)
        })
        .judge(|held| {
            let asked = held
                .point
                .engine
                .map_or(question, |engine| question.on(engine));
            let case = || {
                let inner = held.point.inner.as_ref().ok_or("no inner dtype")?;
                let context = held.point.expression_context.ok_or("no context")?;
                let (constant, form) = held.form.clone().ok_or("no form")?;
                let grouped = context != super::rolling::select();
                if constant && (grouped || held.place == Place::InABody) {
                    return Err(doc::CONSTANT_BODY_NOT_ASKED.to_owned());
                }
                let (width, _) = held.point.arrays.rows();
                let method = held.place.call(held.point.holder, width, form);
                let expression = expression_from(col_root("l"), vec![method]);
                let case = in_a_context(
                    context,
                    expression,
                    table_of(inner, held.point.arrays),
                    None,
                )?;
                unless_by_element(case, context)
            };
            asked.judge(case())
        })
}

/// The grid of the three entries in a predicate of `join_where`, whose columns are those of both
/// tables: the number of values that the method gives, compared with a column of the other table.
fn join_where_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("array-body-join-where")
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(shapes(), |point, arrays| point.arrays = *arrays)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let asked = point.engine.map_or(question, |engine| question.on(engine));
            let case = || {
                let inner = point.inner.as_ref().ok_or("no inner dtype")?;
                let table = table_of(inner, point.arrays);
                let other = renamed(&table);
                let length = point.holder.held().remove(0);
                let held = expression_from(
                    col_root("l"),
                    vec![
                        point.holder.call(elements(Vec::new())),
                        length,
                        call("Expr.le", json!({ "other": column("rm") })),
                    ],
                );
                Case::of_step(
                    "LazyFrame.join_where",
                    json!({ "other": { "table": "other" }, "predicates": many(vec![held]) }),
                    table,
                    Connections::new().table("other", other),
                )
            };
            asked.judge(case())
        })
}

/// The table a join takes: the columns of `table` under the names with `r` before them.
fn renamed(table: &DataFrame) -> DataFrame {
    let columns = table
        .columns()
        .iter()
        .map(|column| {
            let name = format!("r{}", column.name());
            column.clone().with_name(name.as_str().into())
        })
        .collect();
    DataFrame::new(table.height(), columns).expect("the columns of one height")
}

#[test]
fn a_method_after_the_element_of_an_array_is_what_polars_says() {
    methods_grid().assert_agree(&known_of_methods(), 1_000);
}

#[test]
fn a_function_of_the_element_of_an_array_is_what_polars_says() {
    functions_grid().assert_agree(&known_of_functions(), 300);
}

#[test]
fn every_form_of_a_body_of_an_array_is_what_polars_says() {
    bodies_grid().assert_agree(&known_of_bodies(), 1_000);
}

#[test]
fn an_array_body_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known_of_contexts(), 1_000);
}

#[test]
fn a_column_in_an_array_body_is_what_polars_says_after_every_receiver() {
    columns_grid().assert_agree(&known_of_columns(), 1_000);
}

#[test]
fn a_count_beside_the_elements_of_an_array_is_what_polars_says() {
    counts_grid().assert_agree(&known_of_counts(), 500);
}

#[test]
fn a_constant_body_of_an_array_method_is_refused_and_one_near_it_is_what_polars_says() {
    constants_grid().assert_agree(&known_of_constants(), 500);
}

#[test]
fn an_array_body_in_a_predicate_of_join_where_is_what_polars_says() {
    join_where_grid().assert_agree(&known_of_join_where(), 30);
}

/// The inner dtypes of the world whose values are temporal, decimal or categorical, and the lists
/// and the arrays of them.
const LOGICAL_INNERS: [&str; 21] = [
    "Array(Categorical, 2)",
    "Array(Date, 2)",
    "Array(Datetime(us), 2)",
    "Array(Datetime(us, UTC), 2)",
    "Array(Decimal(10, 2), 2)",
    "Array(Duration(us), 2)",
    "Array(Time, 2)",
    "Categorical",
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Decimal(10, 2)",
    "Duration(us)",
    "List(Categorical)",
    "List(Date)",
    "List(Datetime(us))",
    "List(Datetime(us, UTC))",
    "List(Decimal(10, 2))",
    "List(Duration(us))",
    "List(Time)",
    "Time",
];

/// The lines of the grid of the methods for the cells that the walk cannot tell.
fn known_of_methods_not_told() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let not_told =
        |pattern: Pattern, reason| Known::new(Kind::CannotTellPolarsAllows, pattern, reason);
    vec![
        not_told(
            of(&GIVEN_A_LITERAL).one_of("inner dtype", INNERS_A_LITERAL_IS_NOT_TOLD_BESIDE),
            "the walk tells no dtype of a literal without an explicit dtype beside a nested, \
             temporal, decimal or null element, or of a list of such a value, as outside a body \
             (#227)",
        )
        .saying("the dtype of an argument of"),
        not_told(
            of(&["Expr.append", "Expr.fill_null", "Expr.ge"])
                .is("inner dtype", "Struct(x: Int64, y: String)"),
            "the walk tells no dtype of an integer literal without an explicit dtype beside a \
             struct element, as outside a body (#227)",
        )
        .saying("the dtype of an argument of"),
        not_told(
            of(&["Expr.eq"])
                .one_of(
                    "inner dtype",
                    ["Array(String, 2)", "Struct(x: Int64, y: String)"],
                )
                .is("arrays", "width 0"),
            "the walk tells no dtype of an integer literal without an explicit dtype beside a \
             string or a struct element, as outside a body; the body runs on no value, so Polars \
             takes the comparison and compares nothing (#227)",
        )
        .saying("the dtype of an argument of `Expr.eq`"),
        not_told(
            of(&["Expr.list.concat"]).one_of("inner dtype", ["Float16", "Int8", "UInt8"]),
            "the walk tells no dtype of an integer literal without an explicit dtype that \
             `list.concat` joins with a numeric value of another dtype (#227)",
        )
        .saying("the dtype of an argument of `Expr.list.concat`"),
        not_told(
            of(&["Expr.replace_strict"]).one_of("inner dtype", ["Float16", "Int8", "UInt8"]),
            "the walk tells no dtype of an integer literal without an explicit dtype that \
             `replace_strict` replaces in a numeric value of another dtype (#227)",
        )
        .saying("the dtype of an argument of `Expr.replace_strict`"),
        not_told(
            of(&["Expr.replace_strict"]).is("inner dtype", "Categorical"),
            "the walk does not know the categories of what `replace_strict` gives, so it does not \
             know the dtype in full of the body of `arr.eval` or `arr.agg` (#425)",
        )
        .saying("the dtype of the body of"),
        not_told(
            of(&KEEP_THE_DTYPE).one_of("inner dtype", UNITS_NO_CLASS_SAYS),
            "after a call of the tables the walk gives the dtype of the class measured, and not \
             the unit, the zone or the precision, so it does not know the dtype in full of what \
             `arr.eval` or `arr.agg` gives (#425)",
        )
        .saying("the dtype of the body of"),
        not_told(
            of(&["Expr.str.extract_groups"]),
            "the walk follows no fields of the struct that `str.extract_groups` gives, so it does \
             not know the dtype in full of what `arr.eval` or `arr.agg` gives (#425)",
        )
        .saying("the dtype of the body of"),
        not_told(
            of(&["Expr.struct.eval"]).is("inner dtype", "Struct(x: Int64, y: String)"),
            "the walk tells no dtype of a numeric literal without an explicit dtype that is the \
             item of a struct body, so it does not know the dtype in full of what `arr.eval` or `arr.agg` \
             gives (#459)",
        )
        .saying("the dtype of the body of"),
    ]
}

/// The methods that the tables measured no list of the dtypes of these elements for, outside a
/// body as in one.
const OF_A_MEASURED_DTYPE: [&str; 11] = [
    "Expr.add",
    "Expr.approx_quantile",
    "Expr.cast",
    "Expr.diff",
    "Expr.floordiv",
    "Expr.mod",
    "Expr.reverse",
    "Expr.rolling_std",
    "Expr.sub",
    "Expr.to_physical",
    "Expr.truediv",
];

/// The lines of the grid of the methods for the cells that the walk refuses and Polars takes.
fn known_of_methods_refused() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let refused = |pattern: Pattern, reason| Known::new(Kind::WalkRefusesOnly, pattern, reason);
    vec![
        refused(
            of(&OF_A_MEASURED_DTYPE).one_of("inner dtype", inners_of_lists_and_arrays()),
            "the walk takes these calls on a list or an array of the dtypes that were measured, \
             outside a body as in one, and the element is a list or an array of another: stricter \
             by design",
        )
        .saying("rule element-dtype-is-measured"),
        refused(
            of(&["Expr.reverse"]).one_of("inner dtype", inners_of_lists_and_arrays()),
            "the walk refuses a `reverse` of an `Array` of these inner dtypes outside a body, and \
             judges one in a body as that: stricter by design",
        )
        .saying("rule element-dtype-is-implemented"),
        refused(
            of(&["Expr.rolling_mean", "Expr.rolling_std"])
                .is("inner dtype", "Struct(x: Int64, y: String)")
                .is("arrays", "width 0"),
            "the body runs on no value, and the streaming engine of Polars takes there a rolling \
             method of a struct, which it panics on where there are values; its in-memory engine \
             panics there too (#292): stricter by design",
        )
        .saying("rule rolling-values-are-not-a-struct"),
        refused(
            Pattern::new().is("arrays", "width 0"),
            "the body runs on no value, and Polars takes there a call of a dtype that it refuses \
             or panics on where there are values, in both engines for most calls and in the \
             streaming engine alone for some, such as a rolling method: the tables record it and \
             the walk refuses it, stricter by design",
        )
        .saying("tables of Polars at Execution"),
        refused(
            of(&[
                "Expr.cbrt",
                "Expr.ewm_mean",
                "Expr.rolling_mean",
                "Expr.rolling_std",
            ]),
            "Polars plans the dtype of the element and gives `Float64` rows, in the streaming \
             engine at least for a `Null` element, so the walk refuses the call in a body as \
             outside one (a Polars bug candidate, #292)",
        )
        .saying("the rows give"),
        refused(
            of(&["Expr.kurtosis"]).is("inner dtype", "String"),
            "`kurtosis` reads each string as a numeric value: the strings of this grid are \
             numeric, and those that the tables measured are not: decided by the data",
        )
        .saying("conversion from `str`"),
    ]
}

/// The lines of the grid of the methods for the cells that the values decide, the dtype that
/// differs, the panics of Polars and the dtypes that no document writes.
fn known_of_methods_run() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let data = |methods: &[&'static str], reason, words| {
        Known::new(Kind::PolarsRefusesOnly, of(methods), reason).saying(words)
    };
    vec![
        super::interpolate::known_of_a_refused_array("inner dtype", &of(&["Expr.interpolate"])),
        data(
            &["Expr.dt.add_business_days"],
            "a date of the arrays is no business day, which `add_business_days` refuses: decided \
             by the data",
            "is not a business date",
        ),
        data(
            &["Expr.dt.strftime"],
            "the grid gives `a` as the format of a `Duration`, of which Polars takes `iso` and \
             `polars`; the walk reads no format string",
            "not supported for Duration type",
        ),
        data(
            &["Expr.replace_strict"],
            "a value of the arrays has no replacement, which `replace_strict` refuses: decided by \
             the data",
            "incomplete mapping",
        ),
        data(
            &["Expr.bin.decode", "Expr.str.decode"],
            "the values of the arrays are no hexadecimal: decided by the data",
            "invalid `hex` encoding",
        ),
        data(
            &["Expr.diff"],
            "`diff` of a list of lists subtracts each sub-list from the one before it, whose \
             length differs: decided by the data",
            "list lengths differed",
        ),
        data(
            &["Expr.list.to_array"],
            "a sub-list holds another number of values than the width: decided by the data",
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
            Pattern::new()
                .is("arrays", "width 0")
                .one_of("inner dtype", LOGICAL_INNERS),
            "Polars panics on arrays of width 0 whose body gives a value of a temporal, decimal or \
             categorical dtype (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "FixedSizeListArray's child's DataType must match",
            "not implemented",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            of(&["Expr.cat.to"]).is("arrays", "width 0"),
            "the walk cannot tell the dtype of `arr.eval` or `arr.agg` here, and Polars panics on \
             arrays of width 0 whose body gives a categorical value (a Polars bug candidate, \
             #292)",
        )
        .saying("not implemented"),
        Known::new(
            Kind::PolarsPanicked,
            of(&["Expr.rolling_rank"]),
            "`rolling_rank` plans one dtype and gives another of a sub-array of no value, which \
             Polars cannot gather (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "is incompatible with expected type",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            of(&["Expr.interpolate"]).is("inner dtype", "Boolean"),
            "the linear `interpolate` of a `Boolean` gives values of another dtype than its schema \
             says, which Polars cannot gather (a Polars bug, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "dtypes don't match",
            "cannot cast",
            "FixedSizeListArray's child's DataType must match",
        ]),
        Known::new(
            Kind::Unbuildable,
            of(&[
                "Expr.bin.reinterpret",
                "Expr.cast",
                "Expr.cat.to",
                "Expr.str.json_decode",
            ]),
            "the grid gives the call the inner dtype as its dtype, which a document cannot write \
             for a struct, a decimal, an array or a list of decimals",
        )
        .saying("is not a dtype of a document"),
    ]
}

/// The lines of the grid of the methods.
fn known_of_methods() -> Vec<Known<Kind>> {
    let mut known = known_of_methods_not_told();
    known.push(a_string_is_no_code(
        Pattern::new()
            .is("method", "Expr.cat.to")
            .is("inner dtype", "String"),
    ));
    known.extend(known_of_methods_refused());
    known.extend(known_of_methods_run());
    known
}

/// The functions that give a temporal value of the elements or of their parts.
const TEMPORAL_FUNCTIONS: [&str; 13] = [
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.date",
    "polars.datetime",
    "polars.duration",
    "polars.from_epoch",
    "polars.list",
    "polars.max_horizontal",
    "polars.min_horizontal",
    "polars.sum_horizontal",
    "polars.time",
    "polars.time_ranges",
];

/// The lines of the grid of the functions.
fn known_of_functions() -> Vec<Known<Kind>> {
    let of =
        |functions: &[&'static str]| Pattern::new().one_of("function", functions.iter().copied());
    let not_told =
        |pattern: Pattern, reason| Known::new(Kind::CannotTellPolarsAllows, pattern, reason);
    let refused = |pattern: Pattern, reason| Known::new(Kind::WalkRefusesOnly, pattern, reason);
    let body_dtype = "the dtype of the body of";
    vec![
        not_told(
            of(&[
                "polars.arctan2",
                "polars.corr",
                "polars.cov",
                "polars.rolling_corr",
                "polars.rolling_cov",
            ]),
            "the walk tells no dtype of an integer literal without an explicit dtype beside the \
             element in a function that finds a supertype, as outside a body (#227)",
        )
        .saying("the dtype of an argument of"),
        not_told(
            of(&["polars.struct"]),
            "the walk knows no name of the element, so it knows no field name of a struct made \
             of it, and so not the dtype in full of what `arr.eval` or `arr.agg` gives (#425)",
        )
        .saying(body_dtype),
        not_told(
            of(&[
                "polars.coalesce",
                "polars.max_horizontal",
                "polars.min_horizontal",
                "polars.sum_horizontal",
            ])
            .is("inner dtype", "Struct(x: Int64, y: String)"),
            "the walk follows no fields of the struct that these give, as outside a body, so it \
             does not know the dtype in full of what `arr.eval` or `arr.agg` gives (#425)",
        )
        .saying(body_dtype),
        not_told(
            of(&["polars.cum_sum_horizontal"])
                .one_of("inner dtype", ["Float64", "Int64", "String"]),
            "the walk does not know the dtype of the field of the struct that \
             `cum_sum_horizontal` gives, as outside a body, so it does not know the dtype in full \
             of what `arr.eval` or `arr.agg` gives (#425)",
        )
        .saying(body_dtype),
        refused(
            of(&["polars.corr", "polars.cov"]).is("inner dtype", "String"),
            "the walk judges `corr` and `cov` as the tables measured them, where the streaming \
             engine refuses strings in a `select`; in a body both engines take them: stricter by \
             design",
        )
        .saying("operation not supported for dtype `str`"),
        refused(
            of(&[
                "polars.all_horizontal",
                "polars.any_horizontal",
                "polars.concat_str",
                "polars.sum_horizontal",
            ])
            .is("arrays", "width 0"),
            "the body runs on no value, and Polars takes there, in both engines, a call of a \
             dtype that it refuses where there are values, which the tables record and the walk \
             refuses: stricter by design",
        )
        .saying("tables of Polars at Execution"),
        Known::new(
            Kind::PolarsPanicked,
            of(&TEMPORAL_FUNCTIONS).is("arrays", "width 0"),
            "Polars panics on arrays of width 0 whose body gives a temporal value (a Polars bug \
             candidate, #292)",
        )
        .saying("FixedSizeListArray's child's DataType must match"),
        Known::new(
            Kind::PolarsPanicked,
            of(&["polars.struct"]).is("arrays", "width 0"),
            "the walk cannot tell the dtype of `arr.eval` or `arr.agg` of a struct of the \
             element, and Polars panics on arrays of width 0 whose body gives a struct of a \
             temporal value (a Polars bug candidate, #292)",
        )
        .saying("FixedSizeListArray's child's DataType must match"),
        Known::new(
            Kind::Unbuildable,
            of(&["polars.arctan2"]).is("inner dtype", "Struct(x: Int64, y: String)"),
            "Polars overflows its stack on `arctan2` of a `Struct`, which ends the process the \
             grid is asked in, so the cell is not asked: the grid of `arctan2` of a struct asks \
             Polars of it in a child process (#292, #710)",
        )
        .saying(ARCTAN2_OF_A_STRUCT),
    ]
}

/// The bodies that the constant-body rule refuses whose value is a literal.
const LITERAL_BODIES: [&str; 7] = [
    "an integer literal of Int64",
    "an integer literal",
    "a float literal",
    "a string literal",
    "a list literal",
    "a null literal",
    "a Boolean null literal",
];

/// The line of the constant bodies of the cells of `pattern` that are not asked of Polars.
fn held_outside_a_select(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::Unbuildable,
        pattern,
        "a window or a group evaluates an array method of a body that the guard of the harness \
         takes for constant, on which Polars panics, so Polars is not asked",
    )
    .saying("once for each element")
}

/// The lines of the grid of the bodies for the cells that the walk cannot tell.
fn known_of_bodies_not_told() -> Vec<Known<Kind>> {
    let not_told =
        |pattern: Pattern, reason| Known::new(Kind::CannotTellPolarsAllows, pattern, reason);
    let body = |label: &'static str| Pattern::new().is("body", label);
    let body_dtype = "the dtype of the body of";
    vec![
        not_told(
            body("the element where it is not null"),
            "the walk tells no dtype of a condition of the element and the null of `lit(None)`, \
             as it tells none of such a condition outside a body, so it does not know the dtype \
             of the body, which Polars takes (#686)",
        )
        .saying_one_of(&[body_dtype, "the dtype of the expression before"]),
        not_told(
            Pattern::new()
                .one_of(
                    "body",
                    ["a constraint", "a constraint in a body in the body"],
                )
                .is("inner dtype", "Struct(x: Int64, y: String)"),
            "a condition keeps no fields of its struct values, in a body as outside one, so the \
             walk does not know the dtype of a body that is a condition of elements that are \
             structs (#686)",
        )
        .saying(body_dtype),
        not_told(
            Pattern::new()
                .one_of(
                    "body",
                    [
                        "the elements imploded",
                        "a body in the body",
                        "a constraint in a body in the body",
                    ],
                )
                .is("inner dtype", "Datetime(us, UTC)"),
            "`implode` gathers the elements of each sub-array into one list, and the walk follows \
             no time zone through `implode`, so it does not know the dtype in full of what the \
             method gives of it (#425)",
        )
        .saying(body_dtype),
        not_told(
            body("a comparison").one_of(
                "inner dtype",
                ["Datetime(us, UTC)", "String", "Struct(x: Int64, y: String)"],
            ),
            "the walk tells no dtype of an integer literal without an explicit dtype beside a \
             time-zone-aware `Datetime`, a `String` or a struct, as outside a body (#227)",
        )
        .saying("the dtype of an argument of `Expr.gt` is not known"),
        not_told(
            Pattern::new()
                .one_of("receiver", ["the first", "a window"])
                .one_of("inner dtype", NESTED_INNERS),
            "an array of lists and an array of structs have no class, and the walk judges no call \
             of the tables that follows one, such as `first` and `over`, so it does not know \
             what the call before the body gives (#237)",
        )
        .saying("the dtype of the expression before"),
        not_told(
            body("no column"),
            "`nth([])` selects no column, so the walk leaves out the call that holds the body, \
             as Polars does and as it leaves out any call given what selects no column, and it \
             does not tell the columns that such a step is left with",
        )
        .saying("gives no expression"),
    ]
}

/// The lines of the grid of the bodies.
fn known_of_bodies() -> Vec<Known<Kind>> {
    let mut known = known_of_bodies_not_told();
    let null_arrays = || Pattern::new().is("arrays", "null arrays");
    let refused = |pattern: Pattern, reason| Known::new(Kind::WalkRefusesOnly, pattern, reason);
    let constant = "rule aggregated-body-is-no-constant";
    known.extend([
        refused(
            null_arrays()
                .one_of("body", LITERAL_BODIES)
                .one_of("entry", ["arr.agg", "arr.eval as_list"]),
            "every array is null, so Polars evaluates no body and takes a constant one, on which \
             it panics where an array is not null: stricter by design",
        )
        .saying(constant),
        refused(
            Pattern::new()
                .is("body", "no column")
                .one_of("entry", ["arr.agg", "arr.eval as_list"]),
            "`nth([])` selects no column, so Polars leaves out the call that holds the body; the \
             rule reads the structure of the body alone and refuses it: stricter by design",
        )
        .saying(constant),
        refused(
            Pattern::new()
                .is("body", "the first column but one named")
                .one_of("entry", ["arr.agg", "arr.eval as_list"]),
            "an `exclude` can leave no column, which would leave the body a constant, so the \
             rule, which reads the structure of the body alone, refuses it: stricter by design",
        )
        .saying(constant),
        refused(
            null_arrays().is("body", "rolling"),
            "every array is null, so Polars evaluates no body and takes a `rolling` by a column \
             of the table, which it refuses on rows: stricter by design",
        )
        .saying("rule rolling-stands-in-no-element-body"),
        refused(
            null_arrays()
                .is("body", "a comparison")
                .is("inner dtype", "List(Int64)"),
            "every array is null, so Polars evaluates no body and takes a comparison of a list \
             with an integer, which it refuses on rows: stricter by design",
        )
        .saying("could not evaluate '>' comparison"),
        refused(
            Pattern::new().is("body", "arg_sort_by of the element and one"),
            "Polars takes the name of the result from the literal that is added to the element; \
             the walk takes a first key that ends with an `alias` or is one column: stricter by \
             design",
        )
        .saying("rule arg-sort-by-names-its-first-key"),
        refused(
            Pattern::new()
                .is("body", "the element after a body of strings")
                .is("inner dtype", "List(Int64)")
                .one_of("arrays", ["null arrays", "width 0"]),
            "the body runs on no value, or not at all where every array is null, so Polars takes \
             there a cast of a list to a string, which it refuses on rows: stricter by design",
        )
        .saying("cannot cast List type"),
        refused(
            null_arrays().one_of("body", ["a rolling sum", "a rolling rank"]),
            "every array is null, so Polars evaluates no body and takes a rolling method of a \
             dtype that it refuses on rows: stricter by design",
        )
        .saying("operation not supported for dtype"),
        held_outside_a_select(Pattern::new().is("receiver", "a window")),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("inner dtype", "Datetime(us, UTC)")
                .is("arrays", "width 0"),
            "Polars panics on arrays of width 0 whose body gives a temporal value (a Polars bug \
             candidate, #292)",
        )
        .saying("FixedSizeListArray's child's DataType must match"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("body", "a rolling rank")
                .one_of("inner dtype", ["Int64", "Datetime(us, UTC)"])
                .is("arrays", "width 0"),
            "`rolling_rank` plans a `Float64` and gives an integer column of a sub-array of no \
             value, which Polars cannot gather beside the plan (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "is incompatible with expected type",
        ]),
    ]);
    known
}

/// The bodies that hold a body, whose method gives a list of each element.
const BODIES_IN_A_BODY: [&str; 3] = [
    "a body in the body",
    "a column in a body in the body",
    "a constraint in a body in the body",
];

/// The line of a list of lists that `arr.eval` with `as_list` gives of a body in the body.
fn known_of_lists_of_lists() -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new()
            .one_of("body", BODIES_IN_A_BODY)
            .is("entry", "arr.eval as_list"),
        "the body gives a list for each element, so `arr.eval` with `as_list` gives a list of \
         lists, which has no class, and the walk judges no call of the tables that follows one or \
         takes one (#237)",
    )
    .saying_one_of(&[
        "the dtype of the expression before",
        "the dtype of an argument of",
    ])
}

/// The lines of the cells of `arr.agg` of a sum of the element taken every first, a `gather_every`
/// of 1, after which Polars plans a `List` and gives the sum.
fn known_of_a_sum_taken_every_first() -> Vec<Known<Kind>> {
    let body = || {
        Pattern::new()
            .is("entry", "arr.agg")
            .is("body", "a sum taken every first")
    };
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            body().is("after", "whether it holds"),
            "Polars plans a `List` and gives the sum itself, so the `list.len` after it fails as \
             it runs (a Polars bug, #292)",
        )
        .saying("expected List data type"),
        Known::new(
            Kind::PolarsPanicked,
            body()
                .is("after", "whether it holds")
                .one_of("engine", ["the one Polars picks", "streaming"]),
            "Polars plans a `List` and gives the sum itself, and the streaming engine panics on \
             the `list.len` after it in a filter or a window (a Polars bug, #292)",
        )
        .saying("expected List data type"),
        Known::new(
            Kind::PolarsRefusesOnly,
            body().is("context", "aggregate > condition.value"),
            "Polars plans a `List` and gives the sum itself, which does not join the other branch \
             of the condition as it runs (a Polars bug, #292)",
        )
        .saying("failed to determine supertype"),
        Known::new(
            Kind::WalkRefusesOnly,
            body().is("context", "having"),
            "Polars plans a `List`, which the walk takes and refuses as a predicate of `having`, \
             and gives the sum itself, an integer that `having` takes alone: stricter by design",
        )
        .saying("rule having-casts-to-boolean"),
    ]
}

/// The lines of the grid of the contexts.
fn known_of_contexts() -> Vec<Known<Kind>> {
    let mut known = known_of_a_sum_taken_every_first();
    known.extend([
        held_outside_a_select(Pattern::new().is("body", "an integer literal")),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("entry", "arr.agg")
                .is("body", "a sum")
                .is("after", "whether it holds")
                .one_of("context", ["sort", "sort > over.order_by"])
                .one_of("receiver", ["the first", "an array of a literal"]),
            "the receiver is a scalar, so the sort key is one, which Polars does not evaluate, \
             and takes `list.len` of the value that `arr.agg` gives of a scalar body: stricter by \
             design",
        )
        .saying("expected List data type"),
        known_of_lists_of_lists(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter > condition.value")
                .is("after", "whether it holds"),
            "the walk tells no dtype of a condition whose other value is the null of `lit(None)`, \
             so it refuses it as a predicate, as outside a body (#686)",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("receiver", "an array of a literal")
                .one_of(
                    "context",
                    [
                        "aggregate",
                        "aggregate > condition.predicate",
                        "aggregate > condition.value",
                        "aggregate > over.order_by",
                        "aggregate > over.partition_by",
                        "window",
                        "window that joins",
                    ],
                ),
            "the walk takes `pl.lit` followed by casts, aliases and renaming methods alone for a \
             literal, and `list.to_array` after it is none, where Polars keeps it one: stricter \
             by design",
        )
        .saying("rule column-in-a-body-meets-the-rows"),
    ]);
    known
}

/// The lines of the grid of the column in a body.
fn known_of_columns() -> Vec<Known<Kind>> {
    let decided = |receiver: &'static str, contexts: &[&'static str], reason| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("receiver", receiver)
                .one_of("context", contexts.iter().copied()),
            reason,
        )
        .saying("rule column-in-a-body-meets-the-rows")
    };
    let grouped = ["aggregate", "having", "window", "window that joins"];
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("body", "the first column but one named")
                .one_of("entry", ["arr.agg", "arr.eval as_list"]),
            "an `exclude` can leave no column, which would leave the body a constant, so the \
             rule, which reads the structure of the body alone, refuses it: stricter by design",
        )
        .saying("rule aggregated-body-is-no-constant"),
        held_outside_a_select(Pattern::new().is("body", "the first column but one named")),
        known_of_lists_of_lists(),
        decided(
            "the head of two",
            &grouped,
            "no group of the table holds more than two rows, so the head of two of each is the \
             group: decided by the data",
        ),
        decided(
            "an array of a literal",
            &grouped,
            "the walk takes `pl.lit` followed by casts, aliases and renaming methods alone for a \
             literal, and `list.to_array` after it is none, where Polars keeps it one: stricter \
             by design",
        ),
        decided(
            "filtered",
            &[
                "select",
                "filter",
                "sort",
                "group_key",
                "select > over.partition_by",
            ],
            "the predicate of the table holds for one row, whose value Polars broadcasts: decided \
             by the data",
        ),
        decided(
            "a connected column of arrays",
            &["select > over.partition_by"],
            "the connected column holds as many values as the table has rows: decided by the data",
        ),
    ]
}

/// The lines of the grid of the counts.
fn known_of_counts() -> Vec<Known<Kind>> {
    let form = |label: &'static str| Pattern::new().is("count form", label);
    let beside = || Pattern::new().one_of("count form", ["a range beside", "a repeat beside"]);
    let refused = |pattern: Pattern, reason| {
        Known::new(Kind::WalkRefusesOnly, pattern, reason).saying("rule values-meet-in-count")
    };
    let left_to_polars = |pattern: Pattern, reason, said| {
        Known::new(Kind::PolarsRefusesOnly, pattern, reason).saying(said)
    };
    vec![
        Known::new(
            Kind::Unbuildable,
            form("a range alone"),
            "a range reads no element or column, so the guard of the harness takes it for a \
             constant body and holds it back outside a `select`",
        )
        .saying("once for each element"),
        Known::new(
            Kind::WalkRefusesOnly,
            form("a range alone").is("context", "select"),
            "a range reads no element or column, so the rule takes it for a constant body, and \
             Polars evaluates it once for each sub-array in a `select`: stricter by design, as for \
             a list",
        )
        .saying("rule aggregated-body-is-no-constant"),
        refused(
            beside().is("arrays", "width 1"),
            "Polars broadcasts the one element of each array of width 1 to the values beside it, \
             and the rule refuses a written count that differs from the width: stricter by design",
        ),
        refused(
            beside()
                .is("count", "1")
                .one_of("arrays", ["elements of width 3", "width 0"]),
            "Polars broadcasts a count of one to the elements of each sub-array, and the rule \
             refuses a written count that differs from the width: stricter by design",
        ),
        refused(
            form("an exploded list literal beside"),
            "the walk does not count what `explode` gives, so it refuses it beside the elements, \
             as in a list body; Polars takes it where its length is the width or one: decided by \
             the data",
        ),
        refused(
            form("the head beside"),
            "the walk knows only the most values that `head` gives, so it refuses it beside the \
             elements, as in a list body; Polars takes it where its length is the width or one: \
             decided by the data",
        ),
        left_to_polars(
            form("a connected list beside"),
            "the walk does not know the length of a connected list, so it leaves the sum to \
             Polars, which refuses another length than the width as it runs: decided by the data",
            "lengths",
        ),
        left_to_polars(
            form("a range of a column beside"),
            "the length of a range up to a column is the data's, so the walk leaves it to Polars, \
             which refuses another length than the width as it runs: decided by the data",
            "lengths",
        ),
        left_to_polars(
            form("gathered by a range"),
            "the range takes indices past the width of the array, which Polars refuses as it \
             runs: decided by the data",
            "gather indices are out of bounds",
        ),
        Known::new(
            Kind::PolarsPanicked,
            form("a connected list beside")
                .is("arrays", "width 1")
                .is("entry", "arr.eval"),
            "Polars panics where an elementwise body of `arr.eval` on arrays of width 1 gives \
             another number of values than the elements, instead of refusing it (a Polars bug \
             candidate, #292)",
        )
        .saying("not all elements have the specified width"),
    ]
}

/// The forms that the rule takes for constants and that Polars evaluates once for each sub-array
/// of a `select`, of no value where the width is 0, of the cells of the inner dtypes of this grid.
const FORMS_OF_EACH_SUB_ARRAY: [&str; 17] = [
    "element().eq_missing(lit(None)).sum() >= 0",
    "element().first().eq_missing(200)",
    "element().is_null().alias(x).sum() >= 0",
    "element().is_null().sum() >= 0",
    "element().len() >= False",
    "element().len().is_between(0, 5_000_000_000)",
    "element().len().not_().not_() >= 0",
    "element().len().sort_by([]) >= 0",
    "element().max() == a UInt128 above the range of Int128",
    "lit(1).is_null().sum() >= 0",
    "element().null_count().is_between(0, 5_000_000_000)",
    "element().sum().ne_missing(-1)",
    "element().sum() / element().len() >= 0",
    "element().max() >= a date past the range of nanoseconds",
    "lit(0, Int8).is_between(element().len(), 1000)",
    "lit(0, Int8).is_between(-1000, element().len())",
    "lit(1).sort()",
];

/// The lines of the grid of the constant bodies.
fn known_of_constants() -> Vec<Known<Kind>> {
    let form = |label: &'static str| Pattern::new().is("form", label);
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("form", FORMS_OF_EACH_SUB_ARRAY)
                .is("context", "select")
                .one_of("entry", ["arr.agg", "arr.eval as_list"]),
            "the rule reads the structure of the body alone and takes it for a constant, and \
             Polars evaluates this body once for each sub-array, of no value where the width is \
             0: stricter by design",
        )
        .saying("rule aggregated-body-is-no-constant"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("form", constant_labels()),
            "a form that the rule takes for a constant is asked of Polars in a `select` alone: \
             the guard of the harness holds it back in a group, a window and a body",
        )
        .saying("once for each element"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("form", NEAR_FORMS_THE_GUARD_HOLDS),
            "the guard of the harness takes this form for a constant and holds it back in a group, \
             a window and a body, where the rule takes it",
        )
        .saying("once for each element"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            form("coalesce(1, element().sum())"),
            "the walk tells no dtype of an integer literal without an explicit dtype beside the sum \
             of the elements in `coalesce`, as outside a body (#227)",
        )
        .saying("the dtype of an argument of `polars.coalesce`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            form("element().eq_missing(200)").is("inner dtype", "Int8"),
            "200 is out of the range of `Int8`, so the walk tells no dtype of the literal beside \
             the element, as outside a body (#227)",
        )
        .saying("the dtype of an argument of `Expr.eq_missing`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("place", "in a body in the body")
                .is("context", "window"),
            "the body gives a list of lists, which has no class, and the walk judges no call of \
             the tables that follows one, such as `over` (#237)",
        )
        .saying("the dtype of the expression before `Expr.over`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            form("element().implode().list.eval(element())").is("context", "window"),
            "the body gives a list of lists for each sub-array, which has no class, and the walk \
             judges no call of the tables that follows one, such as `over` (#237)",
        )
        .saying("the dtype of the expression before `Expr.over`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("place", "in a function").one_of(
                "form",
                ["element().implode().list.eval(element())", "lit(1).implode()"],
            ),
            "the tables measured `coalesce` on no list, so the engine refuses it one, as outside a \
             body: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
    ]
}

fn known_of_join_where() -> Vec<Known<Kind>> {
    Vec::new()
}
