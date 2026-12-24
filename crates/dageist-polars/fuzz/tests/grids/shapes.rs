//! The grids of this file hold `Expr.reshape` to Polars. They check that the walk and Polars both
//! allow or both refuse the step of each cell, and that the walk gives the dtype that Polars gives
//! at the end of the expression.
//!
//! `reshape` gives the values inside every `List` and `Array` of what it follows, in one `Array`
//! for each dimension after the first. A first dimension that is negative is inferred. Polars
//! refuses no size before it makes the rows of a zero dimension, so each cell is asked only where
//! the guard of the harness bounds its values: `dageist_polars_fuzz::shape_size`.
//!
//! What the grids cross:
//!
//! - every column of the world as the receiver, one of each dtype group in a quick run, with every
//!   form of the dimensions: none, one, two and three of them, a first dimension that is inferred,
//!   a negative one after the first, zeros, counts of values that fit and do not fit the rows, the
//!   edges of the values a column holds, and dimensions whose product wraps;
//! - every form of the receiver, a column, a scalar of it, its first row, a literal, a null and a
//!   literal without an explicit dtype, with every form of the dimensions;
//! - columns of `Int64`, of `Float64`, of `Date` and of every time unit, time zone and precision, a
//!   list and an array of each time unit, time zone and precision, and a column of empty lists as
//!   the receiver, as they are, imploded, in arrays of arrays and repeated by `repeat_by`;
//! - the counted receivers, in a select and in `with_columns`, alone and beside a column;
//! - every context;
//! - the methods of the `list` and `arr` namespaces that need no argument, and `explode`, after
//!   `reshape`;
//! - numeric literals without an explicit dtype at the edges through `reshape`, added to a column.
//!
//! Each cell asks Polars on a table with rows and on a table with none, in each of its engines.
//!
//! What the axes leave out, and why: in a quick run the grid of every column takes one column of
//! each dtype group. The grids of the forms and of the contexts cross the dtypes of
//! `two_expressions::own_receivers`. In the grid of the counts each receiver comes from a `Float64`
//! column or literal, except `a dynamic literal`, an integer literal without an explicit dtype. The
//! rule reads the dimensions and whether the receiver is a list or an array.

use dageist_catalog::{Applies, Entry};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, select};
use super::two_expressions::{ONE_VALUE, STREAMING, counts, own_receivers};
use super::value_methods::{Operand, operand_forms};

/// The dimensions of a `reshape`, by their labels.
const DIMENSIONS: [(&str, &[i64]); 28] = [
    ("(-1)", &[-1]),
    ("(-2)", &[-2]),
    ("(3)", &[3]),
    ("(1)", &[1]),
    ("(4)", &[4]),
    ("(0)", &[0]),
    ("(-1, 1)", &[-1, 1]),
    ("(-1, 3)", &[-1, 3]),
    ("(3, 1)", &[3, 1]),
    ("(1, 3)", &[1, 3]),
    ("(-1, 2)", &[-1, 2]),
    ("(2, -1)", &[2, -1]),
    ("(-1, -1)", &[-1, -1]),
    ("()", &[]),
    ("(3, 0)", &[3, 0]),
    ("(0, 3)", &[0, 3]),
    ("(-1, 0)", &[-1, 0]),
    ("(-1, 1, 1)", &[-1, 1, 1]),
    ("(-1, 3, 1)", &[-1, 3, 1]),
    ("(1, 1, 3)", &[1, 1, 3]),
    ("(3, 0, 4)", &[3, 0, 4]),
    ("(4294967295)", &[4_294_967_295]),
    ("(4294967296)", &[4_294_967_296]),
    ("(4294967295, 1)", &[4_294_967_295, 1]),
    ("(65536, 65536)", &[65_536, 65_536]),
    ("(4294967296, 0)", &[4_294_967_296, 0]),
    // The products of these two are 2 and 1 in the 64 bits of Polars' index.
    (
        "(-1, 6148914691236517206, 3)",
        &[-1, 6_148_914_691_236_517_206, 3],
    ),
    ("(274177, 67280421310721)", &[274_177, 67_280_421_310_721]),
];

/// The dimensions that the grids of the nested receivers, the counts and the contexts cross: one of
/// each that the walk counts and gives a dtype for.
const SHAPES: [&str; 9] = [
    "(-1)",
    "(3)",
    "(1)",
    "(-1, 1)",
    "(-1, 3)",
    "(3, 1)",
    "(1, 3)",
    "(3, 0)",
    "(-1, 3, 1)",
];

fn every_dimension() -> Choices<Vec<i64>> {
    Choices::of(
        "dimensions",
        DIMENSIONS.map(|(label, dimensions)| (label, dimensions.to_vec())),
    )
}

/// The dimensions of [`SHAPES`].
fn shapes() -> Choices<Vec<i64>> {
    every_dimension().keep_unless(|label, _| {
        (!SHAPES.contains(&label)).then(|| {
            "the grid of every column crosses every form of the dimensions, and the rule reads them \
             alone"
                .to_owned()
        })
    })
}

/// The call of `reshape` given `dimensions`.
fn reshape(dimensions: &[i64]) -> Value {
    let list: Vec<Value> = dimensions
        .iter()
        .map(|dimension| json!({ "integer": dimension }))
        .collect();
    call("Expr.reshape", json!({ "dimensions": { "list": list } }))
}

/// How the receiver is given: a value, and the methods before `reshape`.
#[derive(Debug, Clone)]
struct Receiver {
    operand: Operand,
    methods: Vec<Value>,
}

impl Receiver {
    fn column(column: &Column) -> Self {
        Self {
            operand: Operand::Column(column.clone(), Form::Column),
            methods: Vec::new(),
        }
    }

    fn column_of(&self) -> Column {
        match &self.operand {
            Operand::Column(column, _) => column.clone(),
            Operand::Literal(..) => World::get().column("Int64").clone(),
        }
    }

    fn expression(&self, context: ExpressionContext) -> Result<Value, String> {
        let held = match &self.operand {
            Operand::Column(column, form) => {
                let (root, methods) = given(column, *form, context, "as a receiver")?;
                expression_from(root, methods)
            }
            Operand::Literal(written, word) => written.expression(word.as_deref()),
        };
        Ok(if self.methods.is_empty() {
            held
        } else {
            then(held, self.methods.clone())
        })
    }
}

/// One cell of the grids of `reshape`.
#[derive(Default)]
struct Point {
    receiver: Option<Receiver>,
    /// A method before `reshape`, which makes the receiver nested.
    before: Option<Option<Value>>,
    dimensions: Option<Vec<i64>>,
    after: Option<&'static Entry>,
    /// Whether the step is `with_columns`, and whether a column stands beside the expression.
    step: Option<(bool, bool)>,
    context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn context(&self) -> ExpressionContext {
        self.context.unwrap_or_else(select)
    }

    fn expression(&self) -> Result<Value, String> {
        let receiver = self.receiver.as_ref().ok_or("no receiver")?;
        let dimensions = self.dimensions.as_ref().ok_or("no dimensions")?;
        let held = receiver.expression(self.context())?;
        let mut methods: Vec<Value> = self.before.iter().flatten().cloned().collect();
        methods.push(reshape(dimensions));
        if let Some(entry) = self.after {
            methods.push(method_of(entry, &receiver.column_of())?);
        }
        Ok(then(held, methods))
    }

    fn case(&self) -> Result<Case, String> {
        let held = self.expression()?;
        let receiver = self.receiver.as_ref().ok_or("no receiver")?;
        let column_of = receiver.column_of();
        let working = World::get().of(&[column_of.label.as_str()]);
        let (with_columns, beside) = self.step.unwrap_or((false, false));
        let beside = beside.then(|| column("n"));
        match self.context() {
            ExpressionContext::Context(context)
                if context == select_context() && (with_columns || beside.is_some()) =>
            {
                let mut items = vec![held];
                items.extend(beside);
                let step = if with_columns {
                    "LazyFrame.with_columns"
                } else {
                    "LazyFrame.select"
                };
                Case::of_step(
                    step,
                    json!({ "exprs": many(items) }),
                    working,
                    Connections::new(),
                )
            }
            ExpressionContext::Context(context) => contexts::at(context, held, working),
            ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
                let mut over = json!({ "partition_by": many(vec![column("k")]) });
                if self.context() == ExpressionContext::WindowThatJoins {
                    over["mapping_strategy"] = json!({ "choice": "join" });
                }
                Case::of_step(
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                    working,
                    Connections::new(),
                )
            }
            ExpressionContext::PivotAggregate => Case::of_step(
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["k"] },
                    "on_columns": { "table": "on_k" },
                    "index": { "columns": ["n"] },
                    "values": { "columns": [column_of.name] },
                    "aggregate_function": held,
                }),
                working,
                Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
            ),
        }
    }
}

fn select_context() -> dageist_catalog::allowed::Context {
    dageist_catalog::allowed::Context::step(dageist_catalog::allowed::Outer::Select)
}

/// The method `entry`, given what it needs, after what `reshape` gives of the values of `held`.
fn method_of(entry: &'static Entry, held: &Column) -> Result<Value, String> {
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler_of(entry, parameter, Some(held))?,
            );
        }
    }
    Ok(call(entry.id().as_str(), Value::Object(arguments)))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// The judgement of the case, with the dtype the walk gives at the end of the expression held to
/// what Polars resolves, where both allow it in a select.
fn judged_case(case: Result<Case, String>, engine: Engine, held: bool) -> Judged<Outcome> {
    let difference = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .and_then(exact_end_dtype_difference);
    let judged = question().on(engine).judge(case);
    match (judged.outcome(), difference) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn judged(point: &Point) -> Judged<Outcome> {
    let held = point.context() == select() && point.step.is_none_or(|(_, beside)| !beside);
    judged_case(point.case(), point.engine.expect("an engine"), held)
}

fn in_a_select() -> Choices<ExpressionContext> {
    ExpressionContext::select_only(
        "the dtypes, the forms and the counts are crossed in a select only: the grid of every \
         context crosses what follows the rule of each context",
    )
}

/// Every column of the world in each form of the dimensions.
fn columns_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-columns")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = Some(Receiver::column(column));
        })
        .axis(every_dimension(), |point, dimensions| {
            point.dimensions = Some(dimensions.clone());
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The forms of a receiver: those of a column as an operand, and a literal without an explicit
/// dtype.
fn receiver_forms() -> Choices<Form> {
    operand_forms().with("a dynamic literal", Form::IntegerWithoutDtype)
}

/// The grid of every form of a few receivers with every form of the dimensions.
fn forms_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-forms")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(Receiver::column(column));
        })
        .axis(receiver_forms(), |point, form| {
            if let Some(Receiver {
                operand: Operand::Column(_, held),
                ..
            }) = point.receiver.as_mut()
            {
                *held = *form;
            }
        })
        .axis(every_dimension(), |point, dimensions| {
            point.dimensions = Some(dimensions.clone());
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The scalar columns of every time unit, time zone and precision, the lists and arrays of them,
/// and the column of empty lists.
fn units_and_nested() -> Choices<Column> {
    let nested: Vec<_> = dageist_polars_fuzz::world::nested_units()
        .into_iter()
        .map(|(_, dtype)| dtype)
        .collect();
    World::get().columns("receiver").keep_unless(|label, column| {
        let kept = label == "empty lists"
            || nested.contains(&column.dtype)
            || matches!(
                column.dtype,
                DataType::Datetime(..)
                    | DataType::Duration(_)
                    | DataType::Date
                    | DataType::Decimal(..)
                    | DataType::Int64
                    | DataType::Float64
            );
        (!kept).then(|| {
            "the grid crosses the time units, the time zones and the precisions of the inner dtype, \
             beside `Int64`, `Float64` and `Date`: the grid of every column crosses every class"
                .to_owned()
        })
    })
}

/// What stands before `reshape`: nothing, `implode`, a `reshape` into arrays of arrays, or
/// `repeat_by`, which makes a list of what the column holds, and so lists of lists of a list.
fn before() -> Choices<Option<Value>> {
    Choices::of(
        "before",
        [
            ("nothing", None),
            ("implode", Some(call("Expr.implode", json!({})))),
            ("arrays of arrays", Some(reshape(&[-1, 1, 1]))),
            (
                "repeat_by",
                Some(call(
                    "Expr.repeat_by",
                    json!({ "by": doc::integer_literal(2) }),
                )),
            ),
        ],
    )
}

/// The grid of the inner dtypes, of lists, arrays and nested ones.
fn nested_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-nested")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(units_and_nested(), |point, column| {
            point.receiver = Some(Receiver::column(column));
        })
        .axis(before(), |point, before| {
            point.before = Some(before.clone())
        })
        .axis(shapes(), |point, dimensions| {
            point.dimensions = Some(dimensions.clone());
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The counted receivers.
fn counted() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for (label, (operand, methods)) in counts("receiver").iter() {
        axis = axis.with(
            label.to_owned(),
            Receiver {
                operand: operand.clone(),
                methods: methods.clone(),
            },
        );
    }
    axis.leave_out(
        "every other dtype",
        "each counted receiver comes from a `Float64` column or literal, except `a dynamic \
         literal`, an integer literal without an explicit dtype: the count of values is what the \
         grid crosses, and the grid of every column crosses the dtypes",
    )
}

/// The grid of the counted receivers, in a select and in `with_columns`, alone and beside a column.
fn counts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-counts")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(counted(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(shapes(), |point, dimensions| {
            point.dimensions = Some(dimensions.clone());
        })
        .axis(
            Choices::of(
                "step",
                [
                    ("select alone", (false, false)),
                    ("select beside a column", (false, true)),
                    ("with_columns alone", (true, false)),
                    ("with_columns beside a column", (true, true)),
                ],
            ),
            |point, step| point.step = Some(*step),
        )
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The grid of every context.
fn contexts_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-contexts")
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(own_receivers(), |point, column| {
            point.receiver = Some(Receiver::column(column));
        })
        .axis(operand_forms(), |point, form| {
            if let Some(Receiver {
                operand: Operand::Column(_, held),
                ..
            }) = point.receiver.as_mut()
            {
                *held = *form;
            }
        })
        .axis(shapes(), |point, dimensions| {
            point.dimensions = Some(dimensions.clone());
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// The methods of the `list` and `arr` namespaces and `explode`, which read what `reshape` gives.
fn methods() -> Choices<&'static Entry> {
    axes::entries("method", Applies::Expression).keep_unless(|id, entry| {
        if !(id.starts_with("Expr.list.") || id.starts_with("Expr.arr.") || id == "Expr.explode") {
            return Some("it takes nothing out of a list or an array".to_owned());
        }
        entry
            .parameters()
            .iter()
            .any(|parameter| parameter.is_needed())
            .then(|| {
                "a method that is given an argument is held by the grids of the list and array \
                 methods; what this grid holds is the dtype that a method reads of what `reshape` \
                 gives"
                    .to_owned()
            })
    })
}

/// The grid of what follows `reshape`: each method of the arrays it gives.
fn followed_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("reshape-followed")
        .axis(in_a_select(), |point, context| {
            point.context = Some(*context)
        })
        .axis(units_and_nested(), |point, column| {
            point.receiver = Some(Receiver::column(column));
        })
        .axis(
            Choices::of(
                "dimensions",
                [
                    ("(-1)", vec![-1_i64]),
                    ("(-1, 1)", vec![-1, 1]),
                    ("(1, 3)", vec![1, 3]),
                ],
            )
            .leave_out(
                "every other form",
                "what the grid holds is what a method reads of the arrays: a column, arrays of one \
                 value and arrays of three. The grid of every column crosses every form",
            ),
            |point, dimensions| point.dimensions = Some(dimensions.clone()),
        )
        .axis(methods(), |point, entry| point.after = Some(entry))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(judged)
}

/// One cell of the grid of the literals without an explicit dtype.
#[derive(Default)]
struct Dynamic {
    literal: Option<Written>,
    dimensions: Option<Vec<i64>>,
    after: Option<&'static str>,
    beside: Option<Column>,
    engine: Option<Engine>,
}

/// The integers and the floats at the edges, without an explicit dtype.
fn numbers() -> Choices<Written> {
    let mut axis = Choices::new("literal");
    for values in [
        literals::of_run(literals::edge_integers(), 8),
        literals::of_run(literals::edge_floats(), 8),
    ] {
        for (label, written) in values.iter() {
            axis = axis.with(label.to_owned(), written.clone());
        }
    }
    axis.leave_out(
        "a value that is no number",
        "a string, a Boolean or a null keeps no dynamic dtype",
    )
}

/// The columns the value is added to.
fn beside() -> Choices<Column> {
    World::get().classes("column").keep_unless(|label, _| {
        (!["Int8", "Int64", "Float32"].contains(&label)).then(|| {
            "the literal falls back to `Int32` or `Float64`, so that a column of `Int8`, `Int64` \
             or `Float32` tells whether it stayed dynamic"
                .to_owned()
        })
    })
}

impl Dynamic {
    fn case(&self) -> Result<Case, String> {
        let literal = self.literal.as_ref().ok_or("no literal")?;
        let dimensions = self.dimensions.as_ref().ok_or("no dimensions")?;
        let beside = self.beside.as_ref().ok_or("no column")?;
        let mut methods = vec![reshape(dimensions)];
        match self.after.ok_or("nothing after")? {
            "nothing" => {}
            "first" => methods.push(call("Expr.first", json!({}))),
            "arr.first" => methods.push(call("Expr.arr.first", json!({}))),
            "arr.sum" => methods.push(call("Expr.arr.sum", json!({}))),
            "explode" => methods.push(call("Expr.explode", json!({}))),
            "reshape again" => methods.push(reshape(&[-1])),
            _ => return Err("no method".to_owned()),
        }
        methods.push(call("Expr.add", json!({ "other": column(&beside.name) })));
        let taken = then(literal.expression(None), methods);
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![taken]) }),
            World::get().of(&[beside.label.as_str()]),
            Connections::new(),
        )
    }
}

fn dynamic_grid() -> Verdicts<Outcome> {
    Grid::<Dynamic>::new("reshape-of-a-literal-without-a-dtype")
        .axis(numbers(), |point, literal| {
            point.literal = Some(literal.clone())
        })
        .axis(
            Choices::of(
                "dimensions",
                [
                    ("(-1)", vec![-1_i64]),
                    ("(1)", vec![1]),
                    ("(-1, 1)", vec![-1, 1]),
                    ("(1, 1, 1)", vec![1, 1, 1]),
                ],
            )
            .leave_out(
                "every other form",
                "what the grid holds is the dtype of a literal of one value given another shape: \
                 these hold arrays up to two deep",
            ),
            |point, dimensions| point.dimensions = Some(dimensions.clone()),
        )
        .axis(
            Choices::of(
                "after",
                [
                    "nothing",
                    "first",
                    "arr.first",
                    "arr.sum",
                    "explode",
                    "reshape again",
                ]
                .map(|after| (after, after)),
            ),
            |point, after| point.after = Some(after),
        )
        .axis(beside(), |point, beside| {
            point.beside = Some(beside.clone())
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| judged_case(point.case(), point.engine.expect("an engine"), true))
}

/// The dimensions that say how many values each row and array holds, with none inferred and no
/// zero, which fit only as many values as they multiply to.
const FIXED: [&str; 9] = [
    "(3)",
    "(1)",
    "(4)",
    "(3, 1)",
    "(1, 3)",
    "(1, 1, 3)",
    "(4294967295)",
    "(4294967295, 1)",
    "(65536, 65536)",
];

/// The dimensions whose inferred first one is what a value of the rest divides into.
const DIVIDED: [&str; 3] = ["(-1, 2)", "(-1, 3)", "(-1, 3, 1)"];

/// The dimensions that hold a zero.
const WITH_A_ZERO: [&str; 5] = ["(0)", "(3, 0)", "(0, 3)", "(-1, 0)", "(3, 0, 4)"];

/// The time units and the precisions that a column of another dtype than the class's example has.
const OTHER_PARTS: [&str; 5] = [
    "Datetime(ms",
    "Datetime(ns",
    "Duration(ms",
    "Duration(ns",
    "Decimal(38",
];

/// The forms of a receiver that the call makes one value of.
const ONE_VALUE_OF_A_FORM: [&str; 4] = [
    "a literal",
    "a null with an explicit dtype",
    "a scalar",
    "a dynamic literal",
];

/// The counted receivers that the call makes one value of.
const ONE_VALUE_OF_A_RECEIVER: [&str; 5] = [
    "a literal",
    "a null with an explicit dtype",
    "a scalar",
    "a dynamic literal",
    "a sum",
];

/// The shapes that take a fixed count of values, more than one.
const MORE_THAN_ONE: [&str; 7] = [
    "(3)",
    "(4)",
    "(3, 1)",
    "(1, 3)",
    "(1, 1, 3)",
    "(4294967295)",
    "(4294967295, 1)",
];

/// The shapes that one value does not fill: a fixed count of more than one value, an inferred
/// dimension before a two or a three, and a zero.
const NOT_ONE_VALUE: [&str; 15] = [
    "(3)",
    "(4)",
    "(3, 1)",
    "(1, 3)",
    "(1, 1, 3)",
    "(4294967295)",
    "(4294967295, 1)",
    "(-1, 2)",
    "(-1, 3)",
    "(-1, 3, 1)",
    "(0)",
    "(0, 3)",
    "(3, 0)",
    "(3, 0, 4)",
    "(-1, 0)",
];

/// The refusals of a shape for how many values there are, which the data or the call decide and the
/// walk does not hold to the shape.
fn what_the_values_decide() -> Vec<Known<Kind>> {
    // What the call makes one value of: a literal, a scalar of a column or a sum of it.
    let one_value = |pattern: Pattern| {
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern.one_of("dimensions", NOT_ONE_VALUE),
            "the call fixes one value of what `reshape` follows, which does not fill this shape, so \
             Polars refuses it on a table with rows. On a table with none, a window that joins and \
             a `group_by`/`agg` have no group, where Polars can take it. The walk counts what the \
             shape gives and does not hold the one value to the shape, so it allows the call \
             (#129)",
        )
        .saying_one_of(&[
            "cannot reshape array of size",
            "into shape containing a zero dimension",
        ])
    };
    // What the call holds to at most so many values, fewer than the shape takes.
    let at_most = |pattern: Pattern| {
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern,
            "the call holds what `reshape` follows to fewer values than the shape takes: the first \
             row is at most one value and `head(2)` at most two. The walk does not hold that bound \
             to the shape, so it allows the call (#129)",
        )
        .saying("cannot reshape array of size")
    };
    vec![
        one_value(Pattern::new().one_of("form", ONE_VALUE_OF_A_FORM)),
        one_value(Pattern::new().one_of("receiver", ONE_VALUE_OF_A_RECEIVER)),
        at_most(
            Pattern::new()
                .is("form", "the first row")
                .one_of("dimensions", MORE_THAN_ONE),
        ),
        at_most(
            Pattern::new()
                .is("receiver", "the first row")
                .one_of("dimensions", MORE_THAN_ONE),
        ),
        at_most(
            Pattern::new()
                .is("receiver", "two values")
                .one_of("dimensions", ["(3)", "(3, 1)", "(1, 3)"]),
        ),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dimensions", FIXED.into_iter().chain(DIVIDED)),
            "the values do not fill the shape, which Polars finds as it reads them: how many there \
             are, such as the three rows or the elements of their lists, the data decide",
        )
        .saying("cannot reshape array of size"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dimensions", WITH_A_ZERO),
            "a zero dimension takes no values only, which the data decide: here there are values",
        )
        .saying("into shape containing a zero dimension"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dimensions", FIXED),
            "no values fill a shape with no zero and no inferred dimension, which Polars refuses on \
             a table with no rows, or of empty lists alone: how many values there are the data \
             decide",
        )
        .saying("cannot reshape empty array into shape without zero dimension"),
    ]
}

/// The counts that the walk takes for a number other than the rows, where the table of three rows
/// equals them by chance, or where a value is one and not a scalar.
fn counts_that_polars_takes() -> Vec<Known<Kind>> {
    let one_value_beside_a_condition = |forms: &[&str], dimensions: &[&str]| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "select > condition.predicate",
                        "select > condition.value",
                        "group_key > condition.predicate",
                        "group_key > condition.value",
                    ],
                )
                .one_of("form", forms)
                .one_of("dimensions", dimensions),
            "what `reshape` gives here is one value, which Polars broadcasts to the rows beside \
             which the condition stands: the value of the receiver, or the one row that three \
             values make. The walk takes a count of one, or one the data decide, for no scalar \
             (#430)",
        )
        .saying(BESIDE_THE_ROWS)
    };
    let one = "what `reshape` gives here is one value: a value that is one for the whole table, \
               reshaped, or the one array that three rows make. The walk counts exactly one, or a \
               count the data decide, and neither is a scalar, so it refuses it beside the rows, \
               as Polars' in-memory engine does; its streaming engine broadcasts it (#430)";
    let one_value_beside_the_rows = |receivers: &[&str], dimensions: &[&str]| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("receiver", receivers)
                .one_of("dimensions", dimensions)
                .one_of("engine", STREAMING)
                .one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
            one,
        )
        .saying(BESIDE_THE_ROWS)
    };
    vec![
        one_value_beside_the_rows(&ONE_VALUE, &["(-1)", "(-1, 1)", "(1)"]),
        one_value_beside_the_rows(&["the first row"], &["(-1)", "(-1, 1)"]),
        one_value_beside_the_rows(&["a column"], &["(-1, 3)"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("context", "aggregate")
                .is("engine", "in memory")
                .one_of("form", ["a literal", "a null with an explicit dtype"])
                .is("dimensions", "(1)"),
            "a literal fills `(1)` with its one value. In a group by of the table with no rows \
             Polars' in-memory engine evaluates the aggregate for no group and refuses to shape no \
             value, where its streaming engine takes it (#430)",
        )
        .saying("cannot reshape empty array into shape without zero dimension"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "a dynamic literal")
                .one_of("dimensions", ["(-1)", "(-1, 1)", "(1)"])
                .is("engine", "in memory")
                .one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
            "the walk gives what `reshape` makes of a literal without an explicit dtype no class, \
             and judges no count of values of a value of no class, so that it does not refuse the \
             one value beside the rows, which Polars' in-memory engine does and its streaming \
             engine broadcasts (#237, #430)",
        )
        .saying("DataFrame height"),
        one_value_beside_a_condition(&ONE_VALUE_FORMS, &["(-1)", "(-1, 1)", "(1)"]),
        one_value_beside_a_condition(&["a column"], &["(-1, 3)"]),
    ]
}

/// The words of the walk's refusal of a count where a context takes the rows.
const NOT_THE_ROWS: &str = "An expression whose length the data or the arguments decide";

/// The contexts that take the rows where Polars broadcasts one value: a filter, the predicate or
/// the value of a condition, and the partitions of a window.
const BROADCASTS_ONE: [&str; 9] = [
    "filter",
    "filter > condition.predicate",
    "filter > condition.value",
    "filter > over.partition_by",
    "group_key > over.partition_by",
    "select > over.partition_by",
    "sort > condition.predicate",
    "sort > condition.value",
    "sort > over.partition_by",
];

/// The contexts where Polars' in-memory engine takes the shape on the table with no rows, where
/// its streaming engine refuses it.
const TAKEN_IN_MEMORY_ALONE: [&str; 8] = [
    "filter > condition.value",
    "filter > over.partition_by",
    "group_key > condition.value",
    "group_key > over.partition_by",
    "select > condition.value",
    "select > over.partition_by",
    "sort > condition.value",
    "sort > over.partition_by",
];

/// The words of the walk's refusal of a count beside the rows.
const BESIDE_THE_ROWS: &str = "rule values-meet-in-count";

/// The forms of a receiver that are one value, the last of them the first row of a column.
const ONE_VALUE_FORMS: [&str; 4] = [
    "a literal",
    "a null with an explicit dtype",
    "a scalar",
    "the first row",
];

/// One value as a key of a sort, of a receiver of `forms` given `dimensions`.
fn one_value_as_a_sort_key(forms: &[&str], dimensions: &[&str]) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("context", "sort")
            .one_of("form", forms)
            .one_of("dimensions", dimensions)
            .one_of("engine", ["streaming", "the one Polars picks"]),
        "what `reshape` gives here is one value, which Polars' streaming engine broadcasts as a \
         key of a sort and its in-memory engine refuses; the walk takes a count of one, or one the \
         data decide, for no scalar and refuses it in both (#430)",
    )
    .saying(NOT_THE_ROWS)
}

/// The counts where a context takes the rows: one value, which Polars broadcasts or one of its
/// engines refuses, and three, which the table of three rows equals by chance.
fn counts_where_the_rows_are_taken() -> Vec<Known<Kind>> {
    let one_value_in_memory = |form: &str, dimensions: &str| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", TAKEN_IN_MEMORY_ALONE)
                .is("engine", "in memory")
                .is("form", form.to_owned())
                .is("dimensions", dimensions.to_owned()),
            "what `reshape` gives here is one value, which Polars broadcasts. On the table with no \
             rows its in-memory engine takes the shape, where its streaming engine refuses it. The \
             walk takes a count of one for no scalar (#430)",
        )
        .saying_one_of(&[NOT_THE_ROWS, BESIDE_THE_ROWS])
    };
    vec![
        one_value_as_a_sort_key(&ONE_VALUE_FORMS[..3], &["(-1)", "(-1, 1)", "(1)"]),
        one_value_as_a_sort_key(&ONE_VALUE_FORMS[3..], &["(-1)", "(-1, 1)"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "sort")
                .is("form", "a column")
                .one_of("dimensions", ["(-1, 3)", "(-1, 3, 1)"])
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "what `reshape` gives here is the one row that three values make, which Polars' \
             streaming engine broadcasts as a key of a sort and its in-memory engine refuses; the \
             walk takes a count the data decide for a number other than the rows and refuses it in \
             both (#430)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", BROADCASTS_ONE)
                .one_of("form", ONE_VALUE_FORMS)
                .one_of("dimensions", ["(-1)", "(-1, 1)", "(1)"]),
            "what `reshape` gives here is one value, which Polars broadcasts to the rows; the walk \
             takes a count of one, or one the data decide, for no scalar (#430)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", BROADCASTS_ONE)
                .is("form", "a column")
                .one_of("dimensions", ["(-1, 3)", "(-1, 3, 1)"]),
            "what `reshape` gives here is the one row that three values make, which Polars \
             broadcasts to the rows; the walk takes a count the data decide for a number other \
             than the rows (#430)",
        )
        .saying(NOT_THE_ROWS),
        one_value_in_memory("a column", "(1, 3)"),
        one_value_in_memory("the first row", "(1)"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "filter > over.order_by",
                        "group_key > over.order_by",
                        "select > over.order_by",
                        "sort > over.order_by",
                    ],
                )
                .is("form", "a column")
                .one_of("dimensions", ["(3)", "(3, 1)"]),
            "what `reshape` gives here is three values, which equal the rows of the table by \
             chance, as a window's order: the walk takes a count for a number other than the rows \
             (#232)",
        )
        .saying(NOT_THE_ROWS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", TAKEN_IN_MEMORY_ALONE)
                .is("engine", "in memory")
                .is("form", "a column")
                .one_of("dimensions", ["(3)", "(3, 1)"]),
            "what `reshape` gives here is three values, which equal the rows of the table by \
             chance. On the table with no rows Polars' in-memory engine takes the shape, where its \
             streaming engine refuses it. The walk takes a count for a number other than the rows \
             (#232, #430)",
        )
        .saying_one_of(&[NOT_THE_ROWS, BESIDE_THE_ROWS]),
    ]
}

/// What the walk and Polars say apart, each with why.
fn known() -> Vec<Known<Kind>> {
    let mut known = what_the_values_decide();
    known.extend(counts_that_polars_takes());
    known.extend(counts_where_the_rows_are_taken());
    known.extend([
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("dimensions", "(4294967296, 0)"),
            "the walk refuses it, and the guard of the harness holds it, as Polars would make 2^32 \
             rows of it on a table with no rows",
        )
        .saying("makes the rows of a `reshape`"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("context", "group_key")
                .one_of("form", ["a literal", "a null with an explicit dtype"])
                .one_of("engine", STREAMING),
            "Polars' streaming engine panics when it builds the query plan of a grouping by a \
             literal that `reshape` gives another shape, where its in-memory engine does not. The \
             engine refuses the step by `group-keys-depend-on-the-table` before Polars is asked \
             (#292, #430)",
        )
        .saying("lower_group_by.rs"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "pivot aggregate")
                .one_of("dimensions", ["(-1)", "(-1, 1)"]),
            "Polars lets stand in a pivot an aggregate that gives one value for each row of its \
             group, or, of one value or of a literal, that one value, where the walk asks for one \
             value for each group: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "pivot aggregate")
                .one_of("form", ["a literal", "a null with an explicit dtype"])
                .is("dimensions", "(1)")
                .one_of("engine", STREAMING),
            "a literal given the shape `(1)` as a pivot's aggregate, which Polars' streaming engine \
             takes, where its in-memory engine refuses to shape no value on the table with no rows. \
             The walk refuses it, for its one value is no scalar (#430)",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter > condition.value")
                .is("receiver", "Boolean"),
            "the null literal of the other branch of the condition is no `Boolean` to the walk, \
             where the condition ends a predicate: stricter by design",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("dimensions", "(-1, 3, 1)")
                .is("form", "a column")
                .one_of(
                    "context",
                    ["select > condition.value", "group_key > condition.value"],
                ),
            "an array of arrays has no class, so the walk cannot tell what a condition gives of one \
             (#237)",
        )
        .saying("of `When.then` is not known"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "a column")
                .is("dimensions", "(-1, 3, 1)")
                .is("engine", "in memory")
                .one_of(
                    "step",
                    [
                        "select beside a column",
                        "with_columns alone",
                        "with_columns beside a column",
                    ],
                ),
            "an array of arrays has no class, and the walk judges no count of values of a value of \
             no class, so that it does not refuse the one row that three rows make beside the rows, \
             which Polars' in-memory engine does and its streaming engine broadcasts (#237, #430)",
        )
        .saying("DataFrame height"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("receiver", NO_CLASS),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell what \
             `reshape` gives of one (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("before", "arrays of arrays"),
            "an array of arrays has no class, so the walk cannot tell what `reshape` gives of one \
             (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("before", ["implode", "repeat_by"])
                .contains_one_of("receiver", ["List(", "Array(", "empty lists"]),
            "a list of lists or of arrays, which an imploded or a repeated list or array column is, \
             has no class, so the walk cannot tell what `reshape` gives of one (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "after",
                [
                    "nothing",
                    "first",
                    "arr.first",
                    "arr.sum",
                    "explode",
                    "reshape again",
                ],
            ),
            "Polars keeps a numeric literal without an explicit dtype dynamic through `reshape`, \
             so that what is taken of it adapts to the column beside it, and the walk gives it no \
             class and cannot tell what the calls after it give (#227)",
        )
        .saying("the dtype of the expression before"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .contains_one_of("method", ["Expr.arr.", "Expr.explode", "Expr.list.explode"])
                .contains_one_of("receiver", OTHER_PARTS),
            "after a method of an array, or an `explode`, the walk gives the dtype of the class the \
             tables measured, in `us` or as `Decimal(10, 2)`, and not the time unit or the \
             precision of the array (#425)",
        )
        .saying_one_of(&["Datetime(us", "Duration(us", "Decimal(10, 2)"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "method",
                    [
                        "Expr.arr.mean",
                        "Expr.arr.median",
                        "Expr.arr.std",
                        "Expr.arr.var",
                    ],
                )
                // Every `Date`, `Datetime` and list or array of them.
                .contains_one_of("receiver", ["Date"]),
            "Polars resolves the statistic of an array of temporal values as the temporal dtype \
             and gives a float in its rows, which the walk keeps as the refusal the tables record \
             (a Polars bug candidate, #292)",
        )
        .saying("and the rows give"),
    ]);
    // Each grid of this file holds the same list, and names the cells of some of its lines.
    known.into_iter().map(Known::shared).collect()
}

#[test]
fn every_class_given_to_reshape_is_what_polars_says() {
    columns_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_a_receiver_of_reshape_is_what_polars_says() {
    forms_grid().assert_agree(&known(), 100);
}

#[test]
fn reshape_of_nested_values_of_every_unit_is_what_polars_says() {
    nested_grid().assert_agree(&known(), 100);
}

#[test]
fn every_count_of_what_reshape_is_given_is_what_polars_says() {
    counts_grid().assert_agree(&known(), 100);
}

#[test]
fn reshape_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 100);
}

#[test]
fn every_method_after_reshape_is_what_polars_says() {
    followed_grid().assert_agree(&known(), 100);
}

#[test]
fn a_literal_without_a_dtype_through_reshape_is_what_polars_says() {
    dynamic_grid().assert_agree(&known(), 100);
}
