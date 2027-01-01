//! The grids of this file hold the `list` and `arr` namespaces, and `Array` columns of mixed
//! widths, to Polars through step documents.
//!
//! The namespace grids compare the walk with the populated run, the empty run and the rows the step
//! gives. The grids of the methods that take a value, an index, a count or a separator cross each
//! such parameter with the way it is given, on every inner class, in every context. The mixed-width
//! grid runs each catalogue call with a same-width control.

use dageist_polars_fuzz::polars_example_dtype;
use std::sync::LazyLock;

use super::rolling::where_a_literal_does_not_cast;
use dageist_catalog::allowed::{Count, Inner, Representative, ResultLength, dtype_name};
use dageist_catalog::{Entry, Parameter, Reason as LeftOutReason};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Outcome, Report, RowsError, RunError, Step};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::{Dtype, Schema as EditorSchema};
use dageist_engine_contract::{Inputs, Resolution, RunCause, Segment, StepId, StepRows};
use dageist_fuzz::grid::{self, Choices, Grid, Judged, Known, Pattern, Scale};
use dageist_polars::polars_types::{from_polars_dtype, from_polars_schema};
use dageist_polars_fuzz::doc::{
    self, call, column as field, column_call as col_call, document, expression_from,
    integer_literal, many, named, step,
};
use dageist_polars_fuzz::judge::{Case as WorkerCase, Connections, Depth};
use dageist_polars_fuzz::literals::{self, Literal, Written};
use dageist_polars_fuzz::parity::{self, Difference};
use dageist_polars_fuzz::{
    ask as direct, asked_policy, axes, fixture_engine, panics, with_engine, world,
};
use polars::prelude::*;
use serde_json::{Value, json};

/// The no-argument list and array methods, with the settings this sweep compares.
fn namespace_calls() -> Choices<(&'static str, Value)> {
    let mut choices = Choices::new("method");
    let entries = axes::entries("entry", dageist_catalog::Applies::Expression);
    for (id, &entry) in entries
        .iter()
        .filter(|(id, _)| id.starts_with("Expr.list.") || id.starts_with("Expr.arr."))
    {
        let short = id.strip_prefix("Expr.").expect("an expression method");
        if id.ends_with(".to_struct") {
            choices = choices.leave_out(
                short,
                "the struct casts introduce field names, outside this sweep's method set",
            );
            continue;
        }
        if takes_a_value(entry) {
            choices = choices.leave_out(
                short,
                "it takes a value, an index, a count or a separator, which the grids of the \
                 methods that take one cross with the ways to give it",
            );
            continue;
        }
        for setting in axes::settings(entry, None).expect("a method with no required arguments") {
            let selected = matches!(
                setting.label.as_str(),
                "defaults"
                    | "ddof 0"
                    | "ignore_nulls false"
                    | "descending true"
                    | "nulls_last true"
                    | "maintain_order true"
                    | "empty_as_null true"
                    | "keep_nulls false"
            );
            let label = format!("{short} {}", setting.arguments);
            choices = if selected {
                choices.with(label, (entry.id().as_str(), setting.arguments))
            } else {
                choices.leave_out(
                    label,
                    "the sweep compares the default, the opposite Boolean and ddof zero",
                )
            };
        }
    }
    choices
}

/// The name of the column that holds lists or arrays of `class`.
fn column_of(class: Representative) -> String {
    class.name().replace(['(', ')', ','], "_").replace(' ', "")
}

/// The column of arrays of three integers.
const WIDE: &str = "arr_wide";

/// The columns of the table that are no list or array: integers and strings.
const FLAT_COLUMNS: [&str; 2] = ["a", "g"];

/// The name of the column of the scalar dtype `inner`, which holds a value, a null and another.
fn element_column(inner: Inner) -> String {
    format!("e_{inner:?}")
}

/// The column of structs, which `get` is given as an index where a cell crosses it.
const STRUCT: &str = "st";

/// The column of lists of two integers each, which `to_array` of a width of two makes arrays of.
const PAIRS: &str = "lists_of_two";

/// The columns of lists of lists, of lists of arrays and of lists of structs of one field. The
/// first two are no class of the tables.
const BEYOND: [&str; 3] = ["deep_list", "deep_array", "deep_struct"];

fn nested(class: Representative, name: &str) -> Series {
    world::values_of(class, name).unwrap_or_else(|| panic!("integers cast to {class}"))
}

fn make_frame() -> DataFrame {
    let mut columns: Vec<Column> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        columns.push(nested(class, &column_of(class)).into());
    }
    let ints = |name: &str, rows: [Option<i64>; 3]| Series::new(name.into(), rows);
    // A list of lists, of arrays and of structs of one field. The first two have no class, and the
    // methods are asked of them to see that the walk reports no dtype; a list of structs has one.
    columns.push(
        ListChunked::from_iter([
            Some(ListChunked::from_iter([Some(Series::new("".into(), [1_i64, 3]))]).into_series()),
            None,
            Some(ListChunked::from_iter([Some(Series::new("".into(), [3_i64]))]).into_series()),
        ])
        .into_series()
        .with_name("deep_list".into())
        .into(),
    );
    // Lists of arrays and lists of structs: a row holds the one array, or the one struct.
    let arrays = nested(Representative::Array(Inner::Int64), "");
    columns.push(
        ListChunked::from_iter([
            Some(arrays.slice((0_usize, 1))),
            None,
            Some(arrays.slice((2_usize, 1))),
        ])
        .into_series()
        .with_name("deep_array".into())
        .into(),
    );
    let one_struct = |x: i64| {
        StructChunked::from_series("".into(), 1, [Series::new("x".into(), [x])].iter())
            .expect("a struct")
            .into_series()
    };
    columns.push(
        ListChunked::from_iter([Some(one_struct(1)), None, Some(one_struct(3))])
            .into_series()
            .with_name("deep_struct".into())
            .into(),
    );
    // Empty lists.
    columns.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), Vec::<i64>::new())),
            None,
            Some(Series::new("".into(), Vec::<i64>::new())),
        ])
        .into_series()
        .with_name("empty_lists".into())
        .into(),
    );
    // Arrays of three, which are not the width the tables measured arrays at.
    columns.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 3, 2])),
            None,
            Some(Series::new("".into(), [3_i64, 1, 2])),
        ])
        .into_series()
        .with_name(WIDE.into())
        .cast(&DataType::Array(Box::new(DataType::Int64), 3))
        .expect("lists of three cast to arrays of three")
        .into(),
    );
    columns.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 2])),
            None,
            Some(Series::new("".into(), [3_i64, 4])),
        ])
        .into_series()
        .with_name(PAIRS.into())
        .into(),
    );
    columns.extend(depth_two_columns());
    columns.extend(
        world::arrays_of_nested_values()
            .into_iter()
            .map(|(_, values)| Column::from(values)),
    );
    // A column of each dtype that a class of list or array holds, which a method that looks for an
    // element is given.
    for inner in Inner::ALL {
        columns.push(
            world::values_of(inner.class(), &element_column(inner))
                .unwrap_or_else(|| panic!("integers cast to {inner:?}"))
                .into(),
        );
    }
    columns.push(ints("a", [Some(1), Some(2), Some(3)]).into());
    // A column of structs, which no index is.
    columns.push(
        world::values_of(Representative::Struct, STRUCT)
            .expect("a column of structs")
            .into(),
    );
    // Receivers of the dtype `Null` and of dates, beside the integers and the strings.
    columns.push(Series::new_null("n".into(), 3).into());
    columns.push(
        ints("d", [Some(1), Some(2), Some(3)])
            .cast(&DataType::Date)
            .expect("integers cast to dates")
            .into(),
    );
    // One group of all three rows, so that the first two values of it, which a window refuses where
    // they are not as many as the group, are not by chance as many as the group has.
    columns.push(ints("k", [Some(1), Some(1), Some(1)]).into());
    columns.push(Series::new("g".into(), ["x", "y", "x"]).into());
    columns.push(Series::new("f".into(), [true, false, true]).into());
    DataFrame::new(3, columns).expect("columns of three rows")
}

/// The columns each context is asked of beside every class: lists and arrays of an integer, a
/// float, a string, `Null`, a date and a decimal, and empty lists.
fn sampled() -> Vec<String> {
    let mut columns: Vec<String> = [
        Representative::List(Inner::Int64),
        Representative::List(Inner::Float64),
        Representative::List(Inner::String),
        Representative::List(Inner::Null),
        Representative::Array(Inner::Int64),
        Representative::Array(Inner::Date),
        Representative::Array(Inner::Decimal),
    ]
    .map(column_of)
    .to_vec();
    columns.push("empty_lists".to_owned());
    columns.push(WIDE.to_owned());
    columns
}

/// The columns the methods that take a value are asked of in each context: those the other methods
/// are asked of, the lists of two integers, and the arrays of strings, which `join` is given.
fn value_columns() -> Vec<String> {
    let mut columns = sampled();
    columns.push(PAIRS.to_owned());
    columns.push(column_of(Representative::Array(Inner::String)));
    columns
}

fn frame() -> &'static DataFrame {
    static FRAME: LazyLock<DataFrame> = LazyLock::new(make_frame);
    &FRAME
}

fn table(name: &str) -> Option<LazyFrame> {
    match name {
        "other" => Some(
            df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3])
                .expect("the other table")
                .lazy(),
        ),
        "on_g" => Some(df!("g" => ["x", "y"]).expect("the values").lazy()),
        _ => None,
    }
}

fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    for (name, label) in [("other", "Other"), ("on_g", "Values of g")] {
        inputs
            .add_frame(
                name,
                label,
                &fixture_engine().frame_from_lazy(table(name).expect("a connected table")),
            )
            .expect("an input");
    }
    inputs
}

/// The inner dtypes under the second level.
const DEPTH_TWO_ELEMENTS: [Inner; 4] = [Inner::Null, Inner::Date, Inner::String, Inner::Int64];

/// The name of the column of two levels of `prefix` over the element `element`.
fn depth_two_name(prefix: &str, element: Inner) -> String {
    format!("{prefix}{element:?}")
}

/// The columns of lists of lists, of lists of arrays, of lists of structs and of arrays of lists of
/// each inner dtype, where Polars builds them: a row holds one inner list, array or struct.
fn depth_two_columns() -> Vec<Column> {
    let mut columns = Vec::new();
    for element in DEPTH_TWO_ELEMENTS {
        let rows = |inner: &Series| {
            ListChunked::from_iter([
                Some(inner.slice((0_usize, 1))),
                None,
                Some(inner.slice((2_usize, 1))),
            ])
            .into_series()
        };
        let lists = nested(Representative::List(element), "");
        let arrays = nested(Representative::Array(element), "");
        let value = if element == Inner::Null {
            Series::new_null("x".into(), 1)
        } else {
            Series::new("x".into(), [1_i64])
                .cast(&polars_example_dtype(element.class()))
                .expect("an integer casts to the element")
        };
        let one_struct = StructChunked::from_series("".into(), 1, [value].iter())
            .expect("a struct")
            .into_series();
        let list_rows = rows(&lists);
        let built = [
            ("two_list_", Some(list_rows.clone())),
            ("two_array_", Some(rows(&arrays))),
            (
                "two_struct_",
                Some(
                    ListChunked::from_iter([Some(one_struct.clone()), None, Some(one_struct)])
                        .into_series(),
                ),
            ),
            (
                "two_alist_",
                list_rows
                    .cast(&DataType::Array(
                        Box::new(DataType::List(Box::new(polars_example_dtype(
                            element.class(),
                        )))),
                        1,
                    ))
                    .ok(),
            ),
        ];
        for (prefix, series) in built {
            if let Some(series) = series {
                columns.push(
                    series
                        .with_name(depth_two_name(prefix, element).into())
                        .into(),
                );
            }
        }
    }
    columns
}

/// What Polars and the walk say of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// Polars executes the step, or the walk refuses no part of it.
    Accepts,
    /// It is refused, with the words or the rule that refuse it.
    Refuses(String),
    /// The walk does not know.
    NotKnown,
}

fn first_line(text: &impl ToString) -> String {
    text.to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn polars_says(report: &Report) -> Said {
    let step = &report.steps()[0];
    match (step.outcome(), step.rows()) {
        (Outcome::Valid { .. }, StepRows::Counted(_)) => Said::Accepts,
        (Outcome::Valid { .. }, StepRows::Failed(error)) => Said::Refuses(first_line(error)),
        (Outcome::Refused(refusal), _) => Said::Refuses(first_line(refusal)),
        (other, _) => Said::Refuses(format!("{other:?}")),
    }
}

/// The document can stop on an engine guard before Polars evaluates the step.
fn stopped_before_polars(report: &Report) -> bool {
    let step = &report.steps()[0];
    match (step.outcome(), step.rows()) {
        (Outcome::Refused(refusal), _) => matches!(refusal.cause(), RunCause::NotAllowed(_)),
        (Outcome::Valid { .. }, StepRows::NotCounted) => true,
        _ => false,
    }
}

fn walk_says(report: &Report) -> Said {
    let walk = report.steps()[0].walk();
    match (walk.refusal(), walk.not_known()) {
        (Some(refusal), _) => Said::Refuses(match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            _ => first_line(&refusal.refusal().reason()),
        }),
        (None, Some(_)) => Said::NotKnown,
        (None, None) => Said::Accepts,
    }
}

/// What Polars says of the document on a table with no rows, as the tables count a combination.
fn empty_says(document: &Document) -> Said {
    let empty = frame().clear();
    match panics::watch(|| {
        let report = with_engine(|context| {
            document.run_on(
                &inputs(),
                &fixture_engine().working_rows_from_native(empty.clone()),
                context,
            )
        })?;
        if stopped_before_polars(&report) {
            let step = &document.steps()[0];
            let connected = direct::Connected::tables(&table);
            let rows = direct::guarded(step, || {
                direct::collect(step, 0, &empty, connected, usize::MAX)
            });
            return Ok::<_, RunError>(match rows {
                Ok(_) => Said::Accepts,
                Err(reason) => Said::Refuses(reason),
            });
        }
        Ok(polars_says(&report))
    }) {
        Ok(Ok(answer)) => answer,
        Ok(Err(RunError::Engine(error))) => panic!("the in-process run failed: {error}"),
        Ok(Err(error)) => Said::Refuses(first_line(&error)),
        Err(_) => Said::Refuses(POLARS_PANICKED.to_owned()),
    }
}

/// Polars' answer when the walk stops the document before Polars can see the step.
fn direct_answer(
    step: &Step,
    path: &[Segment],
    check_empty: bool,
) -> Result<(Said, Option<Dtype>), String> {
    let connected = direct::Connected::tables(&table);
    let asked = panics::watch(|| {
        direct::guarded(step, || {
            let planned = direct::resolve_schema(step, 0, frame(), connected)
                .ok_or("the direct Polars oracle could not build the step")?;
            let schema = match planned.schema {
                Ok(schema) => schema,
                Err(refusal) => return Ok((Said::Refuses(refusal.reason), None)),
            };
            let rows = match direct::collect(step, 0, frame(), connected, usize::MAX) {
                Ok(rows) => rows,
                Err(reason) => return Ok((Said::Refuses(reason), None)),
            };
            if check_empty {
                if direct::collect(step, 0, &frame().clear(), connected, usize::MAX).is_err() {
                    return Ok((Said::Refuses(NO_ROWS.to_owned()), None));
                }
                if schema_differs(&rows, &schema) {
                    return Ok((
                        Said::Refuses("the schema and the rows differ".to_owned()),
                        None,
                    ));
                }
            }
            let dtype = planned
                .traces
                .iter()
                .find(|trace| trace.location.path() == path)
                .and_then(|trace| match trace.methods.last()? {
                    direct::Said::Dtype(dtype, _, _) => Some(from_polars_dtype(dtype)),
                    _ => None,
                });
            Ok((Said::Accepts, dtype))
        })
    });
    match asked {
        Ok(answer) => answer.map_err(str::to_owned),
        Err(_) => Ok((Said::Refuses(POLARS_PANICKED.to_owned()), None)),
    }
}

/// Whether the rows of a column are of another dtype than the schema says: of another class, or,
/// where the dtype of the rows has no class, as an array of lists has none, another dtype.
fn another_dtype(ran: &Dtype, planned: &Dtype) -> bool {
    ran != planned
        && Representative::of(ran).is_none_or(|class| Representative::of(planned) != Some(class))
}

fn schema_differs(rows: &DataFrame, schema: &Schema) -> bool {
    rows.schema().len() != schema.len()
        || rows
            .schema()
            .iter()
            .zip(schema.iter())
            .any(|((_, ran), (_, planned))| {
                another_dtype(&from_polars_dtype(ran), &from_polars_dtype(planned))
            })
}

fn reported_schema_differs(rows: &DataFrame, schema: &EditorSchema) -> bool {
    let ran = from_polars_schema(rows.schema());
    ran.len() != schema.len()
        || ran
            .iter()
            .zip(schema.iter())
            .any(|(ran, planned)| another_dtype(ran.dtype(), planned.dtype()))
}

// ---------------------------------------------------------------------------
// The documents

/// What a method follows: the column, its first value or a count of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Receiver {
    #[default]
    Column,
    Scalar,
    Count,
    /// The first row of the column, which a table with no rows gives no value for and which is no
    /// null where the table has rows.
    FirstRow,
}

impl Receiver {
    const ALL: [Self; 3] = [Self::Column, Self::Scalar, Self::Count];

    fn methods(self) -> Vec<Value> {
        match self {
            Self::Column => Vec::new(),
            Self::Scalar => vec![call("Expr.first", json!({}))],
            Self::Count => vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
            Self::FirstRow => vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
        }
    }
}

/// Where the expression under test stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Context {
    #[default]
    Select,
    WithColumns,
    FilterContinued,
    FilterEnds,
    Sort,
    JoinKey,
    Window,
    WindowThatJoins,
    ShiftFill,
    PivotAggregate,
}

impl Context {
    const ALL: [Self; 10] = [
        Self::Select,
        Self::WithColumns,
        Self::FilterContinued,
        Self::FilterEnds,
        Self::Sort,
        Self::JoinKey,
        Self::Window,
        Self::WindowThatJoins,
        Self::ShiftFill,
        Self::PivotAggregate,
    ];
}

/// The methods of the expression: the receiver's, the method, and what the context needs after it.
fn methods_of(receiver: Receiver, entry: &str, arguments: &Value, context: Context) -> Vec<Value> {
    let mut methods = receiver.methods();
    methods.push(call(entry, arguments.clone()));
    match context {
        Context::FilterContinued => methods.push(call("Expr.is_not_null", json!({}))),
        Context::JoinKey => {
            methods.push(call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } })))
        }
        Context::Window => methods.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![field("k")]) }),
        )),
        Context::WindowThatJoins => methods.push(call(
            "Expr.over",
            json!({
                "partition_by": many(vec![field("k")]),
                "mapping_strategy": { "choice": "join" },
            }),
        )),
        Context::PivotAggregate => methods.push(call("Expr.first", json!({}))),
        _ => {}
    }
    methods
}

/// The step that holds the expression, and the way from the step to the expression.
fn step_of(context: Context, column: &str, methods: Vec<Value>) -> (Value, Vec<Segment>) {
    let held = || expression_from(col_call(column), methods.clone());
    let item = |parameter: &str| vec![Segment::Parameter(parameter.to_owned()), Segment::Item(0)];
    match context {
        Context::Select => (
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![held()]) }),
            ),
            item("exprs"),
        ),
        Context::WithColumns => (
            step(
                "s",
                "LazyFrame.with_columns",
                json!({ "named_exprs": named(vec![("out", held())]) }),
            ),
            vec![
                Segment::Parameter("named_exprs".to_owned()),
                Segment::Item(0),
            ],
        ),
        Context::FilterContinued | Context::FilterEnds => (
            step(
                "s",
                "LazyFrame.filter",
                json!({ "predicates": many(vec![held()]) }),
            ),
            item("predicates"),
        ),
        Context::Sort => (
            step("s", "LazyFrame.sort", json!({ "by": many(vec![held()]) })),
            item("by"),
        ),
        Context::JoinKey => (
            step(
                "s",
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![held()]),
                    "right_on": many(vec![field("rk")]),
                }),
            ),
            item("left_on"),
        ),
        Context::Window | Context::WindowThatJoins => (
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![held()]) }),
            ),
            item("exprs"),
        ),
        Context::ShiftFill => (
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression_from(
                    col_call("a"),
                    vec![call("Expr.shift", json!({ "fill_value": held() }))],
                )]) }),
            ),
            vec![
                Segment::Parameter("exprs".to_owned()),
                Segment::Item(0),
                Segment::Method(0),
                Segment::Parameter("fill_value".to_owned()),
            ],
        ),
        Context::PivotAggregate => (
            step(
                "s",
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["g"] },
                    "on_columns": { "table": "on_g" },
                    "index": { "columns": ["k"] },
                    "values": { "columns": [column] },
                    "aggregate_function": expression_from(
                        call("polars.element", json!({})),
                        methods,
                    ),
                }),
            ),
            vec![Segment::Parameter("aggregate_function".to_owned())],
        ),
    }
}

/// One document of the sweep: where it stands, what it holds, and the string to say so.
#[derive(Default)]
struct Case {
    context: Context,
    column: String,
    receiver: Receiver,
    entry: &'static str,
    arguments: Value,
}

impl Case {
    fn document(&self) -> (Value, Vec<Segment>) {
        let methods = methods_of(self.receiver, self.entry, &self.arguments, self.context);
        step_of(self.context, &self.column, methods)
    }
}

/// What Polars and the walk say of one case, and the dtype and the number of values each gives
/// at the end of the expression, in a `select`.
struct Found {
    polars: Said,
    /// Whether Polars accepted the document at the schema, where it then panicked on the rows or
    /// failed on a table with no rows: what its schema says is held to the walk's whatever the
    /// rows do.
    schema_accepted_before_a_panic: bool,
    walk: Said,
    /// Why the walk does not know, where it does not.
    walk_unknown: Option<String>,
    polars_dtype: Option<Dtype>,
    polars_values: Option<usize>,
    walked: Option<After>,
    /// The dtype the walk writes for the result of the last call.
    walked_name: Option<String>,
    /// How many values the walk says the expression gives, where it says.
    walked_count: Option<Count>,
}

fn ask(case: &Case) -> Result<Found, String> {
    let (value, path) = case.document();
    let document = Document::read(&document(vec![value]), asked_policy())
        .map_err(|error| format!("unreadable: {error}"))?;
    // A panic of Polars' is a refusal at execution, as the tables count it.
    let (report, panicked) = match panics::watch(|| {
        with_engine(|context| {
            document.run_on(
                &inputs(),
                &fixture_engine().working_rows_from_native(frame().clone()),
                context,
            )
        })
    }) {
        Ok(report) => (report, false),
        Err(_) => (
            with_engine(|context| {
                document.run_frame(
                    &inputs(),
                    &fixture_engine().frame_from_lazy(frame().clone().lazy()),
                    context,
                )
            }),
            true,
        ),
    };
    let report = match report {
        Ok(report) => report,
        Err(RunError::Engine(error)) => panic!("the in-process run failed: {error}"),
        Err(error) => return Err(format!("no schema: {error}")),
    };
    let walk = walk_says(&report);
    let walk_unknown = report.steps()[0].walk().not_known().map(str::to_owned);
    if !panicked && stopped_before_polars(&report) {
        let (polars, polars_dtype) = direct_answer(&document.steps()[0], &path, true)?;
        return Ok(Found {
            polars,
            schema_accepted_before_a_panic: false,
            walk,
            walk_unknown,
            polars_dtype,
            polars_values: None,
            walked: None,
            walked_name: None,
            walked_count: None,
        });
    }
    // The outcome of schema resolution on its own. Where the execution panics, the report is that
    // of the lazy frame, which holds the schema alone. Where the execution on a table of zero
    // rows panics, the report is that of the sample's rows. Either way, Polars gave its schema
    // before the execution failed.
    let schema_accepted = matches!(report.steps()[0].outcome(), Outcome::Valid { .. });
    let mut polars = if panicked {
        Said::Refuses(POLARS_PANICKED.to_owned())
    } else {
        polars_says(&report)
    };
    let mut schema_accepted_before_a_panic = panicked && schema_accepted;
    if polars == Said::Accepts && empty_says(&document) != Said::Accepts {
        polars = Said::Refuses(NO_ROWS.to_owned());
        schema_accepted_before_a_panic = schema_accepted;
    }
    // What the rows give, which the tables count as the dtype when the schema and the rows agree in
    // class, as Polars gives `std` of a list of strings the schema of the strings and a float.
    let rows = (polars == Said::Accepts)
        .then(|| {
            let rows = panics::watch(|| {
                with_engine(|context| {
                    document.rows(
                        &inputs(),
                        &fixture_engine().working_rows_from_native(frame().clone()),
                        &StepId::new("s").expect("an identifier"),
                        10,
                        context,
                    )
                })
            });
            match rows {
                Ok(Ok(rows)) => Some(rows),
                Ok(Err(RowsError::Engine(error))) => panic!("the in-process rows failed: {error}"),
                _ => None,
            }
        })
        .flatten();
    if let (Some(rows), Some(schema)) = (&rows, report.steps()[0].schema())
        && reported_schema_differs(
            fixture_engine()
                .working_rows_native(rows)
                .expect("the fixture rows"),
            schema,
        )
    {
        polars = Said::Refuses("the schema and the rows differ".to_owned());
    }
    let expression = report.steps()[0]
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path);
    let polars_dtype = expression.and_then(|expression| match expression.methods().last()? {
        Resolution::Dtype(dtype) => Some(dtype.clone()),
        _ => None,
    });
    let walked = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .and_then(|expression| expression.insertion_points().last().copied().flatten())
        .map(|context| context.after());
    let walked_count = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .and_then(|expression| expression.count());
    let walked_name = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .and_then(|expression| expression.calls().last()?.verdict()?.allowance())
        .and_then(|allowance| allowance.result().map(ToString::to_string));
    let polars_values = (case.context == Context::Select)
        .then(|| {
            rows.as_ref().map(|rows| {
                fixture_engine()
                    .working_rows_native(rows)
                    .expect("the fixture rows")
                    .height()
            })
        })
        .flatten();
    Ok(Found {
        polars,
        schema_accepted_before_a_panic,
        walk,
        walk_unknown,
        polars_dtype,
        polars_values,
        walked,
        walked_name,
        walked_count,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Agrees,
    Unreadable,
    Panics,
    WalkRefusesOnly,
    PolarsRefusesOnly,
    Unknown,
    Width,
    Dtype,
    Count,
    Shape,
    /// The worker does not say of the document what the engine says in this process.
    WorkerDiffers,
    /// The worker answered that Polars panicked on the document.
    PolarsPanicked,
    /// The worker ended on the document.
    WorkerEnded,
    /// The worker did not answer the document in time.
    NotAnswered,
}

impl From<Difference> for Verdict {
    fn from(difference: Difference) -> Self {
        match difference {
            Difference::Differs(said) => Self(Kind::WorkerDiffers, said),
            Difference::Panicked(said) => Self(Kind::PolarsPanicked, said),
            Difference::Ended(said) => Self(Kind::WorkerEnded, said),
            Difference::NotAnswered(said) => Self(Kind::NotAnswered, said),
        }
    }
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::Agrees,
        Self::Unreadable,
        Self::Panics,
        Self::WalkRefusesOnly,
        Self::PolarsRefusesOnly,
        Self::Unknown,
        Self::Width,
        Self::Dtype,
        Self::Count,
        Self::Shape,
        Self::WorkerDiffers,
        Self::PolarsPanicked,
        Self::WorkerEnded,
        Self::NotAnswered,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agrees => "agrees",
            Self::Unreadable => "unreadable",
            Self::Panics => "panicked",
            Self::WalkRefusesOnly => "only the walk refuses",
            Self::PolarsRefusesOnly => "only Polars refuses",
            Self::Unknown => "the walk does not know",
            Self::Width => "array widths differ",
            Self::Dtype => "dtypes differ",
            Self::Count => "counts differ",
            Self::Shape => "result lengths differ",
            Self::WorkerDiffers => "the worker differs",
            Self::PolarsPanicked => "Polars panicked",
            Self::WorkerEnded => "the worker ended",
            Self::NotAnswered => "Polars did not answer",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Agrees
    }

    fn is_judged(self) -> bool {
        self != Self::Unreadable
    }
}

#[derive(Clone)]
struct Verdict(Kind, String);

impl Verdict {
    fn agrees() -> Self {
        Self(Kind::Agrees, String::new())
    }
}

impl grid::Outcome for Verdict {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// What Polars said where the rows ran and it panicked, which reached the caller of the run.
const POLARS_PANICKED: &str = "Polars panicked";

/// What the judge says of a document that fails on a table with no rows, as the tables count it.
const NO_ROWS: &str = "the table with no rows";

/// The tables the documents of the sweep connect, as the worker is given them.
fn connected() -> Connections {
    Connections::new()
        .table(
            "other",
            df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3]).expect("the other table"),
        )
        .table("on_g", df!("g" => ["x", "y"]).expect("the values"))
}

/// What the worker, which the run may ask of a document of the sweep, says of it, held to what the
/// engine says in this process. A document Polars panicked on in this process is given to it alone.
fn with_worker(value: Value, crashed: bool, judged: Judged<Verdict>) -> Judged<Verdict> {
    let Ok(document) = Document::read(&document(vec![value]), asked_policy()) else {
        return judged;
    };
    let case = WorkerCase {
        document,
        working: frame().clone(),
        connections: connected(),
    };
    parity::second_judge(&case, Depth::Execution, crashed).apply(judged, Verdict::from)
}

fn judge_namespace(case: &Case) -> Judged<Verdict> {
    // The asks of Polars inside `ask` are watched one by one; this catches what the judge itself
    // panics on, which no ask of Polars is.
    let (verdict, crashed) =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ask(case))) {
            Ok(Ok(found)) => {
                let crashed = found.polars == Said::Refuses(POLARS_PANICKED.to_owned());
                (compare_namespace(case, &found), crashed)
            }
            Ok(Err(error)) => (Verdict(Kind::Unreadable, error), false),
            Err(_) => (
                Verdict(Kind::Panics, "the namespace judge panicked".to_owned()),
                true,
            ),
        };
    if verdict.0 == Kind::Unreadable {
        return Judged::new(verdict);
    }
    with_worker(case.document().0, crashed, Judged::new(verdict))
}

/// Where the dtype the walk writes for the result of a call, and its width where it is an array,
/// differ from the schema Polars gives it, in the contexts that show it.
fn schema_difference(case: &Case, said: &Found) -> Option<Verdict> {
    if !matches!(
        case.context,
        Context::Select | Context::Window | Context::WindowThatJoins
    ) {
        return None;
    }
    let dtype = said.polars_dtype.as_ref().and_then(Representative::of);
    let walked_class = match said.walked {
        Some(After::Value { dtype, .. }) => Some(dtype),
        _ => None,
    };
    // An array is written with its own width, which may differ from the width measured.
    if matches!(said.polars_dtype, Some(Dtype::Array(..)))
        && said.walked_name.is_some()
        && said.walked_name.as_deref() != said.polars_dtype.as_ref().map(dtype_name).as_deref()
    {
        return Some(Verdict(
            Kind::Width,
            format!(
                "Polars gives {:?}, the walk writes {:?}",
                said.polars_dtype, said.walked_name
            ),
        ));
    }
    // What the walk does not know after a window of a scalar that joins is no claim.
    let silent = case.context != Context::Select && walked_class.is_none() && dtype.is_some();
    (!silent && walked_class != dtype).then(|| {
        Verdict(
            Kind::Dtype,
            format!(
                "Polars gives {:?}, the walk {walked_class:?}",
                said.polars_dtype
            ),
        )
    })
}

fn compare_namespace(case: &Case, said: &Found) -> Verdict {
    // Where Polars panicked on the rows after it accepted the document at the schema, the walk's
    // dtype and width are still held to the schema, as a slice of the rows of an array that holds a
    // null panics and makes the dtype nonetheless.
    if said.schema_accepted_before_a_panic
        && said.walk == Said::Accepts
        && let Some(difference) = schema_difference(case, said)
    {
        return difference;
    }
    match (&said.polars, &said.walk) {
        (_, Said::NotKnown) => {
            return Verdict(
                Kind::Unknown,
                format!(
                    "Polars {:?}, the walk does not know: {}",
                    said.polars,
                    said.walk_unknown.as_deref().unwrap_or("why")
                ),
            );
        }
        (Said::Accepts, Said::Refuses(reason)) => {
            return Verdict(Kind::WalkRefusesOnly, reason.clone());
        }
        (Said::Refuses(reason), Said::Accepts) => {
            return Verdict(Kind::PolarsRefusesOnly, reason.clone());
        }
        _ => {}
    }
    if said.polars != Said::Accepts {
        return Verdict::agrees();
    }
    if let Some(difference) = schema_difference(case, said) {
        return difference;
    }
    if case.context == Context::Select {
        let walked_shape = match said.walked {
            Some(After::Value {
                result_length: shape,
                ..
            }) => Some(shape),
            _ => None,
        };
        // A method that gives the elements of what it follows gives the values the data decide,
        // however many values it follows and whatever the first rows of them are: the walk says a
        // count it does not know, and Polars' height, which is the rows by chance on a table of
        // three, says no other. Where it follows a column that is no list or array Polars gives the
        // column as it is, and the walk says what it follows, as it does of a method that keeps the
        // count: the comparison below.
        let follows_a_flat_column =
            case.entry == "Expr.list.explode" && FLAT_COLUMNS.contains(&case.column.as_str());
        if !follows_a_flat_column
            && dageist_catalog::entry(case.entry)
                .is_some_and(|entry| dageist_catalog::Counting::of(entry, &[]).is_some())
        {
            return if walked_shape == Some(ResultLength::Counted)
                && said.walked_count == Some(Count::NotKnown)
            {
                Verdict::agrees()
            } else {
                Verdict(
                    Kind::Count,
                    format!(
                        "a counted method gives a count not known, the walk says {walked_shape:?} \
                         and {:?}",
                        said.walked_count
                    ),
                )
            };
        }
        // The first rows of a column are at most that many values, which the walk says as a count.
        let at_most = match case.receiver {
            Receiver::Count => Some(2),
            Receiver::FirstRow => Some(1),
            Receiver::Column | Receiver::Scalar => None,
        };
        // A height past the first rows is no count of them, so it is a difference in result length.
        let polars_shape = said.polars_values.map(|height| match (height, at_most) {
            (height, Some(most)) if u64::try_from(height).is_ok_and(|height| height <= most) => {
                ResultLength::Counted
            }
            (1, _) => ResultLength::Scalar,
            (3, _) => ResultLength::FrameLength,
            _ => ResultLength::Counted,
        });
        if let Some(most) = at_most
            && said.walked_count != Some(Count::AtMost(most))
        {
            return Verdict(
                Kind::Count,
                format!(
                    "the first rows give at most {most}, the walk says {:?}",
                    said.walked_count
                ),
            );
        }
        if let (Some(polars), Some(walked)) = (polars_shape, walked_shape)
            && polars != walked
        {
            return Verdict(
                Kind::Shape,
                format!("Polars gives {polars:?}, the walk {walked:?}"),
            );
        }
    }
    Verdict::agrees()
}

fn namespace_grid(name: &'static str, contexts: &[Context], columns: Vec<String>) -> Grid<Case> {
    Grid::<Case>::new(name)
        .axis(
            Choices::of(
                "context",
                contexts
                    .iter()
                    .map(|context| (format!("{context:?}"), *context)),
            ),
            |case, context| case.context = *context,
        )
        .axis(
            Choices::of(
                "column",
                columns.into_iter().map(|column| (column.clone(), column)),
            ),
            |case, column| case.column.clone_from(column),
        )
        .axis(
            Choices::of(
                "receiver",
                Receiver::ALL.map(|receiver| (format!("{receiver:?}"), receiver)),
            ),
            |case, receiver| case.receiver = *receiver,
        )
        .axis(namespace_calls(), |case, (entry, arguments)| {
            case.entry = entry;
            case.arguments.clone_from(arguments);
        })
}

#[test]
fn each_method_on_each_class_is_what_polars_says_in_a_select() {
    let mut columns: Vec<String> = Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
        .map(column_of)
        .collect();
    columns.extend(["empty_lists", WIDE].map(str::to_owned));
    columns.extend(FLAT_COLUMNS.map(str::to_owned));
    columns.extend(BEYOND.map(str::to_owned));
    let known = [
        Known::new(
            Kind::Unknown,
            Pattern::new().one_of("column", BEYOND),
            "the walk has no measured class for a list of lists, arrays or structs",
        ),
        known_the_values_of_a_sub_list(),
    ];
    namespace_grid(
        "list-and-array-methods-in-select",
        &[Context::Select],
        columns,
    )
    .judge(judge_namespace)
    .assert_agree(&known, 8_874);
}

/// What the rows decide of `list.item`.
fn known_the_values_of_a_sub_list() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("method", "list.item {}"),
        "the rows decide how many values a sub-list holds, which the walk leaves to Polars: Polars \
         refuses `list.item` of a sub-list of no value or of more than one at execution",
    )
    .saying("aggregation 'item' expected a single value, got")
}

fn known_outside_select() -> Vec<Known<Kind>> {
    const EXTREMES: [&str; 4] = [
        "list.first {}",
        "list.last {}",
        "list.min {}",
        "list.max {}",
    ];
    let mut known =
        vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "Sort").is("receiver", "Scalar"),
            "Polars drops a scalar sort key without evaluating it, and the walk checks the key",
        )
        .saying_one_of(&[
            "expected Array datatype for array operation",
            "expected List data type for list operation",
            "invalid series dtype: expected `List`",
            "summing array with dtype:",
            "element-dtype-is-implemented",
            "View to Boolean not supported",
            "`sum` operation not supported for dtype `str`",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "JoinKey")
                .is("column", column_of(Representative::List(Inner::String)))
                .one_of("receiver", ["Column", "Scalar"])
                .one_of("method", EXTREMES),
            "the sampled numeric strings cast to the join key's integer dtype; the duration string \
             used to measure the table does not",
        )
        .saying("conversion from `str`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "ShiftFill")
                .is("column", column_of(Representative::List(Inner::Null)))
                .is("receiver", "Scalar")
                .one_of("method", EXTREMES.into_iter().chain(["list.sum {}"])),
            "the sampled scalar fill is already null, while the integer stand-in for a Null value \
             used to measure the table cannot cast to Null",
        )
        .saying("conversion from `i64` to `null`"),
    ];
    // The elements of the lists and arrays of the sample, or of the first of them or of one, which
    // Polars takes where they are one value, or as many as the rows, as the sample's lists and
    // arrays make them with the Boolean parameters a cell sets.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("method", ["list.explode", "arr.explode"]),
            "with the Boolean parameters the cell sets, the elements of the sample's lists and \
             arrays, or those of their first values or of one, are one value, or as many as the \
             rows. Polars takes them where it needs one value or the rows. The walk says a count \
             that the data decide and refuses them there: stricter by design, on a sample whose \
             counts are its rows' by chance (#232)",
        )
        .saying_one_of(&[
            "cannot end in",
            "values-meet-in-count",
            "window-input-is-not-counted",
        ]),
    );
    known.push(known_the_values_of_a_sub_list());
    let list_statistics = ["list.std ", "list.var "];
    let contexts = ["FilterContinued", "JoinKey", "ShiftFill", "Sort"];
    for (class, methods, contexts, refusal) in [
        (
            Representative::List(Inner::String),
            &list_statistics[..],
            &["FilterContinued", "JoinKey", "Sort"][..],
            "the schema says String and the rows give Float64",
        ),
        (
            Representative::List(Inner::Null),
            &list_statistics[..],
            &contexts[..],
            "the schema says Null and the rows give Float64",
        ),
        (
            Representative::Array(Inner::Date),
            &["arr.mean ", "arr.median ", "arr.std ", "arr.var "][..],
            &contexts[..],
            "the schema says Datetime(us) and the rows give Float64",
        ),
    ] {
        known.push(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", contexts)
                    .is("column", column_of(class))
                    .one_of("receiver", ["Column", "Scalar"])
                    .contains_one_of("method", methods),
                "the aggregate's schema dtype differs from its row dtype; the enclosing step \
                 hides the difference, and the walk keeps the table's refusal",
            )
            .saying(refusal),
        );
    }
    known
}

#[test]
fn each_method_is_what_polars_says_in_each_context() {
    let contexts: Vec<_> = Context::ALL
        .into_iter()
        .filter(|context| *context != Context::Select)
        .collect();
    namespace_grid(
        "list-and-array-methods-outside-select",
        &contexts,
        sampled(),
    )
    .judge(judge_namespace)
    .assert_agree(&known_outside_select(), 14_094);
}

#[derive(Debug, Clone, Copy, Default)]
enum Width {
    #[default]
    Two,
    Three,
}

impl Width {
    fn column(self) -> String {
        match self {
            Self::Two => column_of(Representative::Array(Inner::Int64)),
            Self::Three => WIDE.to_owned(),
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Two => Self::Three,
            Self::Three => Self::Two,
        }
    }
}

#[derive(Clone)]
struct WidthCall {
    entry: &'static dageist_catalog::Entry,
    expressions: Vec<&'static dageist_catalog::Parameter>,
}

impl WidthCall {
    fn methods(&self, other: &str) -> Vec<Value> {
        let mut arguments = serde_json::Map::new();
        for parameter in self.entry.parameters().iter().filter(|parameter| {
            parameter.is_needed() && matches!(parameter.kind(), dageist_catalog::Kind::Dtype)
        }) {
            arguments.insert(parameter.name().to_owned(), json!({ "dtype": "Int64" }));
        }
        for parameter in &self.expressions {
            let value = if parameter.shape() == dageist_catalog::Shape::Many {
                many(vec![field(other)])
            } else {
                field(other)
            };
            arguments.insert(parameter.name().to_owned(), value);
        }
        vec![call(self.entry.id().as_str(), Value::Object(arguments))]
    }
}

fn width_calls() -> Choices<WidthCall> {
    let entries = axes::entries("entry", dageist_catalog::Applies::Expression);
    let mut choices = Choices::new("call");
    for (id, &entry) in entries.iter() {
        let expressions: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
            .collect();
        let needs_more = entry.parameters().iter().any(|parameter| {
            parameter.is_needed()
                && !matches!(
                    parameter.kind(),
                    dageist_catalog::Kind::Expression(_) | dageist_catalog::Kind::Dtype
                )
        });
        if expressions.is_empty() {
            choices =
                choices.leave_out(id, "the call has no expression argument for another array");
            continue;
        }
        if needs_more {
            choices = choices.leave_out(id, "the call needs more than expressions and dtypes");
            continue;
        }

        // Give all required expressions together, or each optional expression on its own.
        let needed: Vec<_> = expressions
            .iter()
            .copied()
            .filter(|parameter| parameter.is_needed())
            .collect();
        let sets = if needed.is_empty() {
            expressions
                .into_iter()
                .map(|parameter| vec![parameter])
                .collect()
        } else {
            vec![needed]
        };
        for expressions in sets {
            let arguments = expressions
                .iter()
                .map(|parameter| parameter.name())
                .collect::<Vec<_>>()
                .join(", ");
            choices = choices.with(
                format!("{id} {arguments}"),
                WidthCall { entry, expressions },
            );
        }
    }
    choices
}

#[derive(Default)]
struct WidthPoint {
    receiver: Width,
    call: Option<WidthCall>,
}

fn polars_and_walk_say(
    column: &str,
    methods: Vec<Value>,
) -> Result<(Said, Said, Option<Dtype>), String> {
    let (value, path) = step_of(Context::Select, column, methods);
    let document = Document::read(&document(vec![value]), asked_policy())
        .map_err(|error| error.to_string())?;
    let ran = panics::watch(|| {
        with_engine(|context| {
            document.run_on(
                &inputs(),
                &fixture_engine().working_rows_from_native(frame().clone()),
                context,
            )
        })
    });
    let report = match ran {
        Ok(Ok(report)) => report,
        Ok(Err(RunError::Engine(error))) => panic!("the in-process run failed: {error}"),
        _ => {
            return Ok((
                Said::Refuses(POLARS_PANICKED.to_owned()),
                Said::NotKnown,
                None,
            ));
        }
    };
    let walk = walk_says(&report);
    if stopped_before_polars(&report) {
        let (polars, dtype) = direct_answer(&document.steps()[0], &path, false)?;
        return Ok((polars, walk, dtype));
    }
    let given = report.steps()[0]
        .expressions()
        .iter()
        .find(|traced| traced.location().path() == path)
        .and_then(|traced| match traced.methods().last()? {
            Resolution::Dtype(dtype) => Some(dtype.clone()),
            _ => None,
        });
    Ok((polars_says(&report), walk, given))
}

fn judge_width(point: &WidthPoint) -> Judged<Verdict> {
    let call = point.call.as_ref().expect("a catalogue call");
    let receiver = point.receiver.column();
    let other = point.receiver.other().column();
    let same = polars_and_walk_say(&receiver, call.methods(&receiver));
    let mixed = polars_and_walk_say(&receiver, call.methods(&other));
    let ((alike, _, _), (met, walked, given)) = match (same, mixed) {
        (Ok(same), Ok(mixed)) => (same, mixed),
        (Err(error), _) | (_, Err(error)) => {
            return Judged::new(Verdict(Kind::Unreadable, error));
        }
    };
    let verdict = match (&alike, &met, &walked) {
        (Said::Accepts, Said::Refuses(reason), Said::Accepts | Said::NotKnown) => {
            Verdict(Kind::PolarsRefusesOnly, reason.clone())
        }
        (_, Said::Accepts, Said::Refuses(reason)) if matches!(given, Some(Dtype::Array(..))) => {
            Verdict(
                Kind::WalkRefusesOnly,
                format!("the walk refuses {reason}, Polars gives {given:?}"),
            )
        }
        _ => Verdict::agrees(),
    };
    let crashed = met == Said::Refuses(POLARS_PANICKED.to_owned());
    with_worker(
        step_of(Context::Select, &receiver, call.methods(&other)).0,
        crashed,
        Judged::new(verdict),
    )
}

#[test]
fn every_call_that_takes_arrays_of_two_widths_is_what_polars_says() {
    Grid::<WidthPoint>::new("mixed-array-widths")
        .axis(width_calls(), |point, call| point.call = Some(call.clone()))
        .axis(
            Choices::of(
                "receiver-width",
                [("two", Width::Two), ("three", Width::Three)],
            ),
            |point, receiver| point.receiver = *receiver,
        )
        .judge(judge_width)
        .assert_agree(&[], 142);
}

// ---------------------------------------------------------------------------
// The methods that take a value, an index, a count or a separator

/// Whether a parameter is one these grids give a value to: an expression, a parameter that must be
/// given, or a count of rows, which the sweep of the methods that take none leaves alone. The
/// options, Boolean parameters and choices, and `ddof`, are that sweep's.
fn is_given(parameter: &Parameter) -> bool {
    matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
        || parameter.is_needed()
        || parameter.name() == "n"
}

/// Whether a method of lists or arrays takes a value, an index, a count or a separator.
fn takes_a_value(entry: &Entry) -> bool {
    entry.parameters().iter().any(is_given)
}

/// What a parameter is about, which decides what a cell gives it besides the way it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    /// The element the method looks for in each sub-list or sub-array, which is of its inner
    /// dtype.
    Elements,
    /// An index or a count of elements: an integer.
    IndexOrCount,
    /// What is put between the elements joined: a string.
    String,
    /// An integer literal, which is no expression and no column.
    Integer,
}

/// What a parameter is about, from its parameter kind and its name in Python.
fn need_of(parameter: &Parameter) -> Need {
    if matches!(parameter.kind(), dageist_catalog::Kind::Value(_)) {
        return Need::Integer;
    }
    match parameter.name() {
        "item" | "element" => Need::Elements,
        "separator" => Need::String,
        _ => Need::IndexOrCount,
    }
}

/// The options a method is given besides what a cell varies, as the setting of the cell.
fn option_arguments(setting: &axes::Setting, entry: &Entry) -> Value {
    let options: serde_json::Map<String, Value> = entry
        .parameters()
        .iter()
        .filter(|parameter| {
            matches!(
                parameter.kind(),
                dageist_catalog::Kind::Boolean | dageist_catalog::Kind::Choice(_)
            )
        })
        .filter_map(|parameter| {
            setting
                .arguments
                .get(parameter.name())
                .map(|value| (parameter.name().to_owned(), value.clone()))
        })
        .collect();
    Value::Object(options)
}

/// Why each item of the inventory of a list or an array namespace, which these grids do not cross,
/// is left out: what the catalogue does not hold, and the methods that take another list, which the
/// grids of `list_pairs` hold.
const SET_ASIDE: [(&str, &str); 16] = [
    (
        "Expr.list.agg",
        "it takes a body whose element() is one sub-list's elements, a position no table is \
         measured in",
    ),
    (
        "Expr.list.eval",
        "it takes a body whose element() is one sub-list's elements: the grids of `list_bodies` \
         cross the forms of its body",
    ),
    (
        "Expr.list.filter",
        "it takes a body whose element() is one sub-list's elements, a position no table is \
         measured in",
    ),
    (
        "Expr.arr.agg",
        "it takes a body whose element() is one sub-array's elements, a position no table is \
         measured in",
    ),
    (
        "Expr.arr.eval",
        "it takes a body whose element() is one sub-array's elements, a position no table is \
         measured in",
    ),
    (
        "Expr.list.sample",
        "its count and its fraction, with and without replacement, are crossed by `samples.rs`, \
         which holds the size of a sample with replacement to what a cell asks of Polars; this \
         grid crosses every setting with the literal edges, a Boolean set beside a count of \
         4294967295, and would ask Polars for a sample of billions of values",
    ),
    ("Expr.list.to_map", "it gives a dtype that is no class"),
    (
        "Expr.list.concat",
        "it takes another list, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.list.gather",
        "it takes a list of indices, which the grids of `list_pairs` cross with every class, form \
         and context",
    ),
    (
        "Expr.list.set_union",
        "it takes another list, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.list.set_difference",
        "it takes another list, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.list.set_intersection",
        "it takes another list, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.list.set_symmetric_difference",
        "it takes another list, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.arr.dot",
        "it takes another array, which the grids of `list_pairs` cross with every class, form and \
         context",
    ),
    (
        "Expr.list.to_struct",
        "the struct casts introduce field names, outside the method set",
    ),
    (
        "Expr.arr.to_struct",
        "the struct casts introduce field names, outside the method set",
    ),
];

/// What a cell calls: a parameter of a method of lists or arrays, with the options set, or an item
/// of the inventory that the catalogue does not hold.
#[derive(Clone)]
enum ValueCall {
    Parameter {
        entry: &'static Entry,
        parameter: &'static Parameter,
        options: Value,
    },
    NotCatalogued(&'static str),
}

/// Whether `id` is an item of the list or the array namespace.
fn is_of_lists(id: &str) -> bool {
    id.starts_with("Expr.list.") || id.starts_with("Expr.arr.")
}

/// The parameters of the methods of the list and array namespaces that take a value, each with the
/// options set one at a time, and every item of those namespaces in the inventory that the
/// catalogue does not hold, so that a method the catalogue lacks is a cell that fails. `wanted`
/// says which parameters the axis keeps: those that take an integer literal, or the rest.
fn value_calls(wanted: impl Fn(Need) -> bool) -> Choices<ValueCall> {
    let mut choices = Choices::new("call");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
        .filter(|entry| is_of_lists(entry.id().as_str()))
    {
        let id = entry.id().as_str();
        if let Some((_, why)) = SET_ASIDE.iter().find(|(set_aside, _)| *set_aside == id) {
            choices = choices.leave_out(id, *why);
            continue;
        }
        if !takes_a_value(entry) {
            choices = choices.leave_out(
                id,
                "it takes no value, index, count or separator: the sweep of the methods that take \
                 none holds it",
            );
            continue;
        }
        let settings = axes::settings(entry, None).expect("a method of lists or arrays");
        for parameter in entry
            .parameters()
            .iter()
            .filter(|parameter| is_given(parameter))
        {
            if !wanted(need_of(parameter)) {
                continue;
            }
            // A setting that sets the parameter a cell varies is the cell's own value for it,
            // which the grid crosses by its axes and no setting leaves to it.
            let own = format!("{} ", parameter.name());
            for setting in settings
                .iter()
                .filter(|setting| !setting.label.starts_with(&own))
            {
                let label = format!("{id}({}) {}", parameter.name(), setting.label);
                choices = choices.with(
                    label,
                    ValueCall::Parameter {
                        entry,
                        parameter,
                        options: option_arguments(setting, entry),
                    },
                );
            }
        }
    }
    for item in dageist_catalog::left_out()
        .iter()
        .filter(|item| is_of_lists(item.id()))
    {
        let set_aside = SET_ASIDE.iter().find(|(id, _)| *id == item.id());
        choices = match (item.reason(), set_aside) {
            (_, Some((_, why))) => choices.leave_out(item.id(), *why),
            (LeftOutReason::NotYetCatalogued, None) => {
                choices.with(item.id(), ValueCall::NotCatalogued(item.id()))
            }
            (_, None) => choices.leave_out(
                item.id(),
                "the catalogue never offers it: it is Python's own syntax for a method that has \
                 its own entry",
            ),
        };
    }
    choices
}

/// How the parameter a cell varies is given.
#[derive(Debug, Clone)]
enum Given {
    /// It is left to its default.
    Omitted,
    /// The literal the cell crosses: a value, and the dtype it is given where it is one.
    Literal,
    /// A literal of the inner dtype of the lists.
    OfTheElement,
    /// A column of the table.
    Column,
    /// The first value of a column.
    Scalar,
    /// A count of the values of a column: the first two.
    Count,
    /// A column of structs, which is no index.
    Struct,
    /// A calculation of two numeric literals, by the method of the operator that makes it.
    Calculation(&'static str),
    /// A numeric literal cast to the dtype named.
    Cast(&'static str),
    /// The difference of two numeric literals, the second taken from the first.
    Difference(i64, i64),
}

impl Given {
    /// What the axis of the ways to give a parameter calls it.
    fn label(&self) -> String {
        match self {
            Self::Omitted => "left to its default".to_owned(),
            Self::Literal => "a literal".to_owned(),
            Self::OfTheElement => "a literal of the element's dtype".to_owned(),
            Self::Column => "a column".to_owned(),
            Self::Scalar => "the first value of a column".to_owned(),
            Self::Count => "a count of a column".to_owned(),
            Self::Struct => "a column of structs".to_owned(),
            Self::Calculation(operator) => format!("a calculation, {operator}"),
            Self::Cast(dtype) => format!("a cast to {dtype}"),
            Self::Difference(left, right) => format!("the difference {left} - {right}"),
        }
    }
}

/// The operators that make a calculation of two numeric literals: the arithmetic, the comparisons
/// and the power, whose names the catalogue gives.
const CALCULATIONS: [&str; 8] = [
    "Expr.add",
    "Expr.sub",
    "Expr.mul",
    "Expr.floordiv",
    "Expr.mod",
    "Expr.pow",
    "Expr.eq",
    "Expr.lt",
];

/// The dtypes a numeric literal is cast to where it stands as an index or a count: each integer
/// class's edges, a float, a string and a Boolean.
const CASTS: [&str; 6] = ["Int8", "Int64", "UInt32", "Float64", "String", "Boolean"];

/// The differences of two numeric literals that stand as an index or a count: one that fits an
/// integer, one that goes below the least `Int64` and one that goes above the greatest.
const DIFFERENCES: [(i64, i64); 3] = [(5, 3), (i64::MIN, 1), (i64::MAX, -1)];

/// The ways to give a parameter that are no literal, which cross the columns of every grid.
const PLAIN_GIVINGS: [Given; 5] = [
    Given::Omitted,
    Given::OfTheElement,
    Given::Column,
    Given::Scalar,
    Given::Count,
];

/// The axis of the given ways to give a parameter.
fn givings(forms: impl IntoIterator<Item = Given>) -> Choices<Given> {
    Choices::of("given", forms.into_iter().map(|form| (form.label(), form)))
}

/// The column the receiver of a cell is, and the dtype of what its lists hold, where it has one.
#[derive(Debug, Clone, Default)]
struct Held {
    name: String,
    element: Option<Inner>,
}

/// The columns of lists and arrays a grid runs on, each with what it holds.
fn held(columns: Vec<String>) -> Choices<Held> {
    Choices::of(
        "column",
        columns.into_iter().map(|name| {
            let element = if name == PAIRS {
                Some(Inner::Int64)
            } else {
                Representative::ALL
                    .into_iter()
                    .find(|class| column_of(*class) == name)
                    .and_then(Representative::element)
            };
            (name.clone(), Held { name, element })
        }),
    )
}

/// Every column of lists and arrays the grids of the methods that take a value can run on, kept
/// to the `kept` ones, each other left out with `why`.
fn held_among(all: Vec<String>, kept: &[String], why: &'static str) -> Choices<Held> {
    held(all)
        .keep_unless(|label, _| (!kept.iter().any(|name| name == label)).then(|| why.to_owned()))
}

/// One cell of the grids of the methods that take a value.
#[derive(Default)]
struct ValuePoint {
    context: Context,
    column: Held,
    receiver: Receiver,
    call: Option<ValueCall>,
    /// How the parameter is given, where the grid crosses ways to give it: a grid that crosses
    /// the literals crosses only them, and the value and the dtype are the literal's.
    given: Option<Given>,
    literal: Literal,
}

impl ValuePoint {
    /// How the parameter is given: as the grid says, or by the literal the cell crosses, which no
    /// value leaves to its default.
    fn given(&self) -> Given {
        match (&self.given, &self.literal.value) {
            (Some(given), _) => given.clone(),
            (None, Some(_)) => Given::Literal,
            (None, None) => Given::Omitted,
        }
    }
}

/// The column a parameter is given when it is given a column, the first value of one or a count of
/// one:
/// the elements the lists hold, integers or strings.
fn source_of(need: Need, held: &Held) -> Result<String, String> {
    match need {
        Need::Elements => held
            .element
            .map(element_column)
            .ok_or_else(|| "the column holds no scalar elements to look for".to_owned()),
        Need::IndexOrCount => Ok("a".to_owned()),
        Need::String => Ok("g".to_owned()),
        Need::Integer => Err("an integer literal is no column".to_owned()),
    }
}

/// The largest integer literal a cell gives a parameter that is no index or count of rows, which is
/// the width `to_array` makes arrays of: Polars makes an array of that width for each sub-list,
/// null where the row holds no sub-list, so a width past this is a memory a probe must not ask
/// for, about a million values over the rows of the sample. The catalogue holds the widths past it
/// as it holds the others.
const WIDEST_ASKED: u64 = 100_000;

/// Whether the call of a cell makes arrays of the width it is given.
fn makes_arrays(point: &ValuePoint) -> bool {
    matches!(
        &point.call,
        Some(ValueCall::Parameter { entry, .. }) if entry.id().as_str() == "Expr.list.to_array"
    )
}

/// What a cell says when its integer literal is past [`WIDEST_ASKED`].
const WIDTH_TOO_WIDE: &str = "a width too wide to ask Polars for";

/// The argument a parameter is given in a cell, `None` where it is left to its default.
fn argument_of(point: &ValuePoint, need: Need) -> Result<Option<Value>, String> {
    let (given, held) = (point.given(), &point.column);
    if need == Need::Integer {
        return match given {
            Given::Literal => match point.literal.written() {
                Written::Integer(number)
                    if number.unsigned_abs() > WIDEST_ASKED && makes_arrays(point) =>
                {
                    Err(format!("{WIDTH_TOO_WIDE}: {number} past {WIDEST_ASKED}"))
                }
                Written::Integer(number) => Ok(Some(doc::integer(*number))),
                _ => Err("a numeric literal holds an integer only".to_owned()),
            },
            Given::Omitted => Ok(None),
            _ => Err("a numeric literal holds an integer only".to_owned()),
        };
    }
    Ok(match given {
        Given::Omitted => None,
        Given::Literal => Some(point.literal.expression()),
        Given::OfTheElement => {
            let element = held
                .element
                .ok_or("the column holds no scalar elements to look for")?;
            let literal = literals::one_of(element.class())
                .ok_or_else(|| format!("a document reads no literal of {element:?}"))?;
            Some(literal.expression())
        }
        Given::Column => Some(field(&source_of(need, held)?)),
        Given::Scalar => Some(expression_from(
            col_call(&source_of(need, held)?),
            vec![call("Expr.first", json!({}))],
        )),
        Given::Count => Some(expression_from(
            col_call(&source_of(need, held)?),
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        )),
        Given::Struct if need == Need::IndexOrCount => Some(field(STRUCT)),
        Given::Struct => return Err("a struct is read as an index only".to_owned()),
        Given::Calculation(operator) if need == Need::IndexOrCount => {
            let parameter = if operator == "Expr.pow" {
                "exponent"
            } else {
                "other"
            };
            Some(expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call(operator, json!({ parameter: integer_literal(1) }))],
            ))
        }
        Given::Calculation(_) => return Err("a calculation is read as an index only".to_owned()),
        Given::Cast(dtype) if need == Need::IndexOrCount => Some(expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.cast", json!({ "dtype": { "dtype": dtype } }))],
        )),
        Given::Cast(_) => return Err("a cast is read as an index only".to_owned()),
        Given::Difference(left, right) if need == Need::IndexOrCount => Some(expression_from(
            call("polars.lit", json!({ "value": { "integer": left } })),
            vec![call("Expr.sub", json!({ "other": integer_literal(right) }))],
        )),
        Given::Difference(..) => return Err("a difference is read as an index only".to_owned()),
    })
}

/// The case a point is: the call with the parameter given as the cell says, each other parameter
/// that must be given an index or an integer that fits, and the options of the setting.
fn case_of(point: &ValuePoint) -> Result<Case, String> {
    let (entry, parameter, options) = match point.call.as_ref().expect("a call") {
        ValueCall::Parameter {
            entry,
            parameter,
            options,
        } => (*entry, *parameter, options),
        ValueCall::NotCatalogued(id) => {
            return Err(format!("the catalogue holds no entry for {id} yet"));
        }
    };
    let mut arguments = options.as_object().cloned().unwrap_or_default();
    for other in entry
        .parameters()
        .iter()
        .filter(|other| other.is_needed() && other.name() != parameter.name())
    {
        arguments.insert(
            other.name().to_owned(),
            match need_of(other) {
                Need::Integer => doc::integer(1),
                _ => integer_literal(0),
            },
        );
    }
    if let Some(value) = argument_of(point, need_of(parameter))? {
        arguments.insert(parameter.name().to_owned(), value);
    } else if parameter.is_needed() {
        return Err(format!("{} must be given", parameter.name()));
    }
    Ok(Case {
        context: point.context,
        column: point.column.name.clone(),
        receiver: point.receiver,
        entry: entry.id().as_str(),
        arguments: Value::Object(arguments),
    })
}

fn judge_value(point: &ValuePoint) -> Judged<Verdict> {
    match case_of(point) {
        Ok(case) => judge_namespace(&case),
        Err(words) => Judged::new(Verdict(Kind::Unreadable, words)),
    }
}

/// The lines that name what no cell of the grids of the methods that take a value could build:
/// a parameter that must be given, left to its default.
fn known_unbuildable(calls: &Choices<ValueCall>, axis: &'static str) -> Vec<Known<Kind>> {
    let needed: Vec<String> = calls
        .iter()
        .filter(|(_, call)| {
            matches!(call, ValueCall::Parameter { parameter, .. } if parameter.is_needed())
        })
        .map(|(label, _)| label.to_owned())
        .collect();
    vec![Known::new(
        Kind::Unreadable,
        Pattern::new()
            .is(axis, "left to its default")
            .one_of("call", needed),
        "a parameter that Python requires cannot be left to a default",
    )]
}

/// The lines of the cells where a literal does not cast to the dtype it is given. They come last in
/// the lists of the grids, after the lines of the same kind that name a cell they also match: of
/// lines as specific as one another, the first names the cell.
fn known_literal_casts() -> Vec<Known<Kind>> {
    where_a_literal_does_not_cast(
        Kind::PolarsRefusesOnly,
        "the value does not cast to the dtype it is given: an integer past its edges, a string \
             that fails to parse as a value of it, a float that overflows it. The engine refuses \
             the step when it builds the literal, as Python's lit does, and the walk allows it, \
             though it could foretell it by casting the value as the catalogue does (#225)",
        &[
            "the root: conversion from `",
            "the root: casting from ",
            "the root: cannot cast ",
        ],
    )
}

/// The lines of the cells that cross a literal: what a literal of a dtype the call does not read
/// does, which the grids of the literals hold apart from the ways to give a parameter.
fn known_literals() -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "deep_struct")
                .contains_one_of("call", ["count_matches"]),
            "Polars casts a number to a `Struct` of one field, which this column holds; the tables \
             measured a number beside a `Struct` of two fields, and refuse it (#895)",
        )
        .saying("could not evaluate comparison")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("call", INDEX_AND_COUNT_PARAMETERS)
                .is("dtype", "Binary")
                .is("value", "null"),
            "Polars takes a null of `Binary` as an index or a count and gives a null for each \
             sub-list or sub-array; the tables measured the cast of the non-null values of \
             `Binary`, which Polars refuses (#228)",
        )
        .saying("casting from BinaryView to")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("dtype", "Categorical")
                .is("value", "null"),
            "a null holds no value to cast, so that Polars takes it as an index, a count, an \
             offset or a length, where the tables measured the call with numbers and recorded \
             that Polars refuses a `Categorical` (#228)",
        )
        .saying("cannot cast categorical types")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("call", ["count_matches(element)"])
                .is("dtype", "Categorical")
                .is("value", "null"),
            "Polars panics on a count of matches of a `Categorical` value, which the tables \
             recorded, and takes a null of one, which holds no value (#835)",
        )
        .saying("can not get dtype of Categorical AnyValue")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of("call", ["count_matches(element)"])
                .one_of(
                    "column",
                    [
                        "List_Categorical_",
                        "List_Enum_",
                        "Array_Categorical_2_",
                        "Array_Enum_2_",
                    ],
                )
                .is("value", "null"),
            "Polars compares no category with the null of a count of matches that is written with \
             the dtype `String`, and the walk allows it (#865)",
        )
        .saying("cannot compare categorical with null")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("call", ["count_matches(element)"]),
            "an `Int128` literal beside decimals is cast to the column's decimal at execution, and \
             one past the precision of the decimal fails there, where the walk reads no literal's \
             value (#225)",
        )
        .saying("to `decimal[")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("call", ["count_matches(element)"])
                .is("value", "null"),
            "the tables measure the element of a count of matches with an integer, which cannot be \
             compared with a list of another dtype than the null is written with. There Polars \
             takes the null as the element and counts zero matches. The walk does not give the \
             null the dtype of the other operand (#228)",
        )
        .saying_one_of(&["cannot compare ", "could not evaluate comparison"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dtype", ["Date", "Datetime(us)", "Datetime(us, UTC)"]),
            "an integer at the edge of the days or the microseconds a Date or a Datetime holds \
             names no date, which Polars casts to one to compare or to read the index and panics \
             on, with 'out-of-range date'; the walk reads no literal's value (#225)",
        )
        .saying("Polars panicked"),
        Known::new(
            Kind::Panics,
            Pattern::new()
                .is("context", "PivotAggregate")
                .is("dtype", "Date"),
            "an integer at the edge of the days a Date holds names no date, which Polars casts to \
             one as it resolves a pivot's aggregate and panics on, with 'out-of-range date', \
             before the engine has a report of what the walk says; the judge records the panic \
             (#225)",
        )
        .saying("the namespace judge panicked")
        .shared(),
        Known::new(
            Kind::Unknown,
            Pattern::new()
                .contains_one_of("call", INDEX_AND_COUNT_PARAMETERS)
                .one_of("value", float_literals()),
            "a float given as an index or a count is no count: Polars casts it to an integer or \
             refuses it by what the rows hold, and the walk does not tell the dtype it takes \
             (#227)",
        ),
        Known::new(
            Kind::Unknown,
            Pattern::new()
                .contains_one_of("call", ["count_matches(element)", "(separator)"])
                .one_of("value", numeric_literals())
                .is("dtype", "none"),
            "a numeric literal without an explicit dtype takes the inner dtype where it fits it. \
             The tables tell no dtype for it beside elements that it does not fit. Examples are an \
             integer past the edges of the inner dtype, and elements that are nulls, dates, \
             decimals or strings. It is the same where a string is wanted. Polars compares or \
             joins the literal as it can. A literal of the inner dtype takes that choice from \
             Polars (#227)",
        )
        .saying("the dtype of an argument of"),
    ];
    // A check of the debug build alone: a release build does not make it, and the reason says what
    // it does instead.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["shift(n)", "tail(n)", "diff(n)"])
                    .contains_one_of(
                        "value",
                        [
                            "-9223372036854775808",
                            "-9223372036854775809",
                            "-9.223372036854776e18",
                        ],
                    ),
                "a count at the least `Int64` value is negated or taken from a length unchecked \
                 where Polars resolves or executes the step, which panics in a build that checks \
                 overflow, as this one does, and wraps in a release build, which runs the step; \
                 the walk reads no value of a count (#229)",
            )
            .saying("Polars panicked"),
        );
    }
    known
}

/// The labels of the numeric literals, which are the integers and the floats.
fn numeric_literals() -> Vec<String> {
    literals::values_of_run(8)
        .iter()
        .filter(|(_, written)| matches!(written, Written::Integer(_) | Written::Float(_)))
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The labels of the floats a literal is written with, which no string, Boolean or integer shares.
fn float_literals() -> Vec<String> {
    literals::edge_floats()
        .iter()
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// Every line of `lines`, held where a cell of the grid names it and not stale where no cell does,
/// as the lines that the grids of the contexts hold for cells another grid does not cross.
fn shared_among(lines: Vec<Known<Kind>>) -> Vec<Known<Kind>> {
    lines.into_iter().map(Known::shared).collect()
}

/// The columns of the arrays of each class whose inner dtype Polars stores as another dtype.
fn arrays_stored_as_another_dtype() -> [String; 8] {
    [
        Inner::Date,
        Inner::Time,
        Inner::Datetime,
        Inner::DatetimeZoned,
        Inner::Duration,
        Inner::Decimal,
        Inner::Categorical,
        Inner::Enum,
    ]
    .map(|inner| column_of(Representative::Array(inner)))
}

/// The calls that take an index or a count: the first and the last values, a slice, a shift, a
/// step, an index read and the width of an array.
const INDEX_AND_COUNT_PARAMETERS: [&str; 5] = ["(n)", "(index)", "(offset)", "(length)", "(width)"];

/// The lines that hold for the cells of every grid of the methods that take a value: what its axes
/// cannot give, what the walk is stricter in by design, and the failures the data decide, each
/// held to Polars by the cells of the grid that name it.
fn known_values() -> Vec<Known<Kind>> {
    let shared = |known: Known<Kind>| known.shared();
    let mut known = vec![
        shared(
            Known::new(
                Kind::Unreadable,
                Pattern::new()
                    .contains_one_of("column", ["Decimal_10_2"])
                    .is("given", "a literal of the element's dtype"),
                "a document reads no literal of a Decimal, so a cell that gives an element of a \
                 column of them as a literal cannot be built",
            )
            .saying("a document reads no literal of Decimal"),
        ),
        shared(
            Known::new(
                Kind::Unreadable,
                Pattern::new()
                    .contains_one_of("column", ["List_Struct", "Array_Struct"])
                    .is("given", "a literal of the element's dtype"),
                "a document reads no literal of a `Struct`, so a cell that gives an element of a \
                 column of them as a literal cannot be built",
            )
            .saying("a document reads no literal of Struct"),
        ),
        shared(
            Known::new(
                Kind::Unreadable,
                Pattern::new().one_of("column", BEYOND.into_iter().chain([WIDE, "empty_lists"])),
                "the column holds no scalar elements to look for or to take one of. Such a column \
                 holds lists of lists, arrays or structs. Or the grid reads no element of it, as \
                 of empty lists and of some numeric arrays",
            )
            .saying("the column holds no scalar elements to look for"),
        ),
        shared(Known::new(
            Kind::Unknown,
            Pattern::new().one_of("column", BEYOND),
            "the walk has no measured class for a list of lists, arrays or structs",
        )),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["as_array true"])
                    .one_of("receiver", ["Column", "Count"]),
                "the arrays of the column that hold no array in a row, a null: Polars builds the \
                 array a slice as an array makes from the values of the rows and panics where a \
                 row has no array, as the length of the values is not the length of the rows, a \
                 panic the data decide, which Python Polars 2.2.0 gives as well",
            )
            .saying("Polars panicked"),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["as_array true"])
                    .is("receiver", "Scalar"),
                "on a table with no rows the first value of the column is a null array, which a \
                 slice as an array makes the array of with a panic, as it does for a row that is \
                 null: the data decide it, as Python Polars 2.2.0 gives it too",
            )
            .saying("the table with no rows"),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("context", "PivotAggregate")
                    .is("receiver", "Scalar")
                    .contains_one_of("call", ["as_array true"]),
                "the first value of the group a pivot's aggregate slices as an array is the null \
                 array of the sample's second row, which Polars makes the array of with a panic: \
                 the data decide it, as Python Polars 2.2.0 gives it too",
            )
            .saying("Polars panicked"),
        ),
        shared(Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "Sort").is("receiver", "Scalar"),
            "Polars drops a scalar sort key without evaluating it, and the walk checks the key",
        )),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("call", ["gather_every"]),
                "the tables measure a step given as a Boolean, a date or a string with a column of \
                 that dtype, which holds a step of 0 or a string that fails to parse as an \
                 integer, where a literal is another step: the data decide it",
            )
            .saying_one_of(&[
                "cannot perform gather every",
                "conversion from `str` to `u",
            ]),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["gather_every"]),
                "a step of 0 or negative, or a negative offset, which the values of a column or of \
                 the lists decide, and a column of steps that is not one step or as many as the \
                 receiver holds",
            )
            .saying_one_of(&[
                "cannot perform gather every",
                "failed in column 'literal'",
                "The lengths of `n` and `offset` should be",
            ]),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["(index)"]),
                "an index out of bounds of the lists or the arrays it reads, which the data \
                 decide, as the index of `gather` is",
            )
            .saying_one_of(&[
                "get index is out of bounds",
                "gather indices are out of bounds",
            ]),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["to_array"]),
                "a width the lists of the column do not all have, which the data decide",
            )
            .saying("not all elements have the specified width"),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["to_array"]),
                "the catalogue holds an integer literal to the range the parameter of Python's \
                 binding takes, a negative width, and refuses one outside it when it builds the \
                 step, as Python does; the walk reads no literal's value (#259)",
            )
            .saying("takes an integer `"),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("context", "PivotAggregate")
                    .is("receiver", "Scalar")
                    .contains_one_of("call", ["diff(n)"]),
                "the rows give the diff of a null list in a pivot's aggregate as a list of Null, \
                 where the schema says the inner dtype",
            )
            .saying("the schema and the rows differ"),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("call", ["count_matches(element)", "(index)"]),
                "the integer that stands in for a value of dtype Null when the tables are measured cannot \
                 cast to Null, where what is given or what the list holds is only nulls",
            )
            .saying("conversion from `i64` to `null`"),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "JoinKey"),
                "the sampled numeric strings cast to the join key's integer dtype; the duration \
                 string used to measure the table does not",
            )
            .saying("conversion from `str`"),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", INDEX_AND_COUNT_PARAMETERS)
                    .is("value", "null"),
                "a null as an index or a count gives a null for each sub-list or sub-array, which \
                 Polars takes \
                 where the tables, measured with numeric values, say the lists of the inner dtype \
                 are not (#228)",
            )
            .saying_one_of(&[
                "cannot cast List type",
                "cannot cast Array type",
                "the schema says",
            ]),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("context", "JoinKey")
                    .contains_one_of("call", INDEX_AND_COUNT_PARAMETERS),
                "an index or a count given as a string, or as a float its dtype cannot hold, is \
                 cast to an integer as null by Polars, which gives a null for each sub-list or \
                 sub-array that it takes as a join's key, where the walk reads the lists of the \
                 inner dtype it cannot cast (#228)",
            )
            .saying_one_of(&["cannot cast List type", "cannot cast Array type"]),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", ["FilterContinued", "WindowThatJoins"])
                    .contains_one_of("call", ["as_array true"])
                    .one_of("column", arrays_stored_as_another_dtype()),
                "an array of a dtype that Polars stores as another dtype, such as one of dates or \
                 of categories, sliced as an array is sliced in a filter's predicate, which only \
                 tests it for a null, so that the dtype of its rows reaches no column, and in the \
                 window of a join, which gives a list of the arrays whose dtype is wrong one \
                 level down, where the tables count the rows against the schema by class and take \
                 a list for a list; Polars accepts both and the walk refuses the slice wherever it \
                 stands",
            )
            .saying("array-cut-keeps-its-dtype"),
        ),
        shared(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of("call", INDEX_AND_COUNT_PARAMETERS),
                "a method that depends on the element is not run on one the tables do not measure, \
                 which Polars may panic on; a null count makes no list of one (#228)",
            )
            .saying("element-dtype-is-measured"),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .contains_one_of("call", ["arr.join(separator)", "list.join(separator)"])
                    .one_of("given", ["a column", "a count of a column"]),
                "a separator given as a column is zipped with the lists: where it does not hold one value for \
                 each of them, or in a window or a fill, Polars refuses it, and the walk applies the count \
                 rule only to the parameters that broadcast",
            )
            .saying_one_of(&[
                "zip node received non-equal length inputs",
                "have different lengths",
                "matching group lengths",
                "must be a scalar value in `shift_and_fill`",
            ]),
        ),
        shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("context", ["Window", "WindowThatJoins"])
                    .is("receiver", "Scalar")
                    .contains_one_of(
                        "call",
                        ["arr.head(n)", "arr.tail(n)", "arr.slice(offset)", "arr.slice(length)"],
                    ),
                "in a window Polars slices a scalar array against a column and gives lists of the \
                 dtype of the column given, which it cannot put beside the lists of the array's \
                 dtype",
            )
            .saying("dtypes don't match"),
        ),
    ];
    // A check of the debug build alone: a release build does not make it, and the reason says what
    // it does instead.
    if cfg!(debug_assertions) {
        known.push(shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["diff(n) null_behavior drop"]),
                "`diff` that drops the values it cannot make takes the count off the length of \
                 each sub-list unchecked: where a sub-list is shorter than the count, a build that \
                 checks overflow, as this one does, panics, and a release build refuses with a \
                 difference of lengths; the data decide it",
            )
            .saying("Polars panicked"),
        ));
    }
    // An outcome of a release build alone: a build that checks overflow panics where this one
    // refuses, which the line above says.
    if cfg!(not(debug_assertions)) {
        known.push(shared(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().contains_one_of("call", ["diff(n) null_behavior drop"]),
                "`diff` that drops the values it cannot make takes the count off the length of \
                 each sub-list as an unsigned integer. For a negative count, it takes the \
                 magnitude. A release build skips the overflow check. There a sub-list shorter \
                 than the count gives a wrapped length, so that one slice is the whole sub-list \
                 and the other is empty. Polars refuses to subtract the two slices with a \
                 difference of lengths, in the in-memory engine and the streaming engine. A count \
                 equal to the length gives zero values. A build that checks overflow panics where \
                 it takes the count off the length. The walk reads no value of a count and allows \
                 it, and the data decide it (a Polars bug candidate, #292)",
            )
            .saying("cannot do arithmetic operation on series of different lengths"),
        ));
    }
    known
}

/// The grid of the methods that take a value, an index, a count or a separator: each parameter
/// crossed with the ways to give it, on each column of lists or arrays, after each way of following
/// a column, in each context.
fn value_grid(
    name: &'static str,
    contexts: &[Context],
    columns: Choices<Held>,
    receivers: &[Receiver],
    calls: Choices<ValueCall>,
) -> Grid<ValuePoint> {
    Grid::<ValuePoint>::new(name)
        .axis(
            Choices::of(
                "context",
                contexts
                    .iter()
                    .map(|context| (format!("{context:?}"), *context)),
            ),
            |point, context| point.context = *context,
        )
        .axis(columns, |point, column| point.column = column.clone())
        .axis(
            Choices::of(
                "receiver",
                receivers
                    .iter()
                    .map(|receiver| (format!("{receiver:?}"), *receiver)),
            ),
            |point, receiver| point.receiver = *receiver,
        )
        .axis(calls, |point, call| point.call = Some(call.clone()))
}

/// The grid of a way to give a parameter, which is no literal.
fn given_grid(
    name: &'static str,
    contexts: &[Context],
    columns: Choices<Held>,
    receivers: &[Receiver],
    calls: Choices<ValueCall>,
    givings: Choices<Given>,
) -> Grid<ValuePoint> {
    value_grid(name, contexts, columns, receivers, calls)
        .axis(givings, |point, given| point.given = Some(given.clone()))
}

/// The grid of the literals a parameter is given, each value at the edges of every class and each
/// dtype it is written with, a null among them with every explicit dtype.
fn literal_grid(
    name: &'static str,
    contexts: &[Context],
    columns: Choices<Held>,
    receivers: &[Receiver],
    calls: Choices<ValueCall>,
    values: Choices<Written>,
    words: Choices<Option<String>>,
) -> Grid<ValuePoint> {
    value_grid(name, contexts, columns, receivers, calls)
        .axis(values, |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(words, |point, word| {
            point.literal.word.clone_from(word);
        })
}

/// The columns of lists and arrays the methods that take a value are asked of: each class, the
/// empty lists and the arrays of three, and what holds a list, an array or a struct, which has no
/// class.
fn every_list_column() -> Vec<String> {
    let mut columns: Vec<String> = Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
        .map(column_of)
        .collect();
    columns.extend(["empty_lists", WIDE, PAIRS].map(str::to_owned));
    columns.extend(BEYOND.map(str::to_owned));
    columns
}

/// Why the grids that cross every context and every way to follow a column hold the lists and
/// arrays of a few inner dtypes and no other class: crossing every class with every context
/// and every receiver is about five times the cells, which the grid of the same parameters in
/// `select` holds whole.
const SHORTER_LIST_OF_COLUMNS: &str = "for the cost of crossing every class with every context and \
     every receiver, which is about five times these cells: this grid holds lists and arrays of \
     integers, floats, strings, nulls, dates and decimals, and the grid in select holds every \
     class";

/// The columns of the grids that cross a context and a way to follow a column, the others left out
/// with why.
fn sampled_columns() -> Choices<Held> {
    held_among(
        every_list_column(),
        &value_columns(),
        SHORTER_LIST_OF_COLUMNS,
    )
}

/// The literals the grids that cross every context and receiver held before they crossed the
/// framework's: an integer, a float, a string, a Boolean and a null, as the grid in `select`
/// crosses them, which no run thins.
const FIRST_LITERALS: [&str; 9] = ["0", "1", "-1", "2", "5", "1.0", "\"1\"", "true", "null"];

/// Why a grid that crosses a literal with more columns, contexts or receivers keeps some of the
/// values and dtypes of the literal: crossing every value (153) with every dtype (22) on every
/// context and receiver is about 40 million cells, thirteen times this grid's, at the rate the
/// grids ran (about 8,000 cells a second), and the grid in select holds every one on every class.
const THINNED_FOR_COST: &str = "for the cost of crossing every value and every dtype with this \
     many contexts and receivers, which is about thirteen times these cells, over an hour of the \
     machine: the grid in select holds every one of them on every class";

/// The values a literal that is crossed with more columns, contexts and receivers may be. These are
/// the [`FIRST_LITERALS`], and one in six of the other integers, floats, strings, Booleans and
/// nulls.
fn thinned_values() -> Choices<Written> {
    let seen = std::cell::RefCell::new(std::collections::BTreeMap::<String, usize>::new());
    literals::values_of_run(8).keep_unless(|label, written| {
        let kind = match written {
            Written::Integer(_) => "an integer",
            Written::Float(_) => "a float",
            Written::String(_) => "a string",
            Written::Boolean(_) => "a Boolean",
            Written::Null => "a null",
        };
        let mut seen = seen.borrow_mut();
        let at = seen.entry(kind.to_owned()).or_default();
        let context = *at;
        *at += 1;
        (!context.is_multiple_of(6) && !FIRST_LITERALS.contains(&label)).then(|| {
            format!("{THINNED_FOR_COST}: one value in six of {kind} stands for the others")
        })
    })
}

/// The dtype words that cross more columns, contexts and receivers: the literal given no explicit
/// dtype and the first dtype of each dtype group.
fn thinned_words() -> Choices<Option<String>> {
    let seen = std::cell::RefCell::new(std::collections::BTreeSet::<&'static str>::new());
    literals::dtype_words_of_run().keep_unless(|label, _| {
        let kind = Representative::from_name(label).map_or("none", axes::dtype_group_of_class);
        (!seen.borrow_mut().insert(kind)).then(|| {
            format!("{THINNED_FOR_COST}: the first dtype of each dtype group stands for the others")
        })
    })
}

/// The calls of a grid at the run's [`Scale`]: a quick run keeps one call of each method and
/// parameter, its options at their first setting, and every method the catalogue lacks. The grid
/// of the ways to give a value in a select crosses every option of every parameter at every scale.
fn calls_of_run(calls: Choices<ValueCall>) -> Choices<ValueCall> {
    calls.one_of_each(
        Scale::of_run(),
        "method and parameter, its first setting of the options standing for the others",
        |label, call| match call {
            ValueCall::Parameter {
                entry, parameter, ..
            } => Ok((entry.id().as_str(), parameter.name())),
            ValueCall::NotCatalogued(_) => Err(label.to_owned()),
        },
    )
}

/// The integers that an integer literal parameter is given, at the run's [`Scale`]: a quick run
/// keeps the default and, of the edges, one integer of each sign and of each smallest integer class
/// that holds it, the first of each.
fn integers_of_run() -> Choices<Option<Written>> {
    let numbers = literals::edge_integers();
    Choices::of(
        "value",
        std::iter::once(("left to its default".to_owned(), None)).chain(
            numbers
                .iter()
                .map(|(label, value)| (label.to_owned(), Some(value.clone()))),
        ),
    )
    .one_of_each(
        Scale::of_run(),
        "sign and smallest class of integers that holds it",
        |label, value| match value {
            Some(Written::Integer(number)) => Ok(literals::sign_and_dtype_of_integer(*number)),
            _ => Err(label.to_owned()),
        },
    )
}

#[test]
fn each_method_that_takes_a_value_is_what_polars_says_in_a_select() {
    let calls = value_calls(|need| need != Need::Integer);
    let mut known = known_unbuildable(&calls, "given");
    known.extend(known_values());
    given_grid(
        "list-and-array-values-in-select",
        &[Context::Select],
        held(every_list_column()),
        &[Receiver::Column],
        calls,
        givings(PLAIN_GIVINGS),
    )
    .judge(judge_value)
    .assert_agree(&known, 8_350);
}

#[test]
fn each_method_that_takes_a_value_is_what_polars_says_in_each_context() {
    let contexts: Vec<_> = Context::ALL
        .into_iter()
        .filter(|context| *context != Context::Select)
        .collect();
    let calls = value_calls(|need| need != Need::Integer);
    let mut known = known_unbuildable(&calls, "given");
    known.extend(known_values());
    given_grid(
        "list-and-array-values-outside-select",
        &contexts,
        sampled_columns(),
        &Receiver::ALL,
        calls_of_run(calls),
        givings(PLAIN_GIVINGS),
    )
    .judge(judge_value)
    .assert_agree(&known, 47_439);
}

#[test]
fn each_literal_a_list_method_takes_is_what_polars_says_in_a_select() {
    let calls = value_calls(|need| need != Need::Integer);
    let mut known = known_literals();
    known.extend(known_values());
    known.extend(known_literal_casts());
    literal_grid(
        "list-and-array-literals-in-select",
        &[Context::Select],
        held(every_list_column()),
        &[Receiver::Column],
        calls_of_run(calls),
        literals::values_of_run(8),
        literals::dtype_words_of_run(),
    )
    .judge(judge_value)
    .assert_agree(&known, 6_732_000);
}

#[test]
fn each_literal_a_list_method_takes_is_what_polars_says_in_each_context() {
    let contexts: Vec<_> = Context::ALL
        .into_iter()
        .filter(|context| *context != Context::Select)
        .collect();
    let calls = value_calls(|need| need != Need::Integer);
    let mut known = known_literals();
    known.extend(known_values());
    known.extend(known_literal_casts());
    literal_grid(
        "list-and-array-literals-outside-select",
        &contexts,
        sampled_columns(),
        &Receiver::ALL,
        calls_of_run(calls),
        thinned_values(),
        thinned_words(),
    )
    .judge(judge_value)
    .assert_agree(&known, 3_136_320);
}

#[test]
fn each_integer_a_list_method_takes_is_what_polars_says() {
    let calls = value_calls(|need| need == Need::Integer);
    let mut known = known_unbuildable(&calls, "value");
    known.extend(shared_among(known_literals()));
    known.push(
        Known::new(
            Kind::Unreadable,
            Pattern::new().contains_one_of("call", ["to_array"]),
            "a width past a hundred thousand makes an array of that many values for each \
             sub-list, null where a sub-list is null, which is more memory than a probe of Polars \
             may ask for: the catalogue holds a width as it holds the others",
        )
        .saying(WIDTH_TOO_WIDE),
    );
    known.extend(known_values());
    known.extend(shared_among(known_literal_casts()));
    value_grid(
        "list-and-array-integers",
        &Context::ALL,
        sampled_columns(),
        &Receiver::ALL,
        calls,
    )
    .axis(integers_of_run(), |point, value| {
        point.literal.value.clone_from(value);
    })
    .judge(judge_value)
    .assert_agree(&known, 45_870);
}

#[test]
fn a_struct_is_no_index_for_a_list_method_as_polars_says() {
    let calls = value_calls(|need| need == Need::IndexOrCount);
    let known = known_values();
    given_grid(
        "list-and-array-struct-indices",
        &Context::ALL,
        sampled_columns(),
        &Receiver::ALL,
        calls,
        givings([Given::Struct]),
    )
    .judge(judge_value)
    .assert_agree(&known, 8_580);
}

/// An index of an array that a calculation of numeric literals gives.
fn known_calculated_index_out_of_an_array() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .starts("call", "Expr.arr.get(index)")
            .starts("given", "a calculation"),
        "the calculation gives an index out of the bounds of the array, which Polars refuses at \
         execution. The walk reads an index that one literal writes, and not the value of a \
         calculation",
    )
    .saying("is out of bounds for array")
}

/// What the walk refuses and Polars takes of a difference of integer literals that goes beyond
/// `Int64`, as the offset, the length or the count of the slice of an array made as an array.
fn known_differences_beyond_int64() -> Known<Kind> {
    let beyond = DIFFERENCES
        .into_iter()
        .filter(|(left, right)| left.checked_sub(*right).is_none())
        .map(|(left, right)| Given::Difference(left, right).label());
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .contains_one_of("call", ["as_array true"])
            .one_of("given", beyond),
        "the difference of two integer literals is a constant where it fits `Int64`. The walk \
         refuses one beyond it, `-9223372036854775808 - 1` and `9223372036854775807 - -1`, as the \
         rule `array-cut-is-of-a-constant` says. Polars takes the slice of an array made as an \
         array from the expression as written, and subtracts as `Int64` does. A release build \
         skips the overflow check: it wraps to the other edge of `Int64`, `9223372036854775807` \
         and `-9223372036854775808`, and slices by that integer, in the in-memory engine and the \
         streaming engine. A build that checks overflow panics at the subtraction. The walk \
         refuses a slice by an integer that the literals do not say, stricter by design",
    )
    .saying("array-cut-is-of-a-constant")
}

#[test]
fn a_calculation_is_an_index_for_a_list_method_as_polars_says() {
    let calls = value_calls(|need| need == Need::IndexOrCount);
    let mut known = known_values();
    known.push(known_calculated_index_out_of_an_array());
    given_grid(
        "list-and-array-calculated-indices",
        &[Context::Select],
        sampled_columns(),
        &[Receiver::Column],
        calls,
        givings(CALCULATIONS.map(Given::Calculation)),
    )
    .judge(judge_value)
    .assert_agree(&known, 2_288);
}

/// The calls of a grid that crosses the slices of an array that make an array, or the `get` of an
/// array, which `wanted` says by the call's label, the others left out with why.
fn calls_among(wanted: impl Fn(&str) -> bool) -> Choices<ValueCall> {
    value_calls(|need| need == Need::IndexOrCount).keep_unless(|label, _| {
        (!wanted(label)).then(|| {
            "this grid holds the slices of an array that make an array and the index `get` reads \
             of an array: the grids of the contexts hold the other calls"
                .to_owned()
        })
    })
}

/// The columns of arrays, of every inner dtype and of every width the sample holds, which the
/// grids of the slices and of the index `get` reads are asked of: a list or a struct is no array,
/// and every method of the `arr` namespace refuses it, which the grid of the methods holds.
fn array_columns() -> Choices<Held> {
    held(every_list_column()).keep_unless(|label, _| {
        let is_array = label == WIDE
            || Representative::ALL.into_iter().any(|class| {
                matches!(class, Representative::Array(_)) && column_of(class) == label
            });
        (!is_array).then(|| {
            "it is no array: every method of the arr namespace refuses it, as the grid of the \
             methods in select holds on every class"
                .to_owned()
        })
    })
}

/// The arrays of two integers and the wide array, which the grids of the slices and of the index
/// `get` reads cross with every value and every dtype: the constants are read from the call alone,
/// by `array-cut-is-of-a-constant`, whatever array the call follows, and the width an array gives a
/// slice is the same of every array of that width, so the grid of every array crosses the thinned
/// ones.
fn few_arrays() -> Choices<Held> {
    held_among(
        every_list_column(),
        &[
            column_of(Representative::Array(Inner::Int64)),
            WIDE.to_owned(),
        ],
        "the constants of a slice are read from the call alone, whatever array it follows: the \
         grid of every array holds the thinned values and dtypes, and this grid every one on two \
         arrays of two widths",
    )
    .keep_unless(|label, _| {
        let is_array = label == WIDE
            || Representative::ALL.into_iter().any(|class| {
                matches!(class, Representative::Array(_)) && column_of(class) == label
            });
        (!is_array).then(|| {
            "it is no array: every method of the arr namespace refuses it, as the grid of the \
             methods in select holds on every class"
                .to_owned()
        })
    })
}

/// The receivers of the grids of the slices of an array that make an array: the column, its first
/// value and its first row. The rows of the column hold a null, from which Polars makes the array
/// of the slice with a panic. The first value of a table with no rows is a null too. Thus the first
/// row is the receiver executed on both tables: the walk's width and dtype are held to the rows
/// there. The schema holds the width on every receiver; a rule that sees only the rows, as
/// `array-cut-keeps-its-dtype` does, is held on a slice of one value or more only on the first row.
const SLICE_RECEIVERS: [Receiver; 3] = [Receiver::Column, Receiver::Scalar, Receiver::FirstRow];

fn the_slices() -> Choices<ValueCall> {
    calls_among(|label| label.contains("as_array true"))
}

fn the_get_indices() -> Choices<ValueCall> {
    calls_among(|label| label.starts_with("Expr.arr.get(index)"))
}

fn known_slices() -> Vec<Known<Kind>> {
    let mut known = shared_among(known_literals());
    known.extend(known_values());
    known.extend(shared_among(known_literal_casts()));
    known
}

#[test]
fn an_array_sliced_as_an_array_by_an_integer_literal_is_what_polars_says() {
    literal_grid(
        "list-and-array-slices-by-integers",
        &[Context::Select],
        array_columns(),
        &SLICE_RECEIVERS,
        the_slices(),
        thinned_values(),
        thinned_words(),
    )
    .judge(judge_value)
    .assert_agree(&known_slices(), 72_864);
}

#[test]
fn an_array_sliced_as_an_array_by_every_integer_literal_is_what_polars_says() {
    literal_grid(
        "list-and-array-slices-by-every-integer",
        &[Context::Select],
        few_arrays(),
        &SLICE_RECEIVERS,
        the_slices(),
        literals::values_of_run(8),
        literals::dtype_words_of_run(),
    )
    .judge(judge_value)
    .assert_agree(&known_slices(), 80_784);
}

#[test]
fn an_array_sliced_as_an_array_by_a_column_or_a_calculation_is_what_polars_says() {
    let mut known = known_slices();
    // An outcome of a release build alone: a build that checks overflow panics at the difference,
    // where the walk and Polars both refuse the cut.
    if cfg!(not(debug_assertions)) {
        known.push(known_differences_beyond_int64());
    }
    given_grid(
        "list-and-array-slices-by-expressions",
        &[Context::Select],
        array_columns(),
        &SLICE_RECEIVERS,
        the_slices(),
        givings(
            [Given::Column, Given::Scalar, Given::Count]
                .into_iter()
                .chain(CALCULATIONS.map(Given::Calculation))
                .chain(CASTS.map(Given::Cast))
                .chain(DIFFERENCES.map(|(left, right)| Given::Difference(left, right))),
        ),
    )
    .judge(judge_value)
    .assert_agree(&known, 5_520);
}

/// The arrays of a list, an array or a struct, of which the tables have a class for the arrays of
/// structs alone, and the slices of them that make an array: what `array-cut-keeps-its-dtype` reads
/// of an inner dtype at any depth.
fn nested_arrays() -> Choices<Held> {
    held(
        world::arrays_of_nested_values()
            .into_iter()
            .map(|(label, _)| world::name_of(&label))
            .collect(),
    )
}

/// The slices of the arrays of [`world::KEPT_NESTED_ARRAYS`], which the walk cannot tell, by what
/// Polars does of each: it panics where a row holds no array and the slice holds values, and
/// answers elsewhere.
fn known_of_the_kept_nested_arrays() -> [Known<Kind>; 3] {
    // The walk has a class for an array of structs, so it judges the slices of one.
    let kept = || {
        Pattern::new().one_of(
            "column",
            world::KEPT_NESTED_ARRAYS
                .into_iter()
                .filter(|label| !label.starts_with("Array(Struct"))
                .map(world::name_of),
        )
    };
    let of_values = ["(n)", "(length)"];
    [
        Known::new(
            Kind::Unknown,
            kept()
                .one_of("receiver", ["Column", "Scalar"])
                .contains_one_of("call", of_values),
            "the walk has no measured class for an array of lists or of arrays, and no rule \
             refuses a slice of one whose inner dtype Polars stores as it is. Polars panics where \
             a row holds no array and the slice holds values: the null row of the column, and, for \
             its first value, the null of a table with no rows (#742)",
        )
        .saying("Polars Refuses(\"Polars panicked\")"),
        Known::new(
            Kind::Unknown,
            kept()
                .one_of("receiver", ["Column", "Scalar"])
                .contains_one_of("call", ["(offset)"]),
            "the walk has no measured class for an array of lists or of arrays, and Polars \
             answers: a slice from offset 1 of arrays of width 1 holds no value, which a null row \
             does not stop",
        )
        .saying("Polars Accepts"),
        Known::new(
            Kind::Unknown,
            kept().is("receiver", "FirstRow"),
            "the walk has no measured class for an array of lists or of arrays, and Polars \
             answers: the first row of the column holds an array where the table has rows",
        )
        .saying("Polars Accepts"),
    ]
}

#[test]
fn an_array_of_nested_values_sliced_as_an_array_is_what_polars_says() {
    let mut known = known_slices();
    known.extend(known_of_the_kept_nested_arrays());
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "column",
                [
                    "Array(Struct(x: Time), 1)",
                    "Array(Struct(x: Categorical), 1)",
                ]
                .map(world::name_of),
            ),
            "Polars gives the field as it is stored, an `Int64` or a `UInt32`, under the dtype of \
             its schema, which this judge, comparing what each accepts, does not see (#831)",
        )
        .saying("array-cut-keeps-its-dtype"),
    );
    literal_grid(
        "list-and-array-slices-of-nested-values",
        &[Context::Select],
        nested_arrays(),
        &SLICE_RECEIVERS,
        the_slices(),
        // One offset, length or count that the width of each of these arrays holds: the grids of
        // the arrays of every class cross the values and the dtypes a constant is written with.
        Choices::of("value", [("1", Written::Integer(1))]),
        Choices::of("dtype", [("none", None)]),
    )
    .judge(judge_value)
    .assert_agree(&known, 100);
}

#[test]
fn the_index_get_reads_of_an_array_is_within_its_width_as_polars_says() {
    literal_grid(
        "array-get-indices-in-the-width",
        &[Context::Select],
        array_columns(),
        &SLICE_RECEIVERS,
        the_get_indices(),
        thinned_values(),
        thinned_words(),
    )
    .judge(judge_value)
    .assert_agree(&known_slices(), 54_648);
}

#[test]
fn every_index_get_reads_of_an_array_is_within_its_width_as_polars_says() {
    literal_grid(
        "array-get-indices-of-every-integer",
        &[Context::Select],
        few_arrays(),
        &SLICE_RECEIVERS,
        the_get_indices(),
        literals::values_of_run(8),
        literals::dtype_words_of_run(),
    )
    .judge(judge_value)
    .assert_agree(&known_slices(), 60_588);
}

#[test]
fn the_calls_that_cross_the_settings_with_the_literal_edges_hold_no_cell_of_list_sample() {
    // A Boolean set beside a count of billions of values asks Polars for a sample of that size,
    // which it draws at once with replacement, so the entry stays set aside however its parameters
    // are read: the grids of the samples cross the Boolean with the numeric values themselves.
    assert!(
        SET_ASIDE.iter().any(|(id, _)| *id == "Expr.list.sample"),
        "Expr.list.sample is no longer set aside"
    );
    let calls = value_calls(|_| true);
    assert!(
        calls
            .labels()
            .all(|label| !label.starts_with("Expr.list.sample")),
        "a cell of Expr.list.sample is crossed with the settings"
    );
    assert!(
        calls
            .left_out()
            .iter()
            .any(|left| left.label == "Expr.list.sample"),
        "Expr.list.sample is not left out of the calls by name"
    );
}
