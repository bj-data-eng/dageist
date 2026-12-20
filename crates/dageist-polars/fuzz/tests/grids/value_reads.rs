//! Five methods that ask what the values are, read one, shorten them or cast them, held to Polars
//! over grids, both ways.
//!
//! The methods are `Expr.is_sorted`, which says whether the values are in order, `get`, which gives
//! the value at an index, `rle`, which gives each run of equal values with its length,
//! `to_physical`, which gives the values as they are stored, and `arr.reverse`, which reverses each
//! array of a column of arrays.
//!
//! Python refuses nothing of these before Polars is asked: `is_sorted` passes its two Boolean
//! parameters on as they are, each a Boolean or `None`; `get` reads its `index` as an expression,
//! and a number written alone is a literal; `arr.reverse` is `eval(element().reverse())`. Polars
//! refuses, whatever the values, a `get` whose index is not one value at schema resolution, and a
//! receiver that is no array for `arr.reverse`. What the rows decide, an index out of bounds, an
//! index that is no integer, and the values a call after `rle` reads, is for a `Known` line.
//!
//! What the grids cross:
//!
//! - the receiver of each method: a column of every class and dtype of the world, lists, arrays and
//!   structs included, each time unit, time zone and precision a column of its own, in each form:
//!   the column, one value of it, its first row, and a literal of the class (the grid of the
//!   receivers);
//! - each engine Polars executes a query with, the one it picks, the in-memory one and the
//!   streaming one, in every grid but the grid of the indexes of `get`, which asks the one it
//!   picks;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate (the grids of the contexts, of a call after a method, of the elements
//!   `to_physical` stores and of the made indexes);
//! - a call after each method, which reads what it gives: an aggregation, a slice of the rows and
//!   of each array, a call of the dtype, a field of the struct `rle` gives, and a window around
//!   them;
//! - the elements `to_physical` stores as another dtype, in a list, an array and a struct, and a
//!   call that reads them;
//! - the Boolean parameters: `descending` and `nulls_last` of `is_sorted` each not set, null, true
//!   and false; `null_on_oob` of `get` not set, true and false beside two indexes the sample holds
//!   and two it does not, and, in the grids of the indexes, not set and true;
//! - the `index` of `get`: a column of every class in each form, a numeric literal at the edges of
//!   the integers and of the floats given each dtype or none, a null given each dtype or none, and
//!   the expressions that are a scalar before execution, which Polars accepts, and those that slice
//!   one value from values, which it refuses;
//! - a struct made of each column, and a struct made of that struct.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives, the full name of it where both allow the call in a select, or both refuse
//! it, and the dtype of schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - the index and the Boolean parameters are crossed in a select, and the made indexes in every
//!   context: a context does not read a Boolean parameter or an index differently, except that
//!   Polars may not evaluate a call in a context, which the grids of every context cross each
//!   method with its base arguments for;
//! - `null_on_oob` as `None`: Python takes a `bool` for it and refuses `None` with a `TypeError`
//!   before Polars is asked; as false in the grids of the indexes, where it is the same as not set
//!   and the grid of its Boolean parameters holds it;
//! - the contexts and the calls after a method cross eight columns, which `own_receivers` names one
//!   by one with the column of its group that stands for each other, and the grid of the receivers
//!   crosses every column;
//! - no column of the world holds two equal neighbours, so no cell shows Polars refusing a count of
//!   runs of `rle` that differs from the rows: the axis of the tables says so;
//! - a column of no class (Binary, Categorical, Enum) is a receiver of the grids that cross every
//!   column, where the tables have no class for it and the walk says it cannot tell (#237).

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, column_then, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, KEYS, NO_CLASS, given, known_unbuildable, select};
use super::value_methods::{Operand, dtype_polars_gives, operands};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    IsSorted,
    Get,
    Rle,
    ToPhysical,
    ArrReverse,
}

impl Which {
    /// The five methods of the batch: the one list of the grids, which a test holds to the
    /// catalogue.
    const ALL: [Self; 5] = [
        Self::IsSorted,
        Self::Get,
        Self::Rle,
        Self::ToPhysical,
        Self::ArrReverse,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::IsSorted => "Expr.is_sorted",
            Self::Get => "Expr.get",
            Self::Rle => "Expr.rle",
            Self::ToPhysical => "Expr.to_physical",
            Self::ArrReverse => "Expr.arr.reverse",
        }
    }
}

/// Every method as an axis named `name`, with `keep` of them.
fn methods(name: &'static str, keep: impl Fn(Which) -> bool) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = if keep(which) {
            axis.with(which.id(), which)
        } else {
            axis.leave_out(
                which.id(),
                "the grid crosses what the method reads; the other grids of the file hold the rest",
            )
        };
    }
    axis
}

/// What `index` of `get` is.
#[derive(Debug, Clone)]
enum Index {
    /// An operand of the value grids: a column in a form, or a numeric or null literal.
    Given(Operand),
    /// An expression that is a scalar before execution, or that slices one value from values.
    Made(Made),
}

/// An expression a document writes as the index of `get`, which is a scalar or is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Made {
    /// The first value of the first value of a column.
    FirstOfFirst,
    /// The first value of a column, and one.
    FirstPlusOne,
    /// The number of rows, less one.
    LenLessOne,
    /// An integer literal and another.
    LiteralPlusLiteral,
    /// An integer literal given the dtype Int64 and another.
    ExplicitLiteralPlusLiteral,
    /// The first value of an integer literal.
    FirstOfLiteral,
    /// The value `get` gives of an integer literal.
    GetOfLiteral,
    /// The greatest value of a column.
    Max,
    /// The sum of a column, which the table's rows do not hold an index of.
    Sum,
    /// The sum of the first two values of a column.
    SumOfTwo,
    /// The sum of a column, sliced to its first value.
    SumHead,
    /// The first value of a column, sliced to its first value.
    FirstHead,
}

impl Made {
    const ALL: [Self; 12] = [
        Self::FirstOfFirst,
        Self::FirstPlusOne,
        Self::LenLessOne,
        Self::LiteralPlusLiteral,
        Self::ExplicitLiteralPlusLiteral,
        Self::FirstOfLiteral,
        Self::GetOfLiteral,
        Self::Max,
        Self::Sum,
        Self::SumOfTwo,
        Self::SumHead,
        Self::FirstHead,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::FirstOfFirst => "the first value of the first value",
            Self::FirstPlusOne => "the first value and one",
            Self::LenLessOne => "the rows less one",
            Self::LiteralPlusLiteral => "a number and a number",
            Self::ExplicitLiteralPlusLiteral => "a number of Int64 and a number",
            Self::FirstOfLiteral => "the first value of a number",
            Self::GetOfLiteral => "the value get gives of a number",
            Self::Max => "the maximum",
            Self::Sum => "the sum",
            Self::SumOfTwo => "the sum of two values",
            Self::SumHead => "the sum cut to one value",
            Self::FirstHead => "the first value cut to one value",
        }
    }

    /// The expression, over the integers of the column `n`.
    fn expression(self) -> Value {
        let first = || call("Expr.first", json!({}));
        let head = |count: i64| call("Expr.head", json!({ "n": doc::integer_literal(count) }));
        let plus_one = || call("Expr.add", json!({ "other": doc::integer_literal(1) }));
        match self {
            Self::FirstOfFirst => column_then("n", vec![first(), first()]),
            Self::FirstPlusOne => column_then("n", vec![first(), plus_one()]),
            Self::LenLessOne => expression_from(
                call("polars.len", json!({})),
                vec![call(
                    "Expr.sub",
                    json!({ "other": doc::integer_literal(1) }),
                )],
            ),
            Self::LiteralPlusLiteral => then(doc::integer_literal(1), [plus_one()]),
            Self::ExplicitLiteralPlusLiteral => then(
                Written::Integer(1).expression(Some("Int64")),
                [call(
                    "Expr.add",
                    json!({ "other": Written::Integer(1).expression(Some("Int64")) }),
                )],
            ),
            Self::FirstOfLiteral => then(doc::integer_literal(1), [first()]),
            Self::GetOfLiteral => then(
                doc::integer_literal(1),
                [call(
                    "Expr.get",
                    json!({ "index": doc::integer_literal(0) }),
                )],
            ),
            Self::Max => column_then("n", vec![call("Expr.max", json!({}))]),
            Self::Sum => column_then("n", vec![call("Expr.sum", json!({}))]),
            Self::SumOfTwo => column_then("n", vec![head(2), call("Expr.sum", json!({}))]),
            Self::SumHead => column_then("n", vec![call("Expr.sum", json!({})), head(1)]),
            Self::FirstHead => column_then("n", vec![first(), head(1)]),
        }
    }
}

/// How a Boolean parameter is given: left to its default, `None` where Python's parameter takes
/// `None`, true and false.
fn boolean_settings(name: &'static str, none: bool) -> Choices<Option<Option<bool>>> {
    let mut axis = Choices::new(name).with("not set", None);
    axis = if none {
        axis.with("none", Some(None))
    } else {
        axis.leave_out(
            "none",
            "Python takes a bool for the Boolean parameter and refuses None with a TypeError before \
             Polars is asked",
        )
    };
    axis.with("true", Some(Some(true)))
        .with("false", Some(Some(false)))
}

/// The two ways the grids of the indexes give `null_on_oob`: not set, which is false, and true.
fn null_on_oob_of_the_indexes() -> Choices<bool> {
    Choices::of("null_on_oob", [("not set", false), ("true", true)])
        .leave_out(
            "false",
            "it is what not set is, and the grid of the Boolean parameters of `get` holds it",
        )
        .leave_out(
            "none",
            "Python takes a bool for the Boolean parameter and refuses None with a TypeError before \
             Polars is asked",
        )
}

/// The argument that holds a Boolean parameter given `how`, where it is given.
fn boolean_argument(how: Option<bool>) -> Value {
    match how {
        Some(set) => doc::boolean(set),
        None => json!({ "boolean": null }),
    }
}

/// A call after a method, which reads what the method gives.
#[derive(Debug, Clone)]
struct After {
    which: Which,
    label: &'static str,
    methods: Vec<Value>,
}

/// The calls after each method, each as an axis choice labelled with both. The calls read what the
/// method gives: an aggregation, a slice, a call that follows the dtype, and a field of a struct.
fn afters() -> Choices<After> {
    let plain = |id: &str| call(id, json!({}));
    let int64_one = || Written::Integer(1).expression(Some("Int64"));
    let mut listed: Vec<After> = Vec::new();
    let mut add = |which: Which, label: &'static str, methods: Vec<Value>| {
        listed.push(After {
            which,
            label,
            methods,
        });
    };
    for which in Which::ALL {
        add(which, "nothing", Vec::new());
    }
    add(Which::IsSorted, "not", vec![plain("Expr.not_")]);
    add(Which::IsSorted, "sum", vec![plain("Expr.sum")]);
    add(Which::IsSorted, "first", vec![plain("Expr.first")]);
    add(Which::Get, "first", vec![plain("Expr.first")]);
    add(Which::Get, "is null", vec![plain("Expr.is_null")]);
    add(Which::Get, "sum", vec![plain("Expr.sum")]);
    add(
        Which::Get,
        "add",
        vec![call("Expr.add", json!({ "other": int64_one() }))],
    );
    add(
        Which::Rle,
        "the field len",
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": "len" } }),
        )],
    );
    add(
        Which::Rle,
        "the field value",
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": "value" } }),
        )],
    );
    add(
        Which::Rle,
        "the field len, summed",
        vec![
            call("Expr.struct.field", json!({ "name": { "field": "len" } })),
            plain("Expr.sum"),
        ],
    );
    for (label, id) in [
        ("first", "Expr.first"),
        ("last", "Expr.last"),
        ("shift", "Expr.shift"),
        ("min", "Expr.min"),
        ("max", "Expr.max"),
        ("arg_max", "Expr.arg_max"),
        ("sort", "Expr.sort"),
        ("unique", "Expr.unique"),
        ("mode", "Expr.mode"),
        ("len", "Expr.len"),
    ] {
        add(Which::Rle, label, vec![plain(id)]);
    }
    for (label, id) in [
        ("sum", "Expr.sum"),
        ("min", "Expr.min"),
        ("mean", "Expr.mean"),
        ("first", "Expr.first"),
        ("sort", "Expr.sort"),
        ("is null", "Expr.is_null"),
        ("year of a date", "Expr.dt.year"),
    ] {
        add(Which::ToPhysical, label, vec![plain(id)]);
    }
    add(
        Which::ToPhysical,
        "add",
        vec![call("Expr.add", json!({ "other": int64_one() }))],
    );
    for (label, id) in [
        ("first", "Expr.first"),
        ("last", "Expr.last"),
        ("n_unique", "Expr.n_unique"),
        ("arr.sum", "Expr.arr.sum"),
        ("arr.to_list", "Expr.arr.to_list"),
        ("arr.reverse", "Expr.arr.reverse"),
    ] {
        add(Which::ArrReverse, label, vec![plain(id)]);
    }
    add(
        Which::ArrReverse,
        "arr.head",
        vec![call(
            "Expr.arr.head",
            json!({ "n": doc::integer_literal(1) }),
        )],
    );
    add(
        Which::ArrReverse,
        "arr.get",
        vec![call(
            "Expr.arr.get",
            json!({ "index": doc::integer_literal(0) }),
        )],
    );
    // The slices of the rows, and the slices of each array as an array, which the width of the
    // array the slice makes is read from.
    add(
        Which::ArrReverse,
        "head",
        vec![call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
    );
    add(
        Which::ArrReverse,
        "tail",
        vec![call("Expr.tail", json!({ "n": doc::integer_literal(2) }))],
    );
    add(
        Which::ArrReverse,
        "slice",
        vec![call(
            "Expr.slice",
            json!({ "offset": doc::integer_literal(1), "length": doc::integer_literal(1) }),
        )],
    );
    add(
        Which::ArrReverse,
        "arr.head as an array",
        vec![call(
            "Expr.arr.head",
            json!({ "n": doc::integer_literal(2), "as_array": doc::boolean(true) }),
        )],
    );
    add(
        Which::ArrReverse,
        "arr.tail as an array",
        vec![call(
            "Expr.arr.tail",
            json!({ "n": doc::integer_literal(2), "as_array": doc::boolean(true) }),
        )],
    );
    add(
        Which::ArrReverse,
        "arr.slice as an array",
        vec![call(
            "Expr.arr.slice",
            json!({
                "offset": doc::integer_literal(0),
                "length": doc::integer_literal(2),
                "as_array": doc::boolean(true),
            }),
        )],
    );
    let mut axis = Choices::new("call after");
    for after in listed {
        axis = axis.with(format!("{} then {}", after.which.id(), after.label), after);
    }
    axis
}

/// What the column a method follows is made into before the method is asked: no change, a struct of
/// it, or a struct of a struct of it, whose fields the walk carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrap {
    Unwrapped,
    Struct,
    StructOfStruct,
}

/// What a cell asks: one call of a method, in a context, on a column.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    arguments: Map<String, Value>,
    receiver: Column,
    form: Form,
    /// The `index` of `get`.
    index: Option<Index>,
    /// The methods that follow the call.
    after: Vec<Value>,
    /// What the receiver is made into first.
    wrap: Wrap,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (mut root, mut methods) = given(
        &spec.receiver,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )?;
    for _ in 0..match spec.wrap {
        Wrap::Unwrapped => 0,
        Wrap::Struct => 1,
        Wrap::StructOfStruct => 2,
    } {
        let made = expression_from(root, methods);
        root = call("polars.struct", json!({ "exprs": many(vec![made]) }));
        methods = Vec::new();
    }
    let mut arguments = spec.arguments.clone();
    if let Some(index) = &spec.index {
        let held = match index {
            Index::Given(Operand::Column(column, form)) => {
                let (root, methods) =
                    given(column, *form, spec.expression_context, "as the index")?;
                expression_from(root, methods)
            }
            Index::Given(Operand::Literal(written, word)) => written.expression(word.as_deref()),
            Index::Made(made) => made.expression(),
        };
        arguments.insert("index".to_owned(), held);
    }
    methods.push(call(spec.which.id(), Value::Object(arguments)));
    methods.extend(spec.after.iter().cloned());
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some(Index::Given(Operand::Column(index, _))) = &spec.index {
        labels.push(index.label.as_str());
    }
    let working = World::get().of(&labels);
    match spec.expression_context {
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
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
                "values": { "columns": [spec.receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

/// What no cell shows of the tables: the columns of the world hold no two equal neighbours, so the
/// runs of `rle` are as many as the rows, or one for a column of nulls.
const NO_EQUAL_NEIGHBOURS: &str = "no column of the world holds two equal values beside one another, so no cell shows \
     Polars refusing a count of runs of `rle` that differs from the table's rows";

/// Every column of the world, as the receiver of the grids that cross every class: no quick run
/// thins it, for each time unit, time zone and precision the walk claims is a column of its own and
/// the axis is small.
fn receivers() -> Choices<Column> {
    World::get()
        .columns("receiver")
        .leave_out("a table with equal neighbours", NO_EQUAL_NEIGHBOURS)
}

/// The columns that stand as the receiver where a grid crosses a context, a call after or an
/// argument: one integer, string, float, date, `Datetime`, list, array and struct, so that the
/// groups the methods read differently are each met. Every other column of the world is left out by
/// name, with the column of its group that stands for it where there is one; the grid of the
/// receivers crosses every column.
const OWN_RECEIVERS: [&str; 8] = [
    "Int64",
    "String",
    "Float64",
    "Date",
    "Datetime(us)",
    "List(Int64)",
    "Array(Int64, 2)",
    "Struct(x: Int64, y: String)",
];

fn own_receivers() -> Choices<Column> {
    World::get()
        .columns("receiver")
        .keep_unless(|label, column| {
            if OWN_RECEIVERS.contains(&label) {
                return None;
            }
            let dtype_group = column.dtype_group();
            let standing = OWN_RECEIVERS
                .iter()
                .find(|kept| World::get().column(kept).dtype_group() == dtype_group);
            Some(match standing {
                Some(kept) => format!(
                    "`{kept}` stands for the dtype group {dtype_group}; the grid of the receivers crosses it"
                ),
                None => format!("the grid of the receivers alone crosses the dtype group {dtype_group}"),
            })
        })
        .leave_out("a table with equal neighbours", NO_EQUAL_NEIGHBOURS)
}

/// The engines a query is executed in: the one Polars picks for the query, and each of the two,
/// which part on the order of the fields `rle` gives and on what a call after it reads.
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

fn forms() -> Choices<Form> {
    Form::axis("form")
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    arguments: Map<String, Value>,
    receiver: Option<Column>,
    form: Option<Form>,
    index: Option<Index>,
    after: Vec<Value>,
    wrap: Option<Wrap>,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            arguments: self.arguments.clone(),
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            index: self.index.clone(),
            after: self.after.clone(),
            wrap: self.wrap.unwrap_or(Wrap::Unwrapped),
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The method is the one given, with the arguments it is given where a cell varies nothing: the
    /// Boolean parameters left to their defaults, and `get` given the index 0 and told to give a
    /// null where the values hold none, as the tables measure it.
    fn call(&mut self, which: Which) {
        self.which = Some(which);
        self.arguments = Map::new();
        self.index = None;
        self.after.clear();
        if which == Which::Get {
            self.index = Some(Index::Given(Operand::Literal(Written::Integer(0), None)));
            self.arguments
                .insert("null_on_oob".to_owned(), doc::boolean(true));
        }
    }
}

/// The dtype Polars resolves for what the first expression of a select gives, as the tables write
/// it.
fn schema_dtype(case: &Case) -> Option<String> {
    let step = &case.document.steps()[0];
    let no_tables = |_: &str| None;
    let planned = dageist_polars_fuzz::panics::watch(|| {
        dageist_polars_fuzz::ask::resolve_schema(
            step,
            0,
            &case.working,
            dageist_polars_fuzz::ask::Connected::tables(&no_tables),
        )
    })
    .ok()??;
    match planned.traces.last()?.methods.last()? {
        dageist_polars_fuzz::ask::Said::Dtype(_, said, _) => Some(said.clone()),
        _ => None,
    }
}

/// Where the dtype of the first column the rows of the select give, on the table of three rows and
/// on the table of zero rows, in the engine the cell asks, is not the dtype Polars resolves for it,
/// with the fields of a struct in the order each gives them: the words of how.
fn execution_dtype_differs_from_schema(case: &Case, engine: Engine) -> Option<String> {
    let planned = schema_dtype(case)?;
    let step = &case.document.steps()[0];
    let no_tables = |_: &str| None;
    for (label, working) in [
        ("the rows", case.working.clone()),
        ("the table with no rows", case.working.clear()),
    ] {
        let frame = dageist_polars_fuzz::panics::watch(|| {
            dageist_polars_fuzz::ask::collect_on(
                engine,
                step,
                0,
                &working,
                dageist_polars_fuzz::ask::Connected::tables(&no_tables),
                100,
            )
        })
        .ok()?
        .ok()?;
        let column = frame.columns().first()?;
        let given = dageist_catalog::allowed::dtype_name(
            &dageist_polars::polars_types::from_polars_dtype(column.dtype()),
        );
        if given != planned {
            return Some(format!(
                "{label} give {given} in {engine:?}, Polars resolves {planned}"
            ));
        }
    }
    None
}

fn judged(point: &Point, question: &Question) -> Judged<dageist_polars_fuzz::judge::Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case.as_ref().ok().filter(|_| held).map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        // The dtype the rows give, which a cell both allow may not give as it resolves: the case is
        // built again where the cell is one of a select, as the schema is read from it.
        (Outcome::BothAllow, None) if held => point
            .spec()
            .and_then(|spec| case_of(&spec).map(|case| (spec, case)))
            .ok()
            .and_then(|(spec, case)| {
                // The dtype in full the walk gives after the method and at the end of the
                // expression, and the dtype the rows give, held to the schema.
                dageist_polars_fuzz::judge::exact_method_dtype_difference(
                    &case,
                    spec.form.methods().len(),
                )
                .or_else(|| dageist_polars_fuzz::judge::exact_end_dtype_difference(&case))
                .or_else(|| execution_dtype_differs_from_schema(&case, question.engine))
            })
            .map_or(judged, |difference| {
                Judged::new(Outcome::DtypeDiffers(difference))
            }),
        _ => judged,
    }
}

/// Why the grids that cross an argument stand in a select only.
const SELECT_ONLY_ARGUMENTS: &str = "every Boolean parameter and every index is crossed in a select \
     only: a context does not read a Boolean parameter or an index differently, except that Polars \
     may not evaluate a call in a context, and the refusals of an index are Polars', in every \
     context; the grids of every context cross each method with the arguments it is given where a \
     cell varies nothing";

/// The grid of every class of receiver in every form and engine, for each method with its base
/// arguments.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method with its base arguments, over the receivers of the
/// groups the methods read differently, in each engine.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of a call after each method, in every context, over the receivers of the groups the
/// methods read differently, in each engine.
fn after_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-calls-after")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(afters(), |point, after| {
            point.call(after.which);
            point.after.clone_from(&after.methods);
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a call after the method reads: the \
                 grids of the receivers and of every context cross every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// What `to_physical` is read through: a column, what it is made into, and the calls that read
/// what it gives.
#[derive(Debug, Clone)]
struct Stored {
    receiver: Column,
    wrap: Wrap,
    methods: Vec<Value>,
}

/// The reads of the elements and fields `to_physical` stores as another dtype: the elements of a
/// list and of an array of dates and of naive `Datetime`s, and the field of a struct made of a
/// column of each dtype it stores as another, a list and an array of dates among them.
fn stored_elements() -> Choices<Stored> {
    let world = World::get();
    let plain = |id: &str| call(id, json!({}));
    let get_at_index = |id: &str| call(id, json!({ "index": doc::integer_literal(0) }));
    let mut axis = Choices::new("read");
    for label in ["List(Date)", "List(Datetime(us))"] {
        for (read, method) in [
            ("list.sum", plain("Expr.list.sum")),
            ("list.first", plain("Expr.list.first")),
            ("list.max", plain("Expr.list.max")),
            ("list.get", get_at_index("Expr.list.get")),
        ] {
            axis = axis.with(
                format!("{label} then {read}"),
                Stored {
                    receiver: world.column(label).clone(),
                    wrap: Wrap::Unwrapped,
                    methods: vec![method],
                },
            );
        }
    }
    for label in ["Array(Date, 2)", "Array(Datetime(us), 2)"] {
        for (read, method) in [
            ("arr.sum", plain("Expr.arr.sum")),
            ("arr.first", plain("Expr.arr.first")),
            ("arr.max", plain("Expr.arr.max")),
            ("arr.get", get_at_index("Expr.arr.get")),
        ] {
            axis = axis.with(
                format!("{label} then {read}"),
                Stored {
                    receiver: world.column(label).clone(),
                    wrap: Wrap::Unwrapped,
                    methods: vec![method],
                },
            );
        }
    }
    for (label, read) in [
        ("Date", "Expr.sum"),
        ("Datetime(us)", "Expr.sum"),
        ("Datetime(us, UTC)", "Expr.max"),
        ("Duration(us)", "Expr.sum"),
        ("Time", "Expr.max"),
        ("Decimal(10, 2)", "Expr.sum"),
        ("List(Date)", "Expr.list.sum"),
        ("Array(Date, 2)", "Expr.arr.sum"),
    ] {
        let column = world.column(label);
        axis = axis.with(
            format!("a struct of {label}, its field, then {read}"),
            Stored {
                receiver: column.clone(),
                wrap: Wrap::Struct,
                methods: vec![
                    call(
                        "Expr.struct.field",
                        json!({ "name": { "field": column.name } }),
                    ),
                    plain(read),
                ],
            },
        );
    }
    axis.leave_out(
        "a list or an array of datetimes in a zone, of lengths of time, of times of day \
         or of decimals",
        "`to_physical` stores their elements as Int64, or as Int128 for a decimal, which Polars \
         accepts, and the tables hold no row of them, so the walk refuses it by the rule \
         element-dtype-is-measured and no read after it is asked: the grid of the receivers \
         crosses each of these lists and arrays, with the line that holds the refusal citing #429",
    )
    .leave_out(
        "a list or an array of datetimes in no zone in the milliseconds or the \
         nanoseconds",
        "the walk reads them as the class of naive Datetimes, as it reads those of the \
         microseconds, and `to_physical` stores them as the same Int64, a list or an array of \
         `Int64` whatever the time unit, so that the cells crossed for the microseconds stand for \
         them",
    )
    .leave_out(
        "a list or an array of integers, floats, text, flags or nulls",
        "`to_physical` gives them as they are, so a read after it is the read of the list or the \
         array itself, which the grids of the lists and arrays hold for each inner dtype; those \
         the tables do not measure, the numerics of other widths and the nulls, the walk refuses \
         by the rule element-dtype-is-measured, with the line of the grid of the receivers that \
         cites #429",
    )
    .leave_out(
        "a struct of a categorical or of an enum, its field",
        "`to_physical` stores a categorical as `UInt32` and an enum of two categories \
         as `UInt8`, which the walk does not tell, since the tables hold no class for \
         either (#237)",
    )
    .leave_out(
        "a struct of a column of another unit, zone, precision or class, its field",
        "the fields crossed hold each way a dtype is stored: a date, a naive and a time-zone-aware \
         Datetime, a Duration, a Time, a decimal, and a list and an array of dates, as an integer \
         of the width `to_physical` gives, and every other dtype is stored as it is; the grid of \
         the structs crosses `to_physical` beside a struct of every column of the world",
    )
    .leave_out(
        "the reads min and sort of a list or an array",
        "`list.min`, `list.sort` and `arr.sort` give the elements, or a list or an array of them, \
         as their own dtype before `to_physical` and as the stored one after, as `list.max`, \
         `first` and `get` do; `arr.min` and `arr.max` of an array of dates or of naive Datetimes \
         panic in Polars 2.2.0 before `to_physical`, which the tables refuse by \
         element-dtype-is-implemented, and give the stored numbers after; the tables hold a line \
         of each for the stored class, which the walk reads",
    )
    .leave_out(
        "the reads mean, median, std and var of a list or an array",
        "after `to_physical` they give a `Float64` of the stored numbers; before it, `mean` and \
         `median` give a Datetime for a list of dates or of Datetimes, which the tables hold, and \
         a `Float64` of the numbers for an array of them, for which the tables hold a Datetime \
         that the rows refuse, `std` gives a `Float64` of nulls for both, for which the tables \
         hold a Datetime that the rows refuse, and `var` is refused by Polars for a list of them, \
         which the tables hold, and gives a `Float64` of nulls for an array of them, for which the \
         tables hold a Datetime that the rows refuse; the tables hold a line of each for the \
         stored class, which the walk reads",
    )
    .leave_out(
        "the reads n_unique, arg_min and arg_max of a list or an array",
        "they give a `UInt32` whether the elements are stored as they are or as \
         numbers, so no dtype that `to_physical` changes is read by them",
    )
    .leave_out(
        "the reads of a struct's field other than sum and max",
        "`min`, `first`, `mean`, `median` and `std` of a field of dates are accepted, refused or \
         given as another dtype by what the field is stored as, as `sum` and `max` of the fields \
         crossed are, and the tables hold a line of each for the stored class, which the walk \
         reads; `n_unique` gives a `UInt32` either way",
    )
}

/// The grid of `to_physical` followed by a call that reads an element or a field whose dtype it
/// changes, in every context, in each engine.
fn stored_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-stored-elements")
        .axis(
            ExpressionContext::axis("context").keep_unless(|_, expression_context| {
                (*expression_context == ExpressionContext::PivotAggregate).then(|| {
                    "a pivot's aggregate begins with element(), whose class the walk does not \
                     know, so a call that reads what `to_physical` stores of it cannot be told: \
                     the grid of the contexts crosses it with no call after"
                        .to_owned()
                })
            }),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::ToPhysical),
            |point, which| point.call(*which),
        )
        .axis(stored_elements(), |point, stored| {
            point.receiver = Some(stored.receiver.clone());
            point.wrap = Some(stored.wrap);
            point.after.clone_from(&stored.methods);
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a call reads of the elements it \
                 stores: the grid of the receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every method beside a struct made of one column of every class and dtype, and a
/// struct made of that struct, in each engine: the fields the walk carries are held to the fields
/// Polars resolves, `to_physical` of a date, a `Datetime`, a decimal and a list of them among them.
fn structs_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-structs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, which| {
            point.call(*which);
        })
        .axis(
            Choices::of(
                "struct",
                [
                    ("of the column", Wrap::Struct),
                    ("of a struct of the column", Wrap::StructOfStruct),
                ],
            ),
            |point, wrap| point.wrap = Some(*wrap),
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "a struct is made of the column alone: the grid of the receivers crosses every \
                 form of the column",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of the two Boolean parameters of `is_sorted`, each not set, null, true and false,
/// beside every class of receiver, in each engine.
fn sorted_boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-boolean-parameters-of-is-sorted")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::IsSorted),
            |point, which| point.call(*which),
        )
        .axis(boolean_settings("descending", true), |point, how| {
            set_boolean_parameter(point, "descending", *how)
        })
        .axis(boolean_settings("nulls_last", true), |point, how| {
            set_boolean_parameter(point, "nulls_last", *how)
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The Boolean parameter `name` of the point, given as `how`: left out, or the argument that holds
/// it.
fn set_boolean_parameter(point: &mut Point, name: &str, how: Option<Option<bool>>) {
    match how {
        Some(held) => {
            point
                .arguments
                .insert(name.to_owned(), boolean_argument(held));
        }
        None => {
            point.arguments.remove(name);
        }
    }
}

/// The indexes `get` reads in the grid of its Boolean parameter: two that a table of three rows
/// holds, counted from the start and from the end, and two it does not.
const INDICES: [i64; 4] = [0, -1, 5, -5];

/// The grid of `null_on_oob` of `get`, not set, true and false, beside the indexes a table of three
/// rows holds and does not, and every class of receiver, in each engine.
fn get_null_on_oob_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut indices = Choices::new("index");
    for index in INDICES {
        indices = indices.with(index.to_string(), index);
    }
    Grid::<Point>::new("value-reads-boolean-parameters-of-get")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::Get),
            |point, which| point.call(*which),
        )
        .axis(boolean_settings("null_on_oob", false), |point, how| {
            set_boolean_parameter(point, "null_on_oob", *how)
        })
        .axis(indices, |point, index| {
            point.index = Some(Index::Given(Operand::Literal(
                Written::Integer(*index),
                None,
            )));
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("one value", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "a Boolean parameter does not read the form of the receiver differently from the \
                 form's own count: the grid of the receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every `index` of `get` that is a column in a form, a numeric or a null literal,
/// beside a receiver of the groups the methods read differently.
fn indexes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("value-reads-indexes")
        .axis(ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS), |point, expression_context| {
            point.expression_context = Some(*expression_context);
        })
        .axis(
            methods("method", |which| which == Which::Get),
            |point, which| point.call(*which),
        )
        .axis(operands("index"), |point, operand| {
            point.index = Some(Index::Given(operand.clone()));
        })
        .axis(null_on_oob_of_the_indexes(), |point, set| {
            if *set {
                point
                    .arguments
                    .insert("null_on_oob".to_owned(), doc::boolean(true));
            } else {
                point.arguments.remove("null_on_oob");
            }
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("one value", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "the form of the receiver does not change what an index is read as: the grid of the \
                 receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of the expressions that are a scalar before execution, or slice one value from values,
/// as the `index` of `get`, in every context, in each engine.
fn made_indexes_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut shapes = Choices::new("index");
    for made in Made::ALL {
        shapes = shapes.with(made.label(), made);
    }
    Grid::<Point>::new("value-reads-made-indexes")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |which| which == Which::Get),
            |point, which| point.call(*which),
        )
        .axis(shapes, |point, made| point.index = Some(Index::Made(*made)))
        .axis(null_on_oob_of_the_indexes(), |point, set| {
            if *set {
                point
                    .arguments
                    .insert("null_on_oob".to_owned(), doc::boolean(true));
            } else {
                point.arguments.remove("null_on_oob");
            }
        })
        .axis(
            Choices::of(
                "receiver",
                [("Int64", World::get().column("Int64").clone())],
            )
            .leave_out(
                "every other class",
                "what an index is is the same whatever class it indexes: the grids of the \
                     receivers and of the indexes cross the classes",
            ),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what an index is read as: the grid of \
                 the receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// What the walk and Polars say apart where the call is not why: a context, and a class the tables
/// have no class of. Every line is shared, for the eight grids of this file use one list, and a
/// grid that holds no cell of a line (the Boolean parameters of `is_sorted` hold no first row of a
/// form it does not cross) would call it stale.
fn known_of_the_contexts() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("receiver", NO_CLASS),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
             what a call gives of one or whether it accepts one, and does not offer it (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "the first row"),
            "the first row is a scalar on every table that has a row, which Polars meets with \
             each of the rows of the others or accepts as a scalar, and the walk reads it as a \
             count the data decide, which is neither a scalar nor the table's rows: stricter by \
             design",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "neither 1 nor the height of the table, cannot end in",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregation that gives a value for each row of its group stand in a \
             pivot where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
    ]
    .map(Known::shared)
    .into()
}

/// The engines of the query Polars picks, and the streaming engine: where Polars 2.2.0 executes
/// `rle` with the fields of its struct in the other order, `value` before `len`.
const STREAMS: [&str; 2] = ["streaming", "the one Polars picks"];

/// What the walk and Polars say apart of the indices `get` reads, of the runs `rle` gives, of the
/// lists and arrays `to_physical` is refused for and of the slices of an array, as lines for each
/// grid: `axis` is the axis that names the method, or the call after it, whose label holds the
/// method's id. Every line is shared, for the same reason as those of `known_of_the_contexts`.
fn known_of_get_and_rle(axis: &'static str) -> Vec<Known<Kind>> {
    let rle = || Pattern::new().contains_one_of(axis, ["Expr.rle"]);
    let mut known: Vec<Known<Kind>> = [
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of(axis, ["Expr.get"])
                .one_of("null_on_oob", ["not set", "false"]),
            "an index out of bounds is refused at execution, as the index of `gather` is, which a \
             table of zero rows holds for every index and a group of fewer values than the index \
             does: the data decide, and the walk reads no value of an index. Where `null_on_oob` \
             is true the same cells give a null, which the grid holds as the control",
        )
        .saying_one_of(&[
            "gather indices are out of bounds",
            "get index is out of bounds",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            rle().is("form", "a column"),
            "every column of the sample holds three values of which no two neighbours are equal, \
             and the column of nulls is one run, so the runs are as many as the table's rows, or \
             one; Polars meets them with what stands beside them, and the walk reads them as a \
             count the data decide and refuses them where the count must be one or the rows: \
             stricter by design, on a sample whose runs are its rows by chance (#232)",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "rule window-input-is-not-counted",
            "neither 1 nor the height of the table, cannot end in",
        ]),
        Known::new(
            Kind::DtypeDiffers,
            rle().one_of("engine", STREAMS),
            "on a table of zero rows the streaming engine of Polars 2.2.0 gives the fields of the \
             struct `rle` makes in the other order, `value` before `len`, where it resolves them \
             `len` before `value`; Polars' main branch gives the resolved order (#292)",
        )
        .saying("the table with no rows give Struct(value:"),
        Known::new(
            Kind::WalkRefusesOnly,
            rle().one_of("form", ["a literal", "one value"]),
            "the runs of a scalar are one run, a column of one row, which the walk counts as \
             exactly one and not as a scalar, and refuses where the count must be one value or \
             the table's rows; Polars accepts that run as the value of a condition and as the \
             partition of a window: stricter by design",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "neither 1 nor the height of the table, cannot end in",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            rle().one_of("engine", STREAMS),
            "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct in \
             the other order, `value` before `len`, so `min`, `max`, `arg_max` and `sort` of the \
             runs, and the runs as a sort key, are refused with \"struct field names differ\"; \
             Polars' main branch answers them (#292)",
        )
        .saying("struct field names differ"),
        Known::new(
            Kind::PolarsRefusesOnly,
            rle()
                .one_of("engine", STREAMS)
                .starts("receiver", "Struct("),
            "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct in \
             the other order, `value` before `len`, so the first and the last of the runs of a \
             column of structs are refused with \"expected `Struct`, got `u32`\" where they are an \
             item of a select, a key, a partition or an arm of a condition; Polars' main branch \
             answers them (#292)",
        )
        .saying("invalid series dtype: expected `Struct`"),
        Known::new(
            Kind::PolarsPanicked,
            rle().one_of("engine", STREAMS),
            "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct in \
             the other order, `value` before `len`, so the first and the last of the runs panic; \
             Polars' main branch answers them (#292)",
        )
        .saying("values.dtype() == &self.in_dtype"),
        Known::new(
            Kind::PolarsPanicked,
            rle().one_of("engine", STREAMS),
            "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct in \
             the other order, `value` before `len`, so a shift of the runs panics with \"struct \
             field names differ\"; Polars' main branch answers it (#292)",
        )
        .saying("should not fail: SchemaMismatch"),
        Known::new(
            Kind::PolarsPanicked,
            rle()
                .one_of("engine", STREAMS)
                .is("context", "group_key")
                .is("form", "a literal"),
            "the streaming engine of Polars 2.2.0 panics on the runs of a literal as the key of a \
             group; Polars' main branch answers it (#292)",
        )
        .saying("called `Option::unwrap()` on a `None` value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("context", KEYS).contains_one_of(
                "call after",
                [
                    "Expr.get then",
                    "Expr.is_sorted then",
                    "then sum",
                    "then mean",
                ],
            ),
            "a key that is wholly a scalar, as `get` and an aggregation give, is taken whole by \
             Polars whatever methods it holds, as a sort key or an order key of a window, and is \
             not evaluated: the walk refuses a call of such a key by what it refuses at execution \
             (the limit of a key that is wholly a scalar)",
        )
        .saying_one_of(&["not allowed on", "operation not supported for dtype"]),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().contains_one_of(axis, ["Expr.get", "Expr.arr.reverse"]),
            "what `get` and `arr.reverse` give is the dtype of what they follow, whose time unit, \
             time zone or precision, in itself or in its elements, the walk gives as the class's \
             example where the column holds another, as it does after every call that keeps the \
             dtype of what it follows (#425)",
        )
        .saying_one_of(&["Datetime(", "Duration(", "Decimal("]),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().contains_one_of(axis, ["Expr.rle"]),
            "the fields of a struct that `polars.struct` makes of a column are written with the \
             dtype of the column's class's example, a time unit, a time zone or a precision among \
             them, which `rle` gives as the value it holds (#425)",
        )
        .saying_one_of(&["Datetime(", "Duration(", "Decimal("]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("index", "a number and a number"),
            "an integer literal without an explicit dtype that is added to another has the dtype \
             Polars resolves beside it, which the walk leaves not known (#227)",
        )
        .saying("the dtype of the expression before `Expr.add` is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of(axis, ["Expr.to_physical"])
                .contains_one_of("receiver", ["List(", "Array("]),
            "the tables measure `to_physical` of a list or an array by the dtype of its elements, \
             on those of the integers and Float64, strings, Booleans, dates and naive Datetimes; \
             the rule element-dtype-is-measured refuses the others, which Polars accepts, giving \
             the list or the array of the dtype it stores the elements as, as the walk tells of a \
             field of a struct (#429)",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "call after",
                [
                    "Expr.arr.reverse then head",
                    "Expr.arr.reverse then tail",
                    "Expr.arr.reverse then slice",
                ],
            ),
            "the first values, the last values and a slice of the rows are a count the arguments \
             decide, which Polars accepts where it is as many as the group's rows or one value, as \
             the sample's groups of two rows and of one make `head(2)` and `tail(2)`, and as \
             `slice(1, 1)` is, and the walk refuses it where the count must be one or the rows: \
             stricter by design (#232)",
        )
        .saying_one_of(&[
            "rule values-meet-in-count",
            "rule window-input-is-not-counted",
            "neither 1 nor the height of the table, cannot end in",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "call after",
                    ["Expr.arr.reverse then head", "Expr.arr.reverse then tail"],
                )
                .is("context", "group_key")
                .is("engine", "in memory"),
            "the first or the last two rows of a column of three are two values, which the \
             in-memory engine of Polars refuses as the key of a group of three rows at execution, \
             where the streaming engine, and the one Polars picks, accept them; the walk allows \
             them",
        )
        .saying("can't broadcast Series"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "call after",
                [
                    "Expr.arr.reverse then arr.head as an array",
                    "Expr.arr.reverse then arr.tail as an array",
                    "Expr.arr.reverse then arr.slice as an array",
                ],
            ),
            "Polars 2.2.0 panics on the first values, the last values or a slice of each array \
             sliced as an array, where the column holds a null array, with or without \
             `arr.reverse` before the slice, and Polars' main branch panics so too (a Polars bug \
             candidate, #292)",
        )
        .saying("length of values"),
    ]
    .map(Known::shared)
    .into();
    // A check of the debug build alone: a release build does not make it. On a release build of
    // Polars 2.2.0 the streaming engine gives the key of a group made of the runs wrong values, and
    // panics on the partition of a window made of them in another context, which the grids do not
    // meet, since they are built as a debug build; `unique` and `mode` of the runs in a select,
    // which fail the check here, give the rows in the other order, which the line below names.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                rle().one_of("engine", STREAMS),
                "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct \
                 in the other order, `value` before `len`, so a key of a group, or the partition \
                 of a window, that is made of the runs fails a check that a debug build of Polars \
                 makes of the dtypes of the keys; Polars' main branch answers both (#292)",
            )
            .saying("df.columns().iter().zip(self.schema.iter_values())")
            .shared(),
        );
    }
    // An outcome of a release build alone: a build with debug assertions fails the check of the
    // line above where this one gives the rows.
    if cfg!(not(debug_assertions)) {
        known.push(
            Known::new(
                Kind::DtypeDiffers,
                Pattern::new()
                    .contains_one_of(axis, ["Expr.rle then unique", "Expr.rle then mode"])
                    .one_of("engine", STREAMS)
                    .is("context", "select")
                    .is("form", "a column"),
                "the streaming engine of Polars 2.2.0 executes `rle` with the fields of its struct \
                 in the other order, `value` before `len`, so `unique` and `mode` of the runs of a \
                 column in a select, which keep the struct, give the rows with `value` before \
                 `len` where Polars resolves `len` before `value`, and the in-memory engine gives \
                 them as it resolves them; a build with debug assertions fails a check of the \
                 dtypes of the keys of both (a Polars bug candidate, #292)",
            )
            .saying("the rows give Struct(value:")
            .shared(),
        );
    }
    known
}

/// What the walk and Polars say apart over the methods of the batch, which each test names as it
/// settles it. The lines of the other files of the grids are those a cell of this file is named by:
/// the first of `known_arguments` (a filter's predicate), the lines of `known_operands` that name
/// the casts of a numeric literal, and no other.
fn known_of_the_methods() -> Vec<Known<Kind>> {
    let mut known = known_of_the_contexts();
    known.extend(super::value_methods::known_arguments());
    known.extend(super::value_methods::known_operands());
    for axis in ["method", "call after"] {
        known.extend(known_of_get_and_rle(axis));
    }
    known
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_of_the_methods());
    known
}

#[test]
fn every_receiver_of_the_value_reads_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 500);
}

#[test]
fn a_value_read_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_call_after_a_value_read_is_what_polars_says_in_every_context() {
    after_grid().assert_agree(&known(), 1_000);
}

#[test]
fn every_value_read_beside_a_struct_made_of_a_column_is_what_polars_says() {
    structs_grid().assert_agree(&known(), 500);
}

#[test]
fn what_a_call_reads_of_the_elements_to_physical_stores_is_what_polars_says() {
    stored_grid().assert_agree(&known(), 500);
}

#[test]
fn the_methods_of_the_grids_are_entries_of_the_catalogue() {
    for which in Which::ALL {
        assert!(
            dageist_catalog::entry(which.id()).is_some(),
            "{} is no entry of the catalogue",
            which.id()
        );
    }
}

#[test]
fn every_boolean_parameter_of_is_sorted_is_what_polars_says() {
    sorted_boolean_parameters_grid().assert_agree(&known(), 500);
}

#[test]
fn every_boolean_parameter_of_get_is_what_polars_says() {
    get_null_on_oob_grid().assert_agree(&known(), 500);
}

#[test]
fn every_index_of_get_is_what_polars_says() {
    indexes_grid().assert_agree(&known(), 1_000);
}

#[test]
fn an_index_that_is_one_value_before_execution_is_what_polars_says_in_every_context() {
    made_indexes_grid().assert_agree(&known(), 500);
}
