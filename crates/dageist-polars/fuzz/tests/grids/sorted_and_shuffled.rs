//! The grids of this file hold `Expr.set_sorted` and `Expr.shuffle` to Polars. The first method
//! marks the values of an expression as sorted, and the second puts them in another order. The
//! grids check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! `set_sorted` takes two keyword Boolean parameters, `descending` and `nulls_last`, which Python
//! takes as a `bool` and passes on as they are; it refuses one given `None`, or a value that is no
//! Boolean, with a `TypeError` before Polars is asked, which the grids leave out. It gives the
//! values it follows as they are, their dtype and their count, and Polars does not check the claim.
//! `shuffle` takes an optional `seed`, which Python passes on as a `UInt64`; with one the order is
//! the same in each run and each engine, with none it differs from run to run, which the grids,
//! comparing dtypes and refusals, do not see. It gives the values it follows, their dtype and their
//! count, in another order.
//!
//! What the grids cross, each in its own grid:
//!
//! - the receivers: a column of every class and dtype of the world, lists, arrays and structs and
//!   each time unit, time zone and precision the walk claims included, in each form (the column, a
//!   scalar of it, its first row, a literal of the class and a null literal, where the editor
//!   writes one), and an integer literal without an explicit dtype, with each setting of each
//!   method: each Boolean parameter of `set_sorted` not set, true and false, crossed with the
//!   other, and the seed of `shuffle` not set and at two values, on the world's rows, which hold a
//!   null between two values, and on rows that are all null;
//! - the contexts: every context, those of the tables, a window that does not join and one that
//!   does, and a pivot's aggregate, over the receivers `own_receivers` names, as the column and as
//!   a scalar of it, with four settings of `set_sorted` and an unseeded and a seeded `shuffle`;
//! - the calls after a method, which read the order it claims or sets: every plain call that the
//!   tables say gives a scalar or keeps as many integer values, and the calls the grid names, a
//!   slice by an integer, the greatest and the least values, the search of one in the order and the
//!   index of the first row that holds one, the bins of a count, the median and a quantile, the
//!   ranks, the counts of the values, the check of the order and the methods again, over the
//!   receivers `own_receivers` names that Polars can sort, in every context on the world's rows,
//!   and in a select on rows in the order the claim says, on rows of three values that are in no
//!   order, `3 1 2` and `2 1 3`, on rows of two values and a null between that are in none, `1 null
//!   0` and `0 null 1`, and on rows of nulls alone, as a column and as a null literal;
//! - the key of each method of `_by` that Polars reads as sorted where it is claimed to be, which a
//!   claim stands in for: the nine rolling methods of `_by`, the two weighted ones, `ewm_mean_by`
//!   and `ewm_sum_by`, and `interpolate_by`, over each group of key the rolling grids cross, on the
//!   rows of the world, on rows in the order the claim says, on the four orders of values that are
//!   in none and on rows that are all null, where the dtype of the key can hold them, beside values
//!   that hold a null and beside values that hold no null.
//!
//! Every grid asks each engine Polars executes a query with, the one it picks, the in-memory one
//! and the streaming one, on a table of three rows and, beside it, on a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives, the full name of it where both allow the call in a select, or both refuse
//! it, and the dtype of schema resolution is compared even where the execution then fails. The
//! cells compare dtypes and refusals, not the values the rows hold: what a false claim does to a
//! value is the data's, and what it does to a call that Polars panics on is a `Known` line that
//! names the engine. A claim of an order that is false of the rows makes some calls panic where a
//! build of Polars checks it, and the lines of a debug build's assertions are built only in a debug
//! build.
//!
//! What the axes leave out, and why, each on its axis:
//!
//! - the Boolean parameters as `None`, and a value that is no Boolean: Python refuses each with a
//!   `TypeError` before Polars is asked;
//! - a negative seed, a float and a string: the grid of the seeds of the catalogue crosses them for
//!   every method that takes one;
//! - the contexts, the calls after a method and the key of a rolling method cross the receivers
//!   `own_receivers` names, which hold an integer, a float, a string, a Boolean, a date and a
//!   time-zone-aware `Datetime`, each other column standing as the column of its group; the grid of
//!   the receivers crosses every column;
//! - rows in the order the claim says and rows in no order are crossed in a select with the
//!   receivers that Polars sorts and that an integer casts to, and with the keys of the same: a
//!   column that cannot be made so is left out of that axis by name, and the grid of the receivers
//!   crosses every column on the world's rows and on rows that are all null; no grid crosses them
//!   in another context, which the grid of the contexts names on its axis of the rows;
//! - the other forms of the receiver in the contexts and after a method: the grid of the receivers
//!   crosses them in a select;
//! - the calls after a method that the framework's axes leave out, which the axis names one by one:
//!   those that need a parameter, the methods of the output's names, the bounds of a dtype, and
//!   every call that gives another class or an integer count;
//! - the methods of `_by` other than the twelve, each named on the axis of the methods with why:
//!   `max_by`, `min_by`, `sort_by` and `top_k_by` have their key crossed with `set_sorted` of no
//!   Boolean parameter set by the grid of the explodes beside, which no other grid does,
//!   `bottom_k_by` stands with `top_k_by`, `dt.offset_by` reads no sorted flag of its `by`,
//!   `LazyFrame.group_by` is a step of a table and `polars.arg_sort_by` follows no expression;
//! - a column of no class (a list or an array of lists, arrays or structs) is a receiver of the
//!   grid of the receivers, where the tables have no class for it and the walk says it cannot tell
//!   (#237).

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{self, Does};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, column_then, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, Engine, IntoSeries, NamedFrom, Series, SortOptions, df};
use serde_json::{Map, Value, json};

use super::explode_elements::{
    by_in_memory_engine, execution_dtype_differs_from_schema, in_memory_line, streaming_line,
};
use super::rolling::{
    COUNTED_KEYS, ExpressionContext, Form, given, keys, known_unbuildable, select,
};
use super::value_methods::dtype_polars_gives;

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    SetSorted,
    Shuffle,
}

impl Which {
    /// The two methods of the batch: the one list of the grids, which a test holds to the
    /// catalogue.
    const ALL: [Self; 2] = [Self::SetSorted, Self::Shuffle];

    const fn id(self) -> &'static str {
        match self {
            Self::SetSorted => "Expr.set_sorted",
            Self::Shuffle => "Expr.shuffle",
        }
    }
}

/// How a Boolean parameter is given: left to its default, true and false.
fn boolean_settings() -> [(&'static str, Option<bool>); 3] {
    [
        ("not set", None),
        ("true", Some(true)),
        ("false", Some(false)),
    ]
}

/// What a call of a method says: the Boolean parameters of `set_sorted`, which are the claim, or
/// the seed of `shuffle`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Setting {
    descending: Option<bool>,
    nulls_last: Option<bool>,
    seed: Option<i64>,
}

impl Setting {
    fn arguments(self) -> Map<String, Value> {
        let mut arguments = Map::new();
        if let Some(set) = self.descending {
            arguments.insert("descending".to_owned(), doc::boolean(set));
        }
        if let Some(set) = self.nulls_last {
            arguments.insert("nulls_last".to_owned(), doc::boolean(set));
        }
        if let Some(seed) = self.seed {
            arguments.insert("seed".to_owned(), doc::integer(seed));
        }
        arguments
    }

    /// The options the rows a claim is true of are sorted by: the claim's own, the defaults where
    /// the parameter is not set.
    fn sort_options(self) -> SortOptions {
        SortOptions::default()
            .with_order_descending(self.descending.unwrap_or(false))
            .with_nulls_last(self.nulls_last.unwrap_or(false))
    }
}

/// A call of a method with its setting.
#[derive(Debug, Clone, Copy)]
struct Called {
    which: Which,
    setting: Setting,
}

/// The seeds `shuffle` is given: not set, and two that the permutation differs by.
const SEEDS: [i64; 2] = [0, 1];

/// Every call of every method with each of its settings, as an axis named `name`: each Boolean
/// parameter of `set_sorted` not set, true and false, crossed with the other, and the seed of
/// `shuffle` not set and at two values.
fn calls(name: &'static str) -> Choices<Called> {
    let mut axis = Choices::new(name);
    for (descending_label, descending) in boolean_settings() {
        for (nulls_label, nulls_last) in boolean_settings() {
            axis = axis.with(
                format!(
                    "{} descending {descending_label}, nulls_last {nulls_label}",
                    Which::SetSorted.id()
                ),
                Called {
                    which: Which::SetSorted,
                    setting: Setting {
                        descending,
                        nulls_last,
                        seed: None,
                    },
                },
            );
        }
    }
    axis = axis.with(
        Which::Shuffle.id(),
        Called {
            which: Which::Shuffle,
            setting: Setting::default(),
        },
    );
    for seed in SEEDS {
        axis = axis.with(
            format!("{} seed {seed}", Which::Shuffle.id()),
            Called {
                which: Which::Shuffle,
                setting: Setting {
                    seed: Some(seed),
                    ..Setting::default()
                },
            },
        );
    }
    axis.leave_out(
        "descending none, nulls_last none",
        "Python takes a bool for each Boolean parameter and refuses None with a TypeError before \
         Polars is asked",
    )
    .leave_out(
        "a shuffle seed that is negative, a fractional float or a string",
        "the grid of the seeds of the catalogue crosses every seed of every method that takes one",
    )
}

/// The calls of the batch that stand for the others where a grid crosses a context or a call after:
/// the defaults, each Boolean parameter alone as it is not its default, both, and a seeded shuffle.
fn own_calls(name: &'static str) -> Choices<Called> {
    let mut axis = Choices::new(name);
    let kept = [
        "Expr.set_sorted descending not set, nulls_last not set",
        "Expr.set_sorted descending true, nulls_last not set",
        "Expr.set_sorted descending not set, nulls_last true",
        "Expr.set_sorted descending true, nulls_last true",
        "Expr.shuffle",
        "Expr.shuffle seed 1",
    ];
    for (label, called) in calls(name).iter() {
        axis = if kept.contains(&label) {
            axis.with(label, *called)
        } else {
            axis.leave_out(
                label,
                "the grid of the receivers crosses every setting; a context or a call after does \
                 not read a Boolean parameter or a seed differently, and the four settings that \
                 stand for the nine of `set_sorted` give each parameter alone as it is not its \
                 default and both, a claim that is the defaults written out being the claim left \
                 to them",
            )
        };
    }
    axis
}

/// What the rows of the receiver a cell executes on are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Data {
    /// The world's rows: a value, a null and another value, which no claim of a whole column in
    /// order is true of, as a null stands between values.
    Rows,
    /// A table of nulls alone.
    AllNull,
    /// The world's rows put in the order the claim says, nulls first or last as it says.
    InOrder,
    /// Three values of the dtype that an integer casts to, `3, 1, 2`, which no claim of an order is
    /// true of: the first is above the next, and the last is above it.
    HighFirst,
    /// Three values of the dtype that an integer casts to, `2, 1, 3`, which no claim of an order is
    /// true of: the first is above the next, and the last is above both.
    HighLast,
    /// Three values of the dtype that an integer casts to with a null between, `1 null 0`, which no
    /// claim of an order is true of: nulls stand at an end of rows in order.
    HighNullLow,
    /// Three values of the dtype that an integer casts to with a null between, `0 null 1`, which no
    /// claim of an order is true of.
    LowNullHigh,
}

/// The rows of `column` as `data` says, with the setting the claim is read from.
fn rows_of(column: &Column, data: Data, setting: Setting) -> Result<Option<Series>, String> {
    let name = column.name.as_str();
    Ok(match data {
        Data::Rows => None,
        Data::AllNull => Some(Series::full_null(name.into(), 3, &column.dtype)),
        Data::InOrder => {
            let rows = World::get()
                .frame()
                .column(name)
                .map_err(|error| error.to_string())?
                .as_materialized_series()
                .clone();
            let sorted = dageist_polars_fuzz::panics::watch(|| rows.sort(setting.sort_options()))
                .map_err(|error| format!("Polars cannot sort {}: {error}", column.label))?
                .map_err(|error| format!("Polars cannot sort {}: {error}", column.label))?;
            Some(sorted)
        }
        Data::HighFirst | Data::HighLast | Data::HighNullLow | Data::LowNullHigh => {
            let numbers: [Option<i64>; 3] = match data {
                Data::HighFirst => [Some(3), Some(1), Some(2)],
                Data::HighLast => [Some(2), Some(1), Some(3)],
                Data::HighNullLow => [Some(1), None, Some(0)],
                _ => [Some(0), None, Some(1)],
            };
            let three = Series::new("".into(), numbers);
            let cast = three.cast(&column.dtype).map_err(|error| {
                format!("an integer does not cast to {}: {error}", column.label)
            })?;
            Some(cast.with_name(name.into()))
        }
    })
}

/// The table a cell executes on: the world's helper columns and the receiver, whose rows are those
/// of `data`.
fn table_of(column: &Column, data: Data, setting: Setting) -> Result<DataFrame, String> {
    let mut working = World::get().of(&[column.label.as_str()]);
    if let Some(series) = rows_of(column, data, setting)? {
        working
            .with_column(series.into_series().into())
            .map_err(|error| format!("the rows cannot be set: {error}"))?;
    }
    Ok(working)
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

/// The columns that stand as the receiver where a grid crosses a context, a call after or a key:
/// one integer, float, string, Boolean, date and time-zone-aware `Datetime`. Every other column of
/// the world is left out by name, with the column of its group that stands for it where there is
/// one.
const OWN_RECEIVERS: [&str; 6] = [
    "Int64",
    "Float64",
    "String",
    "Boolean",
    "Date",
    "Datetime(us, UTC)",
];

/// What a grid that crosses `own_receivers` says of the columns it leaves out: what the grid of the
/// receivers does cross of them, and what no grid does.
#[derive(Debug, Clone, Copy)]
enum Crossed {
    /// A context with no call after.
    InAContext,
    /// A call after the method, in a context or in a select.
    AfterACall,
}

impl Crossed {
    /// Why a column is left out, with the column of its group that stands for it, if one does.
    fn reason(self, standing: Option<&str>, kind: &str) -> String {
        let (stands, why) = match standing {
            Some(kept) => (
                format!("`{kept}` stands for the group {kind}"),
                "; the groups are those the walk and the tables treat alike, so that the column \
                 crossed stands for the others of its group",
            ),
            None => (format!("no column of the group {kind} is crossed here"), ""),
        };
        match self {
            Self::InAContext => format!(
                "{stands}; the grid of the receivers crosses it in a select, and no grid crosses it \
                 in another context{why}"
            ),
            Self::AfterACall => format!(
                "{stands}; the grid of the receivers crosses it in a select with no call after it, \
                 and no grid crosses it with one{why}; as for what a debug build of Polars asserts \
                 of a sorted flag, {ASSERTIONS}"
            ),
        }
    }
}

/// Where the assertions of a debug build of Polars on a sorted flag are, and why they do not depend
/// on the group of a column that a grid leaves out of the calls after a method.
const ASSERTIONS: &str = "it is in `first_null`, `first_non_null` and `last_non_null`, which every \
     `ChunkedArray<T>` has and which read only the null count, whether the first row is a null and \
     that a sorted flag is set, never the direction of the claim or what the values are, so that \
     the group of a column left out decides only whether a call after reads them: `max` and `min` \
     do for numerics (a Date, a Time, a Duration and a Decimal are stored as integers), for \
     strings and for binary, `arg_max` and `arg_min` for numerics that hold a null, for strings \
     and for binary, and for a Boolean through its first true and its first false, and a \
     categorical column's `max`, `min`, `arg_max` and `arg_min` read no sorted flag; the rows of \
     the grids that hold a null and a value hold the null between two values, where a claim is \
     false of them, or at an end, where they are put in the order the claim says and every \
     assertion holds; a null between two values breaks the assertions of `last_non_null` and of \
     `first_null`, and no cell breaks that of `first_non_null`, which only rows that open with a \
     null and hold a \
     null again at the row after the nulls would; the assertions the crossed groups meet are the \
     same code";

fn own_receivers(crossed: Crossed) -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for (label, column) in World::get().columns("receiver").iter() {
        if OWN_RECEIVERS.contains(&label) {
            axis = axis.with(label, column.clone());
            continue;
        }
        let dtype_group = column.dtype_group();
        let standing = OWN_RECEIVERS
            .iter()
            .find(|kept| World::get().column(kept).dtype_group() == dtype_group)
            .copied();
        axis = axis.leave_out(label, crossed.reason(standing, &dtype_group.to_string()));
    }
    for left in World::get().columns("receiver").left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// The receivers of `own_receivers` whose rows can be put in order and made of three integers,
/// which the grids that cross rows in order and not in order need.
fn sortable_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for (label, column) in own_receivers(Crossed::AfterACall).iter() {
        let reasons: Vec<String> = [
            Data::InOrder,
            Data::HighFirst,
            Data::HighLast,
            Data::HighNullLow,
            Data::LowNullHigh,
        ]
        .into_iter()
        .filter_map(|data| rows_of(column, data, Setting::default()).err())
        .collect();
        axis = match reasons.first() {
            None => axis.with(label, column.clone()),
            Some(reason) => axis.leave_out(label, reason.clone()),
        };
    }
    for left in own_receivers(Crossed::AfterACall).left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// Every column as the receiver and how it is given: each form of a column and a null literal,
/// where the editor writes one, and an integer literal without an explicit dtype.
fn receivers() -> Choices<(Column, Form)> {
    let mut axis = Choices::new("receiver");
    for (label, column) in World::get().columns_of_run("receiver").iter() {
        for (form_label, form) in [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null with an explicit dtype", Form::NullWithDtype),
        ] {
            let name = format!("{label} {form_label}");
            let is_literal = match form {
                Form::Literal => column.class.and_then(literals::one_of).is_some(),
                Form::NullWithDtype => column.class.and_then(literals::null_of).is_some(),
                _ => true,
            };
            axis = if is_literal {
                axis.with(name, (column.clone(), form))
            } else {
                axis.leave_out(
                    name,
                    "the editor writes no literal or null of a list, an array or a struct, nor of \
                     a class whose dtype a document cannot write, or the tables have no class of",
                )
            };
        }
    }
    axis.with(
        "a dynamic integer",
        (
            World::get().column("Int64").clone(),
            Form::IntegerWithoutDtype,
        ),
    )
}

/// The engines a query is executed in: the one Polars picks for the query, and each of the two.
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

/// A call after a method, which reads what it gives.
#[derive(Debug, Clone)]
struct After {
    /// The methods the call is made of.
    methods: Vec<Value>,
}

impl After {
    fn no_method() -> Self {
        Self {
            methods: Vec::new(),
        }
    }

    fn named(methods: Vec<Value>) -> Self {
        Self { methods }
    }
}

/// The calls of the framework's axes as calls after a method: each that needs no parameter, as a
/// plain call is made, with no argument. This leaves out, by name, the methods of the output's
/// names and the bounds of a dtype.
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

/// The calls after each method, which read the order: the plain ones are the framework's own, every
/// call that needs no parameter and that gives back the class of the numeric values it follows, as
/// many values of it ([`axes::calls_that_do`] `Keeps`), and every one that gives a scalar of it
/// (`Aggregates`). The calls that give another class or a count, which read the order, and those
/// that need a parameter are named: a slice by an integer, the greatest and the least values, the
/// search of one in the order and the index of the first row that holds one, the bins of a count,
/// the median and a quantile, the ranks, the counts of the values, the check of the order, and the
/// methods again.
fn afters() -> Choices<After> {
    let framework = plain_calls(
        axes::calls_that_do("call after", Does::Keeps, &literals::FALLBACKS).and(
            axes::calls_that_do("call after", Does::Aggregates, &literals::FALLBACKS),
        ),
    );
    let literal_with_dtype = |number: i64| Written::Integer(number).expression(Some("Int64"));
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
            "Expr.top_k(2)",
            vec![call("Expr.top_k", json!({ "k": doc::integer_literal(2) }))],
        ),
        (
            "Expr.bottom_k(2)",
            vec![call(
                "Expr.bottom_k",
                json!({ "k": doc::integer_literal(2) }),
            )],
        ),
        (
            "Expr.search_sorted(1)",
            vec![call(
                "Expr.search_sorted",
                json!({ "element": literal_with_dtype(1) }),
            )],
        ),
        (
            "Expr.index_of(1)",
            vec![call(
                "Expr.index_of",
                json!({ "element": literal_with_dtype(1) }),
            )],
        ),
        (
            "Expr.bin_intervals(2)",
            vec![call(
                "Expr.bin_intervals",
                json!({ "intervals": doc::integer(2), "labels": doc::boolean(false) }),
            )],
        ),
        (
            "Expr.bin_quantiles(2)",
            vec![call(
                "Expr.bin_quantiles",
                json!({ "quantiles": doc::integer(2), "labels": doc::boolean(false) }),
            )],
        ),
        (
            "Expr.bin_ranks(2)",
            vec![call(
                "Expr.bin_ranks",
                json!({ "ranks": doc::integer(2), "labels": doc::boolean(false) }),
            )],
        ),
        ("Expr.median", vec![call("Expr.median", json!({}))]),
        (
            "Expr.quantile(0.5)",
            vec![call(
                "Expr.quantile",
                json!({ "quantile": doc::float_literal(0.5) }),
            )],
        ),
        (
            "Expr.rank(random, seed 1)",
            vec![call(
                "Expr.rank",
                json!({ "method": doc::choice("random"), "seed": doc::integer(1) }),
            )],
        ),
        (
            "Expr.rank(dense)",
            vec![call("Expr.rank", json!({ "method": doc::choice("dense") }))],
        ),
        (
            "Expr.set_sorted(descending)",
            vec![call(
                "Expr.set_sorted",
                json!({ "descending": doc::boolean(true) }),
            )],
        ),
        (
            "Expr.shuffle(seed 1)",
            vec![call("Expr.shuffle", json!({ "seed": doc::integer(1) }))],
        ),
    ] {
        named_calls = named_calls.with(label, After::named(methods));
    }
    for id in [
        "Expr.is_sorted",
        "Expr.n_unique",
        "Expr.unique_counts",
        "Expr.arg_sort",
        "Expr.arg_max",
        "Expr.arg_min",
        "Expr.value_counts",
        "Expr.len",
        "Expr.null_count",
        "Expr.is_null",
        "Expr.implode",
        "Expr.set_sorted",
        "Expr.shuffle",
    ] {
        if framework.get(id).is_none() {
            named_calls = named_calls.with(id, After::named(vec![call(id, json!({}))]));
        }
    }
    Choices::new("call after")
        .with("no method", After::no_method())
        .and(framework)
        .and(named_calls)
}

/// What a cell asks: one call of a method, in a context, on a column.
#[derive(Debug, Clone)]
struct Spec {
    called: Called,
    receiver: Column,
    form: Form,
    data: Data,
    /// The methods that follow the call.
    after: Vec<Value>,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = given(
        &spec.receiver,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )?;
    methods.push(call(
        spec.called.which.id(),
        Value::Object(spec.called.setting.arguments()),
    ));
    methods.extend(spec.after.iter().cloned());
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on the table of the receiver.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let working = table_of(&spec.receiver, spec.data, spec.called.setting)?;
    let other = other_of(&working);
    match spec.expression_context {
        ExpressionContext::Context(context) => contexts::at_with(context, held, working, other),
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

/// One cell of the grids.
#[derive(Default)]
struct Point {
    called: Option<Called>,
    receiver: Option<Column>,
    form: Option<Form>,
    data: Option<Data>,
    after: Vec<Value>,
    expression_context: Option<ExpressionContext>,
    engine: Option<Engine>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            called: self.called.ok_or("no method")?,
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            data: self.data.unwrap_or(Data::Rows),
            after: self.after.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }
}

/// The judgement of a cell: the walk and Polars each say allow or refuse, and where both allow the
/// call in a select, the dtype in full the walk gives and the dtype the rows give are held to the
/// schema Polars resolves.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.as_ref().map_err(Clone::clone).and_then(case_of);
    let held_to_polars = case.as_ref().ok().filter(|_| held).map(dtype_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        (Outcome::BothAllow, None) if held => spec
            .and_then(|spec| case_of(&spec).map(|case| (spec, case)))
            .ok()
            .and_then(|(spec, case)| {
                dageist_polars_fuzz::judge::exact_method_dtype_difference(&case, spec.after.len())
                    .or_else(|| dageist_polars_fuzz::judge::exact_end_dtype_difference(&case))
                    .or_else(|| execution_dtype_differs_from_schema(&case, question.engine))
            })
            .map_or(judged, |difference| {
                Judged::new(Outcome::DtypeDiffers(difference))
            }),
        _ => judged,
    }
}

/// Why the grids that cross every setting stand in a select only.
const SELECT_ONLY_SETTINGS: &str = "every setting is crossed in a select only: a context does not \
     read a Boolean parameter or a seed differently, except that Polars may not evaluate a call in \
     a context, which the grids of every context cross each method with four settings and a seed \
     for";

/// The grid of every class of receiver in every form and engine, for each method with each of its
/// settings, on the world's rows and on rows that are all null.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("sorted-and-shuffled-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SETTINGS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(calls("call"), |point, called| point.called = Some(*called))
        .axis(receivers(), |point, (receiver, form)| {
            point.receiver = Some(receiver.clone());
            point.form = Some(*form);
        })
        .axis(
            Choices::of(
                "data",
                [
                    ("the world's rows", Data::Rows),
                    ("all null", Data::AllNull),
                ],
            )
            .leave_out(
                "rows in the order the claim says and rows not in order",
                "a claim that is true or false of the rows changes no dtype and no refusal the \
                     walk reads, which the grids of the calls after and of the keys cross with the \
                     receivers Polars sorts",
            ),
            |point, data| point.data = Some(*data),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method with four settings, over the receivers
/// `own_receivers` names, as a column and as a scalar of it, in each engine.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("sorted-and-shuffled-contexts")
        .axis(ExpressionContext::axis("context"), |point, expression_context| {
            point.expression_context = Some(*expression_context);
        })
        .axis(own_calls("call"), |point, called| {
            point.called = Some(*called)
        })
        .axis(own_receivers(Crossed::InAContext), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("data", [("the world's rows", Data::Rows)]).leave_out(
                "rows in the order the claim says, rows that are not in order and rows of nulls alone",
                "no grid crosses a context with rows other than the world's: the grid of the \
                 receivers crosses rows of nulls alone in a select, and the grids of the calls \
                 after the data cross each form of rows in a select; at a key, a group or a window \
                 the walk reads no row, and a claim true or false of the rows changes no dtype \
                 Polars resolves and no refusal it makes, so that the cells of the world's rows, \
                 which no claim of a whole column in order is true of, hold what the walk and \
                 Polars say of a claim",
            ),
            |point, data| point.data = Some(*data),
        )
        .axis(
            Choices::of(
                "form",
                [("a column", Form::Column), ("a scalar", Form::Scalar)],
            )
            .leave_out(
                "every other form",
                "the first row and a literal of the class give the count the column gives, or one \
                 value: the grid of the receivers crosses every form in a select",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The receivers `own_receivers` names that the grids of the calls after a method cross: one of
/// each group the calls read differently.
fn receivers_after() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for (label, column) in sortable_receivers().iter() {
        axis = axis.with(label, column.clone());
    }
    for left in sortable_receivers().left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// The grid of a call after each method, in every context, over the receivers Polars sorts, on the
/// world's rows, in each engine.
fn after_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("sorted-and-shuffled-calls-after")
        .axis(ExpressionContext::axis("context"), |point, expression_context| {
            point.expression_context = Some(*expression_context);
        })
        .axis(own_calls("call"), |point, called| point.called = Some(*called))
        .axis(afters(), |point, after| point.after.clone_from(&after.methods))
        .axis(receivers_after(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("data", [("the world's rows", Data::Rows)]).leave_out(
                "rows in the order the claim says, rows that are not in order and rows of nulls alone",
                "the grid of the calls after the data crosses each of them with every call after, \
                 in a select and not in another context; in another context no grid crosses a call \
                 after with rows other than the world's: the walk reads no row, and a claim true \
                 or false of the rows at a key changes no dtype Polars resolves and no refusal it \
                 makes",
            ),
            |point, data| point.data = Some(*data),
        )
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the other forms of the receiver are crossed with a call after in a select only, \
                 and as a null literal, the scalar of a column that the editor writes, by the grid \
                 of the calls after the data; the first value of a column, a literal of its class \
                 and an integer literal without an explicit dtype are crossed with no call after, \
                 by the grid of the receivers in a select; the scalar a call after reads, which \
                 gives the count the walk reads of it, is the same count as the null literal gives",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// The grid of a call after each method, in a select, over the receivers Polars sorts, on the
/// world's rows, on rows in the order the claim says and on rows that are not in order, as a column
/// and as a null literal, in each engine.
fn after_data_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("sorted-and-shuffled-calls-after-data")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_SETTINGS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(own_calls("call"), |point, called| {
            point.called = Some(*called)
        })
        .axis(afters(), |point, after| {
            point.after.clone_from(&after.methods)
        })
        .axis(receivers_after(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "data",
                [
                    ("the world's rows", Data::Rows),
                    ("in order", Data::InOrder),
                    ("not in order, 3 1 2", Data::HighFirst),
                    ("not in order, 2 1 3", Data::HighLast),
                    ("not in order, 1 null 0", Data::HighNullLow),
                    ("not in order, 0 null 1", Data::LowNullHigh),
                    ("all null", Data::AllNull),
                ],
            )
            .leave_out(
                "rows that open with a null, hold a value and then a null again, as `null 1 null`",
                "the shape needs a value with a null before it and a null after it, and the rows \
                 of the grid that hold a value hold at most one null, between two values or, where \
                 they are put in the order the claim says, at an end; the rows of nulls alone, \
                 which open with a null, hold no value, where each assertion of a debug build of \
                 Polars on a flag is passed over because the null count is the length; only a \
                 debug build asserts on such rows, on what the rows are, and a claim that is false \
                 of the rows is the data's",
            ),
            |point, data| point.data = Some(*data),
        )
        .axis(
            Choices::of(
                "form",
                [
                    ("a column", Form::Column),
                    ("a null with an explicit dtype", Form::NullWithDtype),
                ],
            )
            .leave_out(
                "every other form",
                "the first value of a column, a literal of its class and an integer literal \
                 without an explicit dtype are crossed with no call after: the grid of the \
                 receivers crosses them in a select; a null literal is crossed here for the walk \
                 reads a null that a call keeps as a scalar, and a call after it is judged of it, \
                 which is the count the first value of a column gives",
            ),
            |point, form| point.form = Some(*form),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// What the values a method of `_by` reads beside its key are: the rows of the world's integer
/// column, which hold a null, or three integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Values {
    /// The world's rows of integers: a value, a null and another value.
    WithANull,
    /// `1, 2, 3`, which hold no null.
    WithoutANull,
}

/// What a cell of the keys asks: a method of `_by` over values, whose key is a column that a method
/// of the batch is called on.
#[derive(Debug, Clone)]
struct KeySpec {
    method: &'static Entry,
    called: Called,
    key: Column,
    data: Data,
    values: Values,
}

/// Whether a method of `_by` reads its key as sorted where it is claimed to be, and so stands where
/// the keys of a rolling method do: the catalogue has no property that tells these methods, so they
/// are the rolling methods of `_by`, which slice a window out of the key, the weighted ones,
/// which weigh each row by the time since the last, and `interpolate_by`, which reads the order of
/// the key, by their names. Every other method of `_by` is named by [`left_out_of_the_keys`].
fn reads_a_key_as_sorted(id: &str) -> bool {
    id == "Expr.interpolate_by"
        || id.ends_with("_by") && (id.starts_with("Expr.rolling_") || id.starts_with("Expr.ewm_"))
}

/// What the grid of the explodes beside says of a method that takes its key beside values: the
/// key it crosses, and what no grid crosses.
const BESIDE_THE_EXPLODES: &str = "the grid of the explodes beside crosses the key of this method \
     as an explode followed by `set_sorted` with no flag set, on the explodes' receivers and rows, \
     in whatever order their elements stand, so that the claim is true of some keys and false of \
     others; it crosses no other direction of the claim and no `nulls_last`, and no grid crosses \
     this method with the rows that the grid of the keys chooses for their order, `3 1 2`, `2 1 \
     3`, `1 null 0` and `0 null 1`";

/// Why a method of `_by` that is not crossed here is left out of the keys: each reads, or does not
/// read, the sorted flag of what it is given by, and the grid that crosses it, if one does. A
/// method of `_by` that is neither crossed by [`reads_a_key_as_sorted`] nor named here is a failure
/// of the axis, so that a new one is crossed or named.
fn left_out_of_the_keys(id: &str) -> String {
    match id {
        "Expr.max_by" | "Expr.min_by" => format!(
            "it reads the flag of its key, in `arg_max` or `arg_min` and in `first_null`, whose \
             assertion a false claim breaks in a debug build, so that the value it gives changes \
             with the claim in the in-memory engine and no refusal or dtype does, which are what \
             the cells compare; {BESIDE_THE_EXPLODES}"
        ),
        "Expr.sort_by" => format!(
            "with one key it orders by `arg_sort`, which reads the flag of the key to give the \
             order as it is where the claim is the one asked, and hands the flag on to the sort it \
             makes, so that the values it gives change with the claim in the in-memory engine and \
             no refusal or dtype does, which are what the cells compare; {BESIDE_THE_EXPLODES}; \
             the grid of the explodes beside gives `sort_by` one key"
        ),
        "Expr.top_k_by" => format!(
            "it reads no flag of its keys, which it sorts through an encoding of their rows, so that \
             a claim changes nothing it gives; {BESIDE_THE_EXPLODES}"
        ),
        "Expr.bottom_k_by" => "it is the function of `top_k_by` with the direction turned, which \
             reads no flag of its keys, so that what is said of the key of `top_k_by` stands for \
             it, and the grid of the explodes beside crosses the key of `top_k_by`"
            .to_owned(),
        "Expr.repeat_by" => {
            "its `by` is the count of times each value is repeated, which it casts \
             to `UInt32` and reads row by row, so that it reads no sorted flag and a claim changes \
             nothing it gives"
                .to_owned()
        }
        "Expr.dt.offset_by" => {
            "it reads no sorted flag of its `by`, which gives the amounts; it gives the sorted \
             flag of what it follows to its result where `by` is a scalar that is a constant \
             duration for the time zone of what it follows (no months where it is naive or in UTC, \
             and no months, weeks or days in another time zone) and none where it is not (or where \
             `by` is a column of amounts), so that it is a call after a method, which hands a \
             sorted flag on, and not a key that reads one"
                .to_owned()
        }
        "LazyFrame.group_by" => "it is a step of a table, which follows no expression: its key is \
             crossed as the context `group_key` in the grid of the contexts"
            .to_owned(),
        "polars.arg_sort_by" => "it is a function that follows no expression: Polars builds it as \
             a `sort_by` of the indices of the rows by what it is given, so that with one key it \
             reads the sorted flag of that key as `sort_by` does, and the order it gives then \
             changes with a claim in the in-memory engine and no refusal or dtype does, which are \
             what the cells compare; with several keys a claim changes nothing it gives; no grid \
             crosses a claim in what it is given"
            .to_owned(),
        other => panic!(
            "{other} is a method of `_by` that the keys neither cross nor name: cross it in \
             `reads_a_key_as_sorted`, or name why it is left out in `left_out_of_the_keys`"
        ),
    }
}

/// The methods of `_by`, as an axis named `name`: those that Polars reads as sorted where its key
/// is claimed to be, which the grid crosses, and each other, which it names as left out.
fn by_methods(name: &'static str) -> Choices<&'static Entry> {
    let mut axis = Choices::new(name);
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.id().as_str().ends_with("_by"))
    {
        axis = axis.with(entry.id().as_str(), entry);
    }
    axis.keep_unless(|id, _| (!reads_a_key_as_sorted(id)).then(|| left_out_of_the_keys(id)))
}

/// The name of the column of the values a method of `_by` is called on, which no key is named.
const VALUES: &str = "values";

/// The key of a method of `_by` that a method of the batch is called on: the case of a select that
/// holds the method over values, by that key. A rolling method has a window of two rows or two
/// days, and a weighted one a half-life of a day, as the grids of each hold them;
/// `interpolate_by` takes its key alone.
fn key_case_of(spec: &KeySpec) -> Result<Case, String> {
    let mut arguments = Map::new();
    for parameter in spec
        .method
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
    {
        if matches!(parameter.name(), "by" | "window_size" | "half_life") {
            continue;
        }
        arguments.insert(
            parameter.name().to_owned(),
            axes::filler(spec.method, parameter, None).map_err(|error| error.to_string())?,
        );
    }
    let key = column_then(
        &spec.key.name,
        vec![call(
            spec.called.which.id(),
            Value::Object(spec.called.setting.arguments()),
        )],
    );
    arguments.insert("by".to_owned(), key);
    if spec.method.id().as_str().starts_with("Expr.ewm_") {
        arguments.insert("half_life".to_owned(), json!({ "duration": "1d" }));
    } else if spec.method.id().as_str().starts_with("Expr.rolling_") {
        let window = if COUNTED_KEYS.contains(&spec.key.label.as_str()) {
            "2i"
        } else {
            "2d"
        };
        arguments.insert("window_size".to_owned(), json!({ "duration": window }));
    }
    let held = column_then(
        VALUES,
        vec![call(spec.method.id().as_str(), Value::Object(arguments))],
    );
    let mut working = World::get().of(&[spec.key.label.as_str()]);
    let values = match spec.values {
        Values::WithANull => World::get()
            .frame()
            .column(World::get().column("Int64").name.as_str())
            .map_err(|error| error.to_string())?
            .as_materialized_series()
            .clone()
            .with_name(VALUES.into()),
        Values::WithoutANull => Series::new(VALUES.into(), [1_i64, 2, 3]),
    };
    working
        .with_column(values.into_series().into())
        .map_err(|error| format!("the values cannot be set: {error}"))?;
    if let Some(series) = rows_of(&spec.key, spec.data, spec.called.setting)? {
        working
            .with_column(series.into_series().into())
            .map_err(|error| format!("the rows cannot be set: {error}"))?;
    }
    contexts::at(Context::step(Outer::Select), held, working)
}

/// One cell of the grid of the keys.
#[derive(Default)]
struct KeyPoint {
    method: Option<&'static Entry>,
    called: Option<Called>,
    key: Option<(Column, Data)>,
    values: Option<Values>,
    engine: Option<Engine>,
}

fn judged_key(point: &KeyPoint, question: &Question) -> Judged<Outcome> {
    let question = point.engine.map_or(*question, |engine| question.on(engine));
    let case = (|| {
        let (key, data) = point.key.clone().ok_or("no key")?;
        key_case_of(&KeySpec {
            method: point.method.ok_or("no method")?,
            called: point.called.ok_or("no call")?,
            key,
            data,
            values: point.values.ok_or("no values")?,
        })
    })();
    question.judge(case)
}

/// Every group of key a rolling method reads, on each rows it can be given: the world's rows, rows
/// in the order the claim says, the two orders of three values that no claim is true of, and rows
/// of nulls alone. A pair exists where the rows can be made of the dtype of the key, and is left
/// out where Polars cannot sort it or an integer does not cast to it.
fn keys_and_rows() -> Choices<(Column, Data)> {
    let mut axis = Choices::new("key");
    for (label, key) in keys().iter() {
        for (rows_label, data) in [
            ("the world's rows", Data::Rows),
            ("in order", Data::InOrder),
            ("not in order, 3 1 2", Data::HighFirst),
            ("not in order, 2 1 3", Data::HighLast),
            ("not in order, 1 null 0", Data::HighNullLow),
            ("not in order, 0 null 1", Data::LowNullHigh),
            ("all null", Data::AllNull),
        ] {
            let name = format!("{label}, {rows_label}");
            axis = match rows_of(key, data, Setting::default()) {
                Ok(_) => axis.with(name, (key.clone(), data)),
                Err(reason) => axis.leave_out(name, reason),
            };
        }
    }
    for left in keys().left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// The grid of the key of each method of `_by` that Polars reads as sorted where it is claimed to
/// be, the rolling methods, the weighted ones and `interpolate_by`, called on by each method of the
/// batch, over each group of key, on the rows `keys_and_rows` names, in each engine. Each other
/// method of `_by` is named as left out on the axis of the methods.
fn keys_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<KeyPoint>::new("sorted-and-shuffled-rolling-keys")
        .axis(by_methods("method"), |point, method| {
            point.method = Some(method);
        })
        .axis(own_calls("call"), |point, called| {
            point.called = Some(*called)
        })
        .axis(keys_and_rows(), |point, key| point.key = Some(key.clone()))
        .axis(
            Choices::of(
                "values",
                [
                    ("with a null", Values::WithANull),
                    ("without a null", Values::WithoutANull),
                ],
            ),
            |point, values| point.values = Some(*values),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_key(point, &question))
}

/// The rows that hold a null between two values, which no claim of an order is true of: the world's
/// own and the two orders of two values and a null that an integer casts to.
const ROWS_WITH_A_NULL_BETWEEN: [&str; 3] = [
    "the world's rows",
    "not in order, 1 null 0",
    "not in order, 0 null 1",
];

/// What the walk says of a count it does not know, in the words of its rules and of the tables of
/// counts, where Polars accepts the values.
const COUNT_WORDS: [&str; 3] = [
    "rule values-meet-in-count",
    "rule window-input-is-not-counted",
    "neither 1 nor the height of the table, cannot end in",
];

/// What the walk says where it refuses a call that is no elementwise call in a key, by what the
/// tables record of it.
const ELEMENTWISE_WORDS: [&str; 2] = [
    "all join key expressions must be elementwise",
    "window expression with non-elementwise",
];

/// The contexts of the key of the `sort` step, and of the order of a window inside it, which Polars
/// does not evaluate where the key is wholly a scalar.
const SORT_KEYS: [&str; 2] = ["sort", "sort > over.order_by"];

/// The contexts of a key that Polars does evaluate where it is wholly a scalar, and accepts where
/// the walk refuses a call that is not elementwise: a join's left key, and the key that orders a
/// window in an aggregation of a group.
const EVALUATED_KEYS: [&str; 2] = ["join_left", "aggregate > over.order_by"];

/// The calls after a method that take some of the values they follow, and so give the count the
/// arguments and the data decide: the catalogue's own, and the slices the grid names given
/// arguments.
fn counting_calls() -> Vec<String> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry.applies() == dageist_catalog::Applies::Expression
                && dageist_catalog::Counting::of(entry, &[]).is_some()
        })
        .map(|entry| entry.id().as_str().to_owned())
        .chain(
            [
                "Expr.head(2)",
                "Expr.tail(2)",
                "Expr.slice(1, 1)",
                "Expr.top_k(2)",
                "Expr.bottom_k(2)",
            ]
            .map(str::to_owned),
        )
        .collect()
}

/// The calls after a method that give a scalar: the framework's aggregates and the calls the grid
/// names that reduce the values to a scalar.
fn aggregation_calls() -> Vec<String> {
    let mut labels: Vec<String> = axes::aggregates("call after")
        .labels()
        .map(str::to_owned)
        .collect();
    labels.extend(
        [
            "Expr.is_sorted",
            "Expr.n_unique",
            "Expr.arg_max",
            "Expr.arg_min",
            "Expr.len",
            "Expr.null_count",
            "Expr.implode",
            "Expr.index_of(1)",
            "Expr.median",
            "Expr.quantile(0.5)",
        ]
        .map(str::to_owned),
    );
    labels.sort();
    labels.dedup();
    labels
}

/// What the walk and Polars say apart of the calls after a method, which keep the values and the
/// count of what they follow.
fn known_of_the_calls_after() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("call after", counting_calls()),
            "`set_sorted` and `shuffle` give the values they follow, as many of them, and a call \
             after them that takes some of the values, as `head`, `unique` and the rest the \
             catalogue counts do, gives a count the arguments and the data decide, which the walk \
             refuses where the rows or a scalar are needed; on the sample's three rows the count \
             of the default of `head` or `top_k`, the different values of the column, or the slice \
             the grid names, is the rows, the rows of each group of a group by or a window, or \
             `1`, which Polars accepts (#232)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "sort")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .is("call after", "Expr.slice(1, 1)"),
            "a slice of one value is one value, which the streaming engine of Polars, and the one \
             it picks, broadcast as a key of the `sort` step, where the in-memory engine refuses \
             it as a column of one value beside more rows; the walk says a count the data decide \
             and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "sort")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .is("call after", "Expr.mode")
                .is("receiver", "Boolean"),
            "the sample's Boolean holds a true, a null and a true, so `mode` gives `1` value, \
             `true`, which the streaming engine of Polars, and the one it picks, broadcast as a \
             key of the `sort` step, where the in-memory engine refuses it as a column of that \
             length beside more rows; the walk says a count the data decide and refuses it (#430)",
        )
        .saying_one_of(&COUNT_WORDS),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("call after", "Expr.drop_nulls"),
            "`drop_nulls` takes out the nulls the sample's column holds, which the data decide, so \
             that what it keeps of the values of a column is fewer than the rows beside them, the \
             rows of a group or the rows of a window, where the walk, which reads it as keeping \
             what it follows, says as many as the rows (#129)",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("engine", "in memory")
                .one_of(
                    "call after",
                    [
                        "Expr.head(2)",
                        "Expr.tail(2)",
                        "Expr.top_k(2)",
                        "Expr.bottom_k(2)",
                        "Expr.drop_nulls",
                        "Expr.unique",
                        "Expr.unique_counts",
                        "Expr.value_counts",
                    ],
                )
                .one_of(
                    "context",
                    [
                        "group_key",
                        "group_key > over.partition_by",
                        "select > over.partition_by",
                        "filter > over.partition_by",
                        "sort > over.partition_by",
                    ],
                ),
            "the values a slice of two, the different values of a Boolean, or what `drop_nulls` \
             leaves of the nulls the sample's column holds, make are fewer than the rows of the \
             table, which the in-memory engine of Polars refuses as the key of a group of the \
             table's rows or the partition of a window at execution, where the streaming engine, \
             and the one Polars picks, accept them as keys of their own; the walk allows the count \
             the data decide there, as the table of counts says (#430)",
        )
        .saying("can't broadcast Series"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("call after", "Expr.search_sorted(1)")
                .one_of(
                    "context",
                    [
                        "sort > over.order_by",
                        "select > over.order_by",
                        "filter > over.order_by",
                        "group_key > over.order_by",
                        "sort",
                    ],
                ),
            "`search_sorted` of a literal gives that one index, a value fewer than the rows, which \
             the walk accepts as the key of a window's order or of the `sort` step, and which \
             Polars refuses there, in every engine as the order of a window and in the in-memory \
             engine as a key of `sort`, as it does `unique` of a scalar (#430)",
        )
        .saying_one_of(&[
            "order by expression evaluated to a length",
            "sort expressions must have same length as DataFrame",
        ]),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("call after", "Expr.search_sorted(1)")
                .one_of(
                    "context",
                    ["aggregate", "aggregate > condition.value", "having"],
                ),
            "at the `search_sorted` method, Polars gives a list of insertion positions for each \
             group even for the `element` `1`, where the walk gives a scalar index (#244)",
        )
        .saying("Polars gives List(UInt"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", SORT_KEYS)
                .one_of("call after", aggregation_calls()),
            "a key that is wholly a scalar, as an aggregation of the values is, is taken whole by \
             Polars as the key of the `sort` step and as the key that orders a window inside it, \
             whatever methods it holds, and is not evaluated; the walk refuses a call in such a \
             key that a dtype does not accept, as the sum of a date or of a string, by what the \
             tables record of it: stricter by design",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .starts("call", "Expr.shuffle")
                .one_of("context", EVALUATED_KEYS)
                .one_of("call after", aggregation_calls()),
            "Polars evaluates a key that is wholly a scalar, a `shuffle` followed by a call that \
             gives a scalar, as `shuffle(1).max()` is, as a join's left key and as the key that \
             orders a window in an aggregation of a group, and accepts it, where the walk refuses \
             the `shuffle` with the tables' words for a call that is not elementwise (#426)",
        )
        .saying_one_of(&ELEMENTWISE_WORDS),
    ]
    .map(Known::shared)
    .into()
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_of_the_calls_after());
    known.push(super::samples::known_a_sample_the_rows_decide(
        Pattern::new().is("call after", "Expr.sample"),
    ));
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("call after", "Expr.item"),
            "the rows decide how many values `item` follows, which the walk leaves to Polars: \
             Polars refuses another number of values than one at execution",
        )
        .saying("aggregation 'item' expected a single value, got")
        .shared(),
    );
    known.extend(
        [
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars lets an aggregation that gives one value per row of its group, as the \
                 values of a column in another order or marked as in order do, stand in a pivot \
                 where the walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .starts("call", "Expr.shuffle")
                    .one_of("context", EVALUATED_KEYS)
                    .is("form", "a scalar"),
                "Polars evaluates a key that is wholly a scalar, the first value of a column that \
                 `shuffle` follows, as a join's left key and as the key that orders a window in an \
                 aggregation of a group, and accepts it, where the walk refuses the `shuffle` with \
                 the tables' words for a call that is not elementwise (#426)",
            )
            .saying_one_of(&ELEMENTWISE_WORDS),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .starts("method", "Expr.rolling_")
                    .contains_one_of("key", ["Time, all null", "Duration(us), all null"]),
                "Polars reads the dtype of the key of a rolling method of `_by` only where it \
                 reads a value of it, so that a key of Time or of Duration that holds only nulls \
                 is accepted, where the tables record the refusal of such a key on rows that hold \
                 values and the walk refuses it: stricter by design, where Polars skips a part",
            )
            .saying("is not supported"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "filter > condition.value"),
                "the walk refuses a condition that gives the predicate of a filter and a null for \
                 the other rows by the rule filter-predicate-is-boolean, whatever the call is: \
                 Polars accepts the condition as a Boolean, and the call is not why it is refused",
            )
            .saying("rule filter-predicate-is-boolean"),
        ]
        .map(Known::shared),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.interpolate_by"),
            "the values hold a null and `by` holds one, which Polars refuses at execution; the rows \
             decide it, which the walk leaves to Polars",
        )
        .saying("null values in `by` column are not yet supported")
        .shared(),
    );
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("method", "Expr.interpolate_by")
                    .starts("key", "UInt"),
                "`by` is claimed to be sorted and is not, and Polars subtracts its unsigned \
                 values in the order of the claim, which a debug build panics on, such as in the \
                 in-memory engine; whether Polars reads the claim depends on the engine and the \
                 count of threads; a release build wraps them and gives other values (#292)",
            )
            .saying("attempt to subtract with overflow")
            .shared(),
        );
    }
    known.extend(known_of_a_false_claim());
    known
}

/// The four methods of `_by` that slice the window of a row out of their key.
const SLICING_METHODS: [&str; 4] = [
    "Expr.rolling_sum_by",
    "Expr.rolling_mean_by",
    "Expr.rolling_std_by",
    "Expr.rolling_var_by",
];

/// What a claim of an order that is false of the rows makes Polars do, which the rows decide and
/// Polars checks in no build but a debug one, where a claim is the data's.
fn known_of_a_false_claim() -> Vec<Known<Kind>> {
    let mut known = Vec::new();
    // The window a row of `rolling_sum_by` and the three beside it slices out of the key.
    for (call, rows, streaming) in [
        (
            "Expr.set_sorted descending not set,",
            "not in order, 3 1 2",
            SLICING_ASCENDING_STREAMING,
        ),
        (
            "Expr.set_sorted descending true,",
            "not in order, 2 1 3",
            SLICING_DESCENDING_STREAMING,
        ),
    ] {
        known.extend(by_in_memory_engine(
            || {
                Pattern::new()
                    .one_of("method", SLICING_METHODS)
                    .starts("call", call)
                    .contains_one_of("key", [rows])
                    .is("values", "without a null")
            },
            "slice index starts at",
            SLICING_IN_MEMORY,
            streaming,
        ));
    }
    known.extend([UNIQUE_COUNTS_ASCENDING, UNIQUE_COUNTS_DESCENDING].map(
        |(call, rows, reason)| {
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .starts("call", call)
                    .is("call after", "Expr.unique_counts")
                    .is("data", rows)
                    .is("engine", "in memory")
                    .is("receiver", "Boolean"),
                reason,
            )
            .saying("called `Option::unwrap()` on a `None` value")
            .shared()
        },
    ));
    // What a debug build of Polars asserts, which a release build does not check.
    if cfg!(debug_assertions) {
        known.extend(known_of_the_assertions());
    }
    known
}

/// Why `rolling_sum_by` and the three beside it panic on a key claimed in order that is not, in the
/// in-memory engine.
const SLICING_IN_MEMORY: &str = "`rolling_sum_by`, `rolling_mean_by`, `rolling_std_by` and \
     `rolling_var_by` slice the window of a row out of the key, and a key that is claimed to be in \
     order and is not makes the window of a row start after its end, as `3 1 2` does under an \
     ascending claim and `2 1 3` under a descending one, whatever the claim says of the nulls, \
     where the values beside the key hold no null, for beside values that hold a null the same key \
     runs; Polars checks no claim, so the rows decide it, in the in-memory engine at every \
     number of threads from one to four, and a claim that is false of the rows is the data's";

/// The same, in the streaming engine, under an ascending claim of `3 1 2`.
const SLICING_ASCENDING_STREAMING: &str = "`rolling_sum_by`, `rolling_mean_by`, `rolling_std_by` \
     and `rolling_var_by` slice the window of a row out of the key, and a key `3 1 2` that is \
     claimed to be in ascending order makes the window of a row start after its end, where the \
     values beside the key hold no null, in the streaming engine, which the one Polars picks may \
     be, where Polars has one thread or two and not where it has three or four, so that a run \
     names these cells or none by the threads Polars has; the rows decide it, and a claim that is \
     false of the rows is the data's";

/// The same, in the streaming engine, under a descending claim of `2 1 3`.
const SLICING_DESCENDING_STREAMING: &str = "`rolling_sum_by`, `rolling_mean_by`, `rolling_std_by` \
     and `rolling_var_by` slice the window of a row out of the key, and a key `2 1 3` that is \
     claimed to be in descending order makes the window of a row start after its end, where the \
     values beside the key hold no null, in the streaming engine, which the one Polars picks may \
     be, where Polars has one thread and not where it has two, three or four, so that a run names \
     these cells or none by the threads Polars has; the rows decide it, and a claim that is false of \
     the rows is the data's";

/// `unique_counts` of a Boolean that holds a null, under an ascending claim of a true, a null and
/// a false: the call, the rows and the reason.
const UNIQUE_COUNTS_ASCENDING: (&str, &str, &str) = (
    "Expr.set_sorted descending not set,",
    "not in order, 1 null 0",
    "`unique_counts` of a Boolean column that holds a true, a false and a null, and whose first \
     row is no null, reads the flag of its order for the position of its first false, or of its \
     first true, which `first_false_idx` and `first_true_idx` give no position of where the first \
     value that is no null contradicts the claim, and unwraps it: rows of a true, a null and a \
     false under an ascending claim, which a false would lead, give none, in the in-memory engine; \
     the rows decide it, and a claim that is false of the rows is the data's",
);

/// The same under a descending claim of a false, a null and a true.
const UNIQUE_COUNTS_DESCENDING: (&str, &str, &str) = (
    "Expr.set_sorted descending true,",
    "not in order, 0 null 1",
    "`unique_counts` of a Boolean column that holds a true, a false and a null, and whose first \
     row is no null, reads the flag of its order for the position of its first false, or of its \
     first true, which `first_false_idx` and `first_true_idx` give no position of where the first \
     value that is no null contradicts the claim, and unwraps it: rows of a false, a null and a \
     true under a descending claim, which a true would lead, give none, in the in-memory engine; \
     the rows decide it, and a claim that is false of the rows is the data's",
);

/// The contexts where the expression a call after follows is the key that orders a window, which
/// the streaming engine executes in memory.
const WINDOW_ORDER_KEYS: [&str; 4] = [
    "select > over.order_by",
    "filter > over.order_by",
    "group_key > over.order_by",
    "sort > over.order_by",
];

/// The contexts other than the keys that order a window where a run of one thread makes the
/// streaming engine panic on `backward_fill` after a false claim: a select, a key of `sort` or of a
/// group, the value of a condition and the key that partitions a window.
const BACKWARD_FILL_ONE_THREAD: [&str; 10] = [
    "select",
    "sort",
    "group_key",
    "select > condition.value",
    "sort > condition.value",
    "group_key > condition.value",
    "select > over.partition_by",
    "filter > over.partition_by",
    "group_key > over.partition_by",
    "sort > over.partition_by",
];

/// What a debug build of Polars asserts of a rank of the values of a key, in the in-memory engine.
const RANK_IN_MEMORY: &str = "a debug build of Polars asserts that the window of a rank of the \
     values of a key moves forward along it, which a key that is claimed to be in order and is not \
     breaks, in the in-memory engine, at every number of threads from one to four; a release build \
     does not check it and ranks the window it works out, so that the rows decide it, and a claim \
     that is false of the rows is the data's";

/// The same, in the streaming engine, under an ascending claim of `3 1 2`.
const RANK_ASCENDING_STREAMING: &str = "a debug build of Polars asserts that the window of a rank \
     of the values of a key moves forward along it, which a key `3 1 2` that is claimed to be in \
     ascending order breaks, in the streaming engine, which the one Polars picks may be, where \
     Polars has one thread or two and not where it has three or four, so that a run names these \
     cells or none by the threads Polars has; a release build does not check it, so that the rows \
     decide it, and a claim that is false of the rows is the data's";

/// The same, in the streaming engine, under a descending claim of `2 1 3`.
const RANK_DESCENDING_STREAMING: &str = "a debug build of Polars asserts that the window of a rank \
     of the values of a key moves forward along it, which a key `2 1 3` that is claimed to be in \
     descending order breaks, in the streaming engine, which the one Polars picks may be, where \
     Polars has one thread and not where it has two, three or four, so that a run names these \
     cells or none by the threads Polars has; a release build does not check it, so that the rows \
     decide it, and a claim that is false of the rows is the data's";

/// The assertions of a debug build of Polars that a claim false of the rows breaks.
fn known_of_the_assertions() -> Vec<Known<Kind>> {
    let not_boolean: Vec<String> = receivers_after()
        .labels()
        .filter(|label| *label != "Boolean")
        .map(str::to_owned)
        .collect();
    let mut known = Vec::new();
    known.push(in_memory_line(
        Pattern::new()
            .is("method", "Expr.rolling_rank_by")
            .contains_one_of("key", ["not in order"]),
        "self.end <= new_end",
        RANK_IN_MEMORY,
    ));
    for (call, rows, reason) in [
        (
            "Expr.set_sorted descending not set,",
            "not in order, 3 1 2",
            RANK_ASCENDING_STREAMING,
        ),
        (
            "Expr.set_sorted descending true,",
            "not in order, 2 1 3",
            RANK_DESCENDING_STREAMING,
        ),
    ] {
        known.push(streaming_line(
            Pattern::new()
                .is("method", "Expr.rolling_rank_by")
                .starts("call", call)
                .contains_one_of("key", [rows]),
            "self.end <= new_end",
            reason,
        ));
    }
    known.extend(by_in_memory_engine(
        {
            let not_boolean = not_boolean.clone();
            move || {
                Pattern::new()
                    .starts("call", "Expr.set_sorted")
                    .one_of(
                        "call after",
                        [
                            "Expr.max",
                            "Expr.arg_max",
                            "Expr.nan_max",
                            "Expr.min",
                            "Expr.arg_min",
                            "Expr.nan_min",
                        ],
                    )
                    .one_of("data", ROWS_WITH_A_NULL_BETWEEN)
                    .one_of("receiver", not_boolean.clone())
            }
        },
        "incorrect sorted flag",
        "a debug build of Polars asserts, where it reads the greatest or the least value of a column \
         marked as in order, or its position, from the first or the last row that is no null, that \
         the row it takes there is no null; it takes the nulls to stand together at one end of the \
         rows, as a marking of an order says, so that rows that hold a null between two values, as \
         the world's do and the rows `1 null 0` and `0 null 1` do, break it; a release build does not \
         check it, so that a claim that is false of the rows is the data's, in the in-memory engine",
        "a debug build of Polars asserts, where it reads the greatest or the least value of a column \
         marked as in order, or its position, from the first or the last row that is no null, that \
         the row it takes there is no null; it takes the nulls to stand together at one end of the \
         rows, as a marking of an order says, so that rows that hold a null between two values, as \
         the world's do and the rows `1 null 0` and `0 null 1` do, break it, in the streaming \
         engine, which the one Polars picks may be, where Polars has one thread and not where it \
         has two, three or four, so that a run names these cells or none by the threads Polars \
         has; a release build does not check it, so that a claim that is false of the rows is the \
         data's",
    ));
    let backward_fill = |contexts: &[&str]| {
        Pattern::new()
            .starts("call", "Expr.set_sorted")
            .is("call after", "Expr.backward_fill")
            .one_of("context", contexts.iter().copied())
            .one_of("data", ROWS_WITH_A_NULL_BETWEEN)
            .one_of("receiver", not_boolean.clone())
    };
    known.push(in_memory_line(
        Pattern::new()
            .starts("call", "Expr.set_sorted")
            .is("call after", "Expr.backward_fill")
            .one_of("data", ROWS_WITH_A_NULL_BETWEEN)
            .one_of("receiver", not_boolean.clone()),
        "incorrect sorted flag",
        "a debug build of Polars asserts, where it reads the last row that is no null of a column \
         marked as in order to fill from it, that the row it takes there is no null; it takes the \
         nulls to stand together at one end of the rows, as a marking of an order says, so that rows \
         that hold a null between two values, as the world's do and the rows `1 null 0` and \
         `0 null 1` do, break it, in the in-memory engine, at a select, as a key of `sort` or of a \
         group, as the value of a condition and as the key that partitions or orders a window; a \
         release build does not check it, so that a claim that is false of the rows is the data's",
    ));
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .starts("call", "Expr.set_sorted")
                .is("call after", "Expr.bin_intervals(2)")
                .one_of("data", ROWS_WITH_A_NULL_BETWEEN)
                .one_of("receiver", not_boolean.clone()),
            "a debug build of Polars asserts, where `bin_intervals` reads the first or the last \
             row that is no null of a column marked as in order, that the row it takes there is \
             no null; it takes the nulls to stand together at one end of the rows, as a marking \
             of an order says, so that rows that hold a null between two values break it; a \
             release build does not check it, so that a claim that is false of the rows is the \
             data's (#292)",
        )
        .saying("incorrect sorted flag")
        .shared(),
    );
    known.push(streaming_line(
        backward_fill(&WINDOW_ORDER_KEYS),
        "incorrect sorted flag",
        "a debug build of Polars asserts, where it reads the last row that is no null of a column \
         marked as in order to fill from it, that the row it takes there is no null; it takes the \
         nulls to stand together at one end of the rows, as a marking of an order says, so that rows \
         that hold a null between two values, as the world's do and the rows `1 null 0` and \
         `0 null 1` do, break it; as the key that orders a window the streaming engine, which the \
         one Polars picks may be, runs the window in memory, so that it panics there as the \
         in-memory engine does, at every number of threads from one to four; a release build does \
         not check it, so that a claim that is false of the rows is the data's",
    ));
    known.push(streaming_line(
        backward_fill(&BACKWARD_FILL_ONE_THREAD),
        "incorrect sorted flag",
        "a debug build of Polars asserts, where it reads the last row that is no null of a column \
         marked as in order to fill from it, that the row it takes there is no null; it takes the \
         nulls to stand together at one end of the rows, as a marking of an order says, so that rows \
         that hold a null between two values, as the world's do and the rows `1 null 0` and \
         `0 null 1` do, break it; at a select, as a key of `sort` or of a group, as the value of a \
         condition and as the key that partitions a window, the streaming engine, which the one \
         Polars picks may be, panics where Polars has one thread and not where it has two, three or \
         four, so that a run names these cells or none by the threads Polars has; a release build \
         does not check it, so that a claim that is false of the rows is the data's",
    ));
    // `unique_counts` of a Boolean reads where the nulls begin, and `first_null` asserts that the
    // row there is a null.
    known.extend(
        [
            ("Expr.set_sorted descending not set,", "not in order, 0 null 1"),
            ("Expr.set_sorted descending true,", "not in order, 1 null 0"),
        ]
        .map(|(call, rows)| {
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .starts("call", call)
                    .is("call after", "Expr.unique_counts")
                    .is("data", rows)
                    .is("engine", "in memory")
                    .is("receiver", "Boolean"),
                "a debug build of Polars asserts, where it counts the values of a Boolean column \
                 marked as in order that holds a null, and finds where its nulls begin in \
                 `first_null`, that the row after the values that are no null is a null, which it \
                 takes from the flag to be the first of the nulls standing together at the end; \
                 rows of a false, a null and a true under an ascending claim, and of a true, a null \
                 and a false under a descending one, are in the order the claim says but for a null \
                 between values, and hold a value there; a release build does not check it, so that \
                 a claim that is false of the rows is the data's, in the in-memory engine",
            )
            .saying("incorrect sorted flag")
            .shared()
        }),
    );
    known
}

#[test]
fn every_receiver_of_set_sorted_and_shuffle_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 10_296);
}

#[test]
fn set_sorted_and_shuffle_are_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 8_208);
}

#[test]
fn a_call_after_set_sorted_and_shuffle_is_what_polars_says_in_every_context() {
    after_grid().assert_agree(&known(), 254_448);
}

#[test]
fn a_call_after_set_sorted_and_shuffle_is_what_polars_says_of_each_form_of_rows() {
    after_data_grid().assert_agree(&known(), 93_744);
}

#[test]
fn the_key_of_a_rolling_method_called_on_by_set_sorted_and_shuffle_is_what_polars_says() {
    keys_grid().assert_agree(&known(), 79_200);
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
