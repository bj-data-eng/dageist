//! The grids of this file hold to Polars `Expr.rolling`, which aggregates an expression over one
//! window for each row of an index column. They check that the walk and Polars both allow or both
//! refuse the step of each cell, in each of Polars' engines, and that where the walk says a dtype,
//! Polars plans it.
//!
//! Every cell is run on its rows:
//!
//! - an index of every column of the world, and a pattern and a name that the table lacks as the
//!   index, in a `select`, in an `agg` and in an `over`, on rows and on none;
//! - every duration string of the `period` and the `offset`, at and below one time unit of the
//!   index, of each sign, of each unit and mix of units, too large and malformed, beside every
//!   dtype and time unit of an index, in a `select`, an `agg` and an `over`, on rows and on none;
//! - every setting of `closed` and `offset`, beside a column and a sum, on rows and on none;
//! - an index that is sorted, unsorted, descending, with nulls, repeated and with gaps, in a
//!   `select`, an `agg` and an `over`;
//! - every call of an expression before `rolling`, on a column of the dtype it is first said to
//!   accept, on the first value of it and on a literal of that dtype, in windows that hold rows and
//!   in windows that hold none, and every function of the catalogue;
//! - finished conditions of one `when` and of two before `rolling`, in a `select` and an `agg`,
//!   each of whose predicates is a column, its first value, a count of it, a constraint or a
//!   literal, and whose values are a literal, a column, its first value or a count, alone or with a
//!   column or a count of it added, as they are or summed;
//! - the column of every dtype of the world and each aggregation of it, and every literal, whose
//!   dtypes the walk claims;
//! - every context of the axis of contexts, a pivot's aggregate, and the keys and the aggregates of
//!   the steps that group by windows, with a column, a scalar and what follows the call;
//! - a literal before `rolling` that is given the values of a column, for each parameter beside
//!   whose values the walk refuses a literal in an `agg`.
//!
//! The grids of `expression_rolling_schema.rs` hold what else decides that dtype at schema
//! resolution: the arguments of each call, the connected inputs and the options that change it.

use dageist_catalog::allowed::{Context, Representative};
use dageist_catalog::{Applies, Entry};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{self, Effect, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, column_then, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, DataType, Engine};
use serde_json::{Value, json};

use super::expression_rolling_schema::literal_of;
use super::windows::{
    Index, Order, Rows, TEMPORAL_INDEXES, agg, both_engines, close_index, duration, durations_axis,
    index_dtypes, index_of, of_dtype, option_indexes, optional_words, orders, question, rows_axis,
    rows_of, table, units,
};

/// The entry the grids hold.
const ROLLING: &str = "Expr.rolling";

/// Where the call stands: in a `select`, in the `agg` of a group by of `g`, or in a window over
/// `g`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Stands {
    #[default]
    Select,
    Agg,
    Over,
}

fn contexts() -> Choices<Stands> {
    Choices::of(
        "context",
        [
            ("select", Stands::Select),
            ("agg", Stands::Agg),
            ("over", Stands::Over),
        ],
    )
}

/// The call `rolling` over the index `i` of windows of `period`, with `given` besides.
fn rolling(period: &str, mut given: Value) -> Value {
    given["index_column"] = json!({ "columns": ["i"] });
    given["period"] = duration(period);
    call(ROLLING, given)
}

/// The case of `expression` standing where `stands` says, on `table`.
fn standing(stands: Stands, expression: Value, table: DataFrame) -> Result<Case, String> {
    match stands {
        Stands::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
            table,
            Connections::new(),
        ),
        Stands::Agg => Case::of_grouping(
            json!({ "by": many(vec![column("g")]) }),
            vec![agg(vec![expression])],
            table,
            Connections::new(),
        ),
        Stands::Over => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![then(
                expression,
                [call("Expr.over", json!({ "partition_by": many(vec![column("g")]) }))],
            )]) }),
            table,
            Connections::new(),
        ),
    }
}

/// The sum of `v` over the windows of `rolling`.
fn summed(rolling: Value) -> Value {
    column_then("v", vec![call("Expr.sum", json!({})), rolling])
}

// ---------------------------------------------------------------------------
// The dtype of the index

/// What `index_column` names: a column of the world's dtypes, which the table holds as `i`, or
/// a pattern or a name that is not of one column of the table.
#[derive(Clone)]
enum Indexing {
    Column(Box<Column>),
    Name(&'static str),
}

/// Every column of the world, and patterns that match one column of the table of integers, none,
/// two and all of them, and a name that the table lacks.
fn indexings() -> Choices<Indexing> {
    World::get()
        .columns("index")
        .map(|column| Indexing::Column(Box::new(column)))
        .and(Choices::of(
            "index",
            [
                ("the pattern `^i$`", Indexing::Name("^i$")),
                ("the pattern `^z$`", Indexing::Name("^z$")),
                ("the pattern `^[iv]$`", Indexing::Name("^[iv]$")),
                ("`*`", Indexing::Name("*")),
                ("a name that the table lacks", Indexing::Name("z")),
            ],
        ))
}

#[derive(Default)]
struct Indexed {
    column: Option<Indexing>,
    stands: Stands,
    rows: Rows,
    engine: Option<Engine>,
}

fn index_case(point: &Indexed) -> Result<Case, String> {
    let (index, call) = match point.column.as_ref().ok_or("no column")? {
        Indexing::Column(held) => (
            index_of(held)?,
            rolling(&units(&held.dtype, "2"), json!({})),
        ),
        Indexing::Name(name) => {
            let mut call = rolling("2i", json!({}));
            call["arguments"]["index_column"] = json!({ "columns": [name] });
            (
                of_dtype(&[Some(0), Some(1), Some(3)], &DataType::Int64)?,
                call,
            )
        }
    };
    standing(
        point.stands,
        summed(call),
        rows_of(table(index)?, point.rows),
    )
}

fn index_verdicts() -> Verdicts<Outcome> {
    Grid::<Indexed>::new("expression-rolling-index")
        .axis(indexings(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(contexts(), |point, stands| point.stands = *stands)
        .axis(rows_axis(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(index_case(point))
        })
}

#[test]
fn an_index_of_every_dtype_of_a_rolling_expression_is_what_polars_says() {
    index_verdicts().assert_agree(
        &[
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "over").is("rows", "none"),
                "Polars takes an index of any dtype in `over` on a table of no rows, which it \
                 refuses in a `select` and, with rows, in `over`; the walk refuses it whatever \
                 the rows (a Polars bug candidate, #292)",
            )
            .saying("rule window-index-is-a-date-or-integer"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("index", ["the pattern `^i$`", "the pattern `^z$`"]),
                "Polars expands a pattern into the columns it matches, so that one that matches \
                 one column makes the windows of that column and one that matches none gives no \
                 column; the walk refuses a pattern, as `index_column` is the name of one column",
            )
            .saying("rule window-index-is-a-column"),
            Known::new(
                Kind::Unbuildable,
                Pattern::new()
                    .one_of(
                        "index",
                        [
                            "the pattern `^i$`",
                            "the pattern `^z$`",
                            "the pattern `^[iv]$`",
                            "`*`",
                        ],
                    )
                    .one_of("rows", ["three", "one"]),
                "the harness holds the cell back: its guard counts no window of an index that \
                 names no one column, so Polars is asked of a pattern on a table of no rows alone",
            )
            .saying("Polars makes the windows"),
        ],
        100,
    );
}

// ---------------------------------------------------------------------------
// The durations

#[derive(Default)]
struct Timed {
    parameter: &'static str,
    text: &'static str,
    index: Option<Index>,
    stands: Stands,
    rows: Rows,
    engine: Option<Engine>,
}

fn timed_case(point: &Timed) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let call = if point.parameter == "offset" {
        rolling(
            &units(&index.dtype, "2"),
            json!({ "offset": duration(point.text) }),
        )
    } else {
        rolling(point.text, json!({}))
    };
    standing(
        point.stands,
        summed(call),
        rows_of(close_index(&index.dtype)?, point.rows),
    )
}

fn timed_verdicts() -> Verdicts<Outcome> {
    Grid::<Timed>::new("expression-rolling-durations")
        .axis(
            Choices::of("parameter", [("period", "period"), ("offset", "offset")]),
            |point, parameter| point.parameter = *parameter,
        )
        .axis(durations_axis(), |point, text| point.text = *text)
        .axis(index_dtypes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(contexts(), |point, stands| point.stands = *stands)
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question(point.engine.unwrap_or(Engine::Auto)).judge(timed_case(point)))
}

#[test]
fn every_duration_of_a_rolling_expression_is_what_polars_says() {
    timed_verdicts().assert_agree(&known_of_durations(), 1_000);
}

/// The durations of a `period` that the harness holds back on groups: zero, negative or below one
/// time unit of an index, or `i` beside a temporal index, which is below one unit there.
const NO_TIME_ON_GROUPS: [&str; 18] = [
    "\"\"",
    "\"0i\"",
    "\"0ns\"",
    "\"0d\"",
    "\"1i\"",
    "\"2i\"",
    "\"+1i\"",
    "\"-1i\"",
    "\"-2i\"",
    "\"1ns\"",
    "\"-1ns\"",
    "\"1us\"",
    "\"999us\"",
    "\"-1d\"",
    "\"-1w\"",
    "\"-1mo\"",
    "\"1i1ns\"",
    "\"1i1i\"",
];

/// The durations of a `period` that are of no time or negative.
const NO_LENGTH_OR_A_NEGATIVE_ONE: [&str; 10] = [
    "\"\"", "\"0i\"", "\"0ns\"", "\"0d\"", "\"-1i\"", "\"-2i\"", "\"-1ns\"", "\"-1d\"", "\"-1w\"",
    "\"-1mo\"",
];

/// Durations whose amounts an `i64` does not hold, or with which a window reaches the end of
/// `Int64`.
const NEAR_THE_END_OF_INT64: [&str; 5] = [
    "\"106751d\"",
    "\"9223372036854775807ns\"",
    "\"9223372036854775806i\"",
    "\"9223372036854775807i\"",
    "\"99999999999999999999d\"",
];

fn known_of_durations() -> Vec<Known<Kind>> {
    let groups = || Pattern::new().one_of("context", ["agg", "over"]);
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "duration",
                    [
                        "\"1ns\"",
                        "\"-1ns\"",
                        "\"1us\"",
                        "\"999us\"",
                        "\"1500us\"",
                        "\"9223372036854775807ns\"",
                    ],
                )
                .one_of("index", TEMPORAL_INDEXES),
            "Polars drops what is less than one time unit of the index, so that a window can hold \
             other rows than the duration says, with no error; the walk refuses it (a Polars bug \
             candidate, #292)",
        )
        .saying("is not an integer count of the time unit"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("duration", ["\"1i1d\"", "\"1i1ns\""]),
            "Polars reads `i` beside another unit as that many nanoseconds beside an integer \
             index, and in a group or a window it does so beside a temporal index too, which it \
             refuses on a whole table: no count means it, so the walk refuses it (#292)",
        )
        .saying("`i` counts the integers of the index and stands alone"),
        Known::new(
            Kind::WalkRefusesOnly,
            groups(),
            "Polars checks the unit of a duration against the index on a whole table and not in a \
             group or a window, where it reads a calendar unit beside an integer index as \
             nanoseconds, and `i` beside a temporal index as nanoseconds too, with no error; the \
             walk refuses it in every context (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "duration must be a parsed integer",
            "duration may not be a parsed integer",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            groups()
                .is("rows", "none")
                .is("parameter", "period")
                .one_of("duration", NO_LENGTH_OR_A_NEGATIVE_ONE),
            "the walk refuses a `period` of no time or a negative one whatever the rows; a table \
             of no rows has no group, so Polars makes no window there and takes it",
        )
        .saying("period should be strictly positive"),
        Known::new(
            Kind::Unbuildable,
            groups()
                .is("parameter", "period")
                .one_of("duration", NO_TIME_ON_GROUPS),
            "the harness holds the cell back: in a group or a window Polars checks neither the \
             sign nor the unit of a `period`, and a window of no time or a negative one can end \
             before it begins, so that its length wraps; the walk refuses each, as the cells of \
             a `select` show",
        )
        .saying("Polars makes the windows"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("duration", NEAR_THE_END_OF_INT64),
            "the harness holds the cell back: the amounts are ones an `i64` does not hold, which \
             the walk refuses, or a window reaches the end of `Int64`, which the walk takes, as \
             the rows decide what comes of it: Polars gives empty windows, or panics on such an \
             `offset` in a group, a window and its streaming engine (a Polars bug candidate, \
             #292)",
        )
        .saying("Polars makes the windows"),
    ]
}

// ---------------------------------------------------------------------------
// The options

#[derive(Default)]
struct Optioned {
    closed: Option<&'static str>,
    offset: Option<&'static str>,
    summed: bool,
    index: Option<Index>,
    rows: Rows,
    stands: Stands,
    engine: Option<Engine>,
}

fn optioned_case(point: &Optioned) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let mut given = json!({});
    if let Some(word) = point.closed {
        given["closed"] = doc::choice(word);
    }
    if let Some(offset) = point.offset {
        given["offset"] = duration(&units(&index.dtype, offset));
    }
    let call = rolling(&units(&index.dtype, "2"), given);
    let expression = if point.summed {
        summed(call)
    } else {
        column_then("v", vec![call])
    };
    let values = of_dtype(&[Some(0), Some(1), Some(3)], &index.dtype)?;
    standing(
        point.stands,
        expression,
        rows_of(table(values)?, point.rows),
    )
}

#[test]
fn every_option_of_a_rolling_expression_is_what_polars_says() {
    Grid::<Optioned>::new("expression-rolling-options")
        .axis(
            optional_words("closed", dageist_catalog::choices::CLOSED),
            |point, word| point.closed = *word,
        )
        .axis(
            optional_words("offset", &["-2", "-1", "0", "1"]),
            |point, offset| point.offset = *offset,
        )
        .axis(
            Choices::of("receiver", [("the column", false), ("its sum", true)]),
            |point, summed| point.summed = *summed,
        )
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(rows_axis(), |point, rows| point.rows = *rows)
        .axis(contexts(), |point, stands| point.stands = *stands)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(optioned_case(point))
        })
        .assert_agree(&[], 100);
}

// ---------------------------------------------------------------------------
// The data of the index

#[derive(Default)]
struct Ordered {
    data: Option<Order>,
    index: Option<Index>,
    stands: Stands,
    engine: Option<Engine>,
}

fn ordered_case(point: &Ordered) -> Result<Case, String> {
    let index = point.index.as_ref().ok_or("no index")?;
    let data = point.data.ok_or("no data")?;
    let values = of_dtype(data.0, &index.dtype)?;
    standing(
        point.stands,
        summed(rolling(&units(&index.dtype, "2"), json!({}))),
        table(values)?,
    )
}

#[test]
fn an_index_of_a_rolling_expression_in_every_order_is_what_polars_says() {
    Grid::<Ordered>::new("expression-rolling-order")
        .axis(
            orders().leave_out(
                "no rows",
                "an index of no rows has no order of values, no null and no gap; the grid of \
                 the index crosses a table of no rows",
            ),
            |point, data| point.data = Some(*data),
        )
        .axis(option_indexes(), |point, index| {
            point.index = Some(index.clone());
        })
        .axis(contexts(), |point, stands| point.stands = *stands)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question(point.engine.unwrap_or(Engine::Auto)).judge(ordered_case(point)))
        .assert_agree(
            &[
                Known::new(
                    Kind::PolarsRefusesOnly,
                    Pattern::new().one_of(
                        "data",
                        ["a null first", "a null between", "a null last", "all null"],
                    ),
                    "Polars refuses an index that holds a null, which the data decide",
                )
                .saying_one_of(&["null values in `rolling`", "is not sorted"]),
                Known::new(
                    Kind::PolarsRefusesOnly,
                    Pattern::new().is("context", "select").one_of(
                        "data",
                        ["unsorted", "descending", "sorted in each group alone"],
                    ),
                    "Polars refuses an index that is not sorted in a `select`, which the data \
                     decide; in an `agg` and an `over` it gives wrong windows with no error (a \
                     Polars bug candidate, #292)",
                )
                .saying("is not sorted"),
            ],
            100,
        );
}

// ---------------------------------------------------------------------------
// The receivers

/// What a call of the catalogue follows before `rolling`.
#[derive(Clone, Copy, Default, PartialEq)]
enum After {
    #[default]
    TheColumn,
    ItsFirstValue,
    ALiteral,
}

/// `rolling` over windows of two integers of `m`, the sorted column of the world's helpers, whose
/// values are all different.
pub(super) fn over_m() -> Value {
    call(
        ROLLING,
        json!({ "index_column": { "columns": ["m"] }, "period": duration("2i") }),
    )
}

/// `rolling` over windows of one integer of `m` that hold neither of their bounds, so that each
/// window holds no row.
fn over_no_row() -> Value {
    call(
        ROLLING,
        json!({
            "index_column": { "columns": ["m"] },
            "period": duration("1i"),
            "closed": doc::choice("none"),
        }),
    )
}

/// The case of a `select` of `expression` on the column `label` and the helpers, with rows or
/// with none.
fn selected(expression: Value, label: Option<&str>, rows: Rows) -> Result<Case, String> {
    let working = World::get().of(label.as_slice());
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        rows_of(working, rows),
        Connections::new(),
    )
}

pub(super) fn received_rows() -> Choices<Rows> {
    Choices::of("rows", [("three", Rows::Three), ("none", Rows::None)])
}

#[derive(Default)]
struct Received {
    method: Option<&'static Entry>,
    after: After,
    empty_windows: bool,
    rows: Rows,
    engine: Option<Engine>,
}

/// The method on the column of the class that it is first said to accept, on its first value, or on
/// a literal of that class.
fn received_case(point: &Received) -> Result<Case, String> {
    let entry = point.method.ok_or("no method")?;
    let class = axes::accepted_class(entry);
    let column = World::get().column(class.name());
    let mut methods = match point.after {
        After::TheColumn | After::ALiteral => Vec::new(),
        After::ItsFirstValue => vec![call("Expr.first", json!({}))],
    };
    let mut held = axes::call_of(entry, Some(column))?;
    // Python refuses `over` given neither a key to partition by nor one to order by.
    if entry.id().as_str() == "Expr.over" {
        held["arguments"]["partition_by"] = many(vec![doc::column("k")]);
    }
    methods.push(held);
    methods.push(if point.empty_windows {
        over_no_row()
    } else {
        over_m()
    });
    let expression = if point.after == After::ALiteral {
        then(literal_of(class)?, methods)
    } else {
        column_then(&column.name, methods)
    };
    selected(expression, Some(&column.label), point.rows)
}

fn received_verdicts() -> Verdicts<Outcome> {
    Grid::<Received>::new("expression-rolling-receivers")
        .axis(
            axes::entries("method", Applies::Expression)
                .keep_unless(|_, entry| axes::call_of(entry, None).err()),
            |point, entry| point.method = Some(entry),
        )
        .axis(
            Choices::of(
                "after",
                [
                    ("the column", After::TheColumn),
                    ("its first value", After::ItsFirstValue),
                    ("a literal", After::ALiteral),
                ],
            ),
            |point, after| point.after = *after,
        )
        .axis(
            Choices::of(
                "windows",
                [("that hold rows", false), ("that hold none", true)],
            ),
            |point, empty| point.empty_windows = *empty,
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(received_case(point))
        })
}

#[test]
fn every_call_before_rolling_is_what_polars_says() {
    received_verdicts().assert_agree(&known_of_receivers(), 1_000);
}

/// The reason of a cell of which the walk cannot tell an argument's dtype, whatever follows the
/// call.
const NOT_TOLD_OF_AN_ARGUMENT: &str = "the walk does not know the dtype of an argument that the \
    grid gives the call, so it says nothing of what follows, as without `rolling`";

/// Polars' panic of `approx_quantile` in a window of a table of no rows.
const APPROX_QUANTILE_PANICS: &str = "`approx_quantile` under `rolling` panics in Polars' \
    in-memory engine on a table of no rows (a Polars bug candidate, #292)";

/// What the data of the window decide of `item`.
const ITEM_OF_A_WINDOW: &str = "a window of two rows holds two values of a column, so `item` has \
    not one value there: what the data decide";

fn known_of_receivers() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("method", "Expr.cumulative_eval")
                .one_of("after", ["a literal", "its first value"]),
            "the harness holds the cell back: `cumulative_eval` of a scalar is not asked of Polars \
             in a group, which the receiver of `rolling` is, where a call that reads it can read \
             past the end of a buffer (#612)",
        )
        .saying("once for each element"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "method",
                [
                    "Expr.bottom_k_by",
                    "Expr.dt.combine",
                    "Expr.dt.offset_by",
                    "Expr.dt.truncate",
                    "Expr.ewm_mean_by",
                    "Expr.ewm_sum_by",
                    "Expr.filter",
                    "Expr.gather",
                    "Expr.interpolate_by",
                    "Expr.list.concat",
                    "Expr.max_by",
                    "Expr.min_by",
                    "Expr.replace_strict",
                    "Expr.search_sorted",
                    "Expr.sort_by",
                    "Expr.top_k_by",
                ],
            ),
            NOT_TOLD_OF_AN_ARGUMENT,
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("method", "Expr.struct.unnest"),
            "the call gives a column for each field of the `Struct`, of which the walk tells no \
             dtype",
        )
        .saying("the dtype of the expression before `Expr.rolling` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("method", "Expr.exclude"),
            "`exclude` of the one column that it follows leaves no expression, of which the walk \
             tells nothing",
        )
        .saying("gives no expression"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "none")
                .is("engine", "streaming")
                .one_of(
                    "method",
                    [
                        "Expr.arr.join",
                        "Expr.cat.to",
                        "Expr.dt.base_utc_offset",
                        "Expr.dt.dst_offset",
                        "Expr.dt.round",
                        "Expr.is_in",
                        "Expr.str.json_path_match",
                    ],
                ),
            "the walk refuses the call before `rolling` whatever the rows, as in an `agg`, and \
             Polars' streaming engine takes it on a table of no rows",
        )
        .saying_one_of(&[
            "invalid series dtype",
            "rule cat-to-takes-categories",
            "operation not supported for dtype",
            "rule duration-is-valid",
            "rule is-in-takes-a-list",
            "rule json-path-is-valid",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.item")
                .is("after", "the column")
                .is("windows", "that hold rows")
                .is("rows", "three"),
            ITEM_OF_A_WINDOW,
        )
        .saying("aggregation 'item' expected a single value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.item")
                .is("after", "the column")
                .is("windows", "that hold none")
                .is("rows", "three"),
            "a window of no row holds no value, and `item` needs one unless `allow_empty` is set: \
             what the data decide",
        )
        .saying("aggregation 'item' expected a single value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.get")
                .is("after", "the column")
                .is("windows", "that hold none")
                .is("rows", "three"),
            "a window of no row holds no value at the place that `get` reads: what the data decide",
        )
        .saying("get index is out of bounds"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.approx_quantile")
                .is("rows", "none")
                .is("engine", "in memory"),
            APPROX_QUANTILE_PANICS,
        )
        .saying("invalid series dtype: expected `Binary`, got `null`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.item"),
            "a sub-list of the column and the list literal have two values, and `item` needs one: \
             what the data decide. After the column, in windows that hold no row, Polars' \
             in-memory engine still refuses such a sub-list in any row of the column, and its \
             streaming engine in every row but one, which the number of threads decides (a Polars \
             bug candidate, #292)",
        )
        .saying("aggregation 'item' expected a single value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.gather_every"),
            "the filler gives a count that it does not vary the value 0, which is a step of zero \
             for `gather_every`: Polars refuses it, and the walk does not judge the count",
        )
        .saying("cannot perform gather every"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.list.to_array"),
            "the filler gives the width 1, and a sub-list of the column and the list literal have \
             two values: what the data decide. After the column, in windows that hold no row, \
             Polars' in-memory engine still refuses such a sub-list in any row of the column, and \
             its streaming engine in every row but one, which the number of threads decides (a \
             Polars bug candidate, #292)",
        )
        .saying("not all elements have the specified width"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.reshape"),
            "the filler gives the shape of one value, which the windows do not all hold, and a \
             window of no rows holds none: what the data decide",
        )
        .saying("cannot reshape"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.sample")
                .is("after", "the column")
                .is("windows", "that hold none")
                .is("rows", "three"),
            "a window of no row holds no value, and `sample` takes one: what the data decide",
        )
        .saying("cannot take a larger sample than the total population"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "method",
                [
                    "Expr.str.to_date",
                    "Expr.str.to_datetime",
                    "Expr.str.to_time",
                ],
            ),
            "the strings are no dates and no times, so Polars finds no format to parse them by, \
             which the data decide",
        )
        .saying("could not find an appropriate format to parse"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("method", ["Expr.bin.decode", "Expr.str.decode"]),
            "the values are no hexadecimal digits, which `decode` refuses when it reads them: \
             what the data decide",
        )
        .saying("encoding found"),
    ]
}

// ---------------------------------------------------------------------------
// The dtype of the result

/// What stands before `rolling` in the grid of the dtypes: the column, or an aggregation of it.
#[derive(Default)]
struct Typed {
    column: Option<Column>,
    aggregation: Option<Option<&'static Entry>>,
    rows: Rows,
    engine: Option<Engine>,
}

fn typed_case(point: &Typed) -> Result<Case, String> {
    let column = point.column.as_ref().ok_or("no column")?;
    let mut methods = Vec::new();
    if let Some(entry) = point.aggregation.ok_or("no receiver")? {
        methods.push(axes::call_of(entry, Some(column))?);
    }
    methods.push(over_m());
    selected(
        column_then(&column.name, methods),
        Some(&column.label),
        point.rows,
    )
}

/// The column, and each aggregation of it.
fn receivers_of_dtypes() -> Choices<Option<&'static Entry>> {
    let mut choices = Choices::new("receiver").with("the column", None);
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        let id = entry.id().as_str();
        choices = match axes::effect(entry, axes::accepted_class(entry)) {
            Effect::Aggregates | Effect::ChangesToOne if axes::call_of(entry, None).is_ok() => {
                choices.with(id, Some(entry))
            }
            _ => choices.leave_out(
                id,
                "the tables do not say that it gives one value of the class it is first said to \
                 accept, or it needs a parameter no grid gives: the grid of the receivers holds it",
            ),
        };
    }
    choices
}

fn typed_verdicts() -> Verdicts<Outcome> {
    Grid::<Typed>::new("expression-rolling-dtypes")
        .axis(World::get().columns("column"), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(receivers_of_dtypes(), |point, entry| {
            point.aggregation = Some(*entry);
        })
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(typed_case(point))
        })
}

#[test]
fn the_dtype_of_a_column_and_of_each_aggregation_is_what_polars_plans() {
    typed_verdicts().assert_agree(&known_of_dtypes(), 1_000);
}

fn known_of_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "receiver",
                ["Expr.gather", "Expr.index_of", "Expr.max_by", "Expr.min_by"],
            ),
            NOT_TOLD_OF_AN_ARGUMENT,
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("receiver", "Expr.implode"),
            "a `List` of a `List`, an `Array` or a `Struct` has no class that the walk reads, so \
             it does not tell the dtype of what follows it",
        )
        .saying("the dtype of the expression before `Expr.rolling` is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("rows", "none").one_of(
                "receiver",
                [
                    "Expr.all",
                    "Expr.any",
                    "Expr.approx_n_unique",
                    "Expr.gather",
                    "Expr.kurtosis",
                    "Expr.product",
                    "Expr.skew",
                    "Expr.str.join",
                ],
            ),
            "the walk refuses of the dtype what Polars refuses with rows, whatever the rows, and \
             Polars takes it on a table of no rows",
        )
        .saying_one_of(&[
            "operation not supported for dtype",
            "cannot cast",
            "conversion from",
            "casting from",
            "expected integers as index",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .one_of("receiver", ["Expr.kurtosis", "Expr.skew"]),
            "the strings of the column are numbers, which Polars casts to take their moments: \
             what the data decide",
        )
        .saying("conversion from `str` to `f64` failed"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("receiver", "Expr.approx_quantile"),
            "`approx_quantile` of a `List` or an `Array` of an inner dtype that the tables do not \
             measure is refused, though Polars takes it",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "Expr.item")
                .is("rows", "three"),
            ITEM_OF_A_WINDOW,
        )
        .saying("aggregation 'item' expected a single value"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("receiver", "Expr.index_of")
                .one_of("column", ["Float16", "Float32"]),
            "Polars casts the element of index_of to the dtype of the receiver without a loss, \
             which the walk does not read (#225, #504)",
        )
        .saying("losslessly from dyn float to f"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("receiver", "Expr.approx_quantile")
                .is("rows", "none")
                .is("engine", "in memory"),
            APPROX_QUANTILE_PANICS,
        )
        .saying("invalid series dtype: expected `Binary`, got `null`"),
    ]
}

/// A literal, alone or its first value, before `rolling`.
#[derive(Default)]
struct Lettered {
    literal: Option<Written>,
    after: After,
    rows: Rows,
    engine: Option<Engine>,
}

fn lettered_case(point: &Lettered) -> Result<Case, String> {
    let literal = point.literal.as_ref().ok_or("no literal")?;
    let mut methods = match point.after {
        After::TheColumn | After::ALiteral => Vec::new(),
        After::ItsFirstValue => vec![call("Expr.first", json!({}))],
    };
    methods.push(over_m());
    selected(
        doc::expression_from(literal.call(None), methods),
        None,
        point.rows,
    )
}

fn lettered_verdicts() -> Verdicts<Outcome> {
    Grid::<Lettered>::new("expression-rolling-literals")
        .axis(literals::every_value(), |point, literal| {
            point.literal = Some(literal.clone());
        })
        .axis(
            Choices::of(
                "after",
                [
                    ("nothing", After::TheColumn),
                    ("its first value", After::ItsFirstValue),
                ],
            ),
            |point, after| point.after = *after,
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(lettered_case(point))
        })
}

#[test]
fn a_literal_before_rolling_is_what_polars_says() {
    lettered_verdicts().assert_agree(&[], 100);
}

#[derive(Default)]
struct Rooted {
    function: Option<&'static Entry>,
    rows: Rows,
    engine: Option<Engine>,
}

fn rooted_case(point: &Rooted) -> Result<Case, String> {
    let entry = point.function.ok_or("no function")?;
    let root = axes::call_of(entry, Some(World::get().column("Int64")))?;
    selected(
        doc::expression_from(root, vec![over_m()]),
        Some("Int64"),
        point.rows,
    )
}

fn rooted_verdicts() -> Verdicts<Outcome> {
    Grid::<Rooted>::new("expression-rolling-roots")
        .axis(
            axes::entries("function", Applies::Function)
                .keep_unless(|_, entry| axes::call_of(entry, None).err()),
            |point, entry| point.function = Some(entry),
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(rooted_case(point))
        })
}

#[test]
fn every_function_before_rolling_is_what_polars_says() {
    rooted_verdicts().assert_agree(&known_of_functions(), 100);
}

fn known_of_functions() -> Vec<Known<Kind>> {
    let others: Vec<&'static str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Function)
        .map(|entry| entry.id().as_str())
        .collect();
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "function",
                [
                    "polars.all_horizontal",
                    "polars.any_horizontal",
                    "polars.arctan2",
                    "polars.coalesce",
                    "polars.concat_arr",
                    "polars.concat_list",
                    "polars.concat_str",
                    "polars.corr",
                    "polars.cov",
                    "polars.cum_sum_horizontal",
                    "polars.list",
                    "polars.max_horizontal",
                    "polars.mean_horizontal",
                    "polars.min_horizontal",
                    "polars.rolling_corr",
                    "polars.rolling_cov",
                    "polars.sum_horizontal",
                ],
            ),
            NOT_TOLD_OF_AN_ARGUMENT,
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("function", ["polars.all", "polars.exclude"]),
            "the call reads several columns, of which the walk tells no dtype",
        )
        .saying("the dtype of the expression before `Expr.rolling` is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("function", others),
            "the walk does not tell the names of what a function that selects no column gives",
        )
        .saying("gives no expression"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "none")
                .is("engine", "streaming")
                .one_of(
                    "function",
                    [
                        "polars.arg_where",
                        "polars.business_day_count",
                        "polars.date_diff",
                    ],
                ),
            "the walk refuses the call whatever the rows, and Polars' streaming engine takes it \
             on a table of no rows",
        )
        .saying_one_of(&[
            "filter predicate must be of type",
            "invalid series dtype",
            "`date_diff` expects",
        ]),
    ]
}

// ---------------------------------------------------------------------------
// The contexts

/// What stands before `rolling` in each context, and what follows it there.
#[derive(Clone, Copy)]
struct Held {
    receiver: fn() -> Value,
    then: fn(Value) -> Value,
}

fn receivers_of_contexts() -> Choices<fn() -> Value> {
    Choices::of(
        "receiver",
        [
            ("n", (|| column("n")) as fn() -> Value),
            ("n.sum()", || {
                column_then("n", vec![call("Expr.sum", json!({}))])
            }),
            ("f", || column("f")),
            ("f.first()", || {
                column_then("f", vec![call("Expr.first", json!({}))])
            }),
            ("len()", || {
                doc::expression_from(call("polars.len", json!({})), Vec::new())
            }),
            ("lit(1)", || {
                doc::expression_from(
                    call("polars.lit", json!({ "value": { "integer": 1 } })),
                    Vec::new(),
                )
            }),
        ],
    )
}

fn then_of_contexts() -> Choices<fn(Value) -> Value> {
    Choices::of(
        "then",
        [
            ("nothing", (|expression| expression) as fn(Value) -> Value),
            ("sum()", |expression| {
                then(expression, [call("Expr.sum", json!({}))])
            }),
            ("is_null()", |expression| {
                then(expression, [call("Expr.is_null", json!({}))])
            }),
            ("first()", |expression| {
                then(expression, [call("Expr.first", json!({}))])
            }),
        ],
    )
}

#[derive(Default)]
struct Placed {
    context: Option<Context>,
    receiver: Option<fn() -> Value>,
    then: Option<fn(Value) -> Value>,
    rows: Rows,
    engine: Option<Engine>,
}

fn placed_case(point: &Placed) -> Result<Case, String> {
    let held = Held {
        receiver: point.receiver.ok_or("no receiver")?,
        then: point.then.ok_or("nothing follows")?,
    };
    let expression = (held.then)(then((held.receiver)(), [over_m()]));
    let working = World::get().of(&[]);
    contexts::at(
        point.context.ok_or("no context")?,
        expression,
        rows_of(working, point.rows),
    )
}

fn placed_verdicts() -> Verdicts<Outcome> {
    Grid::<Placed>::new("expression-rolling-contexts")
        .axis(contexts::contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(receivers_of_contexts(), |point, receiver| {
            point.receiver = Some(*receiver);
        })
        .axis(then_of_contexts(), |point, then| point.then = Some(*then))
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(placed_case(point))
        })
}

#[test]
fn a_rolling_expression_in_every_context_is_what_polars_says() {
    placed_verdicts().assert_agree(&known_in_contexts(), 1_000);
}

/// The contexts of the key of a window in the `agg` or the `having` of a group by.
const WINDOW_KEYS_IN_A_GROUP: [&str; 4] = [
    "aggregate > over.order_by",
    "aggregate > over.partition_by",
    "having > over.order_by",
    "having > over.partition_by",
];

fn known_in_contexts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a `Boolean`, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "none")
                .contains_one_of("context", ["condition.predicate"]),
            "the walk refuses a predicate that is not `Boolean` whatever the rows, and Polars \
             takes it on a table of no rows",
        )
        .saying("rule condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter")
                .is("receiver", "lit(1)")
                .is("rows", "none"),
            "the walk refuses a predicate that is not `Boolean` whatever the rows, and Polars' \
             streaming engine takes the literal on a table of no rows",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "none")
                .starts("context", "having"),
            "the walk refuses a `having` predicate that is not one `Boolean` for each group \
             whatever the rows; a table of no rows has no group, and Polars takes the predicate \
             there",
        )
        .saying_one_of(&[
            "rule having-gives-one-value",
            "rule having-casts-to-boolean",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "none")
                .one_of("context", WINDOW_KEYS_IN_A_GROUP),
            "the tables refuse `rolling` in the key of a window in a group by, which is no \
             elementwise key; a table of no rows has no group, and Polars takes the key there",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "join_left")
                .one_of("then", ["sum()", "first()"]),
            "Polars accepts a key that is wholly a scalar, which an aggregation after `rolling` \
             makes it, as a join's left key, where the walk refuses `rolling` with the tables' \
             words for a call that is not elementwise (#426)",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "aggregate > over.order_by")
                .is("rows", "three")
                .one_of("then", ["sum()", "first()"]),
            "Polars accepts a key that is wholly a scalar, which an aggregation after `rolling` \
             makes it, as the key that orders a window in an aggregation of a group, where the \
             walk refuses `rolling` with the tables' words for a call that is not elementwise \
             (#426)",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ["sort", "sort > over.order_by"])
                .one_of("receiver", ["n", "f"])
                .is("then", "sum()"),
            "Polars never evaluates a sort key that is one value, so it takes the `sum` of the \
             `List` that `rolling` gives there, which it refuses in a `select`; the walk refuses \
             it",
        )
        .saying("`sum` operation not supported for dtype"),
    ]
}

// ---------------------------------------------------------------------------
// The contexts that the axis of contexts leaves out

/// A pivot's aggregate, and the keys and the aggregates of the steps that group by windows.
#[derive(Clone, Copy, Default, PartialEq)]
enum Further {
    #[default]
    Pivot,
    Rolled,
    RolledKey,
    Spaced,
    SpacedKey,
}

/// The case of `expression` in `further`, on `working`.
fn further_case(further: Further, expression: Value, working: DataFrame) -> Result<Case, String> {
    let windows = |entry: &str, keys: Vec<Value>, aggregates: Vec<Value>| {
        let mut given = if entry == "LazyFrame.rolling" {
            json!({ "period": duration("2i") })
        } else {
            json!({ "every": duration("2i") })
        };
        given["index_column"] = json!({ "columns": ["m"] });
        if !keys.is_empty() {
            given["group_by"] = many(keys);
        }
        Case::of_windows(
            entry,
            given,
            vec![agg(aggregates)],
            working.clone(),
            Connections::new(),
        )
    };
    let count = || doc::expression_from(call("polars.len", json!({})), Vec::new());
    match further {
        Further::Pivot => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["c_Int64"] },
                "aggregate_function": expression,
            }),
            working.clone(),
            Connections::new().table(
                "on_k",
                polars::prelude::df!("k" => ["a", "b"]).map_err(|error| error.to_string())?,
            ),
        ),
        Further::Rolled => windows("LazyFrame.rolling", Vec::new(), vec![expression]),
        Further::RolledKey => windows("LazyFrame.rolling", vec![expression], vec![count()]),
        Further::Spaced => windows("LazyFrame.group_by_dynamic", Vec::new(), vec![expression]),
        Further::SpacedKey => windows(
            "LazyFrame.group_by_dynamic",
            vec![expression],
            vec![count()],
        ),
    }
}

/// What stands before `rolling` there: a column of the table, or in a pivot `element()`, with or
/// without an aggregation.
#[derive(Default)]
struct Furthered {
    further: Further,
    summed: bool,
    rows: Rows,
    engine: Option<Engine>,
}

fn furthered_case(point: &Furthered) -> Result<Case, String> {
    let mut methods = Vec::new();
    if point.summed {
        methods.push(call("Expr.sum", json!({})));
    }
    methods.push(over_m());
    let expression = if point.further == Further::Pivot {
        doc::expression_from(call("polars.element", json!({})), methods)
    } else {
        column_then("c_Int64", methods)
    };
    let working = World::get().of(&["Int64"]);
    further_case(point.further, expression, rows_of(working, point.rows))
}

#[test]
fn a_rolling_expression_in_a_pivot_and_in_window_groupings_is_what_polars_says() {
    Grid::<Furthered>::new("expression-rolling-further-contexts")
        .axis(
            Choices::of(
                "context",
                [
                    ("pivot aggregate", Further::Pivot),
                    ("rolling agg", Further::Rolled),
                    ("rolling key", Further::RolledKey),
                    ("group_by_dynamic agg", Further::Spaced),
                    ("group_by_dynamic key", Further::SpacedKey),
                ],
            ),
            |point, further| point.further = *further,
        )
        .axis(
            Choices::of("receiver", [("the column", false), ("its sum", true)]),
            |point, summed| point.summed = *summed,
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(furthered_case(point))
        })
        .assert_agree(&[], 1);
}

// ---------------------------------------------------------------------------
// A literal before `rolling` that is given the values of a column

/// Where the expression with the literal stands.
#[derive(Clone, Copy, Default, PartialEq)]
enum Place {
    #[default]
    Select,
    Operand,
    Agg,
}

/// The parameters beside whose values of a column the walk refuses a literal in an `agg`, by the
/// rule `literal-beside-values-in-a-group`.
fn beside_in_an_agg(param: &Param) -> bool {
    match param.method() {
        "Expr.dt.replace" => param.name() != "ambiguous",
        "Expr.sort_by" => param.name() == "by",
        "Expr.replace" => matches!(param.name(), "old" | "new"),
        "Expr.replace_strict" => matches!(param.name(), "old" | "new" | "default"),
        "Expr.str.replace" | "Expr.str.replace_all" => param.name() == "value",
        "Expr.str.splitn" | "Expr.str.split_exact" => param.name() == "by",
        _ => false,
    }
}

#[derive(Default)]
struct Beside {
    parameter: Option<Param>,
    integer: bool,
    stands: Place,
    rows: Rows,
    engine: Option<Engine>,
}

/// A literal of the class that the method is first said to accept, followed by the method, which
/// is given a column for the parameter: one of that class, or the small integers `n`.
fn beside_case(point: &Beside) -> Result<Case, String> {
    let param = point.parameter.ok_or("no parameter")?;
    let class = axes::accepted_class(param.entry);
    let literal = literals::one_of(class).ok_or("the editor writes no literal of the class")?;
    let world = World::get();
    let of_class = world.column(class.name());
    // The integers of the world's column hold the ends of `Int64`, which no count is to read.
    let given = if point.integer || class == Representative::Int64 {
        doc::column("n")
    } else {
        doc::column(&of_class.name)
    };
    let held = doc::call(param.method(), axes::arguments(&param, &given, of_class)?);
    let rolled = doc::expression_from(literal.call(), vec![held, over_m()]);
    let working = rows_of(world.of(&[of_class.label.as_str()]), point.rows);
    match point.stands {
        Place::Select => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![rolled]) }),
            working,
            Connections::new(),
        ),
        Place::Operand => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_then(
                "n",
                vec![call("Expr.add", json!({ "other": rolled }))],
            )]) }),
            working,
            Connections::new(),
        ),
        Place::Agg => Case::of_grouping(
            json!({ "by": many(vec![doc::column("k")]) }),
            vec![agg(vec![rolled])],
            working,
            Connections::new(),
        ),
    }
}

#[test]
fn a_literal_given_the_values_of_a_column_before_rolling_is_what_polars_says() {
    Grid::<Beside>::new("expression-rolling-beside-a-literal")
        .axis(
            axes::expression_parameters("parameter").keep_unless(|_, param| {
                (!beside_in_an_agg(param)).then(|| {
                    "the walk refuses no literal for the values given for it in an `agg`; the \
                     grid of the receivers judges the method after a column"
                        .to_owned()
                })
            }),
            |point, param| point.parameter = Some(*param),
        )
        .axis(
            Choices::of("given", [("of the class", false), ("an integer", true)]),
            |point, integer| point.integer = *integer,
        )
        .axis(
            Choices::of(
                "stands",
                [
                    ("in a select", Place::Select),
                    ("as an operand", Place::Operand),
                    ("in an agg", Place::Agg),
                ],
            ),
            |point, stands| point.stands = *stands,
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .judge(beside_case(point))
        })
        .assert_agree(&known_of_beside(), 100);
}

fn known_of_beside() -> Vec<Known<Kind>> {
    let refused = |parameters: Pattern, reason: &'static str| {
        Known::new(Kind::WalkRefusesOnly, parameters, reason)
            .saying("rule literal-beside-values-in-a-group")
    };
    let parts = [
        "year",
        "month",
        "day",
        "hour",
        "minute",
        "second",
        "microsecond",
    ]
    .map(|part| format!("Expr.dt.replace({part})"));
    vec![
        refused(
            Pattern::new().one_of("parameter", parts),
            "the walk judges what stands before `rolling` as in an `agg`, where it refuses a \
             literal's `dt.replace` that is given a column for a part; Polars takes it before \
             `rolling` where every other part is a literal",
        ),
        refused(
            Pattern::new().is("parameter", "Expr.sort_by(by)"),
            "the walk judges what stands before `rolling` as in an `agg`, where it refuses a \
             literal sorted by a column; Polars takes it before `rolling`, and in a `select` it \
             plans a `List` there and gives no `List` (a Polars bug candidate, #292)",
        ),
        refused(
            Pattern::new()
                .one_of(
                    "parameter",
                    [
                        "Expr.replace(old)",
                        "Expr.replace(new)",
                        "Expr.replace_strict(old)",
                        "Expr.replace_strict(new)",
                        "Expr.replace_strict(default)",
                        "Expr.str.replace(value)",
                        "Expr.str.replace_all(value)",
                        "Expr.str.splitn(by)",
                        "Expr.str.split_exact(by)",
                    ],
                )
                .is("rows", "none")
                .is("engine", "streaming"),
            "the walk judges what stands before `rolling` as in an `agg`, where it refuses the \
             values of a column beside this literal whatever the rows; Polars' streaming engine \
             takes them on a table of no rows",
        ),
    ]
}

// ---------------------------------------------------------------------------
// The conditions before `rolling`

/// A predicate of a condition before `rolling`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Predicate {
    #[default]
    Scalar,
    Column,
    Counted,
    Constraint,
    Literal,
}

/// A value of a condition before `rolling`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Given {
    #[default]
    Literal,
    Column,
    Scalar,
    Counted,
}

fn given_value(given: Given) -> Value {
    match given {
        Given::Literal => doc::expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            Vec::new(),
        ),
        Given::Column => column("n"),
        Given::Scalar => column_then("n", vec![call("Expr.first", json!({}))]),
        Given::Counted => column_then("n", vec![head_of_two()]),
    }
}

fn head_of_two() -> Value {
    call("Expr.head", json!({ "n": doc::integer_literal(2) }))
}

fn values_of_conditions(name: &'static str) -> Choices<Given> {
    Choices::of(
        name,
        [
            ("a literal", Given::Literal),
            ("a column", Given::Column),
            ("its first value", Given::Scalar),
            ("two of its values", Given::Counted),
        ],
    )
}

/// What stands beside the condition in the call that follows it, before `rolling`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Added {
    #[default]
    Nothing,
    Column,
    Counted,
}

#[derive(Default)]
struct Conditioned {
    predicate: Predicate,
    then: Given,
    otherwise: Given,
    second: Option<Predicate>,
    added: Added,
    summed: bool,
    grouped: bool,
    rows: Rows,
    engine: Option<Engine>,
}

/// `rolling` over windows of three integers of `m`: the windows of its three rows hold one, two
/// and three rows, so that two of the values are fewer than a window's.
fn over_three() -> Value {
    call(
        ROLLING,
        json!({ "index_column": { "columns": ["m"] }, "period": duration("3i") }),
    )
}

/// The arguments of a `when` of `predicate`, which reads the Boolean column `boolean` or compares
/// `n` with one.
fn when_of(predicate: Predicate, boolean: &str) -> Value {
    let read = |methods: Vec<Value>| column_then(boolean, methods);
    match predicate {
        Predicate::Scalar => json!({ "predicates": many(vec![
            read(vec![call("Expr.first", json!({}))]),
        ]) }),
        Predicate::Column => json!({ "predicates": many(vec![read(Vec::new())]) }),
        Predicate::Literal => json!({ "predicates": many(vec![doc::expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            Vec::new(),
        )]) }),
        Predicate::Counted => json!({ "predicates": many(vec![read(vec![head_of_two()])]) }),
        Predicate::Constraint => json!({
            "predicates": many(Vec::new()),
            "constraints": { "pairs": [[{ "columns": ["n"] }, doc::integer_literal(1)]] },
        }),
    }
}

/// The finished chain of one `when` or two, what follows it and `rolling`, in a `select` or in the
/// `agg` of a group by of `k`.
fn conditioned_case(point: &Conditioned) -> Result<Case, String> {
    let held = World::get().column("Boolean");
    let statement = |id: &str, given: Given| call(id, json!({ "statement": given_value(given) }));
    let mut methods = vec![statement("When.then", point.then)];
    if let Some(second) = point.second {
        methods.push(call("Then.when", when_of(second, &held.name)));
        methods.push(statement("ChainedWhen.then", point.then));
        methods.push(statement("ChainedThen.otherwise", point.otherwise));
    } else {
        methods.push(statement("Then.otherwise", point.otherwise));
    }
    let added = match point.added {
        Added::Nothing => None,
        Added::Column => Some(Given::Column),
        Added::Counted => Some(Given::Counted),
    };
    if let Some(added) = added {
        methods.push(call("Expr.add", json!({ "other": given_value(added) })));
    }
    if point.summed {
        methods.push(call("Expr.sum", json!({})));
    }
    methods.push(over_three());
    let when = when_of(point.predicate, &held.name);
    let expression = doc::expression_from(call("polars.when", when), methods);
    let working = rows_of(World::get().of(&[held.label.as_str()]), point.rows);
    if point.grouped {
        Case::of_grouping(
            json!({ "by": many(vec![column("k")]) }),
            vec![agg(vec![expression])],
            working,
            Connections::new(),
        )
    } else {
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
            working,
            Connections::new(),
        )
    }
}

/// Each form of a predicate, by its name.
const PREDICATES: [(&str, Predicate); 5] = [
    ("its first value", Predicate::Scalar),
    ("a column", Predicate::Column),
    ("two of its values", Predicate::Counted),
    ("a constraint", Predicate::Constraint),
    ("a literal", Predicate::Literal),
];

fn conditioned_verdicts() -> Verdicts<Outcome> {
    Grid::<Conditioned>::new("expression-rolling-conditions")
        .axis(Choices::of("predicate", PREDICATES), |point, predicate| {
            point.predicate = *predicate;
        })
        .axis(values_of_conditions("then"), |point, given| {
            point.then = *given;
        })
        .axis(values_of_conditions("otherwise"), |point, given| {
            point.otherwise = *given;
        })
        .axis(
            Choices::of("second predicate", PREDICATES)
                .map(Some)
                .and(Choices::of("second predicate", [("no second when", None)]))
                .leave_out(
                    "a second `then` of another value",
                    "the second `then` gives the value of the first: the grid crosses each pair \
                     of values in `then` and `otherwise`, and not a third value beside them, \
                     which would multiply its cells by the count of the values",
                )
                .leave_out(
                    "no otherwise",
                    "the walk refuses `rolling` after `then` by structure, which holds a \
                     condition to be finished by `otherwise`",
                ),
            |point, second| point.second = *second,
        )
        .axis(
            Choices::of(
                "added",
                [
                    ("nothing", Added::Nothing),
                    ("a column", Added::Column),
                    ("two of its values", Added::Counted),
                ],
            ),
            |point, added| point.added = *added,
        )
        .axis(
            Choices::of("ends", [("as it is", false), ("in its sum", true)]),
            |point, summed| point.summed = *summed,
        )
        .axis(
            Choices::of("context", [("select", false), ("agg", true)]).leave_out(
                "over",
                "a window judges its receiver where the expression stands, as a `select` does",
            ),
            |point, grouped| point.grouped = *grouped,
        )
        .axis(received_rows(), |point, rows| point.rows = *rows)
        .axis(both_engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            question(point.engine.unwrap_or(Engine::Auto))
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(conditioned_case(point))
        })
}

#[test]
fn a_condition_before_rolling_is_what_polars_says() {
    conditioned_verdicts().assert_agree(&known_of_conditions(), 100);
}

fn known_of_conditions() -> Vec<Known<Kind>> {
    let either = || Pattern::new().one_of("context", ["select", "agg"]);
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            either().is("rows", "none"),
            "the walk refuses values that differ in count, in a condition or beside it, whatever \
             the rows, as in an `agg`; a table of no rows makes no window, and Polars takes them \
             there",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "agg").is("rows", "three"),
            "a group of `k` holds at most two rows, so that two of the values are every value of \
             each window there, and Polars takes them: what the data decide",
        )
        .saying("rule values-meet-in-count"),
    ];
    // A condition of constraints in either `when`.
    for when in ["predicate", "second predicate"] {
        let constrained = |context: &'static str| {
            Pattern::new()
                .is(when, "a constraint")
                .is("context", context)
        };
        known.push(Known::new(
            Kind::DtypeDiffers,
            constrained("agg"),
            "the walk reads a condition of constraints as a scalar in a group, as it does before \
             `rolling`, and so gives the finished condition the dtype of one value where Polars \
             plans a `List` in an `agg` (#671)",
        ));
        known.push(
            Known::new(
                Kind::PolarsRefusesOnly,
                constrained("select").is("rows", "three"),
                "the walk reads a condition of constraints as a scalar before `rolling`, and so \
                 takes two values of a column beside the condition, as a value of it or as the \
                 predicate of the other `when`; Polars gives a value for each row of a window, \
                 and refuses them where a window holds three (#671)",
            )
            .saying("lengths don't match"),
        );
    }
    known
}
