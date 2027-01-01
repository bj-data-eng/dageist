//! The grid of this file holds to Polars the dtype that the walk claims of each field that a call
//! makes of a value. The walk claims a dtype in full only of the fields whose dtype it follows
//! exactly, and of the class alone otherwise, so each claim in full is compared with the dtype that
//! Polars resolves, its time unit, time zone, width and precision included. A field of the class
//! alone is no failure, and the tally counts it. The grid asks for schemas only, so no body runs on
//! rows. A cell where the walk refuses a step that Polars takes, or cannot tell a part of it, is
//! set aside once its claims are compared.
//!
//! What the grid crosses:
//!
//! - the start of the value: a column of each time unit of a `Datetime` and a `Duration`, of two
//!   time zones, of two precisions of a `Decimal` and of `Int64`; two columns of other units joined
//!   by `+`; a list and an array; `first()` with an `exclude`; a literal with a dtype; and a value
//!   that a function makes of the dtype its arguments name;
//! - a call between the start and the maker, or none: each call that keeps the dtype, a cast to
//!   another dtype, `dt.cast_time_unit`, and calls after which the walk does not follow it;
//! - the maker: `polars.struct`, `value_counts`, `rle`, `list.to_struct` and `struct.with_fields`;
//! - the context: a `select`, a group, a window, a body over the elements of a list, of an array
//!   and of `cumulative_eval`, and a body of a list inside another. In a body the maker takes the
//!   element, and the call stands before the body.
//!
//! What the axes leave out: `arr.to_struct`, which makes its fields as `list.to_struct` does, and
//! `struct.eval`, as `struct.with_fields` does; and a connected list or value, whose dtype the walk
//! does not follow into a field.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{Case, Kind as Cell, Outcome, Question, made_field_claims};
use dageist_polars_fuzz::world::World;
use polars::prelude::{
    DataFrame, DataType, IntoSeries, NamedFrom, Series, StructChunked, TimeUnit, TimeZone,
};
use serde_json::{Value, json};

/// The columns of the table: each by its name and its dtype. The first is the one that `first()`
/// reads.
fn dtypes() -> Vec<(&'static str, DataType)> {
    vec![
        ("at_ms", DataType::Datetime(TimeUnit::Milliseconds, None)),
        ("at_us", DataType::Datetime(TimeUnit::Microseconds, None)),
        ("at_ns", DataType::Datetime(TimeUnit::Nanoseconds, None)),
        (
            "in_utc",
            DataType::Datetime(TimeUnit::Milliseconds, Some(TimeZone::UTC)),
        ),
        (
            "in_tokyo",
            DataType::Datetime(TimeUnit::Microseconds, zone_of("Asia/Tokyo")),
        ),
        ("span_ms", DataType::Duration(TimeUnit::Milliseconds)),
        ("span_us", DataType::Duration(TimeUnit::Microseconds)),
        ("span_ns", DataType::Duration(TimeUnit::Nanoseconds)),
        ("below", DataType::Decimal(10, 2)),
        ("widest", DataType::Decimal(38, 10)),
        ("number", DataType::Int64),
        (
            "list_at",
            DataType::List(Box::new(DataType::Datetime(TimeUnit::Milliseconds, None))),
        ),
        (
            "array_span",
            DataType::Array(Box::new(DataType::Duration(TimeUnit::Milliseconds)), 2),
        ),
    ]
}

/// The time zone `name`.
fn zone_of(name: &str) -> Option<TimeZone> {
    TimeZone::opt_try_new(Some(name)).expect("a time zone of the database")
}

/// The table of the columns of the grid: three rows of each, a key and a struct of one integer.
fn table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let integers = Series::new("n".into(), [1_i64, 2, 3]);
        let mut columns = Vec::new();
        for (name, dtype) in dtypes() {
            let values = match &dtype {
                DataType::List(inner) | DataType::Array(inner, _) => {
                    let held = Series::new("".into(), [1_i64, 2])
                        .cast(inner)
                        .expect("integers cast to the inner dtype");
                    Series::new(name.into(), [held.clone(), held.clone(), held])
                        .cast(&dtype)
                        .expect("lists of two cast to the dtype")
                }
                _ => integers
                    .clone()
                    .with_name(name.into())
                    .cast(&dtype)
                    .expect("integers cast to the dtype"),
            };
            columns.push(values.into());
        }
        columns.push(Series::new("k".into(), ["a", "a", "b"]).into());
        let field = integers.clone().with_name("z".into());
        columns.push(
            StructChunked::from_series("base".into(), 3, [field].iter())
                .expect("a struct of one field")
                .into_series()
                .into(),
        );
        DataFrame::new(3, columns).expect("columns of three rows")
    });
    TABLE.clone()
}

/// Where the value that the maker takes comes from.
#[derive(Debug, Clone, Copy)]
enum Start {
    Column(&'static str),
    Sum(&'static str, &'static str),
    /// `first()` with an `exclude`, which reads the first column, also in a body.
    FirstWithAnExclude,
    /// A literal of the dtype that the word names.
    Literal(&'static str),
    /// A value that a function makes of the dtype its arguments name.
    Made(&'static str),
}

const DATETIME_MS: &str = "Datetime(time_unit='ms', time_zone=None)";

fn starts() -> Vec<(&'static str, Start)> {
    let mut starts: Vec<(&'static str, Start)> = [
        "at_ms", "at_us", "at_ns", "in_utc", "in_tokyo", "span_ms", "span_us", "span_ns", "below",
        "widest", "number",
    ]
    .into_iter()
    .map(|name| (name, Start::Column(name)))
    .collect();
    starts.extend([
        ("span_us + span_ms", Start::Sum("span_us", "span_ms")),
        ("span_ms + span_ns", Start::Sum("span_ms", "span_ns")),
        ("at_us + span_ms", Start::Sum("at_us", "span_ms")),
        ("a list of Datetime(ms)", Start::Column("list_at")),
        ("an array of Duration(ms)", Start::Column("array_span")),
        ("first() with an exclude", Start::FirstWithAnExclude),
        ("a literal of Datetime(ms)", Start::Literal(DATETIME_MS)),
        (
            "a literal of Duration(ns)",
            Start::Literal("Duration(time_unit='ns')"),
        ),
        ("polars.datetime", Start::Made("polars.datetime")),
        ("polars.duration", Start::Made("polars.duration")),
        ("polars.from_epoch", Start::Made("polars.from_epoch")),
    ]);
    starts
}

fn value(start: Start) -> Value {
    match start {
        Start::Column(name) => doc::column(name),
        Start::Sum(first, second) => doc::column_then(
            first,
            vec![doc::call(
                "Expr.add",
                json!({ "other": doc::column(second) }),
            )],
        ),
        Start::FirstWithAnExclude => doc::expression_from(
            doc::call("polars.first", json!({})),
            vec![doc::call(
                "Expr.exclude",
                json!({ "columns": doc::columns(&["k"]) }),
            )],
        ),
        Start::Literal(word) => doc::expression_from(
            doc::call(
                "polars.lit",
                json!({ "value": { "integer": 1 }, "dtype": doc::dtype(word) }),
            ),
            Vec::new(),
        ),
        Start::Made(entry) => {
            let arguments = match entry {
                "polars.datetime" => json!({
                    "year": doc::integer_literal(2020),
                    "month": doc::integer_literal(1),
                    "day": doc::integer_literal(1),
                    "time_unit": { "choice": "ms" },
                    "time_zone": { "time_zone": "Asia/Tokyo" },
                }),
                "polars.duration" => json!({
                    "days": doc::column("number"),
                    "time_unit": { "choice": "ms" },
                }),
                _ => json!({
                    "column": doc::column("number"),
                    "time_unit": { "choice": "ms" },
                }),
            };
            doc::expression_from(doc::call(entry, arguments), Vec::new())
        }
    }
}

/// The calls between the start and the maker.
#[derive(Debug, Clone, Copy)]
enum Between {
    None,
    Call(&'static str),
    Cast,
    CastThenAlias,
    CastTimeUnit,
    Sort,
    FillNull,
    ReplaceStrict,
}

const BETWEEN: [(&str, Between); 15] = [
    ("no call", Between::None),
    ("alias", Between::Call("Expr.alias")),
    ("name.suffix", Between::Call("Expr.name.suffix")),
    ("first", Between::Call("Expr.first")),
    ("last", Between::Call("Expr.last")),
    ("item", Between::Call("Expr.item")),
    ("head", Between::Call("Expr.head")),
    ("tail", Between::Call("Expr.tail")),
    ("implode", Between::Call("Expr.implode")),
    ("a cast", Between::Cast),
    ("a cast and alias", Between::CastThenAlias),
    ("dt.cast_time_unit", Between::CastTimeUnit),
    ("sort", Between::Sort),
    ("fill_null", Between::FillNull),
    ("replace_strict", Between::ReplaceStrict),
];

/// The column of the world of another time unit, time zone or precision of the class of `start`.
fn other_of(start: Start) -> &'static str {
    match start {
        Start::Column("at_us") => "at_ms",
        Start::Column("at_ms" | "at_ns") => "at_us",
        Start::Column("in_utc") => "in_tokyo",
        Start::Column("in_tokyo") => "in_utc",
        Start::Column("span_ms") => "span_us",
        Start::Column("span_us" | "span_ns") | Start::Sum(..) => "span_ms",
        Start::Column("below") => "widest",
        Start::Column("widest") => "below",
        _ => "number",
    }
}

/// The dtype that the cast names: another unit of the class of `start` where it has one.
fn cast_to(start: Start) -> &'static str {
    match start {
        Start::Column(name) if name.starts_with("span") => "Duration(time_unit='us')",
        Start::Column("in_utc" | "in_tokyo") => "Datetime(time_unit='us', time_zone='UTC')",
        Start::Column(name) if name.starts_with("at") => "Datetime(time_unit='us', time_zone=None)",
        Start::Sum(..) | Start::Literal(_) => "Duration(time_unit='us')",
        Start::Column("number") => "Float64",
        _ => "Int64",
    }
}

fn after(mut expression: Value, between: Between, start: Start) -> Value {
    let cast = || doc::call("Expr.cast", json!({ "dtype": doc::dtype(cast_to(start)) }));
    let alias = || doc::call("Expr.alias", json!({ "name": doc::string("y") }));
    let calls = match between {
        Between::None => Vec::new(),
        Between::Call("Expr.alias") => vec![alias()],
        Between::Call("Expr.name.suffix") => vec![doc::call(
            "Expr.name.suffix",
            json!({ "suffix": doc::string("_s") }),
        )],
        Between::Call(entry) => vec![doc::call(entry, json!({}))],
        Between::Cast => vec![cast()],
        Between::CastThenAlias => vec![cast(), alias()],
        Between::CastTimeUnit => vec![doc::call(
            "Expr.dt.cast_time_unit",
            json!({ "time_unit": { "choice": "ns" } }),
        )],
        Between::Sort => vec![doc::call("Expr.sort", json!({}))],
        Between::FillNull => vec![doc::call(
            "Expr.fill_null",
            json!({ "value": doc::column(other_of(start)) }),
        )],
        Between::ReplaceStrict => vec![doc::call(
            "Expr.replace_strict",
            json!({
                "old": value(start),
                "new": doc::column(other_of(start)),
            }),
        )],
    };
    expression = doc::then(expression, calls);
    expression
}

/// The call that makes a `Struct` of the value.
#[derive(Debug, Clone, Copy)]
enum Maker {
    Struct,
    ValueCounts,
    Rle,
    ListToStruct,
    WithFields,
}

const MAKERS: [(&str, Maker); 5] = [
    ("polars.struct", Maker::Struct),
    ("value_counts", Maker::ValueCounts),
    ("rle", Maker::Rle),
    ("list.to_struct", Maker::ListToStruct),
    ("struct.with_fields", Maker::WithFields),
];

fn made(maker: Maker, taken: Value) -> Value {
    let alias = doc::call("Expr.alias", json!({ "name": doc::string("x") }));
    match maker {
        Maker::Struct => doc::expression_from(
            doc::call(
                "polars.struct",
                json!({ "exprs": doc::many(vec![doc::then(taken, [alias])]) }),
            ),
            Vec::new(),
        ),
        Maker::ValueCounts => doc::then(taken, [doc::call("Expr.value_counts", json!({}))]),
        Maker::Rle => doc::then(taken, [doc::call("Expr.rle", json!({}))]),
        Maker::ListToStruct => doc::then(
            taken,
            [
                doc::call("Expr.implode", json!({})),
                doc::call(
                    "Expr.list.to_struct",
                    json!({ "fields": doc::many(vec![doc::string("f")]) }),
                ),
            ],
        ),
        Maker::WithFields => doc::column_then(
            "base",
            vec![doc::call(
                "Expr.struct.with_fields",
                json!({ "exprs": doc::many(vec![doc::then(taken, [alias])]) }),
            )],
        ),
    }
}

/// Where the maker stands.
#[derive(Debug, Clone, Copy)]
enum Where {
    Select,
    Group,
    Window,
    ListBody,
    ArrayBody,
    Prefixes,
    ListInList,
}

const WHERE: [(&str, Where); 7] = [
    ("a select", Where::Select),
    ("a group", Where::Group),
    ("a window", Where::Window),
    ("a body of a list", Where::ListBody),
    ("a body of an array", Where::ArrayBody),
    ("a body of cumulative_eval", Where::Prefixes),
    ("a body of a list inside another", Where::ListInList),
];

#[derive(Default)]
struct Point {
    start: Option<Start>,
    between: Option<Between>,
    maker: Option<Maker>,
    at: Option<Where>,
}

fn case(point: &Point) -> Result<Case, String> {
    let start = point.start.ok_or("no start")?;
    let maker = point.maker.ok_or("no maker")?;
    let at = point.at.ok_or("no context")?;
    let held = after(value(start), point.between.ok_or("no call")?, start);
    // In a body, the value of `first()` with an `exclude` is a column that the body reads, beside
    // elements of integers.
    let (followed, taken) = match start {
        Start::FirstWithAnExclude => (doc::column("number"), value(start)),
        _ => (held.clone(), doc::element()),
    };
    let implode = || doc::call("Expr.implode", json!({}));
    let body = |entry: &str, inner: Value| doc::call(entry, json!({ "expr": inner }));
    let last = |inner: Value| doc::then(inner, [doc::call("Expr.last", json!({}))]);
    let expression = match at {
        Where::Select | Where::Group => made(maker, held),
        Where::Window => doc::then(
            made(maker, held),
            [doc::call(
                "Expr.over",
                json!({ "partition_by": doc::many(vec![doc::column("k")]) }),
            )],
        ),
        Where::ListBody => doc::then(
            followed,
            [implode(), body("Expr.list.eval", made(maker, taken))],
        ),
        Where::ArrayBody => doc::then(
            followed,
            [
                implode(),
                doc::call("Expr.list.to_array", json!({ "width": doc::integer(3) })),
                body("Expr.arr.eval", made(maker, taken)),
            ],
        ),
        Where::Prefixes => doc::then(
            followed,
            [body("Expr.cumulative_eval", last(made(maker, taken)))],
        ),
        Where::ListInList => doc::then(
            followed,
            [
                implode(),
                implode(),
                body(
                    "Expr.list.eval",
                    doc::then(doc::element(), [body("Expr.list.eval", made(maker, taken))]),
                ),
            ],
        ),
    };
    let context = match at {
        Where::Group => Context::step(Outer::Aggregate),
        _ => Context::step(Outer::Select),
    };
    contexts::at_with(context, expression, table(), World::get().other().clone())
}

/// Why a cell is set aside once its claims are compared.
const NOT_ALL_JUDGED: &str = "the walk refuses the step or cannot tell a part of it";

/// The outcome of the cell: that of the step at its schema; that the dtype differs where a field
/// that the walk claims in full is not of the dtype that Polars resolves; and set aside where the
/// walk refuses a step that Polars takes or cannot tell a part of it, once the claims that it does
/// make are compared.
fn judged(point: &Point) -> Judged<Outcome> {
    let question = Question::any_refusal().cannot_tell(|words| words.contains("not known"));
    let judged = question.judge(case(point));
    let claims = case(point)
        .ok()
        .and_then(|case| made_field_claims(&case))
        .unwrap_or_default();
    if !claims.differences.is_empty() {
        return Judged::new(Outcome::DtypeDiffers(claims.differences.join("; ")));
    }
    let mut judged = match judged.outcome() {
        Outcome::WalkRefusesOnly { .. } | Outcome::CannotTellPolarsAllows { .. } => {
            Judged::new(Outcome::SetAside(NOT_ALL_JUDGED.to_owned()))
        }
        _ => judged,
    };
    if claims.in_full > 0 {
        judged = judged.note("a field in full");
    }
    if claims.of_the_class_alone > 0 {
        judged = judged.note("a field of the class alone");
    }
    judged
}

#[test]
fn each_field_that_a_call_makes_is_claimed_as_polars_resolves_it() {
    Grid::<Point>::new("made-field-dtypes")
        .axis(Choices::of("start", starts()), |point, start| {
            point.start = Some(*start);
        })
        .axis(Choices::of("between", BETWEEN), |point, between| {
            point.between = Some(*between);
        })
        .axis(Choices::of("made by", MAKERS), |point, maker| {
            point.maker = Some(*maker);
        })
        .axis(
            Choices::of("where", WHERE).leave_out(
                "a body of cumulative_eval inside another",
                "`cumulative_eval` of the element of another is read as one after a scalar, which \
                 the guard of the harness keeps from Polars; \
                 `tests/document/made_fields.rs` of the editor holds it",
            ),
            |point, at| {
                point.at = Some(*at);
            },
        )
        .judge(judged)
        .assert_agree(&known(), 1);
}

fn known() -> Vec<Known<Cell>> {
    vec![Known::new(
        Cell::SetAside,
        Pattern::new(),
        "The walk refuses a step that Polars takes, or cannot tell a part of it. This grid holds \
         the claims of fields, which it has compared; the grids of the bodies, of the lists and \
         of the rules hold what the walk refuses and what it cannot tell",
    )
    .saying(NOT_ALL_JUDGED)]
}
