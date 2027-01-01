//! The grid of this file holds to Polars the dtype that the walk claims of each field that a call
//! makes of a value, and of each field of a `Struct` that another call reads, gathers or stores of
//! it. A claim of a field in full is compared with the dtype that Polars resolves, its time unit,
//! time zone, width, precision and categories included. A field of the class alone is no failure,
//! and the tally counts it. The grid asks at the schema only, whatever the walk refuses, so that no
//! step runs on rows. The claims of a walk that refuses the step are not read. A cell where the
//! walk refuses a step that Polars takes, or cannot tell a part of it, is set aside; what the walk
//! claims of a step that it cannot tell is compared first.
//!
//! What the grid crosses:
//!
//! - the start of the value: a column of each time unit of a `Datetime` and a `Duration`, of two
//!   time zones, of two precisions of a `Decimal`, of `Int64`, of an `Enum` and of a `Categorical`;
//!   a `Struct` and a `List` of them; two columns of other units joined by `+`; a list and an
//!   array; `first()` with an `exclude`; a literal with a dtype; and a value that a function makes
//!   of the dtype its arguments name;
//! - a call between the start and the maker, or none: `alias` and `name.suffix` of the calls that
//!   change the name only; each other call that keeps the dtype; a cast to another dtype;
//!   `dt.cast_time_unit`; calls after which the walk does not follow the dtype; two `implode`,
//!   which give a value of no class; `sort` before them, after which the walk carries the dtype
//!   that the tables measured; and `reshape`, which gives an `Array` of the width of its
//!   dimensions;
//! - the maker: `polars.struct`, `value_counts`, `rle`, `list.to_struct`, `arr.to_struct`,
//!   `struct.with_fields`, `struct.eval`, `bin_intervals` with its breakpoints, a field of a made
//!   `Struct` read back by `struct.field` and by `field()`, `concat_list` of two `Struct` values of
//!   one dtype and of two, and `to_physical`;
//! - the context: a `select`, a group, a window, a body over the elements of a list, of an array
//!   and of `cumulative_eval`, and a body of a list inside another. In a body the maker takes the
//!   element, and the call stands before the body.
//!
//! What the axes leave out: a connected list or value, whose dtype the walk does not follow into a
//! field.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{Case, Depth, Kind as Cell, Outcome, Question, made_field_claims};
use dageist_polars_fuzz::world::World;
use polars::prelude::{
    Categories, DataFrame, DataType, FrozenCategories, IntoSeries, NamedFrom, Series,
    StructChunked, TimeUnit, TimeZone,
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
        (
            "enumeration",
            DataType::from_frozen_categories(
                FrozenCategories::new(["1", "2", "3"]).expect("categories that differ"),
            ),
        ),
        (
            "categorical",
            DataType::from_categories(Categories::global()),
        ),
    ]
}

/// The columns of a `Struct` of a `Datetime(ms)`, and of a `List` of them.
const STRUCTS: [&str; 2] = ["moment", "list_of_moments"];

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
                DataType::Enum(..) | DataType::Categorical(..) => integers
                    .cast(&DataType::String)
                    .and_then(|strings| strings.cast(&dtype))
                    .expect("integers cast to categories")
                    .with_name(name.into()),
                _ => integers
                    .clone()
                    .with_name(name.into())
                    .cast(&dtype)
                    .expect("integers cast to the dtype"),
            };
            columns.push(values.into());
        }
        let moments = integers
            .clone()
            .with_name("x".into())
            .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
            .expect("integers cast to a Datetime");
        let structs = StructChunked::from_series(STRUCTS[0].into(), 3, [moments].iter())
            .expect("a struct of one field")
            .into_series();
        let lists = Series::new(
            STRUCTS[1].into(),
            [structs.clone(), structs.clone(), structs.clone()],
        );
        columns.push(structs.into());
        columns.push(lists.into());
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
        "at_ms",
        "at_us",
        "at_ns",
        "in_utc",
        "in_tokyo",
        "span_ms",
        "span_us",
        "span_ns",
        "below",
        "widest",
        "number",
        "enumeration",
        "categorical",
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
        ("a struct of Datetime(ms)", Start::Column(STRUCTS[0])),
        ("a list of structs", Start::Column(STRUCTS[1])),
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
    /// Two `implode`, which give a value of no class.
    ImplodeTwice,
    /// A call after which the walk carries the dtype that the tables measured, and then two
    /// `implode`.
    SortThenImplodeTwice,
    /// A call that gives an `Array` of a width that it names.
    Reshape,
}

const BETWEEN: [(&str, Between); 18] = [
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
    ("implode twice", Between::ImplodeTwice),
    ("sort and implode twice", Between::SortThenImplodeTwice),
    ("reshape", Between::Reshape),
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
        Start::Column("enumeration") => "enumeration",
        Start::Column("categorical") => "categorical",
        Start::Column(name) if name == STRUCTS[0] => "base",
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
        Start::Column("enumeration" | "categorical") => "String",
        _ => "Int64",
    }
}

fn after(mut expression: Value, between: Between, start: Start) -> Value {
    let cast = || doc::call("Expr.cast", json!({ "dtype": doc::dtype(cast_to(start)) }));
    let alias = || doc::call("Expr.alias", json!({ "name": doc::string("y") }));
    let implode = || doc::call("Expr.implode", json!({}));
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
        Between::ImplodeTwice => vec![implode(), implode()],
        Between::SortThenImplodeTwice => {
            vec![doc::call("Expr.sort", json!({})), implode(), implode()]
        }
        Between::Reshape => vec![doc::call(
            "Expr.reshape",
            json!({ "dimensions": doc::many(vec![doc::integer(-1), doc::integer(3)]) }),
        )],
    };
    expression = doc::then(expression, calls);
    expression
}

/// The call that makes a `Struct` of the value, or reads and gathers what one made.
#[derive(Debug, Clone, Copy)]
enum Maker {
    Struct,
    ValueCounts,
    Rle,
    ListToStruct,
    WithFields,
    Eval,
    ArrayToStruct,
    FieldRead,
    FieldRoot,
    Bins,
    Gathered,
    GatheredOfTwo,
    Physical,
}

const MAKERS: [(&str, Maker); 13] = [
    ("polars.struct", Maker::Struct),
    ("value_counts", Maker::ValueCounts),
    ("rle", Maker::Rle),
    ("list.to_struct", Maker::ListToStruct),
    ("struct.with_fields", Maker::WithFields),
    ("struct.eval", Maker::Eval),
    ("arr.to_struct", Maker::ArrayToStruct),
    ("struct.field of a made struct", Maker::FieldRead),
    ("field() of a made struct", Maker::FieldRoot),
    ("bin_intervals", Maker::Bins),
    ("concat_list of two structs", Maker::Gathered),
    ("concat_list of structs of two dtypes", Maker::GatheredOfTwo),
    ("to_physical of a made struct", Maker::Physical),
];

/// What `maker` makes of `taken`, beside the column `other` where it takes two values.
fn made(maker: Maker, taken: Value, other: &str) -> Value {
    let named = |value: Value| {
        doc::then(
            value,
            [doc::call("Expr.alias", json!({ "name": doc::string("x") }))],
        )
    };
    let structs = |value: Value| {
        doc::expression_from(
            doc::call(
                "polars.struct",
                json!({ "exprs": doc::many(vec![named(value)]) }),
            ),
            Vec::new(),
        )
    };
    let implode = || doc::call("Expr.implode", json!({}));
    let names = |names: &[&str]| doc::many(names.iter().map(|name| doc::string(name)).collect());
    let of_the_base = |entry: &str, item: Value| {
        doc::column_then(
            "base",
            vec![doc::call(entry, json!({ "exprs": doc::many(vec![item]) }))],
        )
    };
    match maker {
        Maker::Struct => structs(taken),
        Maker::ValueCounts => doc::then(taken, [doc::call("Expr.value_counts", json!({}))]),
        Maker::Rle => doc::then(taken, [doc::call("Expr.rle", json!({}))]),
        Maker::ListToStruct => doc::then(
            taken,
            [
                implode(),
                doc::call("Expr.list.to_struct", json!({ "fields": names(&["f"]) })),
            ],
        ),
        Maker::ArrayToStruct => doc::then(
            taken,
            [
                implode(),
                doc::call("Expr.list.to_array", json!({ "width": doc::integer(3) })),
                doc::call(
                    "Expr.arr.to_struct",
                    json!({ "fields": names(&["f", "g", "h"]) }),
                ),
            ],
        ),
        Maker::WithFields => of_the_base("Expr.struct.with_fields", named(taken)),
        Maker::Eval => of_the_base("Expr.struct.eval", named(taken)),
        Maker::FieldRead => doc::expression_from(
            doc::call(
                "polars.struct",
                json!({ "exprs": doc::many(vec![doc::then(
                    structs(taken),
                    [doc::call(
                        "Expr.struct.field",
                        json!({ "name": { "field": "x" }, "more_names": doc::many(Vec::new()) }),
                    )],
                )]) }),
            ),
            Vec::new(),
        ),
        Maker::FieldRoot => doc::then(
            structs(taken),
            [doc::call(
                "Expr.struct.with_fields",
                json!({ "exprs": doc::many(vec![doc::expression_from(
                    doc::call(
                        "polars.field",
                        json!({ "name": doc::many(vec![json!({ "field": "x" })]) }),
                    ),
                    vec![doc::call("Expr.alias", json!({ "name": doc::string("y") }))],
                )]) }),
            )],
        ),
        Maker::Bins => doc::then(
            taken,
            [doc::call(
                "Expr.bin_intervals",
                json!({
                    "intervals": doc::many(vec![doc::integer(1)]),
                    "labels": { "boolean": false },
                    "include_intervals": { "boolean": true },
                }),
            )],
        ),
        Maker::Gathered | Maker::GatheredOfTwo => {
            let second = match maker {
                Maker::GatheredOfTwo => doc::column(other),
                _ => taken.clone(),
            };
            doc::expression_from(
                doc::call(
                    "polars.concat_list",
                    json!({
                        "exprs": structs(taken),
                        "more_exprs": doc::many(vec![structs(second)]),
                    }),
                ),
                Vec::new(),
            )
        }
        Maker::Physical => doc::then(structs(taken), [doc::call("Expr.to_physical", json!({}))]),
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
    let made = |maker, taken| made(maker, taken, other_of(start));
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

/// What the grid asks: whether the walk and Polars take the step, at its schema alone.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::SchemaAlone)
        .cannot_tell(|words| words.contains("not known"))
}

/// What the tally counts of a cell of a place in which claims of fields were compared.
const fn compared_in(at: Where) -> &'static str {
    match at {
        Where::Select => "claims compared in a select",
        Where::Group => "claims compared in a group",
        Where::Window => "claims compared in a window",
        Where::ListBody => "claims compared in a body of a list",
        Where::ArrayBody => "claims compared in a body of an array",
        Where::Prefixes => "claims compared in a body of cumulative_eval",
        Where::ListInList => "claims compared in a body of a list inside another",
    }
}

/// Why a cell is set aside once its claims are compared.
const NOT_ALL_JUDGED: &str = "the walk refuses the step or cannot tell a part of it";

/// The outcome of the cell: that of the step at its schema; that the dtype differs where a field
/// that the walk claims in full is not of the dtype that Polars resolves; and set aside where the
/// walk refuses a step that Polars takes or cannot tell a part of it, once the claims that it does
/// make are compared.
fn judged(point: &Point) -> Judged<Outcome> {
    let judged = question().judge(case(point));
    let claims = case(point)
        .ok()
        .and_then(|case| made_field_claims(&case))
        .unwrap_or_default();
    if !claims.differences.is_empty() {
        return Judged::new(Outcome::DtypeDiffers(claims.differences.join("; ")))
            .decided_by("the schema");
    }
    let mut judged = match judged.outcome() {
        Outcome::WalkRefusesOnly { .. } | Outcome::CannotTellPolarsAllows { .. } => {
            Judged::new(Outcome::SetAside(NOT_ALL_JUDGED.to_owned())).decided_by("the schema")
        }
        _ => judged,
    };
    if claims.in_full > 0 {
        judged = judged.note("a field in full");
    }
    if claims.of_the_class_alone > 0 {
        judged = judged.note("a field of the class alone");
    }
    if claims.unpaired > 0 {
        judged = judged.note("a claimed Struct that Polars gives no one dtype of");
    }
    if let Some(at) = point
        .at
        .filter(|_| claims.in_full + claims.of_the_class_alone > 0)
    {
        judged = judged.note(compared_in(at));
    }
    judged
}

/// The walk refuses a `Struct` as a bound of `clip`, on which Polars panics at the rows and not at
/// the schema: the grid's question takes the schema alone.
#[test]
fn the_grid_runs_no_row_of_a_step_that_the_walk_refuses() {
    let clip = doc::column_then(
        "number",
        vec![doc::call(
            "Expr.clip",
            json!({ "lower_bound": doc::column("base") }),
        )],
    );
    let case = contexts::at_with(
        Context::step(Outer::Select),
        clip,
        table(),
        World::get().other().clone(),
    );
    let judged = question().judge(case);
    assert!(
        matches!(judged.outcome(), Outcome::WalkRefusesOnly { .. }),
        "{:?}",
        judged.outcome()
    );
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
         the claims of fields: it has compared those of a step that the walk cannot tell, and it \
         reads none of a step that the walk refuses. The grids of the bodies, of the lists and of \
         the rules hold what the walk refuses and what it cannot tell",
    )
    .saying(NOT_ALL_JUDGED),
        Known::new(
            Cell::Unbuildable,
            Pattern::new()
                .is("between", "reshape")
                .is("where", "a body of cumulative_eval"),
            "the harness holds the cell back: it counts the elements that `cumulative_eval` reads \
             and cannot read their count after a `reshape` whose first dimension is `-1`",
        )
        .saying("reads every prefix of the values for `cumulative_eval`"),
    ]
}
