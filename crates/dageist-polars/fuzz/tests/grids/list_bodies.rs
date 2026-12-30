//! The grids of this file hold `Expr.list.eval`, `Expr.list.agg`, `Expr.list.filter` and the
//! scope of their bodies to Polars. They check
//! that the walk and Polars both allow or both refuse the step of each cell, and that they give the
//! same dtype.
//!
//! `list.eval` evaluates its body on the elements of each sub-list of the value it follows.
//! `element()` stands for them, as `first()`, `nth(0)` and `col("")` do there, and a column of the
//! table gives the value of the row. Polars judges the body on the dtype of an element, and
//! refuses a body that reads a column where the value the call follows has other than one value
//! for each row in a group or a window, or another number of values than the rows in a `select`.
//!
//! What the grids cross:
//!
//! - the inner dtype: the list of every column of the world, lists, arrays and structs among them,
//!   each time unit, time zone and precision a column of its own;
//! - the lists of the table: rows with a null element, a null list and an empty sub-list beside one
//!   another, rows of elements alone, null lists alone and empty sub-lists alone, each asked on a
//!   table with no rows too;
//! - the receiver: the column, the calls that keep its values for each row and the ones that take
//!   some of them, aggregate or window them, a `list.eval` before, a list literal and calls on it,
//!   a list made of other columns, a condition and a connected list, and receivers of several
//!   parts: conditions, chains of conditions and functions of two expressions given literals,
//!   columns, aggregated columns and counted parts;
//! - before the body after a connected list or a column: calls that keep and change the dtype,
//!   casts of the list and functions of a cast column;
//! - the body: each way to write the element, literals, `len()`, aggregations, columns of the table
//!   alone and beside the element, a constraint, two columns and no column, a condition, a body in
//!   the body, the names, a window, `rolling`, `arg_sort_by`, and every catalogued method of an
//!   expression after `element()` and every catalogued function given `element()`;
//! - the context: every context of the tables, a window that does not join and one that does, a
//!   pivot's aggregate and a predicate of `join_where`;
//! - the engines: the one Polars picks, the in-memory one and the streaming one.
//!
//! What the axes leave out is named on each.

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Applies, Entry, may_be_constant};
use dageist_editor::document::{Document, Step};
use dageist_engine_contract::{Expression, TimeZonePolicy, Value as CallValue};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, DataType, Engine, IdxCa, IntoSeries, NamedFrom, Series, df};
use serde_json::{Value, json};

use super::rolling::ExpressionContext;

/// The lists that the column `l` of a table holds, made of the three values of a column of the
/// world: a value, a null and another value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Lists {
    /// Elements with a null among them, a null list and an empty sub-list.
    #[default]
    Mixed,
    /// Three lists of elements and no null list.
    Elements,
    /// Three null lists.
    Nulls,
    /// Three empty sub-lists.
    Empty,
}

impl Lists {
    const ALL: [(&'static str, Self); 4] = [
        ("mixed", Self::Mixed),
        ("elements", Self::Elements),
        ("null lists", Self::Nulls),
        ("empty sub-lists", Self::Empty),
    ];

    /// The indices of the values of each of the three rows, a null list as none.
    fn rows(self) -> [Option<&'static [u32]>; 3] {
        match self {
            Self::Mixed => [Some(&[0, 1, 2]), None, Some(&[])],
            Self::Elements => [Some(&[0, 2]), Some(&[2]), Some(&[2, 0])],
            Self::Nulls => [None, None, None],
            Self::Empty => [Some(&[]), Some(&[]), Some(&[])],
        }
    }
}

/// The column `l`: a list for each row, of the values of `values`.
fn lists_of(values: &Series, lists: Lists) -> Series {
    let dtype = DataType::List(Box::new(values.dtype().clone()));
    let mut built = Series::full_null("l".into(), 0, &dtype);
    for row in lists.rows() {
        let held = match row {
            Some(indices) => values
                .take(&IdxCa::new("".into(), indices))
                .expect("indices of the three values")
                .implode()
                .expect("a list of the values")
                .into_series(),
            None => Series::full_null("l".into(), 1, &dtype),
        };
        built.append(&held).expect("lists of one dtype");
    }
    built.with_name("l".into())
}

/// The table of the helpers `k`, `n`, `m` and `f` and the column `l` of lists of `inner`.
fn table_of(inner: &Column, lists: Lists) -> DataFrame {
    let world = World::get();
    let values = world
        .frame()
        .column(&inner.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone();
    let mut table = world.of(&[]);
    table
        .with_column(lists_of(&values, lists).into())
        .expect("a column of three rows");
    table
}

/// Every column of the world, as the inner dtype of the lists, a quick run keeping one of each
/// dtype group.
fn inners() -> Choices<Column> {
    World::get().columns_of_run("inner dtype")
}

/// The inner dtypes that the grids of the forms cross: an integer, a float, a string, a time-zone
/// aware `Datetime`, a list and a struct.
const OWN_INNERS: [&str; 6] = [
    "Int64",
    "Float64",
    "String",
    "Datetime(us, UTC)",
    "List(Int64)",
    "Struct(x: Int64, y: String)",
];

fn own_inners() -> Choices<Column> {
    World::get().columns("inner dtype").keep_unless(|label, _| {
        (!OWN_INNERS.contains(&label)).then(|| {
            "the grid of the methods after `element()` crosses every inner dtype".to_owned()
        })
    })
}

/// The inner dtype of the grids that cross the receivers and the contexts.
fn integers() -> Choices<Column> {
    World::get().columns("inner dtype").keep_unless(|label, _| {
        (label != "Int64").then(|| {
            "the grids of the methods and of the bodies cross the inner dtypes, and the grid of a \
             connected list crosses the calls that keep and change them before the body"
                .to_owned()
        })
    })
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

fn shapes() -> Choices<Lists> {
    Choices::of("lists", Lists::ALL)
}

fn element() -> Value {
    call("polars.element", json!({}))
}

fn body(root: Value, methods: Vec<Value>) -> Value {
    expression_from(root, methods)
}

fn elements(methods: Vec<Value>) -> Value {
    body(element(), methods)
}

fn integer(value: i64) -> Value {
    Written::Integer(value).expression(None)
}

fn literal(value: Value) -> Value {
    body(call("polars.lit", json!({ "value": value })), Vec::new())
}

fn eval(held: Value) -> Value {
    call("Expr.list.eval", json!({ "expr": held }))
}

fn agg(held: Value) -> Value {
    call("Expr.list.agg", json!({ "expr": held }))
}

fn filter(predicate: Value) -> Value {
    call("Expr.list.filter", json!({ "predicate": predicate }))
}

/// The method that holds the body of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Holder {
    #[default]
    Eval,
    Agg,
    /// `list.filter` of the body followed by `is_not_null`, a `Boolean` predicate that reads
    /// what the body reads and keeps its length.
    Filter,
    /// `list.filter` of the body as it is written.
    FilterAsWritten,
}

impl Holder {
    fn call(self, held: Value) -> Value {
        match self {
            Self::Eval => eval(held),
            Self::Agg => agg(held),
            Self::Filter => filter(then(held, [call("Expr.is_not_null", json!({}))])),
            Self::FilterAsWritten => filter(held),
        }
    }
}

/// The three entries that hold a body, each by its name.
fn holders() -> Choices<Holder> {
    Choices::of(
        "entry",
        [
            ("list.eval", Holder::Eval),
            ("list.agg", Holder::Agg),
            ("list.filter", Holder::Filter),
        ],
    )
}

/// The three entries with `list.filter` of the body as it is written, for the grids of the
/// methods, the functions and the forms of a body, whose bodies give each dtype.
fn holders_of_each_body(filtered: bool) -> Choices<Holder> {
    let mut held = vec![("list.eval", Holder::Eval), ("list.agg", Holder::Agg)];
    if filtered {
        held.push(("list.filter", Holder::Filter));
    }
    held.push(("list.filter of the body itself", Holder::FilterAsWritten));
    Choices::of("entry", held)
}

/// The bodies that are constants: `list.agg` of one gives one value for each element, and in a
/// group or a window reads memory that nothing wrote.
const CONSTANT_BODIES: [&str; 8] = [
    "an integer literal of Int64",
    "an integer literal",
    "a float literal",
    "a string literal",
    "a list literal",
    "a null literal",
    "a Boolean null literal",
    "no column",
];

/// Whether `held` is one of [`CONSTANT_BODIES`].
fn is_a_constant_body(held: &Value) -> bool {
    bodies()
        .iter()
        .any(|(label, body)| CONSTANT_BODIES.contains(label) && body == held)
}

fn col_root(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

fn added(other: Value) -> Value {
    call("Expr.add", json!({ "other": other }))
}

/// The keyword constraint `f=True` of a condition or a filter, which reads the column `f`.
fn constraint() -> Value {
    json!({ "constraints": doc::named(vec![("f", literal(json!({ "boolean": true })))]) })
}

/// `when(f=True).then(element()).otherwise(element())`.
fn constrained_elements() -> Value {
    let held = || elements(Vec::new());
    body(
        call("polars.when", constraint()),
        vec![
            call("When.then", json!({ "statement": held() })),
            call("Then.otherwise", json!({ "statement": held() })),
        ],
    )
}

/// The bodies that read a column of the table, each by its label.
fn column_bodies() -> Vec<(&'static str, Value)> {
    let column = |name: &str| body(col_root(name), Vec::new());
    vec![
        ("a constraint", constrained_elements()),
        (
            "a constraint in a body in the body",
            elements(vec![
                call("Expr.implode", json!({})),
                eval(constrained_elements()),
            ]),
        ),
        ("a column", column("n")),
        (
            "the sum of a column",
            body(col_root("n"), vec![call("Expr.sum", json!({}))]),
        ),
        (
            "the head of a column",
            body(
                col_root("n"),
                vec![call("Expr.head", json!({ "n": integer(1) }))],
            ),
        ),
        (
            "the element and a column",
            elements(vec![added(column("n"))]),
        ),
        (
            "the elements where a column holds",
            elements(vec![call(
                "Expr.filter",
                json!({ "predicates": many(vec![column("f")]) }),
            )]),
        ),
        (
            "the length and a column",
            body(call("polars.len", json!({})), vec![added(column("n"))]),
        ),
        (
            "the first column but one named",
            body(
                call("polars.first", json!({})),
                vec![call(
                    "Expr.exclude",
                    json!({ "columns": { "columns": ["n"] } }),
                )],
            ),
        ),
        (
            "a column in a body in the body",
            elements(vec![
                call("Expr.implode", json!({})),
                eval(elements(vec![added(column("n"))])),
            ]),
        ),
    ]
}

/// Every form of a body, each by its label.
fn bodies() -> Vec<(&'static str, Value)> {
    let column = |name: &str| body(col_root(name), Vec::new());
    let mut bodies = vec![
        ("element()", elements(Vec::new())),
        ("first()", body(call("polars.first", json!({})), Vec::new())),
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
        ("col(\"\")", column("")),
        (
            "an integer literal of Int64",
            Written::Integer(1).expression(Some("Int64")),
        ),
        ("an integer literal", integer(1)),
        ("a float literal", Written::Float(1.5).expression(None)),
        ("a string literal", literal(json!({ "string": "a" }))),
        (
            "a list literal",
            literal(json!({ "list": [{ "integer": 1 }, { "integer": 2 }] })),
        ),
        ("a null literal", literal(json!({ "boolean": null }))),
        (
            "a Boolean null literal",
            body(
                call(
                    "polars.lit",
                    json!({ "value": { "boolean": null }, "dtype": doc::dtype("Boolean") }),
                ),
                Vec::new(),
            ),
        ),
        (
            "the length",
            body(call("polars.len", json!({})), Vec::new()),
        ),
        ("a sum", elements(vec![call("Expr.sum", json!({}))])),
        ("a count", elements(vec![call("Expr.count", json!({}))])),
        (
            "the elements imploded",
            elements(vec![call("Expr.implode", json!({}))]),
        ),
        (
            "a sum of the element and one",
            elements(vec![added(integer(1)), call("Expr.sum", json!({}))]),
        ),
        (
            "a comparison",
            elements(vec![call("Expr.gt", json!({ "other": integer(1) }))]),
        ),
        (
            "the element where it is not null",
            body(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![elements(vec![call("Expr.is_not_null", json!({}))])]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": elements(Vec::new()) })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": literal(json!({ "boolean": null })) }),
                    ),
                ],
            ),
        ),
        (
            "two columns",
            body(
                call("polars.col", json!({ "name": { "columns": ["n", "m"] } })),
                Vec::new(),
            ),
        ),
        (
            "no column",
            body(
                call("polars.nth", json!({ "indices": { "list": [] } })),
                Vec::new(),
            ),
        ),
        (
            "a body in the body",
            elements(vec![
                call("Expr.implode", json!({})),
                eval(elements(Vec::new())),
            ]),
        ),
        (
            "the element after a body of strings",
            elements(vec![
                call("Expr.cast", json!({ "dtype": { "dtype": "String" } })),
                call("Expr.implode", json!({})),
                eval(elements(Vec::new())),
                call("Expr.list.len", json!({})),
                added(elements(Vec::new())),
            ]),
        ),
        (
            "the name kept of the element",
            elements(vec![call("Expr.name.keep", json!({}))]),
        ),
        (
            "the name kept of the element and a column",
            elements(vec![added(column("n")), call("Expr.name.keep", json!({}))]),
        ),
        (
            "an alias",
            elements(vec![call(
                "Expr.alias",
                json!({ "name": { "string": "x" } }),
            )]),
        ),
        (
            "a sum over the element",
            elements(vec![
                call("Expr.sum", json!({})),
                call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![elements(Vec::new())]) }),
                ),
            ]),
        ),
        (
            "rolling",
            elements(vec![
                call("Expr.sum", json!({})),
                call(
                    "Expr.rolling",
                    json!({ "index_column": { "columns": ["n"] }, "period": { "duration": "2i" } }),
                ),
            ]),
        ),
        (
            "a rolling sum",
            elements(vec![call(
                "Expr.rolling_sum",
                json!({ "window_size": { "integer": 2 } }),
            )]),
        ),
        (
            "a rolling rank",
            elements(vec![call(
                "Expr.rolling_rank",
                json!({ "window_size": { "integer": 2 } }),
            )]),
        ),
        (
            "arg_sort_by of the element",
            body(
                call(
                    "polars.arg_sort_by",
                    json!({ "exprs": elements(Vec::new()) }),
                ),
                Vec::new(),
            ),
        ),
        (
            "arg_sort_by of the element and one",
            body(
                call(
                    "polars.arg_sort_by",
                    json!({ "exprs": elements(vec![added(integer(1))]) }),
                ),
                Vec::new(),
            ),
        ),
        (
            "arg_sort_by of a column",
            body(
                call("polars.arg_sort_by", json!({ "exprs": column("n") })),
                Vec::new(),
            ),
        ),
        (
            "the elements sorted by a column",
            elements(vec![call(
                "Expr.sort_by",
                json!({ "by": many(vec![column("n")]) }),
            )]),
        ),
    ];
    // Counts of none, one and several values, which a predicate of `list.filter` is broadcast
    // to or not, and a sum taken every first value, which Polars makes the sum alone.
    let head = |n: i64| elements(vec![call("Expr.head", json!({ "n": integer(n) }))]);
    bodies.extend([
        ("the head of none", head(0)),
        ("the head of one", head(1)),
        ("the head of two", head(2)),
        (
            "a sum taken every first",
            elements(vec![
                call("Expr.sum", json!({})),
                call("Expr.gather_every", json!({ "n": { "integer": 1 } })),
            ]),
        ),
    ]);
    bodies.extend(column_bodies());
    bodies
}

fn body_axis(name: &'static str, held: Vec<(&'static str, Value)>) -> Choices<Value> {
    Choices::of(name, held)
}

/// The expression that a `list.eval` of a cell follows.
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
    Imploded,
    Windowed,
    ReversedSubLists,
    AfterABody,
    ListLiteral,
    ReversedListLiteral,
    ListOfAColumn,
    ListOfAFirstValue,
    ConditionWithOtherwise,
    ConnectedList,
}

impl Receiver {
    const ALL: [(&'static str, Self); 18] = [
        ("the column", Self::Column),
        ("sorted", Self::Sorted),
        ("reversed", Self::Reversed),
        ("shifted", Self::Shifted),
        ("filtered", Self::Filtered),
        ("the head of one", Self::HeadOfOne),
        ("the head of two", Self::HeadOfTwo),
        ("the first", Self::First),
        ("imploded", Self::Imploded),
        ("a window", Self::Windowed),
        ("its sub-lists reversed", Self::ReversedSubLists),
        ("after a body", Self::AfterABody),
        ("a list literal", Self::ListLiteral),
        ("a list literal reversed", Self::ReversedListLiteral),
        ("a list of a column", Self::ListOfAColumn),
        ("a list of a first value", Self::ListOfAFirstValue),
        (
            "a condition with an otherwise",
            Self::ConditionWithOtherwise,
        ),
        ("a connected list", Self::ConnectedList),
    ];

    /// The root and the methods of the receiver.
    fn written(self) -> (Value, Vec<Value>) {
        let l = col_root("l");
        let n = || body(col_root("n"), Vec::new());
        let list_literal = || {
            call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
            )
        };
        let listed = |held: Value| call("polars.concat_list", json!({ "exprs": held }));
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
            Self::Imploded => (l, vec![call("Expr.implode", json!({}))]),
            Self::Windowed => (
                l,
                vec![call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column("k")]) }),
                )],
            ),
            Self::ReversedSubLists => (l, vec![call("Expr.list.reverse", json!({}))]),
            Self::AfterABody => (l, vec![eval(elements(Vec::new()))]),
            Self::ListLiteral => (list_literal(), Vec::new()),
            Self::ReversedListLiteral => (list_literal(), vec![call("Expr.reverse", json!({}))]),
            Self::ListOfAColumn => (listed(n()), Vec::new()),
            Self::ListOfAFirstValue => (
                listed(body(col_root("n"), vec![call("Expr.first", json!({}))])),
                Vec::new(),
            ),
            Self::ConditionWithOtherwise => (
                condition(),
                vec![
                    then_l(),
                    call("Then.otherwise", json!({ "statement": column("l") })),
                ],
            ),
            Self::ConnectedList => (Value::Null, Vec::new()),
        }
    }
}

fn receivers(name: &'static str) -> Choices<Receiver> {
    Choices::of(name, Receiver::ALL).leave_out(
        "a condition with no otherwise",
        "a method follows a condition in a document only after `otherwise`",
    )
}

/// The receivers the grids of the bodies and of the contexts cross.
fn own_receivers() -> Choices<Receiver> {
    receivers("receiver").keep_unless(|_, receiver| {
        (!matches!(
            receiver,
            Receiver::Column | Receiver::First | Receiver::ListLiteral | Receiver::Windowed
        ))
        .then(|| "the grid of the column in a body crosses every receiver".to_owned())
    })
}

/// What a call after the method of the body gives of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum After {
    #[default]
    Nothing,
    /// Whether a sub-list holds a value, which a predicate takes.
    Held,
}

impl After {
    fn methods(self) -> Vec<Value> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Held => vec![
                call("Expr.list.len", json!({})),
                call("Expr.gt", json!({ "other": integer(0) })),
            ],
        }
    }
}

/// One cell of the grids.
#[derive(Default, Clone)]
struct Point {
    inner: Option<Column>,
    lists: Lists,
    receiver: Receiver,
    body: Option<Value>,
    after: After,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
    method: Option<&'static Entry>,
    holder: Holder,
}

/// The series that the connected list of a cell holds: the lists of the table.
fn connected(table: &DataFrame) -> Series {
    table
        .column("l")
        .expect("the lists")
        .as_materialized_series()
        .clone()
        .with_name("series".into())
}

fn in_a_context(
    expression_context: ExpressionContext,
    held: Value,
    table: DataFrame,
    list: Option<Series>,
) -> Result<Case, String> {
    let listed = |connections: Connections| match &list {
        Some(series) => connections.list("series", series.clone()),
        None => connections,
    };
    let step = |entry: &str, arguments: Value, connections: Connections| {
        Case::of_step(entry, arguments, table.clone(), listed(connections))
    };
    match expression_context {
        ExpressionContext::Context(context) => {
            let other: DataFrame = df_renamed(&table);
            contexts::at_with(context, held, table.clone(), other).map(|mut case| {
                case.connections = listed(case.connections);
                case
            })
        }
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                Connections::new(),
            )
        }
        ExpressionContext::PivotAggregate => step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["l"] },
                "aggregate_function": held,
            }),
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

/// The table a join takes: the columns of `table` under the names with `r` before them.
fn df_renamed(table: &DataFrame) -> DataFrame {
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

/// The case of a cell: the expression of the receiver, the method with its body and what
/// follows, in its context. In a pivot's aggregate the receiver is `element()`, the values of `l`.
fn case_of(point: &Point) -> Result<Case, String> {
    let inner = point.inner.as_ref().ok_or("no inner dtype")?;
    let table = table_of(inner, point.lists);
    let expression_context = point
        .expression_context
        .unwrap_or_else(super::rolling::select);
    let held = point.body.clone().ok_or("no body")?;
    let pivoted = expression_context == ExpressionContext::PivotAggregate;
    let (root, mut methods) = match point.receiver {
        Receiver::ConnectedList => (json!({ "input": "series" }), Vec::new()),
        receiver => receiver.written(),
    };
    // The aggregate of a `pivot` reads the values of its groups as `element()`.
    let root = if pivoted && root == col_root("l") {
        element()
    } else {
        root
    };
    // A constant body of `list.agg` is asked in a `select` alone: elsewhere Polars can read
    // memory that nothing wrote, which the guard of the harness holds back in a group and a
    // window, and this holds back in every other context too.
    if point.holder == Holder::Agg
        && expression_context != super::rolling::select()
        && is_a_constant_body(&held)
    {
        return Err(doc::CONSTANT_BODY_NOT_ASKED.to_owned());
    }
    methods.push(point.holder.call(held));
    methods.extend(point.after.methods());
    if pivoted {
        methods.push(call("Expr.first", json!({})));
    }
    let list = (point.receiver == Receiver::ConnectedList).then(|| connected(&table));
    in_a_context(
        expression_context,
        expression_from(root, methods),
        table,
        list,
    )
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// Judges the cell, and holds the dtype that the walk gives in full at the end of the expression
/// to what Polars resolves where both allow the step in a `select`.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let judged = question.judge(case_of(point));
    let held = point
        .expression_context
        .is_none_or(|context| context == super::rolling::select());
    if held
        && *judged.outcome() == Outcome::BothAllow
        && let Ok(case) = case_of(point)
        && let Some(difference) = exact_end_dtype_difference(&case)
    {
        return Judged::new(Outcome::DtypeDiffers(difference));
    }
    judged
}

/// Every method of an expression that the catalogue holds, as an axis, a quick run keeping one of
/// each family and behaviour that the tables measure.
fn methods() -> Choices<&'static Entry> {
    let entries = axes::entries("method", Applies::Expression)
        .keep_unless(|_, entry| axes::call_of(entry, None).err());
    axes::calls_of_run(entries, |entry| Some(((), *entry)))
}

/// The call of `entry` after `element()` of `inner`, each needed parameter given what the grids
/// give it beside a column of that dtype.
fn method_body(entry: &'static Entry, inner: &Column) -> Result<Value, String> {
    let mut made = axes::call_of(entry, Some(inner))?;
    // `over` needs a key or an order, which the catalogue holds as optional parameters.
    if entry.id().as_str() == "Expr.over" {
        made["arguments"]["partition_by"] = many(vec![elements(Vec::new())]);
    }
    Ok(elements(vec![made]))
}

/// The grid of every method after `element()` of every inner dtype, in a `select`.
fn methods_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-body-methods")
        .axis(inners(), |point, inner| point.inner = Some(inner.clone()))
        .axis(methods(), |point, entry| point.method = Some(entry))
        .axis(
            Choices::of(
                "lists",
                [("mixed", Lists::Mixed), ("elements", Lists::Elements)],
            )
            .leave_out(
                "null lists and empty sub-lists alone",
                "the grid of the bodies crosses them",
            ),
            |point, lists| point.lists = *lists,
        )
        .axis(holders_of_each_body(false), |point, holder| {
            point.holder = *holder
        })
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

/// Every function that takes an expression, given `element()` for the first one.
fn functions() -> Choices<&'static Entry> {
    axes::entries("function", Applies::Function)
        .keep_unless(|_, entry| {
            entry
                .parameters()
                .iter()
                .all(|parameter| !matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
                .then(|| "it takes no expression to give the element to".to_owned())
        })
        .keep_unless(|_, entry| axes::call_of(entry, None).err())
}

/// The call of the function `entry` with `element()` as its first expression.
fn function_body(entry: &'static Entry, inner: &Column) -> Result<Value, String> {
    let mut made = axes::call_of(entry, Some(inner))?;
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
        .ok_or("no expression")?;
    let held = elements(Vec::new());
    made["arguments"][parameter.name()] = match parameter.shape() {
        dageist_catalog::Shape::Many => doc::many(vec![held]),
        dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => held,
    };
    Ok(body(made, Vec::new()))
}

/// The words of a cell that is not asked of Polars: `arctan2` of a `Struct` overflows its stack.
const ARCTAN2_OF_A_STRUCT: &str = "arctan2 of a struct ends the process Polars is asked in";

/// The grid of every function given `element()`, of the inner dtypes of the forms, in a `select`.
fn functions_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-body-functions")
        .axis(own_inners(), |point, inner| {
            point.inner = Some(inner.clone())
        })
        .axis(functions(), |point, entry| point.method = Some(entry))
        .axis(
            Choices::of(
                "lists",
                [("mixed", Lists::Mixed), ("elements", Lists::Elements)],
            )
            .leave_out(
                "null lists and empty sub-lists alone",
                "the grid of the bodies crosses them",
            ),
            |point, lists| point.lists = *lists,
        )
        .axis(holders_of_each_body(false), |point, holder| {
            point.holder = *holder
        })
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

/// The grid of every form of a body, over the lists of each form of the table.
fn bodies_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-body-bodies")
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
        .axis(shapes(), |point, lists| point.lists = *lists)
        .axis(holders_of_each_body(true), |point, holder| {
            point.holder = *holder
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The bodies that the grid of the contexts crosses.
fn context_bodies() -> Vec<(&'static str, Value)> {
    let held = [
        "element()",
        "an integer literal",
        "a sum",
        "a column",
        "the element and a column",
        "a body in the body",
        "a column in a body in the body",
        "a constraint",
        "an alias",
        "first()",
        "the sum of a column",
        "a sum taken every first",
    ];
    bodies()
        .into_iter()
        .filter(|(label, _)| held.contains(label))
        .collect()
}

/// The grid of every context, with a body that reads a column and with one that does not.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-body-contexts")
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
        .axis(
            Choices::of(
                "after",
                [
                    ("nothing", After::Nothing),
                    ("whether it holds", After::Held),
                ],
            ),
            |point, after| point.after = *after,
        )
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
    Grid::<Point>::new("list-body-columns")
        .axis(contexts, |point, expression_context| {
            point.expression_context = Some(*expression_context)
        })
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(body_axis("body", column_bodies()), |point, held| {
            point.body = Some(held.clone())
        })
        .axis(receivers("receiver"), |point, receiver| {
            point.receiver = *receiver
        })
        .axis(
            Choices::of(
                "lists",
                [("mixed", Lists::Mixed), ("elements", Lists::Elements)],
            ),
            |point, lists| point.lists = *lists,
        )
        .axis(
            Choices::of(
                "after",
                [
                    ("nothing", After::Nothing),
                    ("whether it holds", After::Held),
                ],
            ),
            |point, after| point.after = *after,
        )
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The list literal `[1, 2]`, the root of a literal receiver.
fn list_literal_root() -> Value {
    call(
        "polars.lit",
        json!({ "value": { "list": [{ "integer": 1 }, { "integer": 2 }] } }),
    )
}

fn literal_list() -> Value {
    body(list_literal_root(), Vec::new())
}

/// The calls of `entry` that a literal receiver is given: the call with each needed parameter
/// given what the grids give it, and one more for each word of each choice and each value of each
/// Boolean parameter and option, which may change what Polars takes.
fn variants(entry: &'static Entry) -> Vec<(String, Result<Value, String>)> {
    let base = axes::call_of(entry, None).map(|mut made| {
        // `over` needs a key or an order, which the catalogue holds as optional parameters.
        if entry.id().as_str() == "Expr.over" {
            made["arguments"]["partition_by"] = many(vec![column("k")]);
        }
        made
    });
    let mut found = vec![(entry.id().as_str().to_owned(), base.clone())];
    let Ok(base) = base else {
        return found;
    };
    // A week mask is seven Booleans, of which one alone is no mask.
    for parameter in entry
        .parameters()
        .iter()
        .filter(|held| !held.is_needed() && held.name() != "week_mask")
    {
        let values: Vec<(String, Value)> = match parameter.kind() {
            dageist_catalog::Kind::Choice(words) => words
                .iter()
                .map(|word| ((*word).to_owned(), doc::choice(word)))
                .collect(),
            dageist_catalog::Kind::Boolean => vec![
                ("true".to_owned(), doc::boolean(true)),
                ("false".to_owned(), doc::boolean(false)),
            ],
            dageist_catalog::Kind::Value(dageist_catalog::ValueType::Integer) => {
                vec![("1".to_owned(), doc::integer(1))]
            }
            dageist_catalog::Kind::Expression(_) => vec![("a literal".to_owned(), integer(1))],
            _ => Vec::new(),
        };
        for (word, value) in values {
            let mut made = base.clone();
            made["arguments"][parameter.name()] = match parameter.shape() {
                dageist_catalog::Shape::Many => many(vec![value]),
                dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => value,
            };
            found.push((
                format!("{} {}={word}", entry.id().as_str(), parameter.name()),
                Ok(made),
            ));
        }
    }
    // `fill_null` takes its value or its strategy, and neither alone is a call.
    if entry.id().as_str() == "Expr.fill_null" {
        found.retain(|(label, _)| label != entry.id().as_str());
    }
    found
}

/// A receiver of no column: the root and the methods of an expression.
type Literal = (Value, Vec<Value>);

/// Every catalogued method after a list literal, with its variants, every function given
/// literals, and conditions of literals, each as a receiver.
fn literal_receivers() -> Choices<Result<Literal, String>> {
    let mut receivers: Vec<(String, Result<Literal, String>)> = vec![(
        "a list literal".to_owned(),
        Ok((list_literal_root(), Vec::new())),
    )];
    let of = |applies| {
        dageist_catalog::entries()
            .iter()
            .filter(move |entry| entry.applies() == applies)
    };
    for entry in of(Applies::Expression) {
        for (label, made) in variants(entry) {
            receivers.push((label, made.map(|made| (list_literal_root(), vec![made]))));
        }
    }
    for entry in of(Applies::Function) {
        let takes_expressions = entry
            .parameters()
            .iter()
            .any(|held| matches!(held.kind(), dageist_catalog::Kind::Expression(_)));
        if takes_expressions {
            receivers.push((
                entry.id().as_str().to_owned(),
                axes::call_of(entry, None).map(|made| (made, Vec::new())),
            ));
        }
    }
    let when =
        |predicates: Vec<Value>| call("polars.when", json!({ "predicates": many(predicates) }));
    let held = || literal(json!({ "boolean": true }));
    let then = |statement: Value| call("When.then", json!({ "statement": statement }));
    let otherwise = |statement: Value| call("Then.otherwise", json!({ "statement": statement }));
    let conditions = [
        (
            "a condition of literals",
            (
                when(vec![held()]),
                vec![then(literal_list()), otherwise(literal_list())],
            ),
        ),
        (
            "a condition of two predicates",
            (
                when(vec![held(), held()]),
                vec![then(literal_list()), otherwise(literal_list())],
            ),
        ),
        (
            "a chained condition of literals",
            (
                when(vec![held()]),
                vec![
                    then(literal_list()),
                    call("Then.when", json!({ "predicates": many(vec![held()]) })),
                    call("ChainedWhen.then", json!({ "statement": literal_list() })),
                    call(
                        "ChainedThen.otherwise",
                        json!({ "statement": literal_list() }),
                    ),
                ],
            ),
        ),
        (
            "a condition of a column",
            (
                when(vec![body(col_root("f"), Vec::new())]),
                vec![then(literal_list()), otherwise(literal_list())],
            ),
        ),
        (
            "a condition whose value is a method of a literal",
            (
                when(vec![held()]),
                vec![
                    then(body(
                        list_literal_root(),
                        vec![call("Expr.reverse", json!({}))],
                    )),
                    otherwise(literal_list()),
                ],
            ),
        ),
    ];
    receivers.extend(
        conditions
            .into_iter()
            .map(|(label, held)| (label.to_owned(), Ok(held))),
    );
    receivers.extend(
        functions_of_list_literals()
            .into_iter()
            .chain(literals_made_lists())
            .chain(literals_beside_columns())
            .map(|(label, held)| (label, Ok(held))),
    );
    // Each receiver again, gathered into one list, which Polars keeps as a literal only after
    // some of them.
    let gathered: Vec<(String, Result<Literal, String>)> = receivers
        .iter()
        .map(|(label, held)| {
            let held = held.clone().map(|(root, mut methods)| {
                methods.push(call("Expr.implode", json!({})));
                (root, methods)
            });
            (format!("{label}, then implode"), held)
        })
        .collect();
    receivers.extend(gathered);
    Choices::of("receiver", receivers).leave_out(
        "a connected list value",
        "the harness connects an integer value alone, which no cast makes a list; a test of \
         `tests/document` runs a connected list value in a group and a window",
    )
}

/// Every function that takes expressions, given a list literal for the first one.
fn functions_of_list_literals() -> Vec<(String, Literal)> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Function)
        .filter_map(|entry| {
            let parameter = entry
                .parameters()
                .iter()
                .find(|held| matches!(held.kind(), dageist_catalog::Kind::Expression(_)))?;
            let mut made = axes::call_of(entry, None).ok()?;
            made["arguments"][parameter.name()] = match parameter.shape() {
                dageist_catalog::Shape::Many => doc::many(vec![literal_list()]),
                dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => literal_list(),
            };
            Some((
                format!("{} of a list literal", entry.id().as_str()),
                (made, Vec::new()),
            ))
        })
        .collect()
}

/// Typed literals, casts and names of a literal, scalar literals that a call makes a list and a
/// condition of a comparison.
fn literals_made_lists() -> Vec<(String, Literal)> {
    let lit = |value: Value, dtype: Option<&str>| {
        let mut arguments = json!({ "value": value });
        if let Some(dtype) = dtype {
            arguments["dtype"] = json!({ "dtype": dtype });
        }
        call("polars.lit", arguments)
    };
    let one = || lit(json!({ "integer": 1 }), Some("Int64"));
    let text = || lit(json!({ "string": "a,b" }), None);
    let typed = || {
        lit(
            json!({ "list": [{ "integer": 1 }, { "integer": 2 }] }),
            Some("List(Int64)"),
        )
    };
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let alias = || call("Expr.alias", json!({ "name": { "string": "x" } }));
    let renamed =
        |method: &str, parameter: &str| call(method, json!({ parameter: { "string": "x" } }));
    let split = || call("Expr.str.split", json!({ "by": integer_or_string(",") }));
    let repeated = || call("Expr.repeat_by", json!({ "by": integer(2) }));
    let twice = |method: Value| vec![method, repeated()];
    let when = |values: Value| {
        (
            call(
                "polars.when",
                json!({ "predicates": many(vec![expression_from(
                    one(),
                    vec![call("Expr.gt", json!({ "other": integer(0) }))],
                )]) }),
            ),
            vec![
                call("When.then", json!({ "statement": values.clone() })),
                call("Then.otherwise", json!({ "statement": values })),
            ],
        )
    };
    let held: Vec<(&str, Literal)> = vec![
        ("a typed list literal", (typed(), Vec::new())),
        (
            "a null literal cast to a list",
            (
                lit(json!({ "boolean": null }), None),
                vec![cast("List(Int64)")],
            ),
        ),
        (
            "a list literal cast",
            (typed(), vec![cast("List(Float64)")]),
        ),
        (
            "a list literal named twice",
            (
                typed(),
                vec![alias(), renamed("Expr.name.suffix", "suffix")],
            ),
        ),
        (
            "a list literal cast and named",
            (
                typed(),
                vec![
                    cast("List(Float64)"),
                    renamed("Expr.name.prefix", "prefix"),
                    call("Expr.name.to_uppercase", json!({})),
                    call("Expr.name.to_lowercase", json!({})),
                ],
            ),
        ),
        ("a text literal split", (text(), vec![split()])),
        (
            "a text literal in capitals, split",
            (
                text(),
                vec![call("Expr.str.to_uppercase", json!({})), split()],
            ),
        ),
        (
            "a text literal split and sorted",
            (text(), vec![split(), call("Expr.list.sort", json!({}))]),
        ),
        ("a literal repeated", (one(), vec![repeated()])),
        (
            "the magnitude of a literal, repeated",
            (one(), twice(call("Expr.abs", json!({})))),
        ),
        (
            "a literal negated, repeated",
            (one(), twice(call("Expr.neg", json!({})))),
        ),
        (
            "a literal compared, repeated",
            (
                one(),
                twice(call("Expr.eq", json!({ "other": integer(1) }))),
            ),
        ),
        (
            "a field of a struct of a list literal",
            (
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![expression_from(typed(), vec![alias()])]) }),
                ),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "x" } }),
                )],
            ),
        ),
        (
            "a condition of a comparison",
            when(expression_from(typed(), Vec::new())),
        ),
    ];
    held.into_iter()
        .map(|(label, held)| (label.to_owned(), held))
        .collect()
}

/// A literal of text written alone, as an argument.
fn integer_or_string(text: &str) -> Value {
    Written::String(text.to_owned()).expression(None)
}

/// List literals that a call is given a column beside.
fn literals_beside_columns() -> Vec<(String, Literal)> {
    let column = |name: &str| body(col_root(name), Vec::new());
    let held: Vec<(&str, Literal)> = vec![
        (
            "a list literal plus a column",
            (list_literal_root(), vec![added(column("n"))]),
        ),
        (
            "a list literal sorted by a column",
            (
                list_literal_root(),
                vec![call(
                    "Expr.sort_by",
                    json!({ "by": many(vec![column("n")]) }),
                )],
            ),
        ),
    ];
    held.into_iter()
        .map(|(label, held)| (label.to_owned(), held))
        .collect()
}

/// The cell of a literal receiver.
#[derive(Default, Clone)]
struct LiteralPoint {
    receiver: Option<Result<Literal, String>>,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
    holder: Holder,
}

/// The grid of a body that reads a column after every literal receiver, in the contexts that
/// evaluate the receiver for each group.
fn literal_receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(label, "aggregate" | "having" | "window"))
            .then(|| "a literal is broadcast to the rows outside a group and a window".to_owned())
    });
    Grid::<LiteralPoint>::new("list-body-literal-receivers")
        .axis(contexts, |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(literal_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let asked = point.engine.map_or(question, |engine| question.on(engine));
            let case = point
                .receiver
                .clone()
                .ok_or_else(|| "no receiver".to_owned())
                .and_then(|held| held)
                .and_then(|(root, mut methods)| {
                    let context = point.expression_context.ok_or("no context")?;
                    methods.push(point.holder.call(body(col_root("n"), Vec::new())));
                    if context == ExpressionContext::Context(Context::step(Outer::Having)) {
                        methods.extend(After::Held.methods());
                    }
                    let table = World::get().of(&[]);
                    in_a_context(context, expression_from(root, methods), table, None)
                });
            asked.judge(case)
        })
}

/// Receivers made of several parts, each a literal, a column or an aggregated column: a condition
/// of each predicate with each value in each branch, chains of conditions and functions of two
/// expressions. After them, the receivers of [`receivers_of_counted_parts`].
fn receivers_of_parts() -> Vec<(String, Literal)> {
    let truth = |value: bool| literal(json!({ "boolean": value }));
    let listed = || literal(json!({ "list": [{ "integer": 7 }, { "integer": 8 }] }));
    let predicates = [
        (
            "a literal",
            json!({ "predicates": many(vec![truth(true)]) }),
        ),
        (
            "a comparison of literals",
            json!({ "predicates": many(vec![body(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.gt", json!({ "other": integer(0) }))],
            )]) }),
        ),
        ("a column", json!({ "predicates": many(vec![column("f")]) })),
        ("a constraint", constraint()),
        (
            "a count",
            json!({ "predicates": many(vec![body(
                call("polars.len", json!({})),
                vec![call("Expr.gt", json!({ "other": integer(0) }))],
            )]) }),
        ),
        (
            "an aggregated column",
            json!({ "predicates": many(vec![body(
                col_root("f"),
                vec![call("Expr.any", json!({}))],
            )]) }),
        ),
    ];
    let values: [(&str, Value); 3] = [
        ("a literal", listed()),
        ("a column", column("l")),
        (
            "an aggregated column",
            body(col_root("l"), vec![call("Expr.first", json!({}))]),
        ),
    ];
    let when = |predicate: &Value| call("polars.when", predicate.clone());
    let then = |statement: &Value| call("When.then", json!({ "statement": statement }));
    let otherwise = |statement: &Value| call("Then.otherwise", json!({ "statement": statement }));
    let mut found = Vec::new();
    for (predicate, held) in &predicates {
        for (one, taken) in &values {
            for (other, left) in &values {
                found.push((
                    format!("when {predicate}, then {one}, otherwise {other}"),
                    (when(held), vec![then(taken), otherwise(left)]),
                ));
            }
        }
    }
    let [(_, fixed), _, (_, read), (_, constrained), _, _] = &predicates;
    let (_, column_value) = &values[1];
    let unread = json!({ "predicates": many(vec![truth(false)]) });
    let chain = |first: &Value, second: &Value, taken: Value, left: Value| {
        (
            when(first),
            vec![
                then(&listed()),
                call("Then.when", second.clone()),
                call("ChainedWhen.then", json!({ "statement": taken })),
                call("ChainedThen.otherwise", json!({ "statement": left })),
            ],
        )
    };
    let chains = [
        ("literals alone", chain(fixed, fixed, listed(), listed())),
        (
            "a later column predicate",
            chain(&unread, read, listed(), listed()),
        ),
        (
            "a later constraint",
            chain(&unread, constrained, listed(), listed()),
        ),
        (
            "a later column value",
            chain(&unread, &unread, column_value.clone(), listed()),
        ),
        (
            "a last column value",
            chain(&unread, &unread, listed(), column_value.clone()),
        ),
    ];
    found.extend(
        chains
            .into_iter()
            .map(|(label, held)| (format!("a chain with {label}"), held)),
    );
    for function in ["polars.coalesce", "polars.concat_list"] {
        for (one, first) in &values {
            for (other, second) in &values {
                let made = call(
                    function,
                    json!({ "exprs": first, "more_exprs": many(vec![second.clone()]) }),
                );
                found.push((
                    format!("{function} of {one} and {other}"),
                    (made, Vec::new()),
                ));
            }
        }
    }
    found.extend(receivers_of_counted_parts());
    found
}

/// Receivers with a part of a counted number of values, `head` of one and of two of a column and
/// `head` of one of a literal: the part alone, a function or a condition of it, and it beside a
/// literal, a column or an aggregated column.
fn receivers_of_counted_parts() -> Vec<(String, Literal)> {
    let head = |n: i64| call("Expr.head", json!({ "n": integer(n) }));
    let listed = || literal(json!({ "list": [{ "integer": 7 }, { "integer": 8 }] }));
    let parts = [
        ("head(1) of a column", col_root("l"), head(1)),
        ("head(2) of a column", col_root("l"), head(2)),
        (
            "head(1) of a literal",
            call(
                "polars.lit",
                json!({ "value": { "list": [{ "integer": 7 }, { "integer": 8 }] } }),
            ),
            head(1),
        ),
    ];
    let beside = [
        ("a literal", listed()),
        ("a column", column("l")),
        (
            "an aggregated column",
            body(col_root("l"), vec![call("Expr.first", json!({}))]),
        ),
    ];
    let mut found = Vec::new();
    for (label, root, counting) in parts {
        let part = body(root.clone(), vec![counting.clone()]);
        let of_it = |function: &str| {
            (
                call(function, json!({ "exprs": many(vec![part.clone()]) })),
                Vec::new(),
            )
        };
        let coalesce = |other: Option<&Value>| {
            let mut arguments = json!({ "exprs": part });
            if let Some(other) = other {
                arguments["more_exprs"] = many(vec![other.clone()]);
            }
            (call("polars.coalesce", arguments), Vec::new())
        };
        found.push((label.to_owned(), (root.clone(), vec![counting.clone()])));
        found.push((format!("polars.coalesce of {label}"), coalesce(None)));
        for (other, value) in &beside {
            found.push((
                format!("polars.coalesce of {label} and {other}"),
                coalesce(Some(value)),
            ));
        }
        found.push((
            format!("polars.max_horizontal of {label}"),
            of_it("polars.max_horizontal"),
        ));
        found.push((
            format!("polars.concat_list of {label}"),
            (
                call("polars.concat_list", json!({ "exprs": part })),
                Vec::new(),
            ),
        ));
        let named = body(
            root,
            vec![
                counting,
                call("Expr.alias", json!({ "name": { "string": "x" } })),
            ],
        );
        found.push((
            format!("a field of a struct of {label}"),
            (
                call("polars.struct", json!({ "exprs": many(vec![named]) })),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "x" } }),
                )],
            ),
        ));
        found.push((
            format!("when a column, then {label}, otherwise {label}"),
            (
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": part })),
                    call("Then.otherwise", json!({ "statement": part })),
                ],
            ),
        ));
    }
    found
}

/// The receivers of a counted column that are a function or a struct whose values the walk does not
/// count. Those of a counted literal are left out: the walk takes that part for one value, and
/// refuses the body after a function of it in a group.
fn receivers_the_walk_does_not_count() -> Vec<String> {
    receivers_of_counted_parts()
        .into_iter()
        .map(|(label, _)| label)
        .filter(|label| {
            [
                "polars.coalesce of ",
                "polars.max_horizontal of ",
                "a field of a struct of ",
            ]
            .iter()
            .any(|form| label.starts_with(form))
                && !label.contains("head(1) of a literal")
        })
        .collect()
}

/// The grid of a body that reads a column after every receiver of several parts,
/// in a `select` and in the contexts that evaluate the receiver for each group.
fn parts_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(label, "select" | "aggregate" | "having" | "window")).then(|| {
            "it counts the values of a receiver for the rows, as `select` does, or for each \
             group, as `aggregate` does; the grid of the contexts crosses it with its own \
             receivers"
                .to_owned()
        })
    });
    Grid::<LiteralPoint>::new("list-body-parts")
        .axis(contexts, |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(
            Choices::of(
                "receiver",
                receivers_of_parts()
                    .into_iter()
                    .map(|(label, held)| (label, Ok(held))),
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let asked = point.engine.map_or(question, |engine| question.on(engine));
            let case = point
                .receiver
                .clone()
                .ok_or_else(|| "no receiver".to_owned())
                .and_then(|held| held)
                .and_then(|(root, mut methods)| {
                    let context = point.expression_context.ok_or("no context")?;
                    methods.push(point.holder.call(elements(vec![added(column("n"))])));
                    if context == ExpressionContext::Context(Context::step(Outer::Having)) {
                        methods.extend(After::Held.methods());
                    }
                    let inner = integers()
                        .iter()
                        .next()
                        .map(|(_, inner)| inner.clone())
                        .ok_or("no inner dtype")?;
                    // Groups of three rows and of two, so that no `head` of one or of two
                    // gives a value for each row of every group.
                    let rows = IdxCa::new("".into(), [0, 1, 2, 0, 1]);
                    let table = table_of(&inner, Lists::Mixed)
                        .take(&rows)
                        .map_err(|error| error.to_string())?;
                    in_a_context(context, expression_from(root, methods), table, None)
                });
            asked.judge(case)
        })
}

/// The receivers whose count of values a method gives or the rows decide, each by its label: the
/// methods of the column after which there are none, one or two values, and a filter before the
/// first one.
fn counted_receivers() -> Vec<(&'static str, Vec<Value>)> {
    let of = |name: &str, arguments: Value| call(name, arguments);
    let head = |n: i64| of("Expr.head", json!({ "n": integer(n) }));
    let kept = |name: &str| {
        of(
            "Expr.filter",
            json!({ "predicates": many(vec![body(col_root(name), Vec::new())]) }),
        )
    };
    vec![
        ("head(0)", vec![head(0)]),
        ("head(1)", vec![head(1)]),
        ("head(2)", vec![head(2)]),
        ("tail(0)", vec![of("Expr.tail", json!({ "n": integer(0) }))]),
        (
            "limit(0)",
            vec![of("Expr.limit", json!({ "n": integer(0) }))],
        ),
        (
            "slice(0, 0)",
            vec![of(
                "Expr.slice",
                json!({ "offset": integer(0), "length": integer(0) }),
            )],
        ),
        (
            "head(1), then slice(1, 1)",
            vec![
                head(1),
                of(
                    "Expr.slice",
                    json!({ "offset": integer(1), "length": integer(1) }),
                ),
            ],
        ),
        (
            "a filter that keeps a row, head(1)",
            vec![kept("f"), head(1)],
        ),
        (
            "a filter that keeps no row, head(1)",
            vec![
                of(
                    "Expr.filter",
                    json!({ "predicates": many(vec![body(
                        col_root("f"),
                        vec![of("Expr.and_", json!({ "others": many(vec![body(
                            col_root("f"),
                            vec![of("Expr.not_", json!({}))],
                        )]) }))],
                    )]) }),
                ),
                head(1),
            ],
        ),
    ]
}

/// The cell of a counted receiver.
#[derive(Default, Clone)]
struct CountPoint {
    calls: Vec<Value>,
    expression_context: Option<ExpressionContext>,
    rows: bool,
    engine: Option<Engine>,
    holder: Holder,
}

/// The grid of a body that reads a column after a receiver of a given count, on a table with rows
/// and on a table with none.
fn counts_grid() -> Verdicts<Outcome> {
    let question = question();
    let contexts = ExpressionContext::axis("context").keep_unless(|label, _| {
        (!matches!(
            label,
            "select" | "filter" | "sort" | "group_key" | "select > over.partition_by"
        ))
        .then(|| "a group and a window count the values of each group".to_owned())
    });
    let receivers = Choices::of("receiver", counted_receivers());
    Grid::<CountPoint>::new("list-body-counts")
        .axis(contexts, |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(receivers, |point, calls| point.calls.clone_from(calls))
        .axis(
            Choices::of("table", [("with rows", true), ("with no rows", false)]),
            |point, rows| point.rows = *rows,
        )
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let asked = point.engine.map_or(question, |engine| question.on(engine));
            let case = point
                .expression_context
                .ok_or_else(|| "no context".to_owned())
                .and_then(|context| {
                    let mut methods = point.calls.clone();
                    methods.push(point.holder.call(body(col_root("n"), Vec::new())));
                    if context == ExpressionContext::Context(Context::step(Outer::Filter)) {
                        methods.extend(After::Held.methods());
                    }
                    let inner = World::get().column("Int64");
                    let mut table = table_of(inner, Lists::Mixed);
                    if !point.rows {
                        table = table.clear();
                    }
                    in_a_context(
                        context,
                        expression_from(col_root("l"), methods),
                        table,
                        None,
                    )
                });
            asked.judge(case)
        })
}

/// The first keys of an `arg_sort_by` in a body, each by its label: every form of a root and of a
/// name method that Polars may take a name from, or none.
fn sort_keys() -> Vec<(&'static str, Value)> {
    let root = |entry: &str, arguments: Value| body(call(entry, arguments), Vec::new());
    let col = |names: &[&str]| {
        let mut arguments = json!({ "name": { "columns": [names[0]] } });
        if names.len() > 1 {
            arguments["more_names"] = many(
                names[1..]
                    .iter()
                    .map(|name| json!({ "columns": [name] }))
                    .collect(),
            );
        }
        root("polars.col", arguments)
    };
    let first_of = |names: &[&str]| {
        root(
            "polars.first",
            json!({ "columns": many(names.iter().map(|name| json!({ "columns": [name] })).collect()) }),
        )
    };
    let n = || col(&["n"]);
    let element_and = |method: &str, arguments: Value| elements(vec![call(method, arguments)]);
    let added_call = added;
    let added = |other: Value| elements(vec![added_call(other)]);
    let suffix = || call("Expr.name.suffix", json!({ "suffix": { "string": "x" } }));
    let last = || root("polars.last", json!({}));
    let above = || element_and("Expr.gt", json!({ "other": integer(1) }));
    let when = |predicate: Value, then: Value, otherwise: Option<Value>| {
        let mut calls = vec![call("When.then", json!({ "statement": then }))];
        calls.extend(otherwise.map(|held| call("Then.otherwise", json!({ "statement": held }))));
        body(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            calls,
        )
    };
    let of_many = |entry: &str, held: Vec<Value>| root(entry, json!({ "exprs": many(held) }));
    vec![
        ("element()", elements(Vec::new())),
        ("first()", root("polars.first", json!({}))),
        ("last()", last()),
        (
            "nth(0)",
            root(
                "polars.nth",
                json!({ "indices": { "list": [{ "integer": 0 }] } }),
            ),
        ),
        (
            "nth(1)",
            root(
                "polars.nth",
                json!({ "indices": { "list": [{ "integer": 1 }] } }),
            ),
        ),
        ("col of two names", col(&["n", "m"])),
        ("col of every column", col(&["*"])),
        ("col of a pattern", col(&["^n$"])),
        ("col of a name", n()),
        ("col of the empty name", col(&[""])),
        ("all()", root("polars.all", json!({}))),
        (
            "exclude",
            root("polars.exclude", json!({ "columns": { "columns": ["l"] } })),
        ),
        ("first of a name", first_of(&["n"])),
        ("first of two names", first_of(&["n", "m"])),
        ("len()", root("polars.len", json!({}))),
        ("a literal", integer(1)),
        (
            "a condition with no otherwise",
            when(above(), elements(Vec::new()), None),
        ),
        (
            "a condition of the element",
            when(above(), elements(Vec::new()), Some(elements(Vec::new()))),
        ),
        (
            "a condition of the element and a literal",
            when(above(), elements(Vec::new()), Some(integer(0))),
        ),
        ("a condition of a column", when(above(), n(), Some(last()))),
        (
            "coalesce of the element and a column",
            root(
                "polars.coalesce",
                json!({ "exprs": elements(Vec::new()), "more_exprs": many(vec![n()]) }),
            ),
        ),
        (
            "sum_horizontal of the element",
            of_many("polars.sum_horizontal", vec![elements(Vec::new())]),
        ),
        (
            "sum_horizontal of a column and last()",
            of_many("polars.sum_horizontal", vec![n(), last()]),
        ),
        (
            "sum_horizontal of the element and last()",
            of_many("polars.sum_horizontal", vec![elements(Vec::new()), last()]),
        ),
        (
            "struct of the element",
            of_many("polars.struct", vec![elements(Vec::new())]),
        ),
        ("struct of a column", of_many("polars.struct", vec![n()])),
        (
            "concat_list of the element",
            root(
                "polars.concat_list",
                json!({ "exprs": elements(Vec::new()) }),
            ),
        ),
        ("the element plus a literal", added(integer(1))),
        ("the element plus a column", added(n())),
        (
            "the element plus last()",
            added(root(
                "polars.nth",
                json!({ "indices": { "list": [{ "integer": 1 }] } }),
            )),
        ),
        (
            "name.keep of the element",
            element_and("Expr.name.keep", json!({})),
        ),
        (
            "name.keep of a column",
            body(col_root("n"), vec![call("Expr.name.keep", json!({}))]),
        ),
        ("name.suffix of the element", elements(vec![suffix()])),
        (
            "name.suffix of a column",
            body(col_root("n"), vec![suffix()]),
        ),
        (
            "name.suffix of the element plus a literal",
            elements(vec![added_call(integer(1)), suffix()]),
        ),
        (
            "name.to_uppercase of the element",
            element_and("Expr.name.to_uppercase", json!({})),
        ),
        (
            "an alias",
            element_and("Expr.alias", json!({ "name": { "string": "x" } })),
        ),
        (
            "a window of the element",
            element_and("Expr.over", json!({ "partition_by": many(vec![n()]) })),
        ),
        (
            "a sum of last()",
            body(
                call("polars.last", json!({})),
                vec![call("Expr.sum", json!({}))],
            ),
        ),
        (
            "the element cast",
            element_and("Expr.cast", json!({ "dtype": { "dtype": "Int64" } })),
        ),
        (
            "the element sorted by last()",
            element_and("Expr.sort_by", json!({ "by": many(vec![last()]) })),
        ),
        (
            "the element filtered by a column",
            element_and(
                "Expr.filter",
                json!({ "predicates": many(vec![col(&["f"])]) }),
            ),
        ),
        (
            "the element compared with a column",
            element_and("Expr.eq", json!({ "other": n() })),
        ),
        (
            "the elements imploded",
            element_and("Expr.implode", json!({})),
        ),
        (
            "a list.eval of a column after the element",
            elements(vec![call("Expr.implode", json!({})), eval(n())]),
        ),
        ("row_index", root("polars.row_index", json!({}))),
        (
            "arg_where of the element",
            root("polars.arg_where", json!({ "condition": above() })),
        ),
    ]
    .into_iter()
    .chain(sort_keys_of_inputs())
    .collect()
}

/// The first keys whose name Polars takes from a part that the document does not write as an
/// expression, or from no part: the fields of a struct, a name method that Polars builds as
/// `name.map`, named expressions beside positional ones, a pattern, a default and a value.
fn sort_keys_of_inputs() -> Vec<(&'static str, Value)> {
    let root = |entry: &str, arguments: Value| body(call(entry, arguments), Vec::new());
    let column = |name: &str| body(col_root(name), Vec::new());
    let element_and = |method: &str, arguments: Value| elements(vec![call(method, arguments)]);
    let struct_of_n = || {
        call(
            "polars.struct",
            json!({ "exprs": many(vec![body(col_root("n"), Vec::new())]) }),
        )
    };
    let strip = |method: &str, parameter: &str| {
        root(
            "polars.coalesce",
            json!({
                "exprs": elements(vec![call(method, json!({ parameter: { "string": "1" } }))]),
                "more_exprs": many(vec![column("n")]),
            }),
        )
    };
    let named_beside = |held: Value| {
        root(
            "polars.struct",
            json!({
                "exprs": many(vec![held]),
                "named_exprs": doc::named(vec![("b", column("n"))]),
            }),
        )
    };
    let pattern = || json!({ "pattern": "(1)" });
    vec![
        (
            "a field of a struct by index",
            body(
                struct_of_n(),
                vec![call(
                    "Expr.struct.__getitem__",
                    json!({ "item": { "integer": 0 } }),
                )],
            ),
        ),
        (
            "a struct unnested",
            body(struct_of_n(), vec![call("Expr.struct.unnest", json!({}))]),
        ),
        (
            "a field of a struct by name",
            body(
                struct_of_n(),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "n" } }),
                )],
            ),
        ),
        (
            "coalesce of the element with a prefix stripped and a column",
            strip("Expr.name.strip_prefix", "prefix"),
        ),
        (
            "coalesce of the element with a suffix stripped and a column",
            strip("Expr.name.strip_suffix", "suffix"),
        ),
        (
            "struct of last() and a named column",
            named_beside(root("polars.last", json!({}))),
        ),
        (
            "struct of the element with its name kept and a named column",
            named_beside(elements(vec![call("Expr.name.keep", json!({}))])),
        ),
        (
            "whether the element holds a pattern",
            element_and("Expr.str.contains", json!({ "pattern": pattern() })),
        ),
        (
            "the element stripped",
            element_and("Expr.str.strip_chars", json!({})),
        ),
        (
            "a group of a pattern of the element",
            element_and("Expr.str.extract", json!({ "pattern": pattern() })),
        ),
        ("the element shifted", element_and("Expr.shift", json!({}))),
        (
            "the changes of the element",
            element_and("Expr.diff", json!({})),
        ),
        (
            "the element's change as a share",
            element_and("Expr.pct_change", json!({})),
        ),
        (
            "a duration of the element in days",
            root("polars.duration", json!({ "days": elements(Vec::new()) })),
        ),
        (
            "the ranges between the element and itself",
            root(
                "polars.int_ranges",
                json!({ "start": elements(Vec::new()), "end": elements(Vec::new()) }),
            ),
        ),
        (
            "the element with its name kept",
            element_and("Expr.name.keep", json!({})),
        ),
    ]
}

/// The grid of the first key of an `arg_sort_by` in the body of a `select`.
fn sort_keys_grid() -> Verdicts<Outcome> {
    let question = question();
    let inners = World::get().columns("inner dtype").keep_unless(|label, _| {
        (!matches!(label, "Int64" | "String"))
            .then(|| "a key reads the element as an integer or as a string".to_owned())
    });
    Grid::<Point>::new("list-body-sort-keys")
        .axis(inners, |point, inner| point.inner = Some(inner.clone()))
        .axis(Choices::of("key", sort_keys()), |point, key| {
            point.body = Some(key.clone());
        })
        .axis(
            Choices::of("alias", [("none", false), ("an alias at the end", true)]),
            |point, aliased| {
                let mut key = point.body.take().expect("a key");
                if *aliased {
                    key["expression"]["methods"]
                        .as_array_mut()
                        .expect("the methods")
                        .push(call("Expr.alias", json!({ "name": { "string": "x" } })));
                }
                point.body = Some(body(
                    call("polars.arg_sort_by", json!({ "exprs": key })),
                    Vec::new(),
                ));
            },
        )
        .axis(
            Choices::of(
                "lists",
                [("mixed", Lists::Mixed), ("elements", Lists::Elements)],
            ),
            |point, lists| point.lists = *lists,
        )
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The calls between a connected list and the method, each by its label: none, calls that keep
/// the dtype of what they follow and calls that change it.
fn calls_after_a_connected_list() -> Vec<(&'static str, Vec<Value>)> {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let implode = || call("Expr.implode", json!({}));
    vec![
        ("none", Vec::new()),
        ("head", vec![call("Expr.head", json!({ "n": integer(2) }))]),
        ("sort", vec![call("Expr.sort", json!({}))]),
        ("a cast to strings", vec![cast("List(String)")]),
        ("a cast to floats", vec![cast("List(Float64)")]),
        ("implode", vec![implode()]),
        (
            "implode, then head",
            vec![implode(), call("Expr.head", json!({ "n": integer(1) }))],
        ),
        ("list.reverse", vec![call("Expr.list.reverse", json!({}))]),
    ]
    .into_iter()
    .chain(casts_then_calls())
    .chain(casts_to_the_same_dtype())
    .collect()
}

/// Two casts of the list to one dtype with a call between or after, a cast in an argument of a
/// method and a cast in a body before the body.
fn casts_to_the_same_dtype() -> Vec<(&'static str, Vec<Value>)> {
    let cast = || {
        call(
            "Expr.cast",
            json!({ "dtype": { "dtype": "List(Float64)" } }),
        )
    };
    let reverse = || call("Expr.list.reverse", json!({}));
    let head = || call("Expr.head", json!({ "n": integer(2) }));
    let floats = body(col_root("l"), vec![cast()]);
    vec![
        (
            "two casts to floats, then list.reverse",
            vec![cast(), cast(), reverse()],
        ),
        (
            "a cast to floats, head, a cast to floats, then list.reverse",
            vec![cast(), head(), cast(), reverse()],
        ),
        (
            "fill_null with a cast to floats",
            vec![call("Expr.fill_null", json!({ "value": floats }))],
        ),
        (
            "a body that casts the elements",
            vec![eval(elements(vec![call(
                "Expr.cast",
                json!({ "dtype": { "dtype": "Float64" } }),
            )]))],
        ),
        (
            "a body that casts the sub-lists",
            vec![eval(elements(vec![cast()]))],
        ),
    ]
}

/// What the calls before the body follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum From {
    #[default]
    Connected,
    Column,
    Coalesced,
    ConcatenatedList,
    HorizontalMaximum,
    FieldOfAStruct,
}

impl From {
    const ALL: [(&'static str, Self); 6] = [
        ("a connected list", Self::Connected),
        ("a column", Self::Column),
        ("coalesce of a cast column", Self::Coalesced),
        ("concat_list of a cast column", Self::ConcatenatedList),
        ("max_horizontal of a cast column", Self::HorizontalMaximum),
        ("a field of a struct of a cast column", Self::FieldOfAStruct),
    ];

    /// The root and the first methods of the expression.
    fn written(self) -> (Value, Vec<Value>) {
        let cast = || {
            body(
                col_root("l"),
                vec![call(
                    "Expr.cast",
                    json!({ "dtype": { "dtype": "List(Float64)" } }),
                )],
            )
        };
        match self {
            Self::Connected => (json!({ "input": "series" }), Vec::new()),
            Self::Column => (col_root("l"), Vec::new()),
            Self::Coalesced => (
                call("polars.coalesce", json!({ "exprs": cast() })),
                Vec::new(),
            ),
            Self::ConcatenatedList => (
                call("polars.concat_list", json!({ "exprs": cast() })),
                Vec::new(),
            ),
            Self::HorizontalMaximum => (
                call(
                    "polars.max_horizontal",
                    json!({ "exprs": many(vec![cast()]) }),
                ),
                Vec::new(),
            ),
            Self::FieldOfAStruct => (
                call("polars.struct", json!({ "exprs": many(vec![cast()]) })),
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "l" } }),
                )],
            ),
        }
    }
}

/// A cast of the list to another dtype and then a call that does not keep what the walk follows of
/// the cast.
fn casts_then_calls() -> Vec<(&'static str, Vec<Value>)> {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let calls = [
        ("list.reverse", call("Expr.list.reverse", json!({}))),
        ("sort", call("Expr.sort", json!({}))),
        ("shift", call("Expr.shift", json!({}))),
        (
            "filter",
            call(
                "Expr.filter",
                json!({ "predicates": many(vec![body(col_root("f"), Vec::new())]) }),
            ),
        ),
        (
            "over",
            call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("k")]) }),
            ),
        ),
    ];
    let mut held = Vec::new();
    for (name, after) in calls {
        for (to, dtype) in [("floats", "List(Float64)"), ("strings", "List(String)")] {
            let label: &'static str = Box::leak(format!("a cast to {to}, then {name}").into());
            held.push((label, vec![cast(dtype), after.clone()]));
        }
    }
    held
}

/// The bodies that read what the elements are.
fn bodies_of_an_element_dtype() -> Vec<(&'static str, Value)> {
    let method = |name: &str| elements(vec![call(name, json!({}))]);
    vec![
        ("element()", elements(Vec::new())),
        ("the lengths of the elements", method("Expr.list.len")),
        (
            "the characters of the elements",
            method("Expr.str.len_chars"),
        ),
        (
            "the element plus an integer of Int64",
            elements(vec![added(Written::Integer(1).expression(Some("Int64")))]),
        ),
        (
            "the element cast",
            elements(vec![call(
                "Expr.cast",
                json!({ "dtype": { "dtype": "String" } }),
            )]),
        ),
        (
            "the element plus a float of Float64",
            elements(vec![added(Written::Float(1.5).expression(Some("Float64")))]),
        ),
        (
            "the characters of the elements of the elements",
            elements(vec![eval(method("Expr.str.len_chars"))]),
        ),
    ]
}

/// The cell of a body after a connected list, or a column, and the calls on it.
#[derive(Default, Clone)]
struct ConnectedPoint {
    from: From,
    calls: Vec<Value>,
    point: Point,
}

/// The grid of a body after a connected list, or a column, and the calls on it.
fn connected_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<ConnectedPoint>::new("list-body-connected")
        .axis(own_inners(), |point, inner| {
            point.point.inner = Some(inner.clone());
        })
        .axis(
            Choices::of("calls", calls_after_a_connected_list()),
            |point, calls| point.calls.clone_from(calls),
        )
        .axis(Choices::of("from", From::ALL), |point, from| {
            point.from = *from;
        })
        .axis(
            body_axis("body", bodies_of_an_element_dtype()),
            |point, held| point.point.body = Some(held.clone()),
        )
        .axis(holders(), |point, holder| point.point.holder = *holder)
        .axis(engines(), |point, engine| {
            point.point.engine = Some(*engine)
        })
        .judge(|held| {
            let question = held
                .point
                .engine
                .map_or(question, |engine| question.on(engine));
            let case = || {
                let inner = held.point.inner.as_ref().ok_or("no inner dtype")?;
                let table = table_of(inner, Lists::Mixed);
                let list = (held.from == From::Connected).then(|| connected(&table));
                let (root, mut methods) = held.from.written();
                methods.extend(held.calls.clone());
                let held_body = held.point.body.clone().ok_or("no body")?;
                methods.push(held.point.holder.call(held_body));
                in_a_context(
                    super::rolling::select(),
                    expression_from(root, methods),
                    table,
                    list,
                )
            };
            let judged = question.judge(case());
            if *judged.outcome() == Outcome::BothAllow
                && let Ok(case) = case()
                && let Some(difference) = exact_end_dtype_difference(&case)
            {
                return Judged::new(Outcome::DtypeDiffers(difference));
            }
            judged
        })
}

/// The inner dtypes of [`OWN_INNERS`] whose lists hold values that have no class of their own
/// once they are listed again.
const NESTED_INNERS: [&str; 2] = ["List(Int64)", "Struct(x: Int64, y: String)"];

/// The lines of the cells of a body that the walk cannot tell.
fn known_cannot_tell() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("body", "the element where it is not null"),
            "the walk tells no dtype of a condition of the element and the null of `lit(None)`, \
             as it tells none of such a condition outside a body, so it does not know the dtype \
             of the body, which Polars takes (#686)",
        )
        .saying_one_of(&[
            "the dtype of the body of",
            "the dtype of the expression before",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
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
        .saying("the dtype of the body of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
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
            "`implode` gathers the elements of each sub-list into one list, and the walk follows \
             no time zone through `implode`, so it does not know the dtype in full of the list of \
             lists that `list.eval` gives (#425)",
        )
        .saying("the dtype of the body of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("body", "a comparison").one_of(
                "inner dtype",
                ["Datetime(us, UTC)", "String", "Struct(x: Int64, y: String)"],
            ),
            "the walk tells no dtype of an integer literal without an explicit dtype beside a \
             zoned `Datetime`, a `String` or a struct, as outside a body (#227)",
        )
        .saying("the dtype of an argument of `Expr.gt` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("receiver", ["the first", "a window"])
                .one_of("inner dtype", NESTED_INNERS),
            "a list of lists and a list of structs have no class, and the walk judges no call \
             of the tables that follows one, such as `first` and `over`, so it does not know \
             what the call before the body gives (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("body", "no column"),
            "`nth([])` selects no column, so the walk leaves out the call that holds the body, \
             as Polars does and as it leaves out any call given what selects no column, and it \
             does not tell the columns that such a step is left with",
        )
        .saying("gives no expression"),
    ]
}

/// The lines of the cells that the walk refuses and Polars takes, and of the panics of Polars.
fn known_refusals() -> Vec<Known<Kind>> {
    let null_lists = || Pattern::new().is("lists", "null lists");
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            null_lists().is("body", "rolling"),
            "every list is null, so Polars evaluates no body and takes a `rolling` by a column \
             of the table, which it refuses on rows: stricter by design",
        )
        .saying("rule rolling-stands-in-no-list-body"),
        Known::new(
            Kind::WalkRefusesOnly,
            null_lists()
                .is("body", "a comparison")
                .is("inner dtype", "List(Int64)"),
            "every list is null, so Polars evaluates no body and takes a comparison of a list \
             with an integer, which it refuses on rows: stricter by design",
        )
        .saying("could not evaluate '>' comparison"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("body", "arg_sort_by of the element and one"),
            "Polars takes the name of the result from the literal that is added to the element; \
             the walk takes a first key that ends with an `alias` or is one column: stricter by \
             design",
        )
        .saying("rule arg-sort-by-names-its-first-key"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("body", "the element after a body of strings")
                .is("inner dtype", "List(Int64)")
                .one_of("lists", ["empty sub-lists", "null lists"]),
            "there is no element to run the body on, so Polars casts no list to a string, which \
             it refuses on rows: stricter by design",
        )
        .saying("cannot cast List type"),
        Known::new(
            Kind::WalkRefusesOnly,
            null_lists().one_of("body", ["a rolling sum", "a rolling rank"]),
            "every list is null, so Polars evaluates no body and takes a rolling method of a \
             dtype that it refuses on rows: stricter by design",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("body", "a rolling rank")
                .one_of("inner dtype", ["Int64", "Datetime(us, UTC)"])
                .one_of("lists", ["mixed", "empty sub-lists"]),
            "`rolling_rank` plans a `Float64` and gives an integer column of an empty sub-list, \
             which Polars cannot gather beside the plan (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "is incompatible with expected type",
        ]),
    ]
}

/// The lines of the grid of the functions that are on its refusals and on the cells that are not
/// asked of Polars.
fn known_of_functions_refused() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("function", ["polars.corr", "polars.cov"])
                .is("inner dtype", "String"),
            "the walk judges `corr` and `cov` as the tables measured them, where the streaming \
             engine refuses strings in a `select`; in a body both engines take them: stricter by \
             design",
        )
        .saying("operation not supported for dtype `str`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.concat_str")
                .is("inner dtype", "Struct(x: Int64, y: String)")
                .is("lists", "elements"),
            "Polars refuses a `concat_str` of one struct where the tables measured it, with a \
             struct whose fields are all null; these lists hold none: decided by the data",
        )
        .saying("conversion from `struct["),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.sum_horizontal")
                .is("inner dtype", "List(Int64)")
                .is("lists", "elements"),
            "Polars refuses a `sum_horizontal` of one list that holds a null list, as the tables \
             measured it; these lists hold none: decided by the data",
        )
        .saying("fill null strategy not yet supported"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("function", "polars.arctan2")
                .is("inner dtype", "Struct(x: Int64, y: String)"),
            "Polars overflows its stack on `arctan2` of a `Struct`, which ends the process the \
             grid is asked in, so the cell is not asked: the grid of `arctan2` of a struct asks \
             Polars of it in a child process. Beside a literal without an explicit dtype the \
             walk does not tell the call, in a body as outside one (#292, #710)",
        )
        .saying(ARCTAN2_OF_A_STRUCT),
    ]
}

/// The lines of the grid of the functions.
fn known_of_functions() -> Vec<Known<Kind>> {
    let body_of =
        |functions: &[&'static str]| Pattern::new().one_of("function", functions.iter().copied());
    let mut known = vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            body_of(&[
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
        Known::new(
            Kind::CannotTellPolarsAllows,
            body_of(&["polars.struct"]),
            "the walk knows no name of the element, so it knows no field name of a struct made \
             of it, and so not the dtype in full of the list of structs that `list.eval` gives \
             (#425)",
        )
        .saying("the dtype of the body of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            body_of(&[
                "polars.coalesce",
                "polars.max_horizontal",
                "polars.min_horizontal",
                "polars.sum_horizontal",
            ])
            .is("inner dtype", "Struct(x: Int64, y: String)"),
            "the walk follows no fields of the struct that these give, as outside a body, so it \
             does not know the dtype in full of the list of structs that `list.eval` gives (#425)",
        )
        .saying("the dtype of the body of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            body_of(&["polars.cum_sum_horizontal"])
                .one_of("inner dtype", ["Float64", "Int64", "String"]),
            "the walk does not know the dtype of the field of the struct that \
             `cum_sum_horizontal` gives, as outside a body, so it does not know the dtype in full \
             of the list of structs that `list.eval` gives (#425)",
        )
        .saying("the dtype of the body of"),
    ];
    known.extend(known_of_functions_refused());
    known
}

/// The methods that the grid of the methods gives a literal without an explicit dtype beside the
/// element, whose dtype the walk does not tell beside a nested, temporal, decimal or null value.
const GIVEN_A_LITERAL: [&str; 21] = [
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
    "Expr.replace_strict",
];

/// The inner dtypes of the world that are nested, temporal, decimal or `Null`, beside whose
/// values the walk does not tell the dtype of a literal without an explicit dtype.
const INNERS_A_LITERAL_IS_NOT_TOLD_BESIDE: [&str; 28] = [
    "Array(Boolean, 2)",
    "Array(Date, 2)",
    "Array(Datetime(us), 2)",
    "Array(Datetime(us, UTC), 2)",
    "Array(Decimal(10, 2), 2)",
    "Array(Duration(us), 2)",
    "Array(Int64, 2)",
    "Array(Null, 2)",
    "Array(Time, 2)",
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Decimal(10, 2)",
    "Duration(us)",
    "List(Boolean)",
    "List(Date)",
    "List(Datetime(us))",
    "List(Datetime(us, UTC))",
    "List(Decimal(10, 2))",
    "List(Duration(us))",
    "List(Float16)",
    "List(Int64)",
    "List(Null)",
    "List(String)",
    "List(Time)",
    "List(UInt8)",
    "Null",
    "Time",
];

/// The methods of the grid of the methods that give some of the values they follow, or each of
/// them, as they are, of whose result the walk gives the dtype of the class that the tables
/// measured.
const KEEP_THE_DTYPE: [&str; 15] = [
    "Expr.alias",
    "Expr.approx_quantile",
    "Expr.arr.reverse",
    "Expr.arr.shift",
    "Expr.arr.to_list",
    "Expr.backward_fill",
    "Expr.cast",
    "Expr.interpolate",
    "Expr.list.diff",
    "Expr.list.drop_nulls",
    "Expr.list.reverse",
    "Expr.over",
    "Expr.repeat_by",
    "Expr.reverse",
    "Expr.shift",
];

/// The inner dtypes of the world whose unit, zone or precision no class says.
const UNITS_NO_CLASS_SAYS: [&str; 14] = [
    "Array(Datetime(us), 2)",
    "Array(Datetime(us, UTC), 2)",
    "Array(Decimal(10, 2), 2)",
    "Array(Duration(us), 2)",
    "List(Date)",
    "List(Datetime(us))",
    "List(Datetime(us, UTC))",
    "List(Decimal(10, 2))",
    "List(Duration(us))",
    "List(Time)",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Decimal(10, 2)",
    "Duration(us)",
];

/// The lines of the grid of the methods for the cells that the walk cannot tell.
fn known_of_methods_not_told() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&GIVEN_A_LITERAL).one_of("inner dtype", INNERS_A_LITERAL_IS_NOT_TOLD_BESIDE),
            "the walk tells no dtype of a literal without an explicit dtype beside a nested, \
             temporal, decimal or null element, or of a list of such a value, as outside a body \
             (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&["Expr.list.concat"]).one_of("inner dtype", ["Float16", "Int8", "UInt8"]),
            "the walk tells no dtype of an integer literal without an explicit dtype that \
             `list.concat` joins with a number of another dtype (#227)",
        )
        .saying("the dtype of an argument of `Expr.list.concat`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&KEEP_THE_DTYPE).one_of("inner dtype", UNITS_NO_CLASS_SAYS),
            "after a call of the tables the walk gives the dtype of the class measured, and not \
             the unit, the zone or the precision, so it does not know the dtype in full of the \
             list that `list.eval` gives (#425)",
        )
        .saying("the dtype of the body of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            of(&["Expr.str.extract_groups"]),
            "the walk follows no fields of the struct that `str.extract_groups` gives, so it does \
             not know the dtype in full of the list of structs that `list.eval` gives (#425)",
        )
        .saying("the dtype of the body of"),
    ]
}

/// The inner dtypes of the world that are lists or arrays.
fn inners_of_lists_and_arrays() -> Vec<String> {
    inners()
        .labels()
        .filter(|label| label.starts_with("List(") || label.starts_with("Array("))
        .map(str::to_owned)
        .collect()
}

/// The lines of the grid of the methods for the cells that the walk refuses and Polars takes.
fn known_of_methods_refused() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    vec![
        known_of_a_constant(
            of(&["Expr.lower_bound", "Expr.upper_bound"]),
            CONSTANT_IN_A_SELECT,
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.interpolate"])
                .is("entry", "list.filter of the body itself")
                .is("inner dtype", "Boolean"),
            "Polars plans `Float64` for a linear `interpolate` of a `Boolean`, which the walk \
             takes, and gives `Boolean` values, which the streaming engine takes as a predicate (a \
             Polars bug, #292)",
        )
        .saying("rule list-filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&[
                "Expr.add",
                "Expr.approx_quantile",
                "Expr.cast",
                "Expr.diff",
                "Expr.floordiv",
                "Expr.mod",
                "Expr.reverse",
                "Expr.sub",
                "Expr.to_physical",
                "Expr.truediv",
            ])
            .one_of("inner dtype", inners_of_lists_and_arrays()),
            "the walk takes these calls on a list or an array of the dtypes that were measured, \
             outside a body as in one, and the element is a list or an array of another: stricter \
             by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.reverse"]).one_of("inner dtype", inners_of_lists_and_arrays()),
            "the walk refuses a `reverse` of an `Array` of these inner dtypes outside a body, and \
             judges one in a body as that: stricter by design",
        )
        .saying("rule element-dtype-is-implemented"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&[
                "Expr.cbrt",
                "Expr.ewm_mean",
                "Expr.rolling_mean",
                "Expr.rolling_std",
            ]),
            "Polars plans the dtype of the element and gives `Float64` rows, so the walk refuses \
             the call in a body as outside one (a Polars bug candidate, #292)",
        )
        .saying("the rows give"),
        Known::new(
            Kind::WalkRefusesOnly,
            of(&["Expr.kurtosis"]).is("inner dtype", "String"),
            "`kurtosis` reads each string as a number: the strings of this grid are numbers, and \
             those that the tables measured are not: decided by the data",
        )
        .saying("conversion from `str`"),
    ]
}

/// The lines of the grid of the methods for the cells that the values decide, the dtype that
/// differs and the panics of Polars.
fn known_of_methods_run() -> Vec<Known<Kind>> {
    let of = |methods: &[&'static str]| Pattern::new().one_of("method", methods.iter().copied());
    let data = |methods: &[&'static str], reason, words| {
        Known::new(Kind::PolarsRefusesOnly, of(methods), reason).saying(words)
    };
    vec![
        data(
            &["Expr.dt.add_business_days"],
            "a date of the lists is no business day, which `add_business_days` refuses: decided \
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
            "a value of the lists has no replacement, which `replace_strict` refuses: decided by \
             the data",
            "incomplete mapping",
        ),
        data(
            &["Expr.bin.decode", "Expr.str.decode"],
            "the values of the lists are no hexadecimal: decided by the data",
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
            of(&["Expr.rolling_rank"]),
            "`rolling_rank` plans one dtype and gives another of a sub-list, such as integers of \
             an empty one, which Polars cannot gather (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "is incompatible with expected type",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            of(&["Expr.interpolate"]),
            "the linear `interpolate` of a `Boolean`, or of an `Array` of temporal values or of \
             categories, gives values of another dtype than its schema says, which Polars cannot \
             gather (a Polars bug, #292)",
        )
        .saying_one_of(&[
            "cannot build list with different dtypes",
            "dtypes don't match",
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
    known.extend(known_of_methods_refused());
    known.extend(known_of_methods_run());
    known
}

/// The bodies that hold a body, whose `list.eval` gives a list of lists.
const BODIES_IN_A_BODY: [&str; 3] = [
    "a body in the body",
    "a column in a body in the body",
    "a constraint in a body in the body",
];

/// The line of a list of lists that a body in a body gives, which no class says.
fn known_of_lists_of_lists() -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of("body", BODIES_IN_A_BODY),
        "the body gives a list for each element, so `list.eval` gives a list of lists, which has \
         no class, and the walk judges no call of the tables that follows one or takes one \
         (#237)",
    )
    .saying_one_of(&[
        "the dtype of the expression before",
        "the dtype of an argument of",
    ])
}

/// Every key of `arg_sort_by` but those that the rule takes with no alias at the end: one column
/// by its name and a key that already ends with an `alias`. A refusal of one of these is named by
/// no line.
fn keys_the_rule_refuses() -> Vec<&'static str> {
    sort_keys()
        .into_iter()
        .map(|(label, _)| label)
        .filter(|label| {
            !matches!(
                *label,
                "col of a name" | "col of the empty name" | "an alias"
            )
        })
        .collect()
}

/// The receivers that are a list literal given a column.
const BESIDE_A_COLUMN: [&str; 2] = [
    "a list literal plus a column",
    "a list literal plus a column, then implode",
];

/// Whether the receiver of the label is one that the rule takes after a group or a window: `pl.lit`
/// followed by nothing but casts, aliases and the `name` methods that rename.
fn the_rule_takes(receiver: &str) -> bool {
    const LITERALS: [&str; 6] = [
        "a list literal",
        "a typed list literal",
        "a list literal cast",
        "a list literal named twice",
        "a list literal cast and named",
        "a null literal cast to a list",
    ];
    const CALLS: [&str; 9] = [
        "Expr.cast",
        "Expr.alias",
        "Expr.name.prefix",
        "Expr.name.suffix",
        "Expr.name.replace",
        "Expr.name.strip_prefix",
        "Expr.name.strip_suffix",
        "Expr.name.to_lowercase",
        "Expr.name.to_uppercase",
    ];
    !receiver.ends_with(", then implode")
        && (LITERALS.contains(&receiver)
            || receiver
                .split(' ')
                .next()
                .is_some_and(|call| CALLS.contains(&call)))
}

/// Every literal receiver that the rule does not take, but those that are given a column, so that
/// a refusal of a receiver that the rule takes is named by no line.
fn receivers_the_rule_refuses() -> Vec<String> {
    literal_receivers()
        .labels()
        .filter(|label| !the_rule_takes(label) && !BESIDE_A_COLUMN.contains(label))
        .map(str::to_owned)
        .collect()
}

/// The lines of the grid of the literal receivers.
fn known_of_literal_receivers() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("receiver", "a list literal cast and named")
                .is("entry", "list.filter"),
            "the walk loses the inner dtype of a cast list through the names after the cast, so it \
             does not know what `list.filter` gives of it (#425)",
        )
        .saying("the dtype of the body of"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "polars.sum_horizontal of a list literal"),
            "Polars refuses a `sum_horizontal` of one list that holds a null list, as the tables \
             measured it; the literal holds none: decided by the data",
        )
        .saying("fill null strategy not yet supported"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().starts("receiver", "a list literal cast"),
            "after a cast of a list to a list of another dtype the walk gives the dtype that the \
             list had, outside a body as before one (#425)",
        )
        .saying("after method"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("receiver", BESIDE_A_COLUMN),
            "a column that a call is given does not make the literal a column: Polars takes this \
             literal plus a column, and refuses a body after the literal that is sorted by a \
             column, so the walk reads the root alone: stricter by design",
        )
        .saying("rule column-in-a-body-meets-the-rows"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("receiver", receivers_the_rule_refuses()),
            "Polars keeps some of these receivers as a literal, such as a literal through a call \
             that changes each value alone or through a function of literals, and the walk takes \
             a literal alone: `pl.lit` or a connected value, then casts, aliases and the `name` \
             methods that rename: stricter by design",
        )
        .saying("rule column-in-a-body-meets-the-rows"),
    ]
}

/// The lines of the grid of the receivers of several parts.
fn known_of_parts() -> Vec<Known<Kind>> {
    let refused = |receivers: &[&'static str], contexts: &[&'static str], reason| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("receiver", receivers.iter().copied())
                .one_of("context", contexts.iter().copied()),
            reason,
        )
        .saying("rule column-in-a-body-meets-the-rows")
    };
    let grouped = ["aggregate", "window"];
    vec![
        refused(
            &[
                "when a literal, then a literal, otherwise a literal",
                "when a comparison of literals, then a literal, otherwise a literal",
                "a chain with literals alone",
                "polars.coalesce of a literal and a literal",
                "polars.concat_list of a literal and a literal",
            ],
            &grouped,
            "Polars keeps a condition and a function of literals alone as a literal, where the \
             walk takes `pl.lit` and a connected value alone: stricter by design",
        ),
        refused(
            &[
                "when a literal, then a literal, otherwise an aggregated column",
                "when a comparison of literals, then a literal, otherwise an aggregated column",
            ],
            &grouped,
            "Polars folds a predicate of literals and keeps the value that it takes, a literal \
             here, where the walk reads every part: stricter by design",
        ),
        refused(
            &[
                "when a constraint, then a literal, otherwise a literal",
                "when a constraint, then a literal, otherwise an aggregated column",
                "when a constraint, then an aggregated column, otherwise a literal",
                "when a constraint, then an aggregated column, otherwise an aggregated column",
                "a chain with a later constraint",
            ],
            &grouped,
            "the walk reads a condition of constraints as a scalar in a group and in a window, \
             so it does not read its values row by row, where the constraint makes Polars give \
             one for each row (#671)",
        ),
        refused(
            &[
                "when a column, then a literal, otherwise a literal",
                "when a column, then an aggregated column, otherwise an aggregated column",
                "a chain with a later column predicate",
            ],
            &["window"],
            "in a window the walk reads a condition whose values are one expression as that \
             expression, without its predicates, so it reads no value row by row there, where \
             Polars keeps the predicate and takes the body (#671)",
        ),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("context", "aggregate")
                .is("engine", "in memory")
                .starts("receiver", "when "),
            "in memory, an `agg` of the table with no rows gives a `List` of no dtype for a \
             condition that holds `len()` or an aggregated column in a predicate or a value, and \
             `list.eval` refuses it: a Polars bug (#292)",
        )
        .saying("the table with no rows: invalid series dtype: expected `List`, got `null`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("receiver", receivers_the_walk_does_not_count())
                .one_of("context", ["select", "aggregate", "window"]),
            "the walk takes a function or a struct that is given a counted value for one value \
             for each row, so it allows the body after it, which Polars refuses where a group, \
             or the table in a `select`, has another number of rows than the function gives \
             values; in `over`, and for the function beside a column, Polars refuses some of \
             these with no body after them too (#673)",
        )
        .saying_one_of(&[
            "an `eval` that reads columns is not supported",
            "lengths don't match",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is(
                    "receiver",
                    "when a column, then head(1) of a literal, otherwise head(1) of a literal",
                )
                .one_of("context", grouped),
            "the walk takes the `head` of a literal for one value in a group, where Polars gives \
             a list for each group, which the condition refuses beside its predicate, with no \
             body after it too (#244)",
        )
        .saying("are not suitable for `zip_with` operation"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is(
                    "receiver",
                    "when a column, then head(1) of a column, otherwise head(1) of a column",
                )
                .is("context", "select"),
            "the walk refuses a condition whose values are a counted number beside a predicate \
             on the rows, whatever follows it; `head(1)` of a column gives one value where the \
             table has rows and none where it has none, and Polars takes both: stricter by \
             design",
        )
        .saying("rule values-meet-in-count"),
    ]
}

/// The lines of the grid of the counts.
fn known_of_counts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("table", "with no rows").one_of(
                "receiver",
                [
                    "head(0)",
                    "head(2)",
                    "tail(0)",
                    "limit(0)",
                    "slice(0, 0)",
                    "head(1), then slice(1, 1)",
                ],
            ),
            "on a table with no rows each of these receivers gives no value, as many as the rows, \
             so Polars takes it; the walk does not know the rows of a table and refuses the \
             count: stricter by design",
        )
        .saying("rule column-in-a-body-meets-the-rows"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("table", "with rows")
                .is("receiver", "a filter that keeps no row, head(1)"),
            "the filter keeps no row, so there is no value to broadcast to the rows, where the \
             walk reads at most one value and cannot know which: decided by the data",
        )
        .saying_one_of(&[
            "does not match the input of length 0",
            "zip node received non-equal length inputs",
        ]),
    ]
}

/// The lines of the grid of the sort keys.
fn known_of_sort_keys() -> Vec<Known<Kind>> {
    let aliased = |key: &'static str| {
        Pattern::new()
            .is("alias", "an alias at the end")
            .is("key", key)
    };
    vec![
        known_of_a_constant(
            Pattern::new()
                .is("alias", "an alias at the end")
                .one_of("key", ["a literal", "a struct unnested", "row_index"]),
            "the rule reads the structure of the body, and this key reads no element, column or \
             `len` that it knows of, though Polars evaluates `arg_sort_by` for each sub-list: \
             stricter by design",
        ),
        known_of_a_constant(
            Pattern::new()
                .is("alias", "an alias at the end")
                .is("key", "col of a pattern"),
            "a pattern can leave no column, so the rule, which reads the structure of the body \
             alone, refuses it: stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("alias", "none")
                .one_of("key", keys_the_rule_refuses()),
            "Polars takes a name from this key too, such as from a literal, a column after its \
             calls or an argument that it adds; the walk takes a key that ends with an `alias` or \
             is one column: stricter by design",
        )
        .saying("rule arg-sort-by-names-its-first-key"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("key", "the element filtered by a column"),
            "the key keeps as many values as the value of the column in the row decides, which \
             the walk refuses beside the positions that are sorted; the rows keep every value: \
             decided by the data",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            aliased("a condition with no otherwise"),
            "a method follows a condition in a document only after `otherwise`",
        )
        .saying("`Expr.alias` cannot follow `then`"),
        Known::new(
            Kind::WalkRefusesOnly,
            aliased("struct of last() and a named column"),
            "the walk judges no `polars.struct` given a named expression, for which the tables \
             hold nothing, outside a body as in one (#211)",
        )
        .saying("is not supported with `named_exprs`"),
        Known::new(
            Kind::WalkRefusesOnly,
            aliased("the element cast").is("inner dtype", "String"),
            "a cast of strings to integers reads each string: those of this grid are numbers, and \
             those that the tables measured are not: decided by the data",
        )
        .saying("conversion from `str`"),
        Known::new(
            Kind::WalkRefusesOnly,
            aliased("a sum of last()"),
            "`last()` reads the last column of the table, a list, whose sum Polars refuses as a \
             value and does not check as a sort key: stricter by design",
        )
        .saying("`sum` operation not supported"),
    ]
}

/// The roots of the grid of a connected list that are a function of a cast column.
const FUNCTIONS_OF_A_CAST_COLUMN: [&str; 4] = [
    "coalesce of a cast column",
    "concat_list of a cast column",
    "max_horizontal of a cast column",
    "a field of a struct of a cast column",
];

/// The lines of the grid of a connected list.
fn known_of_connected() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("inner dtype", NESTED_INNERS),
            "the walk reads no connected list of lists or of structs, which have no class (#237)",
        )
        .saying("the dtype of the connected input"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("calls", "implode, then head"),
            "`implode` of a list gives a list of lists, which has no class, so the walk judges no \
             call of the tables that follows it (#237)",
        )
        .saying("the dtype of the expression before `Expr.head`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of(
                "calls",
                [
                    ", then list.reverse",
                    ", then sort",
                    ", then shift",
                    ", then filter",
                    ", then over",
                ],
            ),
            "a call after a cast of a list drops the dtype that the cast names, and the class that \
             the walk has of such a cast is the one of the list before it, so the walk says \
             nothing of the elements (#425)",
        )
        .saying_one_of(&[
            "the dtype of the expression before",
            "the dtype of the body of",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("from", "a column")
                .one_of("inner dtype", NESTED_INNERS),
            "a list of lists and a list of structs have no class, and the walk judges no call of \
             the tables that follows one (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("inner dtype", "Datetime(us, UTC)")
                .starts("calls", "a cast to "),
            "the rule of element dtypes refuses the cast of a list of this dtype itself, outside \
             a body as before one: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("calls", "a cast to floats")
                .one_of("inner dtype", ["Int64", "String"]),
            "after a cast of a list to a list of another dtype the walk gives the dtype that the \
             list had, outside a body as before one; what `list.eval` gives of it is the dtype \
             that the cast names (#425)",
        )
        .saying("after method"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("calls", "a cast to strings")
                .one_of("from", FUNCTIONS_OF_A_CAST_COLUMN)
                .one_of("inner dtype", ["Int64", "String"]),
            "the argument of the function casts a list to a list of another dtype, for which the \
             walk gives the dtype that the list had, outside a body as before one (#425)",
        )
        .saying("after method"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("from", FUNCTIONS_OF_A_CAST_COLUMN),
            "the root holds a cast to a list in an argument, and the walk follows the dtype that \
             a cast names from the casts that follow the root alone, so it says nothing of the \
             elements (#425)",
        )
        .saying_one_of(&[
            "the dtype of the expression before",
            "the dtype of the body of",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("from", "a column").one_of(
                "calls",
                [
                    "a body that casts the sub-lists",
                    "fill_null with a cast to floats",
                ],
            ),
            "a body or an argument of a call before casts to a list, and the walk follows the \
             dtype that a cast names from the casts that follow the root alone, so it says \
             nothing of the elements (#425)",
        )
        .saying_one_of(&[
            "the dtype of the expression before",
            "the dtype of the body of",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("inner dtype", "Datetime(us, UTC)")
                .one_of("from", FUNCTIONS_OF_A_CAST_COLUMN),
            "the rule of element dtypes refuses the cast of a list of this dtype in the argument \
             itself, outside a body as before one: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("inner dtype", "Datetime(us, UTC)")
                .one_of(
                    "calls",
                    [
                        "fill_null with a cast to floats",
                        "two casts to floats, then list.reverse",
                    ],
                ),
            "the rule of element dtypes refuses the cast of a list of this dtype itself, outside \
             a body as before one: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("inner dtype", "String")
                .is("calls", "a body that casts the elements"),
            "a cast of strings to floats reads each string: those of this grid are numbers, and \
             those that the tables measured are not: decided by the data",
        )
        .saying("conversion from `str`"),
    ]
}

/// The line of the bodies of `list.agg` that the rule takes for constant and Polars takes in a
/// `select`.
fn known_of_a_constant(pattern: Pattern, reason: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.is("entry", "list.agg"),
        reason,
    )
    .saying("rule aggregated-body-is-no-constant")
}

/// Why the walk refuses a constant body that Polars takes in a `select`.
const CONSTANT_IN_A_SELECT: &str = "Polars takes a constant body in a `select`, where it gives one \
     value for each element instead of each sub-list, and in a group or a window reads memory \
     that nothing wrote: stricter by design";

/// Why the walk refuses a body after `first()` with an `exclude` that Polars takes.
const AN_EXCLUDE_AFTER_FIRST: &str = "an `exclude` can leave no column, which would leave the \
     body a constant, so the rule, which reads the structure of the body alone, refuses it: \
     stricter by design";

/// The line of the cells of a constant body of `list.agg` that are not asked of Polars.
fn known_of_constants_held(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::Unbuildable,
        pattern.is("entry", "list.agg"),
        "a group or a window evaluates a `list.agg` of a body that the guard of the harness takes \
         for constant, or the grid asks a constant body in a `select` alone, so Polars is not \
         asked",
    )
    .saying("once for each element")
}

/// The line of a predicate of `list.filter` of a counted number of elements, which the walk refuses
/// as it does of `filter` outside a body.
fn known_of_heads_as_predicates() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("entry", "list.filter").one_of(
            "body",
            ["the head of none", "the head of one", "the head of two"],
        ),
        "the predicate keeps a count of values, which the walk refuses beside the elements, as \
         outside a body; these sub-lists hold as many elements, or the count is one, so Polars \
         takes it: decided by the data",
    )
    .saying("rule values-meet-in-count")
}

/// The line of a predicate of `list.filter` that keeps as many elements as the values of a column
/// decide.
fn known_of_counted_predicates() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("entry", "list.filter")
            .is("body", "the elements where a column holds"),
        "the predicate keeps as many values as the column of the row decides, which the walk \
         refuses beside the elements, as outside a body; these rows keep a count that Polars \
         takes: decided by the data",
    )
    .saying("rule values-meet-in-count")
}

/// The lines of a sum that `gather_every` takes every first value of in `list.agg`, of which
/// Polars plans a `List` and gives the sum itself.
fn known_of_a_sum_taken_every_first() -> Vec<Known<Kind>> {
    let body = || {
        Pattern::new()
            .is("entry", "list.agg")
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
             the `list.len` after it in a window (a Polars bug, #292)",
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
        known_of_a_constant(
            Pattern::new().is("body", "an integer literal"),
            CONSTANT_IN_A_SELECT,
        ),
        known_of_constants_held(Pattern::new().is("body", "an integer literal")),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("entry", "list.agg")
                .is("body", "a sum")
                .is("after", "whether it holds")
                .one_of("context", ["sort", "sort > over.order_by"])
                .one_of("receiver", ["the first", "a list literal"]),
            "the receiver is a scalar, so the sort key is one, which Polars does not evaluate, \
             and takes `list.len` of the value that `list.agg` gives of a scalar body: stricter \
             by design",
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
    vec![
        known_of_a_constant(
            Pattern::new().is("body", "the first column but one named"),
            AN_EXCLUDE_AFTER_FIRST,
        ),
        known_of_constants_held(Pattern::new().is("body", "the first column but one named")),
        known_of_counted_predicates(),
        known_of_lists_of_lists(),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("receiver", "imploded"),
            "the elements of an imploded receiver are lists, so `list.eval` gives a list of \
             lists, which has no class, and the walk judges no call of the tables that follows \
             one or takes one (#237)",
        )
        .saying_one_of(&[
            "the dtype of the expression before",
            "the dtype of an argument of",
        ]),
        decided(
            "the head of two",
            &["aggregate", "having", "window", "window that joins"],
            "no group of the table holds more than two rows, so the head of two of each is the \
             group: decided by the data",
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
            "a connected list",
            &["select > over.partition_by"],
            "the connected list holds as many values as the table has rows: decided by the data",
        ),
    ]
}

/// The lines of the grid of the forms of a body.
fn known_of_bodies() -> Vec<Known<Kind>> {
    let mut known = known_cannot_tell();
    known.extend(known_refusals());
    known.extend([
        known_of_a_constant(
            Pattern::new().one_of("body", CONSTANT_BODIES),
            CONSTANT_IN_A_SELECT,
        ),
        known_of_a_constant(
            Pattern::new().is("body", "the first column but one named"),
            AN_EXCLUDE_AFTER_FIRST,
        ),
        known_of_constants_held(Pattern::new().is("receiver", "a window")),
        known_of_counted_predicates(),
        known_of_heads_as_predicates(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("entry", "list.filter of the body itself")
                .is("lists", "null lists"),
            "every list is null, so Polars evaluates no predicate and takes one that is no \
             `Boolean`, which it refuses on rows: stricter by design",
        )
        .saying("rule list-filter-predicate-is-boolean"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("entry", "list.filter")
                .one_of("body", BODIES_IN_A_BODY),
            "the predicate is `is_not_null` of a list of lists, which has no class, and the walk \
             judges no call of the tables that follows one (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("entry", "list.filter")
                .is("body", "the elements imploded"),
            "the predicate is `is_not_null` of a list of lists, which has no class, and the walk \
             judges no call of the tables that follows one (#237)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("entry", "list.filter of the body itself")
                .one_of(
                    "body",
                    [
                        "the elements imploded",
                        "a body in the body",
                        "a column in a body in the body",
                        "a constraint in a body in the body",
                    ],
                )
                .is("lists", "null lists"),
            "the predicate is a list, of no class where its elements have none, so the walk does \
             not know whether it is a `Boolean`; every list is null, so Polars evaluates none \
             (#237)",
        )
        .saying("the dtype of the body of"),
    ]);
    known
}

/// The body of `list.agg` of each form of the constant-body rule, with a flag that says whether
/// it is a constant: the forms that Polars evaluates once for each element, and forms near them
/// that it evaluates once for each sub-list. A connected value, which needs a connection of its
/// own, is left out: a test of `dageist-editor` and one of the judge of the catalogue hold it.
fn constant_forms() -> Vec<(&'static str, (bool, Value))> {
    let lit = |value: Value| literal(value);
    let one = || integer(1);
    let null = || lit(json!({ "boolean": null }));
    let column = || body(col_root("n"), Vec::new());
    let then_of = |root: Value, methods: Vec<Value>| then(root, methods);
    let method = |name: &str| call(name, json!({}));
    let with = |name: &str, other: Value| call(name, json!({ "other": other }));
    let sum = || elements(vec![method("Expr.sum")]);
    let count = || elements(vec![method("Expr.len")]);
    let length = || body(call("polars.len", json!({})), Vec::new());
    let between = |low: Value, high: Value| {
        call(
            "Expr.is_between",
            json!({ "lower_bound": low, "upper_bound": high }),
        )
    };
    let coalesce = |first: Value, second: Value| {
        body(
            call(
                "polars.coalesce",
                json!({ "exprs": first, "more_exprs": many(vec![second]) }),
            ),
            Vec::new(),
        )
    };
    let listed = || literal(json!({ "list": [{ "integer": 1 }, { "integer": 2 }] }));
    let beside = |dropped: Value| coalesce(one(), then_of(sum(), vec![with("Expr.add", dropped)]));
    let everything = || {
        body(
            call(
                "polars.exclude",
                json!({ "columns": { "columns": ["^.*$"] } }),
            ),
            Vec::new(),
        )
    };
    let condition = |predicate: Value, value: Value, otherwise: Value| {
        body(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": value })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    let counted = |held: Value| then_of(held, vec![with("Expr.ge", integer(0))]);
    let small_zero = || Written::Integer(0).expression(Some("Int8"));
    let open_between = |low: Value, high: Value| {
        call(
            "Expr.is_between",
            json!({ "lower_bound": low, "upper_bound": high, "closed": { "choice": "none" } }),
        )
    };
    let constant = |held: Value| (true, held);
    let near = |held: Value| (false, held);
    vec![
        ("lit(1)", constant(one())),
        (
            "lit(1).sort()",
            constant(then_of(one(), vec![method("Expr.sort")])),
        ),
        (
            "lit(1).implode()",
            constant(then_of(one(), vec![method("Expr.implode")])),
        ),
        (
            "element().lower_bound()",
            constant(elements(vec![method("Expr.lower_bound")])),
        ),
        (
            "element().sum().upper_bound()",
            constant(elements(vec![
                method("Expr.sum"),
                method("Expr.upper_bound"),
            ])),
        ),
        (
            "len().lower_bound()",
            constant(then_of(length(), vec![method("Expr.lower_bound")])),
        ),
        (
            "element().len() >= 0",
            constant(then_of(count(), vec![with("Expr.ge", integer(0))])),
        ),
        (
            "element().null_count() > -1",
            constant(elements(vec![
                method("Expr.null_count"),
                with("Expr.gt", integer(-1)),
            ])),
        ),
        (
            "element().sum() == lit(None)",
            constant(then_of(sum(), vec![with("Expr.eq", null())])),
        ),
        (
            "lit(None) == element().sum()",
            constant(then_of(null(), vec![with("Expr.eq", sum())])),
        ),
        (
            "element().sum().is_between(0, lit(None))",
            constant(then_of(sum(), vec![between(integer(0), null())])),
        ),
        (
            "element().first().eq_missing(200)",
            constant(elements(vec![
                method("Expr.first"),
                with("Expr.eq_missing", integer(200)),
            ])),
        ),
        (
            "element().sum().ne_missing(-1)",
            constant(then_of(sum(), vec![with("Expr.ne_missing", integer(-1))])),
        ),
        (
            "coalesce(1, sum + exclude(everything))",
            constant(beside(everything())),
        ),
        (
            "coalesce(1, sum + nth())",
            constant(beside(body(call("polars.nth", json!({})), Vec::new()))),
        ),
        (
            "lit([1, 2]).list.eval(element())",
            constant(then_of(listed(), vec![eval(elements(Vec::new()))])),
        ),
        (
            "lit([1, 2]).list.agg(element().sum())",
            constant(then_of(listed(), vec![agg(sum())])),
        ),
        (
            "sum_horizontal(1, 1)",
            constant(body(
                call(
                    "polars.sum_horizontal",
                    json!({ "exprs": many(vec![one(), one()]) }),
                ),
                Vec::new(),
            )),
        ),
        (
            "when(lit(True)).then(1).otherwise(1)",
            constant(condition(lit(json!({ "boolean": true })), one(), one())),
        ),
        (
            "element().is_null().sum() >= 0",
            constant(counted(elements(vec![
                method("Expr.is_null"),
                method("Expr.sum"),
            ]))),
        ),
        (
            "lit(1).is_null().sum() >= 0",
            constant(counted(then_of(
                one(),
                vec![method("Expr.is_null"), method("Expr.sum")],
            ))),
        ),
        (
            "element().is_null().alias(x).sum() >= 0",
            constant(counted(elements(vec![
                method("Expr.is_null"),
                call("Expr.alias", json!({ "name": { "string": "x" } })),
                method("Expr.sum"),
            ]))),
        ),
        (
            "element().eq_missing(lit(None)).sum() >= 0",
            constant(counted(elements(vec![
                with("Expr.eq_missing", null()),
                method("Expr.sum"),
            ]))),
        ),
        (
            "element().len().not_().not_() >= 0",
            constant(counted(elements(vec![
                method("Expr.len"),
                method("Expr.not_"),
                method("Expr.not_"),
            ]))),
        ),
        (
            "element().len().sort_by([]) >= 0",
            constant(counted(elements(vec![
                method("Expr.len"),
                call("Expr.sort_by", json!({ "by": many(vec![]) })),
            ]))),
        ),
        (
            "element().drop_nulls().len() >= 0",
            constant(counted(elements(vec![
                method("Expr.drop_nulls"),
                method("Expr.len"),
            ]))),
        ),
        (
            "element().sort().len() >= 0",
            constant(counted(elements(vec![
                method("Expr.sort"),
                method("Expr.len"),
            ]))),
        ),
        (
            "element().sum() / element().len() >= 0",
            constant(counted(then_of(sum(), vec![with("Expr.truediv", count())]))),
        ),
        (
            "element().len() >= False",
            constant(then_of(
                count(),
                vec![with("Expr.ge", lit(json!({ "boolean": false })))],
            )),
        ),
        (
            "element().len().is_between(0, 5_000_000_000)",
            constant(then_of(
                count(),
                vec![between(integer(0), integer(5_000_000_000))],
            )),
        ),
        (
            "element().null_count().is_between(0, 5_000_000_000)",
            constant(elements(vec![
                method("Expr.null_count"),
                between(integer(0), integer(5_000_000_000)),
            ])),
        ),
        (
            "lit(0, Int8).is_between(element().len(), 1000)",
            constant(then_of(
                small_zero(),
                vec![open_between(count(), integer(1000))],
            )),
        ),
        (
            "lit(0, Int8).is_between(-1000, element().len())",
            constant(then_of(
                small_zero(),
                vec![between(integer(-1000), count())],
            )),
        ),
        ("element()", near(elements(Vec::new()))),
        ("len()", near(length())),
        ("element().sum()", near(sum())),
        (
            "lit(1).sum()",
            near(then_of(one(), vec![method("Expr.sum")])),
        ),
        (
            "lit(1) + len()",
            near(then_of(one(), vec![with("Expr.add", length())])),
        ),
        (
            "element().len() > 0",
            near(then_of(count(), vec![with("Expr.gt", integer(0))])),
        ),
        (
            "element().len() == 0",
            near(then_of(count(), vec![with("Expr.eq", integer(0))])),
        ),
        (
            "element().count() >= 0",
            near(elements(vec![
                method("Expr.count"),
                with("Expr.ge", integer(0)),
            ])),
        ),
        (
            "len() >= 0",
            near(then_of(length(), vec![with("Expr.ge", integer(0))])),
        ),
        (
            "element().sum() > 5",
            near(then_of(sum(), vec![with("Expr.gt", integer(5))])),
        ),
        (
            "element().sum().eq_missing(5)",
            near(then_of(sum(), vec![with("Expr.eq_missing", integer(5))])),
        ),
        (
            "element().sum().eq_missing(lit(None))",
            near(then_of(sum(), vec![with("Expr.eq_missing", null())])),
        ),
        (
            "element() > lit(None)",
            near(elements(vec![with("Expr.gt", null())])),
        ),
        (
            "element().eq_missing(200)",
            near(elements(vec![with("Expr.eq_missing", integer(200))])),
        ),
        (
            "element().lower_bound().sum()",
            near(elements(vec![
                method("Expr.lower_bound"),
                method("Expr.sum"),
            ])),
        ),
        (
            "element().implode().list.sum()",
            near(elements(vec![
                method("Expr.implode"),
                method("Expr.list.sum"),
            ])),
        ),
        ("col(n)", near(column())),
        (
            "col(n).sum().lower_bound()",
            near(body(
                col_root("n"),
                vec![method("Expr.sum"), method("Expr.lower_bound")],
            )),
        ),
        (
            "lit(1) + col(n)",
            near(then_of(one(), vec![with("Expr.add", column())])),
        ),
        ("coalesce(1, element().sum())", near(coalesce(one(), sum()))),
        (
            "when(sum() == lit(None)).then(1).otherwise(max())",
            near(condition(
                then_of(sum(), vec![with("Expr.eq", null())]),
                one(),
                elements(vec![method("Expr.max")]),
            )),
        ),
        (
            "element().implode().list.eval(element())",
            near(elements(vec![
                method("Expr.implode"),
                eval(elements(Vec::new())),
            ])),
        ),
    ]
}

/// Where the form of a cell of the constant bodies stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    /// The body of `list.agg`.
    #[default]
    Alone,
    /// The body of `list.agg`, in a function beside itself.
    InAFunction,
    /// The body of a `list.agg` in the body of `list.eval`, over the elements imploded.
    InABody,
}

impl Place {
    const ALL: [(&'static str, Self); 3] = [
        ("alone", Self::Alone),
        ("in a function", Self::InAFunction),
        ("in a body in the body", Self::InABody),
    ];

    fn call(self, held: Value) -> Value {
        match self {
            Self::Alone => agg(held),
            Self::InAFunction => agg(body(
                call(
                    "polars.coalesce",
                    json!({ "exprs": held, "more_exprs": many(vec![held.clone()]) }),
                ),
                Vec::new(),
            )),
            Self::InABody => eval(elements(vec![call("Expr.implode", json!({})), agg(held)])),
        }
    }
}

/// The cell of a constant body.
#[derive(Default, Clone)]
struct ConstantPoint {
    /// Whether the rule takes the form for a constant, and the form.
    form: Option<(bool, Value)>,
    place: Place,
    point: Point,
}

/// The grid of the constant-body rule: each form and the forms near it, alone, in a function and
/// in a body in the body, in a `select`, a group and a window. A form that the rule takes for a
/// constant is asked of Polars in a `select` alone: the guard of the harness holds it back in a
/// group, a window and a body.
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
    Grid::<ConstantPoint>::new("list-body-constants")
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
            Choices::of(
                "lists",
                [("mixed", Lists::Mixed), ("elements", Lists::Elements)],
            )
            .leave_out(
                "null lists and empty sub-lists alone",
                "the grid of the bodies crosses them",
            ),
            |point, lists| point.point.lists = *lists,
        )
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
                let expression = expression_from(col_root("l"), vec![held.place.call(form)]);
                in_a_context(context, expression, table_of(inner, held.point.lists), None)
            };
            asked.judge(case())
        })
}

/// The labels of the forms of [`constant_forms`] that the rule takes for constants.
fn constant_labels() -> Vec<&'static str> {
    constant_forms()
        .into_iter()
        .filter_map(|(label, (constant, _))| constant.then_some(label))
        .collect()
}

/// The forms near the constants that the guard of the harness holds back all the same: it takes a
/// comparison of the element with a literal, and what a bound drops, for constants.
const NEAR_FORMS_THE_GUARD_HOLDS: [&str; 10] = [
    "element().len() > 0",
    "element().len() == 0",
    "element().count() >= 0",
    "len() >= 0",
    "element().sum() > 5",
    "element().sum().eq_missing(5)",
    "element().sum().eq_missing(lit(None))",
    "element() > lit(None)",
    "element().eq_missing(200)",
    "col(n).sum().lower_bound()",
];

/// The forms that Polars makes constants where it simplifies the body twice, as where a call
/// follows `list.agg` and in a group, and not where `list.agg` ends the expression of a `select`,
/// as in the cells of this grid.
const FORMS_FOLDED_WHERE_A_CALL_FOLLOWS: [&str; 10] = [
    "element().is_null().sum() >= 0",
    "lit(1).is_null().sum() >= 0",
    "element().is_null().alias(x).sum() >= 0",
    "element().len().not_().not_() >= 0",
    "element().len().sort_by([]) >= 0",
    "element().len() >= False",
    "element().len().is_between(0, 5_000_000_000)",
    "element().null_count().is_between(0, 5_000_000_000)",
    "lit(0, Int8).is_between(element().len(), 1000)",
    "lit(0, Int8).is_between(-1000, element().len())",
];

/// The forms that the rule takes for constants and that Polars evaluates once for each sub-list
/// in a `select`, each with the inner dtypes for which it does.
const FORMS_OF_EACH_SUB_LIST: [(&str, &[&str]); 5] = [
    (
        "element().sum() / element().len() >= 0",
        &["Int64", "Int8", "UInt64"],
    ),
    (
        "element().eq_missing(lit(None)).sum() >= 0",
        &["Int64", "Int8", "UInt64"],
    ),
    ("lit(1).sort()", &["Int64", "Int8", "UInt64"]),
    ("element().first().eq_missing(200)", &["Int64", "UInt64"]),
    ("element().sum().ne_missing(-1)", &["Int64", "Int8"]),
];

/// The lines of the cells of a `select` that the rule refuses and Polars takes: the forms that
/// Polars evaluates once for each element, and those that it evaluates once for each sub-list.
fn known_of_the_constant_bodies_of_a_select() -> Vec<Known<Kind>> {
    let refused = |pattern: Pattern, reason| {
        Known::new(
            Kind::WalkRefusesOnly,
            pattern.is("context", "select"),
            reason,
        )
        .saying("rule aggregated-body-is-no-constant")
    };
    let of_each_sub_list: Vec<&str> = FORMS_OF_EACH_SUB_LIST
        .iter()
        .map(|(form, _)| *form)
        .collect();
    let of_each_element = constant_labels().into_iter().filter(|label| {
        !of_each_sub_list.contains(label) && !FORMS_FOLDED_WHERE_A_CALL_FOLLOWS.contains(label)
    });
    let mut known = vec![
        refused(
            Pattern::new().one_of("form", of_each_element),
            CONSTANT_IN_A_SELECT,
        ),
        refused(
            Pattern::new().one_of("form", FORMS_FOLDED_WHERE_A_CALL_FOLLOWS),
            "Polars makes this body a constant where it simplifies the body twice, as where a \
             call follows `list.agg` and in a group, and not where `list.agg` ends the expression \
             of a `select`, as here; the rule refuses it wherever it stands: stricter by design",
        ),
    ];
    for (form, inners) in FORMS_OF_EACH_SUB_LIST {
        known.push(refused(
            Pattern::new()
                .is("form", form)
                .one_of("inner dtype", inners.iter().copied()),
            "the rule reads the structure of the body alone and takes it for a constant, and \
             Polars evaluates this body once for each sub-list: stricter by design",
        ));
        // The literal of the comparison is out of the range of the other dtypes, where Polars
        // makes the comparison a literal.
        let others: Vec<&str> = ["Int64", "Int8", "UInt64"]
            .into_iter()
            .filter(|inner| !inners.contains(inner))
            .collect();
        if !others.is_empty() {
            known.push(refused(
                Pattern::new()
                    .is("form", form)
                    .one_of("inner dtype", others),
                CONSTANT_IN_A_SELECT,
            ));
        }
    }
    known
}

/// The lines of the grid of the constant bodies.
fn known_of_the_constant_bodies() -> Vec<Known<Kind>> {
    let form = |label: &'static str| Pattern::new().is("form", label);
    let mut known = known_of_the_constant_bodies_of_a_select();
    known.extend([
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
                .is("context", "window")
                .one_of(
                    "form",
                    ["element()", "element().implode().list.eval(element())"],
                ),
            "the body gives lists of lists, which have no class, and the walk judges no call of \
             the tables that follows one, such as `over` (#237)",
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
    ]);
    known
}

#[test]
fn a_constant_body_of_list_agg_is_refused_and_one_near_it_is_what_polars_says() {
    constants_grid().assert_agree(&known_of_the_constant_bodies(), 500);
}

/// The grid of the three entries in a predicate of `join_where`, whose columns are those of both
/// tables: the length of what the method gives, compared with a column of the other table.
fn join_where_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("list-body-join-where")
        .axis(integers(), |point, inner| point.inner = Some(inner.clone()))
        .axis(holders(), |point, holder| point.holder = *holder)
        .axis(shapes(), |point, lists| point.lists = *lists)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let asked = point.engine.map_or(question, |engine| question.on(engine));
            let case = || {
                let inner = point.inner.as_ref().ok_or("no inner dtype")?;
                let table = table_of(inner, point.lists);
                let other = df_renamed(&table);
                let held = point.holder.call(elements(Vec::new()));
                let lengths = expression_from(
                    col_root("l"),
                    vec![
                        held,
                        call("Expr.list.len", json!({})),
                        call("Expr.le", json!({ "other": column("rm") })),
                    ],
                );
                Case::of_step(
                    "LazyFrame.join_where",
                    json!({ "other": { "table": "other" }, "predicates": many(vec![lengths]) }),
                    table,
                    Connections::new().table("other", other),
                )
            };
            asked.judge(case())
        })
}

/// The line of `list.filter` in a predicate of `join_where`, which Polars builds as
/// `list.eval(col("").filter(..))` and takes the empty name for a column of the tables.
fn known_of_join_where() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("entry", "list.filter"),
            "Polars does not find the element of `list.filter` in a predicate of `join_where`, \
             which it takes for a column of the tables (a Polars bug, #292)",
        )
        .saying("unable to find column"),
    ]
}

#[test]
fn a_body_in_a_predicate_of_join_where_is_what_polars_says() {
    join_where_grid().assert_agree(&known_of_join_where(), 30);
}

#[test]
fn a_method_after_the_element_is_what_polars_says() {
    methods_grid().assert_agree(&known_of_methods(), 1_000);
}

#[test]
fn a_function_of_the_element_is_what_polars_says() {
    functions_grid().assert_agree(&known_of_functions(), 300);
}

#[test]
fn every_form_of_a_body_is_what_polars_says() {
    bodies_grid().assert_agree(&known_of_bodies(), 1_000);
}

#[test]
fn a_list_eval_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known_of_contexts(), 1_000);
}

#[test]
fn a_column_in_a_body_is_what_polars_says_after_every_receiver() {
    columns_grid().assert_agree(&known_of_columns(), 1_000);
}

#[test]
fn a_literal_receiver_is_what_polars_says_before_a_body_that_reads_a_column() {
    literal_receivers_grid().assert_agree(&known_of_literal_receivers(), 1_000);
}

#[test]
fn a_receiver_of_several_parts_is_what_polars_says_before_a_body_that_reads_a_column() {
    parts_grid().assert_agree(&known_of_parts(), 300);
}

#[test]
fn a_count_of_values_before_a_body_that_reads_a_column_is_what_polars_says() {
    counts_grid().assert_agree(&known_of_counts(), 100);
}

#[test]
fn the_first_key_of_arg_sort_by_in_a_body_is_named_as_polars_says() {
    sort_keys_grid().assert_agree(&known_of_sort_keys(), 100);
}

#[test]
fn a_body_after_a_connected_list_is_what_polars_says() {
    connected_grid().assert_agree(&known_of_connected(), 300);
}

/// The comparisons of two expressions.
const COMPARISONS: [&str; 8] = [
    "Expr.eq",
    "Expr.ne",
    "Expr.lt",
    "Expr.le",
    "Expr.gt",
    "Expr.ge",
    "Expr.eq_missing",
    "Expr.ne_missing",
];

/// What a body can be compared with: a count of the elements or of their nulls, made each way
/// that Polars makes one, and values that are no count.
fn compared_values() -> Vec<(&'static str, Value)> {
    let of =
        |methods: &[&str]| elements(methods.iter().map(|name| call(name, json!({}))).collect());
    let cast = call("Expr.cast", json!({ "dtype": { "dtype": "Int8" } }));
    let a_null = || literal(json!({ "boolean": null }));
    vec![
        ("len", of(&["Expr.len"])),
        ("null_count", of(&["Expr.null_count"])),
        ("is_null.sum", of(&["Expr.is_null", "Expr.sum"])),
        ("is_not_null.sum", of(&["Expr.is_not_null", "Expr.sum"])),
        (
            "eq_missing(None).sum",
            elements(vec![
                call("Expr.eq_missing", json!({ "other": a_null() })),
                call("Expr.sum", json!({})),
            ]),
        ),
        (
            "ne_missing(None).sum",
            elements(vec![
                call("Expr.ne_missing", json!({ "other": a_null() })),
                call("Expr.sum", json!({})),
            ]),
        ),
        (
            "lit(1).is_null.sum",
            body(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.is_null", json!({})), call("Expr.sum", json!({}))],
            ),
        ),
        (
            "lit(1).len",
            body(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.len", json!({}))],
            ),
        ),
        ("pl.len", body(call("polars.len", json!({})), Vec::new())),
        ("sum", of(&["Expr.sum"])),
        ("max", of(&["Expr.max"])),
        ("first", of(&["Expr.first"])),
        ("count", of(&["Expr.count"])),
        (
            "max of Int8",
            elements(vec![cast, call("Expr.max", json!({}))]),
        ),
        (
            "lit(1).sum",
            body(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.sum", json!({}))],
            ),
        ),
        ("element", of(&[])),
        ("is_null", of(&["Expr.is_null"])),
    ]
}

/// The literals of the comparisons: at 0, below it, above it, out of the range of a count and of
/// `Int8`, null and the two Booleans.
fn compared_literals() -> Vec<(&'static str, Value)> {
    let of = |value: Value| literal(value);
    vec![
        ("0", of(json!({ "integer": 0 }))),
        ("-1", of(json!({ "integer": -1 }))),
        ("1", of(json!({ "integer": 1 }))),
        ("200", of(json!({ "integer": 200 }))),
        ("5e9", of(json!({ "integer": 5_000_000_000_i64 }))),
        ("null", of(json!({ "boolean": null }))),
        ("True", of(json!({ "boolean": true }))),
        ("False", of(json!({ "boolean": false }))),
    ]
}

/// `body` followed by `methods`.
fn followed(held: &Value, methods: Vec<Value>) -> Value {
    then(held.clone(), methods)
}

/// Each body of each catalogued method where it can stand between the elements and a comparison
/// and between a count and a comparison, and of each comparison and `is_between` of
/// [`compared_values`] with [`compared_literals`].
fn bodies_about_comparisons(inner: &Column, boolean: &Column) -> Vec<(String, Value)> {
    let method = |name: &str| call(name, json!({}));
    let at_least_zero = || call("Expr.ge", json!({ "other": integer(0) }));
    let a_null = || literal(json!({ "boolean": null }));
    let equals_null = || call("Expr.eq", json!({ "other": a_null() }));
    let mut held = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        let name = entry.id().as_str();
        for filler in [inner, boolean] {
            let Ok(mut made) = axes::call_of(entry, Some(filler)) else {
                continue;
            };
            if name == "Expr.over" {
                made["arguments"]["partition_by"] = many(vec![elements(Vec::new())]);
            }
            let zero = body(
                call("polars.lit", json!({ "value": { "integer": 0 } })),
                vec![made.clone()],
            );
            let forms: [(&str, Value); 11] = [
                (
                    "element.M.len >= 0",
                    elements(vec![made.clone(), method("Expr.len"), at_least_zero()]),
                ),
                (
                    "element.M.null_count >= 0",
                    elements(vec![
                        made.clone(),
                        method("Expr.null_count"),
                        at_least_zero(),
                    ]),
                ),
                (
                    "element.M.is_null.sum >= 0",
                    elements(vec![
                        made.clone(),
                        method("Expr.is_null"),
                        method("Expr.sum"),
                        at_least_zero(),
                    ]),
                ),
                (
                    "element.is_null.M.sum >= 0",
                    elements(vec![
                        method("Expr.is_null"),
                        made.clone(),
                        method("Expr.sum"),
                        at_least_zero(),
                    ]),
                ),
                (
                    "element.len.M >= 0",
                    elements(vec![method("Expr.len"), made.clone(), at_least_zero()]),
                ),
                (
                    "element.is_null.sum.M >= 0",
                    elements(vec![
                        method("Expr.is_null"),
                        method("Expr.sum"),
                        made.clone(),
                        at_least_zero(),
                    ]),
                ),
                (
                    "element.len.M.is_between(0, 5e9)",
                    elements(vec![
                        method("Expr.len"),
                        made.clone(),
                        call(
                            "Expr.is_between",
                            json!({
                                "lower_bound": integer(0),
                                "upper_bound": integer(5_000_000_000),
                            }),
                        ),
                    ]),
                ),
                (
                    "element.len >= lit(0).M",
                    elements(vec![
                        method("Expr.len"),
                        call("Expr.ge", json!({ "other": zero })),
                    ]),
                ),
                (
                    "element.sum.M == None",
                    elements(vec![method("Expr.sum"), made.clone(), equals_null()]),
                ),
                (
                    "element.M == None",
                    elements(vec![made.clone(), equals_null()]),
                ),
                ("element.M", elements(vec![made.clone()])),
            ];
            for (form, held_body) in forms {
                held.push((format!("{form}, M = {name} of {}", filler.label), held_body));
            }
        }
    }
    let values = compared_values();
    let literals = compared_literals();
    for (value_name, value) in &values {
        for (literal_name, against) in &literals {
            for comparison in COMPARISONS {
                let ahead = followed(value, vec![call(comparison, json!({ "other": against }))]);
                let behind = followed(against, vec![call(comparison, json!({ "other": value }))]);
                held.push((format!("{value_name} {comparison} {literal_name}"), ahead));
                held.push((format!("{literal_name} {comparison} {value_name}"), behind));
            }
        }
        for (low_name, low) in &literals {
            for (high_name, high) in &literals {
                for closed in ["both", "none"] {
                    let between = call(
                        "Expr.is_between",
                        json!({
                            "lower_bound": low,
                            "upper_bound": high,
                            "closed": { "choice": closed },
                        }),
                    );
                    held.push((
                        format!("{value_name} is_between({low_name}, {high_name}) {closed}"),
                        followed(value, vec![between]),
                    ));
                }
            }
        }
        for needle in ["0", "-1", "True"] {
            let needle_value = &literals
                .iter()
                .find(|(name, _)| *name == needle)
                .expect("a literal")
                .1;
            for other in ["-1", "0", "1", "200", "5e9"] {
                let other_value = &literals
                    .iter()
                    .find(|(name, _)| *name == other)
                    .expect("a literal")
                    .1;
                for closed in ["both", "none"] {
                    for (low, high, label) in [
                        (value, other_value, format!("({value_name}, {other})")),
                        (other_value, value, format!("({other}, {value_name})")),
                    ] {
                        let between = call(
                            "Expr.is_between",
                            json!({
                                "lower_bound": low,
                                "upper_bound": high,
                                "closed": { "choice": closed },
                            }),
                        );
                        held.push((
                            format!("{needle} is_between{label} {closed}"),
                            followed(needle_value, vec![between]),
                        ));
                    }
                }
            }
        }
    }
    held
}

/// The body of the `list.agg` that the one expression of `step` calls.
fn aggregated_body(step: &Step) -> Option<&Expression> {
    let Some(CallValue::List(items)) = step.call().argument("exprs") else {
        return None;
    };
    let Some(CallValue::Expression(expression)) = items.first() else {
        return None;
    };
    match expression.methods().first()?.argument("expr")? {
        CallValue::Expression(body) => Some(body),
        _ => None,
    }
}

/// Each body that the judge of the constant-body rule takes for no constant is asked of Polars in
/// a `select` alone, with a call after `list.agg`, as Polars simplifies the direct input of the
/// root of an expression once more: Polars must give one value for each sub-list of it, and not
/// one for each element. A body that the judge takes for constant is not asked here.
#[test]
fn polars_gives_one_value_for_each_sub_list_of_a_body_that_the_judge_allows() {
    let world = World::get();
    let (inner, boolean) = (world.column("Int64"), world.column("Boolean"));
    let table = table_of(inner, Lists::Elements);
    let connected = |_: &str| None;
    let (mut judged_constant, mut answered, mut refused) = (0, 0, 0);
    let mut missed = Vec::new();
    for (name, held) in bodies_about_comparisons(inner, boolean) {
        let expression = expression_from(
            col_root("l"),
            vec![agg(held), call("Expr.is_null", json!({}))],
        );
        let text = doc::document(vec![doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]);
        let Ok(document) = Document::read(&text, TimeZonePolicy::Validate) else {
            refused += 1;
            continue;
        };
        let step = &document.steps()[0];
        if may_be_constant(aggregated_body(step).expect("the body of list.agg")) {
            judged_constant += 1;
            continue;
        }
        let collected = panics::watch(|| {
            ask::collect_on(
                Engine::Auto,
                step,
                0,
                &table,
                Connected::tables(&connected),
                10,
            )
        });
        match collected {
            Ok(Ok(frame)) => {
                answered += 1;
                if frame.height() != table.height() {
                    missed.push(format!("{name}: {} rows", frame.height()));
                }
            }
            Ok(Err(_)) | Err(_) => refused += 1,
        }
    }
    println!(
        "{judged_constant} bodies judged constant, {answered} given rows, {refused} refused, {} \
         evaluated once for each element",
        missed.len()
    );
    assert_eq!(missed, Vec::<String>::new());
    assert!(
        answered > 2_000,
        "Polars gave rows of {answered} bodies alone"
    );
}
