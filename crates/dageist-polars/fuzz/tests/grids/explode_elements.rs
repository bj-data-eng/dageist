//! The grids of this file hold `Expr.explode`, `Expr.list.explode` and `Expr.arr.explode` to
//! Polars. These methods give each element of a `List` or an `Array` as a value of its own. The
//! grids check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! Each takes two Boolean keyword parameters, `empty_as_null` and `keep_nulls`, which Python takes
//! as a `bool` and passes on as they are, and refuses one given `None`, or a value that is no
//! Boolean, with a `TypeError` before Polars is asked, which the grids leave out. `explode` and
//! `list.explode` are the one native explode of the expression, which Polars takes after a list,
//! after an array and after a column that is neither, and gives that column as it is; `arr.explode`
//! is the native explode of an array, which Polars refuses after any other dtype, with rows and
//! with no rows. Each gives the inner dtype, and how many values the data decide: an empty list
//! gives no value or, with `empty_as_null`, one null; a null list or array gives one null or,
//! without `keep_nulls`, no value; an array of width 0 gives what an empty list does.
//!
//! What the grids cross, each in its own grid:
//!
//! - the receivers: a column of every class and dtype of the world, lists and arrays of every inner
//!   class and each time unit, time zone and precision the walk claims included, a list or an array
//!   of lists, of arrays and of structs, a column that is no list or array, and the tables of rows
//!   a list or an array can hold, empty lists and a null list, arrays of width 0 and a null array,
//!   and nulls alone, in each form (the column, a scalar of it, its first row and a literal of the
//!   class), with each method's Boolean parameters left to their defaults, in a select;
//! - the Boolean parameters: `empty_as_null` and `keep_nulls`, each not set, true and false, beside
//!   every one of those receivers, as the column and as a scalar of it, in a select;
//! - the contexts: every context, those of the tables, a window that does not join and one that
//!   does, and a pivot's aggregate, over the receivers `own_receivers` names, as the column and as
//!   a scalar of it, with four settings of the Boolean parameters;
//! - the calls after a method, which read what it gives: every plain call that the tables say gives
//!   a scalar or keeps as many values of integers, and the calls the grid names, a slice by an
//!   integer, a count, a reader of the inner dtype, and a method of the lists, the arrays or the
//!   struct the elements are, and the method again, in every context, over the same receivers, as
//!   the column;
//! - the values beside: the values an explode gives beside a column in a select, in `with_columns`,
//!   added to a column, as the key of `sort_by`, `top_k_by`, `min_by` and `max_by`, and as the key
//!   of a group by whose aggregate reads a column, where the count the data decide stands beside
//!   the table's rows, with no method after the explode, an aggregate and a call that keeps the
//!   values, as the column and as a scalar of it, over the same receivers with four settings of the
//!   Boolean parameters.
//!
//! Every grid asks each engine of Polars, the one it picks, the in-memory engine and the streaming
//! engine, on a table of three rows and, beside it, on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives, the full name of it where both allow the call in a select, or both refuse it, and the
//! dtype of the schema is compared even where execution then fails. The cells compare dtypes and
//! refusals, not the values the rows hold: how many values an explode gives is held by the tables
//! and by the walk's count, which a cell sees only as a refusal or an allowance.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - the Boolean parameters are crossed with every receiver in a select only, and with four
//!   settings in the contexts: a context does not read a Boolean parameter differently, except that
//!   Polars may not evaluate a call in a context, which the grids of the contexts cross each method
//!   with its Boolean parameters for; the settings of the two the four leave out are named on the
//!   axis;
//! - the Boolean parameters as `None`, and a value that is no Boolean: Python refuses each with a
//!   `TypeError` before Polars is asked;
//! - the contexts, the calls after a method and the values beside cross the receivers
//!   `own_receivers` names, which hold an integer, a string, a date, a datetime in a time zone,
//!   lists and arrays of integers, strings, dates and datetimes, a struct, and the tables of
//!   integers in `OWN_TABLES`, and no float, each other column standing as the named column of its
//!   dtype group (`Column::dtype_group`); the grid of the receivers crosses every column;
//! - the calls after a method that the framework's axes leave out, which the axis names one by one:
//!   those that need a parameter, the methods of the output's names, the bounds of a dtype, and
//!   every call that gives another class or a count of integers;
//! - the contexts beside which the values stand: the grid of the contexts crosses the explode alone
//!   in every other context, among them the key of the frame's `sort` step, the key of
//!   `bottom_k_by` takes the parameters of `top_k_by` and stands for it, and `arg_sort_by` follows
//!   no expression;
//! - a column of no class (Binary, Categorical, Enum, and a list or an array of lists, arrays or
//!   structs) is a receiver of the grids that cross every column, where the tables have no class
//!   for it and the walk says it cannot tell (#237);
//! - the lists, arrays and tables the receivers do not hold, which `receivers` names.

use dageist_catalog::Entry;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{self, Does};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    self, call, column, column_then, expression_from, many, named, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::world::{self, Column, World};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoSeries, ListChunked, Series, StructChunked, df,
};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::samples::known_a_sample_the_rows_decide;
use super::value_methods::dtype_polars_gives;

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Explode,
    ListExplode,
    ArrExplode,
}

impl Which {
    /// The three methods of the batch: the one list of the grids, which a test holds to the
    /// catalogue.
    const ALL: [Self; 3] = [Self::Explode, Self::ListExplode, Self::ArrExplode];

    const fn id(self) -> &'static str {
        match self {
            Self::Explode => "Expr.explode",
            Self::ListExplode => "Expr.list.explode",
            Self::ArrExplode => "Expr.arr.explode",
        }
    }
}

/// Every method as an axis named `name`.
fn methods(name: &'static str) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = axis.with(which.id(), which);
    }
    axis
}

/// How a Boolean parameter is given: left to its default, true and false.
fn boolean_settings(name: &'static str) -> Choices<Option<bool>> {
    Choices::of(
        name,
        [
            ("not set", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
    .leave_out(
        "none",
        "Python takes a bool for the parameter and refuses None with a TypeError before Polars is \
         asked",
    )
}

/// The Boolean parameters a grid sets: the two Python names, each given or left to its default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct BooleanParameters {
    empty_as_null: Option<bool>,
    keep_nulls: Option<bool>,
}

impl BooleanParameters {
    fn arguments(self) -> Map<String, Value> {
        let mut arguments = Map::new();
        if let Some(set) = self.empty_as_null {
            arguments.insert("empty_as_null".to_owned(), doc::boolean(set));
        }
        if let Some(set) = self.keep_nulls {
            arguments.insert("keep_nulls".to_owned(), doc::boolean(set));
        }
        arguments
    }
}

/// The four settings the grids that do not cross every Boolean parameter give: each alone as it is
/// not its default, both, and neither.
fn boolean_parameter_pairs() -> Choices<BooleanParameters> {
    let set = |empty_as_null, keep_nulls| BooleanParameters {
        empty_as_null: Some(empty_as_null),
        keep_nulls: Some(keep_nulls),
    };
    let alone = "the other Boolean parameter is left to its default, which the grid of the Boolean \
                 parameters holds beside every receiver";
    Choices::of(
        "Boolean parameters",
        [
            ("defaults", BooleanParameters::default()),
            ("empty_as_null", set(true, true)),
            ("no keep_nulls", set(false, false)),
            ("both", set(true, false)),
        ],
    )
    .leave_out(
        "empty_as_null false, keep_nulls true",
        "they are the defaults written out, which the grid of the Boolean parameters holds beside \
         every receiver",
    )
    .leave_out("empty_as_null not set, keep_nulls true", alone)
    .leave_out("empty_as_null not set, keep_nulls false", alone)
    .leave_out("empty_as_null true, keep_nulls not set", alone)
    .leave_out("empty_as_null false, keep_nulls not set", alone)
}

/// What a receiver is: a column of the world, or a column of its own that the grid builds, with
/// the rows it holds.
#[derive(Debug, Clone)]
struct Receiver {
    column: Column,
    /// The values of a column that is not the world's: its rows, named as the column is.
    made: Option<Series>,
}

impl Receiver {
    fn of_world(column: &Column) -> Self {
        Self {
            column: column.clone(),
            made: None,
        }
    }

    fn made(label: &str, series: Series) -> Self {
        let name = world::name_of(label);
        let series = series.with_name(name.as_str().into());
        Self {
            column: Column {
                label: label.to_owned(),
                name,
                dtype: series.dtype().clone(),
                class: dageist_catalog::allowed::Representative::of(
                    &dageist_polars::polars_types::from_polars_dtype(series.dtype()),
                ),
            },
            made: Some(series),
        }
    }

    /// The table the cell runs on: the helpers of the world and the receiver's own column.
    fn working(&self) -> DataFrame {
        match &self.made {
            None => World::get().of(&[self.column.label.as_str()]),
            Some(series) => World::get()
                .of(&[])
                .hstack(&[series.clone().into()])
                .expect("a column of three rows"),
        }
    }
}

/// The table `working` as the other table of a join takes it: each column under the name that
/// `contexts::at_with` reads on the right.
fn other_of(working: &DataFrame) -> DataFrame {
    let mut other = working.clone();
    let names: Vec<String> = other
        .get_column_names()
        .iter()
        .map(ToString::to_string)
        .collect();
    for name in names {
        other
            .rename(&name, format!("r{name}").as_str().into())
            .expect("a column to rename");
    }
    other
}

/// The elements of the lists and arrays that the grids nest, which are the world's own.
const NESTED_ELEMENTS: [&str; 5] = ["Int64", "String", "Date", "Null", "Datetime(ms, UTC)"];

/// A column of the world as a series of its three rows.
fn world_rows(label: &str) -> Series {
    let column = World::get().column(label);
    World::get()
        .frame()
        .column(&column.name)
        .expect("the world holds its columns")
        .as_materialized_series()
        .clone()
}

/// Lists and arrays that hold a list, an array or a struct in each row: one inner list, array or
/// struct, a null and another. The walk has no class for them (#237), so every cell that crosses
/// one is a cell it cannot tell.
fn deep_receivers() -> Vec<Receiver> {
    let mut receivers = Vec::new();
    for element in NESTED_ELEMENTS {
        let lists_label = format!("List({element})");
        let arrays_label = format!("Array({element}, 2)");
        let lists = world_rows(&lists_label);
        let arrays = world_rows(&arrays_label);
        let rows = |inner: &Series| {
            ListChunked::from_iter([
                Some(inner.slice((0_usize, 1))),
                None,
                Some(inner.slice((2_usize, 1))),
            ])
            .into_series()
        };
        let list_of_lists = rows(&lists);
        receivers.push(Receiver::made(
            &format!("List({lists_label})"),
            list_of_lists.clone(),
        ));
        receivers.push(Receiver::made(
            &format!("List({arrays_label})"),
            rows(&arrays),
        ));
        if let Ok(cast) = list_of_lists.cast(&DataType::Array(Box::new(lists.dtype().clone()), 1)) {
            receivers.push(Receiver::made(&format!("Array({lists_label}, 1)"), cast));
        }
        let value = world_rows(element);
        let one = |at: usize| {
            StructChunked::from_series(
                "".into(),
                1,
                [value.slice((at, 1)).with_name("x".into())].iter(),
            )
            .expect("a struct of one field")
            .into_series()
        };
        receivers.push(Receiver::made(
            &format!("List(Struct({element}))"),
            ListChunked::from_iter([Some(one(0)), None, Some(one(2))]).into_series(),
        ));
    }
    receivers
}

/// The elements of the lists and arrays whose tables the tables of rows cross: an integer, a
/// string, a datetime in a time zone and a null, which the kernel of Polars reads as a primitive, a
/// string, a datetime and a null. A list or an array of lists, of arrays or of structs holds the
/// table the world's rows make, which the grid of the receivers crosses.
const TABLE_ELEMENTS: [&str; 4] = ["Int64", "String", "Datetime(us, UTC)", "Null"];

/// The tables of the rows a list or an array holds, as receivers: lists of no element and a null
/// list, arrays of width 0 and a null array, and a column of only nulls of each dtype.
fn table_receivers() -> Vec<Receiver> {
    let mut receivers = Vec::new();
    for element in TABLE_ELEMENTS {
        let flat = world_rows(&format!("List({element})"));
        let DataType::List(inner) = flat.dtype().clone() else {
            continue;
        };
        let inner_dtype = *inner;
        let none = Series::new_empty("".into(), &inner_dtype);
        let empty_lists =
            ListChunked::from_iter([Some(none.clone()), None, Some(none)]).into_series();
        let lists_label = format!("List({element})");
        receivers.push(Receiver::made(
            &format!("{lists_label}, empty lists and a null list"),
            empty_lists.clone(),
        ));
        receivers.push(Receiver::made(
            &format!("{lists_label}, nulls"),
            Series::full_null("".into(), 3, flat.dtype()),
        ));
        let arrays_label = format!("Array({element}, 2)");
        let width_two = world_rows(&arrays_label);
        receivers.push(Receiver::made(
            &format!("{arrays_label}, nulls"),
            Series::full_null("".into(), 3, width_two.dtype()),
        ));
        let width_zero = DataType::Array(Box::new(inner_dtype), 0);
        if let Ok(arrays) = empty_lists.cast(&width_zero) {
            receivers.push(Receiver::made(
                &format!("Array({element}, 0), empty arrays and a null array"),
                arrays,
            ));
        }
        receivers.push(Receiver::made(
            &format!("Array({element}, 0), nulls"),
            Series::full_null("".into(), 3, &width_zero),
        ));
        let scalar = world_rows(element);
        receivers.push(Receiver::made(
            &format!("{element}, nulls"),
            Series::full_null("".into(), 3, scalar.dtype()),
        ));
    }
    receivers
}

/// Every column of the world, every list and array nested a level deeper, and every table of rows
/// a list or an array holds, as the receiver of the grids that cross every column: no quick run
/// thins it, for each unit, zone and precision the walk claims is a column of its own and the axis
/// is small.
fn receivers() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for (label, column) in World::get().columns("receiver").iter() {
        axis = axis.with(label, Receiver::of_world(column));
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    for receiver in deep_receivers().into_iter().chain(table_receivers()) {
        axis = axis.with(receiver.column.label.clone(), receiver);
    }
    axis.leave_out(
        "a list or an array nested a level deeper of any other element, or nested two levels deeper",
        "the walk has no class for what holds a list, an array or a struct (#237), so every cell \
         that crosses one is one it cannot tell, whatever the element; the five elements cross \
         each path of the kernel that gives the elements, an integer, a string, a date, a null and \
         a datetime with a time unit and a time zone",
    )
    .leave_out(
        "the tables of empty lists, of arrays of width 0 and of nulls of any other element",
        "an integer, a string, a datetime in a time zone and a null each take a path of the kernel \
         that gives the elements, a primitive, a string, a datetime and a null, and which rows a \
         list or an array holds is what the table decides, not the element, so the tables of the \
         four stand for the others; the grid of the receivers crosses a list and an array of every \
         element with the sample's rows",
    )
    .leave_out(
        "arrays of a width other than 2 and 0, and tables of more or fewer than three rows",
        "an array gives as many values as its width, which 2 and 0 stand for, and a table of no \
         rows is asked beside each table by the question; the world holds three rows",
    )
}

/// The columns that stand as the receiver where a grid crosses a context, a call after or a value
/// beside: one integer, string, date, datetime in a time zone, list of integers, of strings and of
/// datetimes, array of integers and of dates, and a struct, so that the dtypes the methods read
/// differently are each met; no float. Every other column of the world is left out by name, with
/// the column of its dtype group (`Column::dtype_group`) that stands for it where there is one; the
/// grid of the receivers crosses every column.
const OWN_RECEIVERS: [&str; 10] = [
    "Int64",
    "String",
    "Date",
    "Datetime(us, UTC)",
    "List(Int64)",
    "List(String)",
    "List(Datetime(us, UTC))",
    "Array(Int64, 2)",
    "Array(Date, 2)",
    "Struct(x: Int64, y: String)",
];

/// The tables of rows, and the lists and arrays nested a level deeper, that stand where a grid
/// crosses a context: the tables of lists and of arrays of integers, and of integers alone, and one
/// list of lists and one array of lists; no table of strings.
const OWN_TABLES: [&str; 8] = [
    "List(Int64), empty lists and a null list",
    "List(Int64), nulls",
    "Array(Int64, 2), nulls",
    "Array(Int64, 0), empty arrays and a null array",
    "Array(Int64, 0), nulls",
    "Int64, nulls",
    "List(List(Int64))",
    "Array(List(Int64), 1)",
];

fn own_receivers() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for (label, receiver) in receivers().iter() {
        if OWN_RECEIVERS.contains(&label) || OWN_TABLES.contains(&label) {
            axis = axis.with(label, receiver.clone());
            continue;
        }
        let dtype_group = receiver.column.dtype_group();
        let standing = OWN_RECEIVERS
            .iter()
            .find(|kept| World::get().column(kept).dtype_group() == dtype_group);
        axis = axis.leave_out(
            label,
            match standing {
                Some(kept) => {
                    format!(
                        "`{kept}` stands for the dtype group {dtype_group}; the grid of the receivers crosses it"
                    )
                }
                None => format!("the grid of the receivers alone crosses the dtype group {dtype_group}"),
            },
        );
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// The engines of Polars the query is executed in: the one Polars picks for the plan, and each of
/// the two, which part where the count of values an explode gives is not the rows beside it.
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

/// Where the values an explode gives stand beside the table's rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    /// Nowhere: the expression stands alone in its context.
    Nothing,
    /// An item of a select, beside a column of the table.
    AColumn,
    /// A column `with_columns` adds.
    WithColumns,
    /// The key that `sort_by` orders a column by.
    SortKey,
    /// The key that `top_k_by` ranks a column by.
    TopKKey,
    /// The key that `min_by` picks a column's value by.
    MinKey,
    /// The key that `max_by` picks a column's value by.
    MaxKey,
    /// The operand of an addition to a column.
    Operand,
    /// The key of a group by whose aggregate reads a column of the table.
    GroupKeyReadingAColumn,
}

impl Beside {
    fn axis() -> Choices<Self> {
        Choices::of(
            "beside",
            [
                ("a select beside a column", Self::AColumn),
                ("with_columns", Self::WithColumns),
                ("the key of sort_by", Self::SortKey),
                ("the key of top_k_by", Self::TopKKey),
                ("the key of min_by", Self::MinKey),
                ("the key of max_by", Self::MaxKey),
                ("added to a column", Self::Operand),
                (
                    "a group key, an aggregate of a column",
                    Self::GroupKeyReadingAColumn,
                ),
            ],
        )
        .leave_out(
            "nothing",
            "the grids of every context cross the explode alone, in the contexts of the tables, \
             among them a group key whose only aggregate is `len`",
        )
        .leave_out(
            "the key of bottom_k_by",
            "it takes the parameters of `top_k_by`, whose key stands for it",
        )
        .leave_out(
            "the key of the frame's `sort` step",
            "the grid of the contexts crosses it, as the key of `sort`",
        )
        .leave_out(
            "an argument of arg_sort_by",
            "it is a function that follows no expression: what it is given is the keys of a sort \
             of the table's rows, which the key of `sort_by` stands for",
        )
    }
}

/// A call after a method, which reads what it gives.
#[derive(Debug, Clone)]
struct After {
    /// The methods the call is made of.
    methods: Vec<Value>,
}

impl After {
    fn nothing() -> Self {
        Self::named(Vec::new())
    }

    fn named(methods: Vec<Value>) -> Self {
        Self { methods }
    }
}

/// The calls of the framework's axes as calls after a method: each that needs no parameter, as a
/// plain call is made, with no argument. The framework's axes leave out the calls that need a
/// parameter, to which the expression gives no argument: the grid of the calls after a method names
/// five of them given arguments (`head`, `tail`, `slice`, `add(1)` and `struct.field`), the grid of
/// the values beside names none, and the rest stay left out by the framework's reason. This leaves
/// out, by name, the methods of the output's names and the bounds of a dtype.
fn plain_calls(calls: Choices<&'static Entry>) -> Choices<After> {
    calls
        .keep_unless(|_, entry| {
            let id = entry.id().as_str();
            if id.starts_with("Expr.name.") {
                Some(
                    "it changes the name of the output and no value, which the grids of the \
                     output's names cross in every context"
                        .to_owned(),
                )
            } else if matches!(id, "Expr.lower_bound" | "Expr.upper_bound") {
                Some(
                    "it gives the least or the greatest value of a dtype, which no method before \
                     it changes, and the grid of the methods that give a scalar crosses it"
                        .to_owned(),
                )
            } else {
                None
            }
        })
        .map(|entry| After::named(vec![call(entry.id().as_str(), json!({}))]))
}

/// The plain calls that keep as many values as they follow, and those that give a scalar, as the
/// framework's axes say of the numeric classes ([`axes::calls_that_do`]). The two axes are
/// joined before the calls that no plain call after a method is are left out, so that a call the
/// grid leaves out names the grid's reason, not the framework's for the axis that does not hold it.
fn plain_framework_calls() -> Choices<After> {
    plain_calls(
        axes::calls_that_do("call after", Does::Keeps, &literals::FALLBACKS).and(
            axes::calls_that_do("call after", Does::Aggregates, &literals::FALLBACKS),
        ),
    )
}

/// The calls after each method, which read what it gives. The plain ones are the framework's own:
/// every call that needs no parameter and that gives back the numeric class it follows, as many
/// values of it ([`axes::calls_that_do`] `Keeps`), and every one that gives a scalar of it
/// (`Aggregates`), which are the calls a column of any class may be given as the tables say. The
/// framework says what a call does after the numeric classes, so the calls that give another
/// class or a count, which read what the elements are, and those whose class is not numeric, are
/// named: the counts and the Booleans the elements make, the methods of the datetimes, the strings,
/// the lists, the arrays and the struct they may be, and the method again. The calls given
/// arguments are named too, for the framework gives each parameter one value of one class: a slice
/// by an integer whose value decides how many values are left, an addition of a numeric literal
/// with an explicit dtype, and the field of a struct.
fn afters() -> Choices<After> {
    let framework = plain_framework_calls();
    let int64_one = || literals::Written::Integer(1).expression(Some("Int64"));
    let mut named_calls = Choices::new("call after");
    for (label, methods) in [
        (
            "Expr.head(2)",
            vec![call("Expr.head", json!({ "n": doc::integer_literal(2) }))],
        ),
        (
            "Expr.tail(2)",
            vec![call("Expr.tail", json!({ "n": doc::integer_literal(2) }))],
        ),
        (
            "Expr.slice(1, 1)",
            vec![call(
                "Expr.slice",
                json!({ "offset": doc::integer_literal(1), "length": doc::integer_literal(1) }),
            )],
        ),
        (
            "Expr.add(1)",
            vec![call("Expr.add", json!({ "other": int64_one() }))],
        ),
        (
            "Expr.struct.field(x)",
            vec![call(
                "Expr.struct.field",
                json!({ "name": { "field": "x" } }),
            )],
        ),
    ] {
        named_calls = named_calls.with(label, After::named(methods));
    }
    for id in [
        "Expr.n_unique",
        "Expr.len",
        "Expr.null_count",
        "Expr.is_null",
        "Expr.implode",
        "Expr.dt.year",
        "Expr.str.len_chars",
        "Expr.list.sum",
        "Expr.list.first",
        "Expr.list.len",
        "Expr.arr.sum",
        "Expr.arr.first",
        "Expr.explode",
        "Expr.list.explode",
        "Expr.arr.explode",
    ] {
        if framework.get(id).is_none() {
            named_calls = named_calls.with(id, After::named(vec![call(id, json!({}))]));
        }
    }
    Choices::new("call after")
        .with("nothing", After::nothing())
        .and(framework)
        .and(named_calls)
}

/// The calls after each method in the grid of the values beside a column: an aggregate, which gives
/// a scalar, and a call that keeps the values it follows, as the framework's axes say of the
/// numeric classes ([`axes::calls_that_do`]), each that needs no parameter.
fn afters_beside() -> Choices<After> {
    Choices::new("call after")
        .with("nothing", After::nothing())
        .and(plain_framework_calls())
}

/// What a cell asks: one call of a method, in a context, on a column.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    boolean_parameters: BooleanParameters,
    receiver: Receiver,
    form: Form,
    /// The methods that follow the call.
    after: Vec<Value>,
    expression_context: ExpressionContext,
    beside: Beside,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = given(
        &spec.receiver.column,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )?;
    methods.push(call(
        spec.which.id(),
        Value::Object(spec.boolean_parameters.arguments()),
    ));
    methods.extend(spec.after.iter().cloned());
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on the table of the receiver.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let working = spec.receiver.working();
    let other = other_of(&working);
    match (spec.expression_context, spec.beside) {
        (ExpressionContext::Context(context), Beside::Nothing) => {
            contexts::at_with(context, held, working, other)
        }
        (ExpressionContext::Context(_), beside) if spec.expression_context == select() => {
            let beside_a_column =
                |method: Value| json!({ "exprs": many(vec![column_then("n", vec![method])]) });
            let (step, arguments) = match beside {
                Beside::AColumn => (
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![held, column("n")]) }),
                ),
                Beside::WithColumns => (
                    "LazyFrame.with_columns",
                    json!({ "exprs": many(vec![held]) }),
                ),
                Beside::SortKey => (
                    "LazyFrame.select",
                    beside_a_column(call("Expr.sort_by", json!({ "by": many(vec![held]) }))),
                ),
                Beside::TopKKey => (
                    "LazyFrame.select",
                    beside_a_column(call(
                        "Expr.top_k_by",
                        json!({ "by": many(vec![held]), "k": doc::integer_literal(2) }),
                    )),
                ),
                Beside::MinKey => (
                    "LazyFrame.select",
                    beside_a_column(call("Expr.min_by", json!({ "by": held }))),
                ),
                Beside::MaxKey => (
                    "LazyFrame.select",
                    beside_a_column(call("Expr.max_by", json!({ "by": held }))),
                ),
                Beside::Operand => (
                    "LazyFrame.select",
                    beside_a_column(call("Expr.add", json!({ "other": held }))),
                ),
                Beside::GroupKeyReadingAColumn => {
                    // An aggregate that reads a column of the table, `n`, beside the key: the grids
                    // of the contexts give a key whose only aggregate is `len`.
                    return Case::of_grouping(
                        json!({ "by": many(vec![held]) }),
                        vec![call(
                            "LazyGroupBy.agg",
                            json!({ "named_aggs": named(vec![(
                                "out",
                                column_then("n", vec![call("Expr.sum", json!({}))]),
                            )]) }),
                        )],
                        working,
                        Connections::new(),
                    );
                }
                Beside::Nothing => unreachable!("a context alone is the arm above"),
            };
            Case::of_step(step, arguments, working, Connections::new())
        }
        (ExpressionContext::Context(context), _) => Err(format!(
            "a value beside another stands in a select, not at {context}"
        )),
        (ExpressionContext::Window | ExpressionContext::WindowThatJoins, _) => {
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
        (ExpressionContext::PivotAggregate, _) => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [spec.receiver.column.name] },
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

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    boolean_parameters: BooleanParameters,
    receiver: Option<Receiver>,
    form: Option<Form>,
    after: Vec<Value>,
    expression_context: Option<ExpressionContext>,
    beside: Option<Beside>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            boolean_parameters: self.boolean_parameters,
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            after: self.after.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
            beside: self.beside.unwrap_or(Beside::Nothing),
        })
    }
}

/// The dtype Polars resolves at schema resolution for what the first expression of a select gives,
/// as the tables write it.
pub(super) fn schema_dtype(case: &Case) -> Option<String> {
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

/// Where the dtype of the first column that execution of the select gives, on the table of three
/// rows and on the empty table, in the engine the cell asks, is not the dtype Polars resolves for
/// it at schema resolution: the words of how.
pub(super) fn execution_dtype_differs_from_schema(case: &Case, engine: Engine) -> Option<String> {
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

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select() && spec.beside == Beside::Nothing);
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case.as_ref().ok().filter(|_| held).map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        // The dtype execution gives, which a cell both allow may not give as its schema resolution
        // does: the case is built again where the cell is one of a select, as the schema is
        // resolved from it.
        (Outcome::BothAllow, None) if held => point
            .spec()
            .and_then(|spec| case_of(&spec).map(|case| (spec, case)))
            .ok()
            .and_then(|(spec, case)| {
                // The dtype in full the walk gives after the method and at the end of the
                // expression, and the dtype execution gives, held to the resolved schema.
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

/// Why the grids that cross the Boolean parameters stand in a select only.
const SELECT_ONLY_BOOLEAN_PARAMETERS: &str = "every Boolean parameter is crossed in a select only: a context \
     does not read a Boolean parameter differently, except that Polars may not evaluate a call in \
     a context, which the grids of every context cross each method with the Boolean parameters it \
     is given for";

/// The grid of every class of receiver in every form and engine, for each method with its Boolean
/// parameters left to their defaults.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("explode-elements-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_BOOLEAN_PARAMETERS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method"), |point, which| point.which = Some(*which))
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of each Boolean parameter, not set, true and false, beside every receiver, in each
/// engine.
fn boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("explode-elements-boolean-parameters")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_BOOLEAN_PARAMETERS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method"), |point, which| point.which = Some(*which))
        .axis(boolean_settings("empty_as_null"), |point, set| {
            point.boolean_parameters.empty_as_null = *set;
        })
        .axis(boolean_settings("keep_nulls"), |point, set| {
            point.boolean_parameters.keep_nulls = *set;
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a scalar", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "a Boolean parameter does not read the form of the receiver differently from the \
                 form's own count: the grid of the receivers crosses every form, in a select",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method, over the receivers `own_receivers` names, as a
/// column and as a scalar of it, with the four settings of the Boolean parameters
/// `boolean_parameter_pairs` names, in each engine.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("explode-elements-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method"), |point, which| point.which = Some(*which))
        .axis(boolean_parameter_pairs(), |point, boolean_parameters| {
            point.boolean_parameters = *boolean_parameters
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a scalar", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "the first row and a literal of the class give the count the column gives, or one \
                 value: the grid of the receivers crosses every form in a select, and no grid \
                 crosses the first row or a literal in another context or beside another value",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of a call after each method, in every context, over the receivers of the dtypes the
/// methods read differently, in each engine.
fn after_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("explode-elements-calls-after")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method"), |point, which| point.which = Some(*which))
        .axis(afters(), |point, after| {
            point.after.clone_from(&after.methods);
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a call after the method reads: the \
                 grid of the receivers crosses every form in a select, the grid of the contexts a \
                 column and a scalar in every context, and no grid crosses the first row or a \
                 literal in another context or after a call",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of the values an explode gives beside a column of the table, in a select, in
/// `with_columns`, added to a column, as the key of `sort_by`, `top_k_by`, `min_by` and `max_by`
/// and as the key of a group by whose aggregate reads a column, with each call after the explode
/// the axis `call after` names (no method, an aggregate and a call that keeps the values, each as a
/// plain call; none given arguments), over the receivers `own_receivers` names, as a column and as
/// a scalar of it, with the four settings of the Boolean parameters `boolean_parameter_pairs`
/// names, in each engine.
fn beside_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("explode-elements-beside")
        .axis(
            ExpressionContext::select_only(
                "a value beside another stands in a select, `with_columns`, a key or an operand: \
                 the grid of the contexts crosses the explode alone in every other context",
            ),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(Beside::axis(), |point, beside| point.beside = Some(*beside))
        .axis(methods("method"), |point, which| point.which = Some(*which))
        .axis(afters_beside(), |point, after| {
            point.after.clone_from(&after.methods);
        })
        .axis(boolean_parameter_pairs(), |point, boolean_parameters| {
            point.boolean_parameters = *boolean_parameters
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a scalar", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "the first row and a literal of the class give the count the column gives, or one \
                 value: the grid of the receivers crosses every form in a select, and no grid \
                 crosses the first row or a literal in another context or beside another value",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The methods that take a column that is no list or array and give it as it is: `explode` and
/// `list.explode`, which are one native call of Polars; `arr.explode` refuses such a column.
const COLUMN_EXPLODES: [&str; 2] = ["Expr.explode", "Expr.list.explode"];

/// What the walk and Polars say apart where the call is not why: a class the tables have no class
/// of. Every line is shared, for the grids of this file use one list.
fn known_of_the_contexts() -> Vec<Known<Kind>> {
    [Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of("receiver", NO_CLASS),
        "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell what a \
         call gives of one or whether it takes it, and does not offer it (#237)",
    )
    .saying("is not known")]
    .map(Known::shared)
    .into()
}

/// The lists and arrays that hold a list, an array or a struct in each row, which the tables have
/// no class for.
const NESTED_DEEPER: [&str; 3] = ["(List(", "(Array(", "(Struct("];

/// What the walk and Polars say apart of the elements an explode gives.
fn known_of_the_elements() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().contains_one_of("receiver", ["Datetime(", "Duration(", "Decimal("]),
            "what `explode`, `list.explode` and `arr.explode` give is the inner dtype of \
             what they follow, or, of a column that is no list, its own, whose unit, zone or \
             precision the walk gives as the class's example where the column holds another, as it \
             does after every call that keeps the dtype of what it follows (#425)",
        )
        .saying_one_of(&["Datetime(", "Duration(", "Decimal("]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of("receiver", NESTED_DEEPER),
            "the tables have no class for a list or an array that holds lists, arrays or \
             structs, so the walk cannot tell what a call gives of one or whether it takes it, and \
             does not offer it (#237)",
        )
        .saying("is not known"),
    ]
    .map(Known::shared)
    .into()
}

/// The labels of the receivers the grids cross that `wanted` says.
fn receivers_where(wanted: impl Fn(&Receiver) -> bool) -> Vec<String> {
    receivers()
        .iter()
        .filter(|(_, receiver)| wanted(receiver))
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// What the walk says of a count it does not know, in the words of its rules and of the tables of
/// counts, where Polars takes the values.
const COUNT_WORDS: [&str; 3] = [
    "rule values-meet-in-count",
    "rule window-input-is-not-counted",
    "neither 1 nor the height of the table, cannot end in",
];

/// What the walk says where a key that is wholly a scalar is refused by what refuses it when run.
const KEY_WORDS: [&str; 3] = [
    "expected Array datatype for array operation",
    "operation not supported for dtype",
    "not allowed on",
];

/// What Polars says where `drop_nulls` leaves fewer values than the rows beside them.
const DROP_WORDS: [&str; 3] = [
    "lengths don't match",
    "`by` column's",
    "doesn't match the DataFrame height",
];

/// What Polars says where it refuses one value beside more rows in a select, or as a key that must
/// be as many as they.
const SCALAR_WORDS: [&str; 5] = [
    "doesn't match the DataFrame height",
    "`sort_by` produced different length",
    "`by` column's",
    "column in min_by expression has incorrect length",
    "column in max_by expression has incorrect length",
];

/// The calls after a method, in the grids that cross them, that leave what they follow as one value
/// where it is one: every call but `drop_nulls`, which takes a null out and leaves no value.
fn calls_that_keep_a_scalar() -> Vec<String> {
    let mut labels: Vec<String> = afters()
        .labels()
        .chain(afters_beside().labels())
        .filter(|label| *label != "Expr.drop_nulls")
        .map(str::to_owned)
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

/// The calls after a method that take some of the values they follow, and so give the count the
/// arguments and the data decide: the catalogue's own, and the cuts the grid names given arguments.
fn counting_calls() -> Vec<String> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry.applies() == dageist_catalog::Applies::Expression
                && dageist_catalog::Counting::of(entry, &[]).is_some()
        })
        .map(|entry| entry.id().as_str().to_owned())
        .chain(["Expr.head(2)", "Expr.tail(2)", "Expr.slice(1, 1)"].map(str::to_owned))
        .collect()
}

/// The calls after an explode, in the grid of the values beside, that give as many values as they
/// follow, no call among them: no call, and the plain calls that keep the values of an integer.
fn calls_that_keep_the_count() -> Vec<String> {
    Choices::new("call after")
        .with("nothing", After::nothing())
        .and(plain_calls(axes::calls_that_do(
            "call after",
            Does::Keeps,
            &literals::FALLBACKS,
        )))
        .labels()
        .map(str::to_owned)
        .collect()
}

/// The calls that aggregate, as the framework says: what a key holds one of is wholly a scalar.
fn key_aggregates() -> Vec<String> {
    axes::aggregates("call after")
        .labels()
        .map(str::to_owned)
        .collect()
}

/// What the walk and Polars say apart where the count of the values the data decide stands beside
/// the rows, or beside a scalar, in a context.
fn known_of_the_counts() -> Vec<Known<Kind>> {
    let methods = ["Expr.explode", "Expr.list.explode", "Expr.arr.explode"];
    let flat = receivers_where(|receiver| receiver.column.depth() == 0);
    let nested = receivers_where(|receiver| receiver.column.depth() > 0);
    let empty_receivers = receivers_where(|receiver| receiver.column.label.contains(", empty "));
    let beside_a_key_of_a_pick = ["the key of min_by", "the key of max_by"];
    let only_nulls = receivers_where(|receiver| {
        receiver.column.depth() == 0 && receiver.column.label.ends_with(", nulls")
    });
    let only_nulls_nested = receivers_where(|receiver| {
        receiver.column.depth() > 0 && receiver.column.label.ends_with(", nulls")
    });
    // The tables whose elements are no value without `keep_nulls`: every list or array of the table
    // is empty or null.
    let no_values: Vec<String> = empty_receivers
        .iter()
        .chain(only_nulls_nested.iter())
        .cloned()
        .collect();
    let keeps_the_count = calls_that_keep_the_count();
    let with_values: Vec<String> = flat
        .iter()
        .filter(|label| !only_nulls.contains(label))
        .cloned()
        .collect();
    [
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .one_of("call after", counting_calls()),
            "what `explode` and `list.explode` give of a column that is no list is the column, as \
             many values as the table has rows, and a call after it that takes some of the values, \
             as `head`, `unique` and the rest the catalogue counts do, gives a count the arguments \
             and the data decide, which the walk refuses where the rows or a scalar are needed; \
             on the sample's three rows the count of the default of `head` or `top_k`, the \
             different values of the column, or the slice the grid names, is the rows, the rows of \
             each group of a group by or a window, or one value, which Polars takes (#232)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("Boolean parameters", "defaults")
                .one_of(
                    "beside",
                    [
                        "a select beside a column",
                        "with_columns",
                        "the key of sort_by",
                        "the key of top_k_by",
                    ],
                )
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", empty_receivers.clone()),
            "the lists and the arrays of width 0 of the sample, empty and null, give one null with \
             the Boolean parameters left to their defaults, which the streaming engine of Polars, \
             and the one it picks, take beside the table's rows by repeating it, in a select, in \
             `with_columns` and as the key of `sort_by` or of `top_k_by`, where the in-memory \
             engine refuses it as a column of one value beside more rows; the walk says a count \
             the data decide and refuses it beside a column (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("Boolean parameters", "defaults")
                .is("context", "sort")
                .is("form", "a column")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", empty_receivers.clone()),
            "the lists and the arrays of width 0 of the sample, empty and null, give one null with \
             the Boolean parameters left to their defaults, which the streaming engine of Polars, \
             and the one it picks, take as a key of the `sort` step by repeating it, where the \
             in-memory engine refuses it as a column of one value beside more rows; the walk says \
             a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("Boolean parameters", ["defaults", "empty_as_null"])
                .is("form", "a scalar")
                .one_of(
                    "beside",
                    [
                        "a select beside a column",
                        "with_columns",
                        "the key of sort_by",
                        "the key of top_k_by",
                    ],
                )
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", only_nulls_nested.clone())
                .one_of("call after", calls_that_keep_a_scalar()),
            "the first value of a table of only null lists or arrays is a null list or array, \
             which gives one null with `keep_nulls` true or left to its default, and so one value, \
             which the streaming engine of Polars, and the one it picks, take beside the table's \
             rows by repeating it, in a select, in `with_columns` and as the key of `sort_by` or \
             of `top_k_by`, where the in-memory engine refuses it as a column of one value beside \
             more rows; the walk says a count the data decide and refuses it beside a column \
             (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("Boolean parameters", ["defaults", "empty_as_null"])
                .is("form", "a scalar")
                .is("context", "sort")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", only_nulls_nested.clone()),
            "the first value of a table of only null lists or arrays is a null list or array, \
             which gives one null with `keep_nulls` true or left to its default, and so one value, \
             which the streaming engine of Polars, and the one it picks, take as a key of the \
             `sort` step by repeating it, where the in-memory engine refuses it as a column of one \
             value beside more rows; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("Boolean parameters", ["empty_as_null", "both"])
                .is("form", "a scalar")
                .one_of(
                    "beside",
                    [
                        "a select beside a column",
                        "with_columns",
                        "the key of sort_by",
                        "the key of top_k_by",
                    ],
                )
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", empty_receivers.clone())
                .one_of("call after", calls_that_keep_a_scalar()),
            "the first value of a table of empty lists or of arrays of width 0 is one empty list \
             or array, which gives one null with `empty_as_null` true, and so one value, which the \
             streaming engine of Polars, and the one it picks, take beside the table's rows by \
             repeating it, in a select, in `with_columns` and as the key of `sort_by` or of \
             `top_k_by`, where the in-memory engine refuses it as a column of one value beside \
             more rows; the walk says a count the data decide and refuses it beside a column \
             (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("Boolean parameters", ["empty_as_null", "both"])
                .is("form", "a scalar")
                .is("context", "sort")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("receiver", empty_receivers.clone()),
            "the first value of a table of empty lists or of arrays of width 0 is one empty list \
             or array, which gives one null with `empty_as_null` true, and so one value, which the \
             streaming engine of Polars, and the one it picks, take as a key of the `sort` step by \
             repeating it, where the in-memory engine refuses it as a column of one value beside \
             more rows; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "the key of top_k_by")
                .is("engine", "in memory")
                .is("Boolean parameters", "no keep_nulls")
                .one_of("receiver", no_values.clone())
                .one_of("call after", keeps_the_count.clone()),
            "without `keep_nulls` the elements of lists and arrays that are empty or null are no \
             value, so the key of `top_k_by` holds no value, which the in-memory engine of Polars \
             takes beside the table's rows, where the streaming engine, and the one Polars picks, \
             refuse it; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "the key of top_k_by")
                .is("engine", "in memory")
                .is("Boolean parameters", "both")
                .one_of("receiver", only_nulls_nested)
                .one_of("call after", keeps_the_count.clone()),
            "with `empty_as_null` and without `keep_nulls` the elements of a null list or array \
             are no value, so the key of `top_k_by` holds no value, which the in-memory engine of \
             Polars takes beside the table's rows, where the streaming engine, and the one Polars \
             picks, refuse it; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "the key of top_k_by")
                .is("engine", "in memory")
                .is("call after", "Expr.drop_nulls")
                .one_of("receiver", no_values.clone()),
            "what the lists and arrays of an empty table, or of a table of nulls, give is only \
             nulls or no value, so `drop_nulls` after them leaves no value and the key of \
             `top_k_by` holds no value, which the in-memory engine of Polars takes beside the \
             table's rows, where the streaming engine, and the one Polars picks, refuse it; the \
             walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "the key of top_k_by")
                .is("engine", "in memory")
                .is("Boolean parameters", "defaults")
                .is("form", "a scalar")
                .one_of("receiver", empty_receivers.clone())
                .one_of("call after", keeps_the_count),
            "the first value of a table of empty lists or of arrays of width 0 is one empty list \
             or array, which gives no value with the Boolean parameters left to their defaults, so \
             the key of `top_k_by` holds no value, which the in-memory engine of Polars takes \
             beside the table's rows, where the streaming engine, and the one Polars picks, refuse \
             it; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("receiver", nested.clone()),
            "the elements of the sample's lists and arrays, or what a call after them makes of \
             them, are as many as the rows, or the rows of each group, or one value, with the \
             Boolean parameters the cell sets, which Polars takes where it needs a scalar or the \
             rows; the walk says a count the data decide and refuses them there: stricter by \
             design, on a sample whose counts are its rows' by chance (#232)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("context", "pivot aggregate"),
            "Polars lets an aggregate that gives the elements of what it follows, or what a call \
             after them makes, stand in a pivot, where the walk refuses it for it gives no one \
             value for each group: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("context", ["sort", "sort > over.order_by"])
                .one_of("call after", key_aggregates()),
            "a key that is wholly a scalar, as an aggregate of the elements is, is taken whole by \
             Polars as the key of the `sort` step and as the key that orders a window inside it, \
             whatever calls it holds, and is not evaluated, so that Polars takes a call there that \
             it refuses in a select, as the sum of a date or `arr.explode` of a column that is no \
             array: the walk refuses a call of such a key by what it refuses when it is run (the \
             limit of a key that is wholly a scalar)",
        )
        .saying_one_of(&KEY_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "the key of sort_by")
                .one_of("call after", key_aggregates()),
            "a key of `sort_by` in a select that is wholly a scalar, as an aggregate of the \
             elements is, is taken whole by Polars, in each engine, whatever calls it holds, and is \
             not evaluated, so that Polars takes a call there that it refuses in a select, as the \
             sum of a date or `arr.explode` of a column that is no array: the walk refuses a call \
             of such a key by what it refuses when it is run (the limit of a key that is wholly a \
             scalar)",
        )
        .saying_one_of(&KEY_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("context", "group_key")
                .is("engine", "in memory"),
            "the values the elements of the sample's lists and arrays make, or what a call after \
             them makes of them, are more or fewer than the rows with the Boolean parameters the \
             cell sets, which the in-memory engine of Polars refuses as the key of a group of the \
             table's rows at execution, where the streaming engine, and the one Polars picks, take \
             them as keys of their own when no aggregate reads a column; the walk allows the count \
             the data decide there, as the table of counts says (#430)",
        )
        .saying("can't broadcast Series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .is("beside", "a group key, an aggregate of a column")
                .one_of("receiver", nested.clone()),
            "the values the elements of the sample's lists and arrays make, or what a call after \
             them makes of them, are more or fewer than the rows of the table, and a group by whose \
             aggregate reads a column of it needs a key as many as the rows, in every engine of \
             Polars, which refuses it beside them as it does the key of any group; the walk allows \
             the count the data decide there, as the table of counts says (#430)",
        )
        .saying_one_of(&["can't broadcast Series", "zip node received non-equal length inputs"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", methods)
                .one_of("beside", beside_a_key_of_a_pick)
                .one_of("receiver", nested),
            "the key of `min_by` and of `max_by` is as many values as what they pick of in every \
             engine of Polars, which refuses the values the elements of the sample's lists and \
             arrays make, or what a call after them makes of them, where they are more or fewer \
             than the rows, or no value, and the in-memory engine refuses one value of them, which \
             the streaming engine takes; the walk compares no count with a key of these, and \
             allows it (#434, and #430 for the one value)",
        )
        .saying_one_of(&[
            "column in min_by expression has incorrect length",
            "column in max_by expression has incorrect length",
            "zip node received non-equal length inputs",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .is("form", "a scalar")
                .one_of("call after", calls_that_keep_a_scalar())
                .is("engine", "in memory"),
            "`explode` and `list.explode` of a scalar of a column that is no list, or of a numeric \
             literal, gives that one value, which the walk takes beside the table's rows, and \
             which the in-memory engine of Polars refuses where the rows are more, in a select, in \
             `with_columns`, as a key that must be as many as they, as it does `unique` of a \
             scalar; the streaming engine repeats it (#430)",
        )
        .saying_one_of(&SCALAR_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .is("form", "a scalar")
                .is("context", "sort")
                .is("engine", "in memory"),
            "`explode` and `list.explode` of a scalar of a column that is no list, or of a numeric \
             literal, gives that one value, which the walk takes as a key of the `sort` step, and \
             which the in-memory engine of Polars refuses where the rows are more, as it does \
             `unique` of a scalar; the streaming engine repeats it (#430)",
        )
        .saying("sort expressions must have same length as DataFrame"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .is("form", "a scalar")
                .one_of(
                    "context",
                    [
                        "sort > over.order_by",
                        "select > over.order_by",
                        "filter > over.order_by",
                        "group_key > over.order_by",
                    ],
                ),
            "`explode` and `list.explode` of a scalar of a column that is no list give that one \
             value, which the walk takes as the key that orders a window, and which Polars refuses \
             there in every engine for it is fewer values than the rows, as it does `unique` of a \
             scalar (#430)",
        )
        .saying("order by expression evaluated to a length"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .is("form", "a scalar")
                .one_of("context", ["aggregate", "aggregate > condition.value"]),
            "`explode` and `list.explode` of a scalar of a column that is no list can give a \
             series even where it follows a scalar: in the aggregates of a group by Polars gives \
             a list for each group, and the walk keeps the dtype of the value (#244)",
        )
        .saying("Polars gives List("),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .starts("receiver", "Struct(")
                .is("form", "a scalar")
                .is("context", "aggregate > condition.value"),
            "`explode` and `list.explode` of a scalar of a struct can give a series even where it \
             follows a scalar: the value of a condition in the aggregates of a group by is then a \
             list for each group, as many values as the group's rows are not, which `zip_with` \
             refuses, where the walk keeps a scalar (#244)",
        )
        .saying("zip_with"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat)
                .is("form", "a column")
                .is("call after", "Expr.drop_nulls"),
            "`drop_nulls` takes out the nulls the sample's column holds, which the data decide, so \
             that what it keeps of the values of a column that is no list is fewer than the rows \
             beside them, where the walk, which reads it as keeping what it follows, says as many \
             as the rows (#129)",
        )
        .saying_one_of(&DROP_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", only_nulls)
                .is("form", "a scalar")
                .is("call after", "Expr.drop_nulls"),
            "`drop_nulls` of the first value of a column of only nulls, which is a null, takes it \
             out and leaves no value, where the walk, which reads it as keeping what it follows, \
             says a scalar, which broadcasts to the rows beside it (#129)",
        )
        .saying_one_of(&DROP_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", with_values)
                .is("form", "a scalar")
                .is("call after", "Expr.drop_nulls")
                .is("engine", "in memory"),
            "`drop_nulls` of the first value of a column that is no list, which is no null, leaves \
             that one value, which the walk takes beside the table's rows, and which the in-memory \
             engine of Polars refuses where the rows are more, as it does `unique` of a scalar; \
             the streaming engine repeats it (#430)",
        )
        .saying_one_of(&SCALAR_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .is("receiver", "Int64, nulls")
                .one_of("beside", beside_a_key_of_a_pick)
                .one_of("call after", ["Expr.mode", "Expr.unique"])
                .is("engine", "in memory"),
            "`unique` and `mode` of a column of only nulls are one null, one value of the values \
             the column has, which the in-memory engine of Polars refuses as the key of `min_by` \
             and `max_by`, which must be as many values as what they pick of, where the streaming \
             engine takes it; the walk compares no count with a key of these, and allows it (#430)",
        )
        .saying_one_of(&[
            "column in min_by expression has incorrect length",
            "column in max_by expression has incorrect length",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .starts("receiver", "Struct(")
                .is("call after", "Expr.implode"),
            "`implode` gathers the structs a column that is no list gives into a list of structs, \
             a dtype the tables have no class for, so the walk cannot tell what a context that \
             reads it takes (#237)",
        )
        .saying("is not known"),
    ]
    .map(Known::shared)
    .into()
}

/// What a debug build of Polars asserts of a claim of an order that the sample's rows are not in,
/// which a release build does not check: a line for each engine that names the cells only where the
/// build asserts.
fn known_of_a_claim_of_an_order() -> Vec<Known<Kind>> {
    if !cfg!(debug_assertions) {
        return Vec::new();
    }
    let flat = receivers_where(|receiver| receiver.column.depth() == 0);
    by_in_memory_engine(
        || {
            Pattern::new()
                .one_of("method", COLUMN_EXPLODES)
                .one_of("receiver", flat.clone())
                .is("beside", "the key of max_by")
                .is("call after", "Expr.set_sorted")
        },
        "incorrect sorted flag",
        "a debug build of Polars asserts, where `max_by` reads the greatest of a key marked as in \
         ascending order that holds a null, in `first_null`, that the row after the values that \
         are no null is a null, which it takes from the flag to be the first of the nulls standing \
         together at the end; the key is a column that is no list, which `explode` and \
         `list.explode` give as it is, and the sample's rows hold a null between two values, which \
         the marking is false of, so that the row there holds a value; a release build does not \
         check it, so that a claim that is false of the rows is the data's, in the in-memory engine",
        "a debug build of Polars asserts, where `max_by` reads the greatest of a key marked as in \
         ascending order that holds a null, in `first_null`, that the row after the values that \
         are no null is a null, which it takes from the flag to be the first of the nulls standing \
         together at the end; the key is a column that is no list, which `explode` and \
         `list.explode` give as it is, and the sample's rows hold a null between two values, which \
         the marking is false of, so that the row there holds a value; a release build does not \
         check it, so that a claim that is false of the rows is the data's, in the streaming \
         engine, which the one Polars picks may be, where Polars has one thread and not where it \
         has two, three or four, so that a run names these cells or none by the threads Polars \
         has",
    )
    .into_iter()
    .collect()
}

/// The line of a pattern for the in-memory engine, where a build of Polars panics.
pub(super) fn in_memory_line(
    pattern: Pattern,
    saying: &'static str,
    reason: &'static str,
) -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        pattern.is("engine", "in memory"),
        reason,
    )
    .saying(saying)
    .shared()
}

/// The line of a pattern for the streaming engine, which the one Polars picks may be: it names the
/// cells that engine makes, which are none where a run of Polars has more threads than the engine
/// panics with.
pub(super) fn streaming_line(
    pattern: Pattern,
    saying: &'static str,
    reason: &'static str,
) -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        pattern.one_of("engine", ["streaming", "the one Polars picks"]),
        reason,
    )
    .saying(saying)
    .shared()
}

/// What a build of Polars does where a claim of an order is false of the rows, as a line for the
/// in-memory engine and one for the streaming engine, which the one Polars picks may be, each of
/// the same cells.
pub(super) fn by_in_memory_engine(
    pattern: impl Fn() -> Pattern,
    saying: &'static str,
    in_memory: &'static str,
    streaming: &'static str,
) -> [Known<Kind>; 2] {
    [
        in_memory_line(pattern(), saying, in_memory),
        streaming_line(pattern(), saying, streaming),
    ]
}

/// What the walk and Polars say apart where a condition gives a filter its predicate: the one line
/// of the list the grids of the methods share that these cells need.
fn known_of_a_filter() -> Vec<Known<Kind>> {
    [Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("context", "filter > condition.value"),
        "the walk refuses a condition that gives the predicate of a filter and a null for the \
         other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars takes \
         the condition as a Boolean, and the call is not why it is refused",
    )
    .saying("rule filter-predicate-is-boolean")]
    .map(Known::shared)
    .into()
}

/// What the walk and Polars say apart over the methods of the batch, which each test names as it
/// settles it.
fn known_of_the_methods() -> Vec<Known<Kind>> {
    let mut known = known_of_the_contexts();
    known.extend(known_of_the_elements());
    known.extend(known_of_the_counts());
    known.extend(known_of_a_claim_of_an_order());
    known.extend(known_of_a_filter());
    known
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_of_the_methods());
    known.push(known_a_sample_the_rows_decide(
        Pattern::new().is("call after", "Expr.sample"),
    ));
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("call after", "Expr.sample")
                .is("engine", "in memory"),
            "a sample of the values of an explode is as many as the rows of a group or the values it \
             follows, which the in-memory engine of Polars refuses beside the values that a `min_by` \
             or a `max_by` picks by where they are not as many; the walk says a count the data \
             decide and allows it, as it does of the other calls that take some of the values",
        )
        .saying_one_of(&[
            "'by' column in max_by expression has incorrect length",
            "'by' column in min_by expression has incorrect length",
        ])
        .shared(),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("call after", "Expr.item"),
            "the data decide how many elements an explode gives, which the walk leaves to Polars: \
             Polars refuses `item` of another number of values than one at execution",
        )
        .saying("aggregation 'item' expected a single value, got")
        .shared(),
    );
    known
}

#[test]
fn every_receiver_of_the_explodes_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 3_951);
}

#[test]
fn every_boolean_parameter_of_the_explodes_is_what_polars_says() {
    boolean_parameters_grid().assert_agree(&known(), 22_032);
}

#[test]
fn an_explode_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 49_248);
}

#[test]
fn a_call_after_an_explode_is_what_polars_says_in_every_context() {
    after_grid().assert_agree(&known(), 344_736);
}

#[test]
fn the_values_an_explode_gives_beside_the_rows_are_what_polars_says() {
    beside_grid().assert_agree(&known(), 393_984);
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
