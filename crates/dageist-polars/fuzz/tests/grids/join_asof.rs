//! The grids of this file hold to Polars the step `LazyFrame.join_asof`. They check that the walk
//! and Polars both allow or both refuse the step of each cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads: `on`, a
//! name or an expression, replaces `left_on` and `right_on`; `by` replaces `by_left` and
//! `by_right`; a key that either table lacks is refused; `tolerance` is a duration string beside a
//! number. The walk refuses `on` or `by` beside the parameters they replace, a key or a `by`
//! column given on one side only, a key that is `Null` or nested, `strategy="nearest"` beside a
//! key with no distance, a `tolerance` that is a Boolean or negative, one the key cannot bound, a
//! numeric one beside a `Decimal` whose scale is above 0, and `by` columns that are empty, nested
//! alone, paired twice with two names or of two dtypes. It judges the keys in the contexts of the
//! keys of `join`, and leaves to Polars what `join` leaves to it, such as two keys of dtypes that
//! do not meet.
//!
//! What the grids cross:
//!
//! - every pair of the dtypes of two keys, sorted, with `strategy`, `tolerance` and `by`, in each
//!   of Polars' engines;
//! - every dtype as both keys with each `strategy` and kind of `tolerance`, with and without `by`,
//!   on tables of rows, of no rows and of nulls, in each of Polars' engines;
//! - every dtype as both keys with each edge of a `tolerance`, on the same tables and engines;
//! - every dtype as both keys with each option and `by`, in each of Polars' engines;
//! - every pair of the dtypes of a `by` column, with one and two `by` columns, on the same tables
//!   and engines;
//! - every dtype as a `by` column of both tables, with the forms of `by`, `strategy` and
//!   `tolerance`;
//! - each form of the key expression on each side and in `on`, with each dtype;
//! - each form of the keys and the `by` columns and their names, with `coalesce` and `suffix`, on
//!   tables of rows and of no rows, in each of Polars' engines;
//! - the grids of the `by` columns and of the names, also on tables that Polars knows as sorted by
//!   the `by` columns;
//! - keys that are sorted, unsorted, descending, with nulls first or last, flagged sorted or not,
//!   with `check_sortedness`, `strategy` and `by`, in each of Polars' engines.
//!
//! The grids compare what is allowed and refused. The value tests of the builder hold the rows.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::doc::{self, columns, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::two_tables::{UNEQUAL, dtype_pairs, dtypes, pair_label, table};
use polars::prelude::{DataFrame, Engine, NamedFrom, Series, SortMultipleOptions, SortOptions};
use polars::series::IsSorted;
use serde_json::{Map, Value, json};

const ASOF: &str = "LazyFrame.join_asof";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, and a step that the
/// walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true)
}

/// The column of `series` in ascending order, nulls first, which is the order an asof join takes
/// its keys in.
fn sorted(series: &Series) -> Series {
    series
        .sort(SortOptions::default())
        .unwrap_or_else(|_| series.clone())
}

fn integers(values: [i64; 3]) -> Series {
    Series::new("integers".into(), values)
}

fn key_expression(name: &str) -> Value {
    doc::column(name)
}

/// What `tolerance` is given as.
#[derive(Debug, Clone, Copy, Default)]
enum Tolerance {
    #[default]
    None,
    Integer(i64),
    Float(f64),
    Text(&'static str),
    Boolean(bool),
    Unset,
}

impl Tolerance {
    fn argument(self) -> Option<Value> {
        Some(match self {
            Self::None => return None,
            Self::Integer(amount) => doc::integer(amount),
            Self::Float(amount) => doc::float(amount),
            Self::Text(text) => doc::string(text),
            Self::Boolean(value) => doc::boolean(value),
            Self::Unset => json!({ "boolean": null }),
        })
    }
}

/// The arguments of an asof join beyond its keys.
#[derive(Debug, Clone, Default)]
struct Options {
    strategy: Option<&'static str>,
    tolerance: Tolerance,
    by: By,
    coalesce: Option<bool>,
    suffix: Option<&'static str>,
    allow_parallel: Option<bool>,
    force_parallel: Option<bool>,
    allow_exact_matches: Option<bool>,
    check_sortedness: Option<bool>,
}

/// The `by` parameters a step gives, the names of each, in order.
#[derive(Debug, Clone, Copy, Default)]
struct By {
    by: Option<&'static [&'static str]>,
    by_left: Option<&'static [&'static str]>,
    by_right: Option<&'static [&'static str]>,
}

impl By {
    const NONE: Self = Self {
        by: None,
        by_left: None,
        by_right: None,
    };

    const fn shared(names: &'static [&'static str]) -> Self {
        Self {
            by: Some(names),
            ..Self::NONE
        }
    }

    const fn paired(left: &'static [&'static str], right: &'static [&'static str]) -> Self {
        Self {
            by: None,
            by_left: Some(left),
            by_right: Some(right),
        }
    }
}

/// The arguments of a join with the second table, by the key parameters `keys` gives.
fn arguments(keys: &[(&str, Value)], options: &Options) -> Value {
    let mut arguments = Map::new();
    arguments.insert("other".to_owned(), json!({ "table": "other" }));
    for (parameter, key) in keys {
        arguments.insert((*parameter).to_owned(), key.clone());
    }
    for (parameter, names) in [
        ("by", options.by.by),
        ("by_left", options.by.by_left),
        ("by_right", options.by.by_right),
    ] {
        if let Some(names) = names {
            arguments.insert(
                parameter.to_owned(),
                many(names.iter().map(|name| columns(&[name])).collect()),
            );
        }
    }
    if let Some(strategy) = options.strategy {
        arguments.insert("strategy".to_owned(), doc::choice(strategy));
    }
    if let Some(tolerance) = options.tolerance.argument() {
        arguments.insert("tolerance".to_owned(), tolerance);
    }
    if let Some(suffix) = options.suffix {
        arguments.insert("suffix".to_owned(), doc::string(suffix));
    }
    for (parameter, given) in [
        ("coalesce", options.coalesce),
        ("allow_parallel", options.allow_parallel),
        ("force_parallel", options.force_parallel),
        ("allow_exact_matches", options.allow_exact_matches),
        ("check_sortedness", options.check_sortedness),
    ] {
        if let Some(value) = given {
            arguments.insert(parameter.to_owned(), doc::boolean(value));
        }
    }
    Value::Object(arguments)
}

fn on_k() -> [(&'static str, Value); 1] {
    [("on", key_expression("k"))]
}

fn judged(
    arguments: Value,
    left: DataFrame,
    right: DataFrame,
    engine: Option<Engine>,
) -> Judged<Outcome> {
    let built = Case::of_step(
        ASOF,
        arguments,
        left,
        Connections::new().table("other", right),
    );
    question().on(engine.unwrap_or(Engine::Auto)).judge(built)
}

fn strategies() -> Choices<Option<&'static str>> {
    Choices::of(
        "strategy",
        [
            ("omitted", None),
            ("backward", Some("backward")),
            ("forward", Some("forward")),
            ("nearest", Some("nearest")),
        ],
    )
}

fn tolerance_kinds() -> Choices<Tolerance> {
    Choices::of(
        "tolerance",
        [
            ("none", Tolerance::None),
            ("integer 1", Tolerance::Integer(1)),
            ("float 1.5", Tolerance::Float(1.5)),
            ("duration 1d", Tolerance::Text("1d")),
            ("duration 0d", Tolerance::Text("0d")),
        ],
    )
}

/// Whether the step gives `by`: both tables hold `g`, sorted integers with a repeat.
fn with_by() -> Choices<By> {
    Choices::of("by", [("no by", By::NONE), ("by g", By::shared(&["g"]))])
}

/// The table of the key `key`, a column `g` to match by and a column of its own, `v` or `w`.
fn keyed(key: &Series, by: &Series, value: &str) -> DataFrame {
    let numbers = integers([10, 20, 30]);
    table(&[("k", key), ("g", by), (value, &numbers)])
}

fn group() -> Series {
    integers([1, 1, 2])
}

/// Whether Polars knows both tables of a step as sorted by their `by` columns, as after `sort` or
/// `set_sorted` by them. Polars' streaming engine then matches the `by` groups as sorted runs.
fn known_as_sorted() -> Choices<bool> {
    Choices::of(
        "known as sorted",
        [("neither table", false), ("both by the by columns", true)],
    )
    .leave_out(
        "one table alone, some of the `by` columns or another order of them",
        "Polars' streaming engine takes the sorted runs only where both tables are known as sorted \
         by all the `by` columns in the order the step names them",
    )
    .leave_out(
        "a descending order and nulls last",
        "Polars' streaming engine takes sorted runs of either direction and place of the nulls, \
         where both tables agree in them",
    )
}

/// `frame` with its rows sorted by the columns `by` and then by its key `k`, ascending with nulls
/// first, and marked as sorted by the `by` columns, which are its first columns in that order, as
/// Polars reads the marks of a table. A name the table lacks is no column to sort by.
fn marked_as_sorted(frame: &DataFrame, by: Option<&[&str]>) -> DataFrame {
    let mut names: Vec<&str> = Vec::new();
    for name in by.unwrap_or_default() {
        if frame.column(name).is_ok() && !names.contains(name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return frame.clone();
    }
    let mut order = names.clone();
    if !order.contains(&"k") && frame.column("k").is_ok() {
        order.push("k");
    }
    let sorted_rows = frame
        .sort(order, SortMultipleOptions::default())
        .expect("a table that sorts by its columns");
    let others = sorted_rows
        .columns()
        .iter()
        .map(|column| column.name().as_str())
        .filter(|name| !names.contains(name));
    let columns = names
        .iter()
        .map(|name| {
            let mut series = sorted_rows
                .column(name)
                .expect("a column of the table")
                .as_materialized_series()
                .clone();
            series.set_sorted_flag(IsSorted::Ascending);
            series.into()
        })
        .chain(others.map(|name| {
            sorted_rows
                .column(name)
                .expect("a column of the table")
                .clone()
        }))
        .collect();
    DataFrame::new(sorted_rows.height(), columns).expect("columns of one height")
}

/// The two tables of a step, marked as sorted by the `by` columns of each where `sorted`.
fn known_tables(left: DataFrame, right: DataFrame, by: By, sorted: bool) -> (DataFrame, DataFrame) {
    if !sorted {
        return (left, right);
    }
    (
        marked_as_sorted(&left, by.by.or(by.by_left)),
        marked_as_sorted(&right, by.by.or(by.by_right)),
    )
}

// ---------------------------------------------------------------------------
// The dtypes of the keys

#[derive(Default, Clone)]
struct OfKeys {
    pair: Option<(Series, Series)>,
    strategy: Option<&'static str>,
    tolerance: Tolerance,
    by: By,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_keys(point: &OfKeys) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let options = Options {
        strategy: point.strategy,
        tolerance: point.tolerance,
        by: point.by,
        ..Options::default()
    };
    judged(
        arguments(&on_k(), &options),
        shaped(
            &keyed(&sorted(first), &group(), "v"),
            point.left_rows.unwrap_or(TableRows::AsTheyAre),
        ),
        shaped(
            &keyed(&sorted(second), &group(), "w"),
            point.right_rows.unwrap_or(TableRows::AsTheyAre),
        ),
        point.engine,
    )
}

fn key_pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<OfKeys>::new("asof-key-pairs")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(
            Choices::of(
                "strategy",
                [("backward", Some("backward")), ("nearest", Some("nearest"))],
            )
            .leave_out(
                "forward",
                "`backward` and `forward` read the dtypes of the keys alike, and the grid of each \
                 dtype crosses both",
            ),
            |point, given| point.strategy = *given,
        )
        .axis(
            Choices::of(
                "tolerance",
                [
                    ("none", Tolerance::None),
                    ("integer 1", Tolerance::Integer(1)),
                    ("duration 1d", Tolerance::Text("1d")),
                ],
            ),
            |point, given| point.tolerance = *given,
        )
        .axis(with_by(), |point, by| point.by = *by)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_keys)
}

fn key_dtypes_verdicts() -> Verdicts<Outcome> {
    Grid::<OfKeys>::new("asof-keys")
        .axis(dtypes("dtype"), |point, column| {
            point.pair = Some((column.clone(), column.clone()));
        })
        .axis(strategies(), |point, given| point.strategy = *given)
        .axis(tolerance_kinds(), |point, given| point.tolerance = *given)
        .axis(with_by(), |point, by| point.by = *by)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_keys)
}

// ---------------------------------------------------------------------------
// The edges of a tolerance

fn tolerance_edges() -> Choices<Tolerance> {
    Choices::of(
        "tolerance",
        [
            ("unset", Tolerance::Unset),
            ("integer -1", Tolerance::Integer(-1)),
            ("integer 0", Tolerance::Integer(0)),
            ("integer 1", Tolerance::Integer(1)),
            ("integer i64 max", Tolerance::Integer(i64::MAX)),
            ("integer i64 min", Tolerance::Integer(i64::MIN)),
            ("float -1.5", Tolerance::Float(-1.5)),
            ("float -0.0", Tolerance::Float(-0.0)),
            ("float 0.0", Tolerance::Float(0.0)),
            ("float 1.5", Tolerance::Float(1.5)),
            ("float 1e38", Tolerance::Float(1e38)),
            (
                "float 2^127",
                Tolerance::Float(170_141_183_460_469_231_731_687_303_715_884_105_728.0),
            ),
            (
                "float 2^128",
                Tolerance::Float(340_282_366_920_938_463_463_374_607_431_768_211_456.0),
            ),
            ("float 1e39", Tolerance::Float(1e39)),
            ("boolean true", Tolerance::Boolean(true)),
            ("boolean false", Tolerance::Boolean(false)),
            ("duration empty", Tolerance::Text("")),
            ("duration 1d", Tolerance::Text("1d")),
            ("duration -1d", Tolerance::Text("-1d")),
            ("duration -0d", Tolerance::Text("-0d")),
            ("duration 23h", Tolerance::Text("23h")),
            ("duration 999us", Tolerance::Text("999us")),
            ("duration 1ns", Tolerance::Text("1ns")),
            ("duration 1i", Tolerance::Text("1i")),
            ("duration 1w", Tolerance::Text("1w")),
            ("duration 1mo", Tolerance::Text("1mo")),
            ("duration 1q", Tolerance::Text("1q")),
            ("duration 1y", Tolerance::Text("1y")),
            ("duration 0mo", Tolerance::Text("0mo")),
            ("duration abc", Tolerance::Text("abc")),
            ("duration of too many days", Tolerance::Text("200000000d")),
            (
                "duration of too many digits",
                Tolerance::Text("99999999999999999999d"),
            ),
        ],
    )
    .leave_out(
        "a float that is not finite",
        "a step document refuses a float that is not finite, so no step gives `NaN` or `inf`",
    )
}

fn tolerance_verdicts() -> Verdicts<Outcome> {
    Grid::<OfKeys>::new("asof-tolerance")
        .axis(dtypes("dtype"), |point, column| {
            point.pair = Some((column.clone(), column.clone()));
        })
        .axis(tolerance_edges(), |point, given| point.tolerance = *given)
        .axis(with_by(), |point, by| point.by = *by)
        .axis(table_rows(), |point, rows| {
            point.left_rows = Some(*rows);
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_keys)
}

// ---------------------------------------------------------------------------
// The options

#[derive(Default, Clone)]
struct OfOptions {
    column: Option<Series>,
    options: Options,
    by: By,
    engine: Option<Engine>,
}

fn options_axis() -> Choices<Options> {
    let set = |set: fn(&mut Options)| {
        let mut options = Options::default();
        set(&mut options);
        options
    };
    Choices::of(
        "option",
        [
            ("strategy nearest", set(|o| o.strategy = Some("nearest"))),
            ("strategy forward", set(|o| o.strategy = Some("forward"))),
            ("coalesce true", set(|o| o.coalesce = Some(true))),
            ("coalesce false", set(|o| o.coalesce = Some(false))),
            (
                "allow_parallel true",
                set(|o| o.allow_parallel = Some(true)),
            ),
            (
                "allow_parallel false",
                set(|o| o.allow_parallel = Some(false)),
            ),
            (
                "force_parallel true",
                set(|o| o.force_parallel = Some(true)),
            ),
            (
                "force_parallel false",
                set(|o| o.force_parallel = Some(false)),
            ),
            (
                "allow_exact_matches true",
                set(|o| o.allow_exact_matches = Some(true)),
            ),
            (
                "allow_exact_matches false",
                set(|o| o.allow_exact_matches = Some(false)),
            ),
            (
                "check_sortedness true",
                set(|o| o.check_sortedness = Some(true)),
            ),
            (
                "check_sortedness false",
                set(|o| o.check_sortedness = Some(false)),
            ),
            ("suffix _x", set(|o| o.suffix = Some("_x"))),
        ],
    )
}

fn options_verdicts() -> Verdicts<Outcome> {
    Grid::<OfOptions>::new("asof-options")
        .axis(
            dtypes("dtype").leave_out(
                "a pair of dtypes",
                "the grids of the pairs cross them; an option changes no dtype that a rule reads",
            ),
            |point, column| point.column = Some(column.clone()),
        )
        .axis(options_axis(), |point, options| {
            point.options = options.clone();
        })
        .axis(with_by(), |point, by| point.by = *by)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let column = sorted(point.column.as_ref().expect("a column"));
            let options = Options {
                by: point.by,
                ..point.options.clone()
            };
            judged(
                arguments(&on_k(), &options),
                keyed(&column, &group(), "v"),
                keyed(&column, &group(), "w"),
                point.engine,
            )
        })
}

// ---------------------------------------------------------------------------
// The dtypes of the by columns

/// Which `by` columns a step pairs: one column `g` of each table, or two, of which the second is
/// of integers in both.
fn by_forms() -> Choices<By> {
    Choices::of(
        "by",
        [
            ("by_left g, by_right g", By::paired(&["g"], &["g"])),
            (
                "by_left g and h, by_right g and h",
                By::paired(&["g", "h"], &["g", "h"]),
            ),
        ],
    )
}

#[derive(Default, Clone)]
struct OfBy {
    pair: Option<(Series, Series)>,
    by: By,
    strategy: Option<&'static str>,
    tolerance: Tolerance,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    sorted: bool,
    engine: Option<Engine>,
}

/// The table of a key of sorted integers, the `by` column `g` under test, a `by` column `h` of
/// integers and a column of its own.
fn grouped(by: &Series, value: &str) -> DataFrame {
    let (key, numbers) = (integers([1, 2, 3]), integers([10, 20, 30]));
    let second = group();
    table(&[("k", &key), ("g", by), ("h", &second), (value, &numbers)])
}

fn judged_by(point: &OfBy) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let options = Options {
        strategy: point.strategy,
        tolerance: point.tolerance,
        by: point.by,
        ..Options::default()
    };
    let (left, right) = known_tables(
        shaped(
            &grouped(first, "v"),
            point.left_rows.unwrap_or(TableRows::AsTheyAre),
        ),
        shaped(
            &grouped(second, "w"),
            point.right_rows.unwrap_or(TableRows::AsTheyAre),
        ),
        point.by,
        point.sorted,
    );
    judged(arguments(&on_k(), &options), left, right, point.engine)
}

fn by_pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<OfBy>::new("asof-by-pairs")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(by_forms(), |point, by| point.by = *by)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(known_as_sorted(), |point, sorted| point.sorted = *sorted)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_by)
}

fn by_dtypes_verdicts() -> Verdicts<Outcome> {
    Grid::<OfBy>::new("asof-by")
        .axis(dtypes("dtype"), |point, column| {
            point.pair = Some((column.clone(), column.clone()));
        })
        .axis(
            Choices::of(
                "by",
                [
                    ("by g", By::shared(&["g"])),
                    ("by g and h", By::shared(&["g", "h"])),
                    ("by h and g", By::shared(&["h", "g"])),
                    ("by_left g, by_right g", By::paired(&["g"], &["g"])),
                    (
                        "by_left g and h, by_right h and g",
                        By::paired(&["g", "h"], &["h", "g"]),
                    ),
                    ("by g and g", By::shared(&["g", "g"])),
                ],
            ),
            |point, by| point.by = *by,
        )
        .axis(strategies(), |point, given| point.strategy = *given)
        .axis(
            Choices::of(
                "tolerance",
                [
                    ("none", Tolerance::None),
                    ("integer 1", Tolerance::Integer(1)),
                ],
            ),
            |point, given| point.tolerance = *given,
        )
        .axis(table_rows(), |point, rows| {
            point.left_rows = Some(*rows);
            point.right_rows = Some(*rows);
        })
        .axis(known_as_sorted(), |point, sorted| point.sorted = *sorted)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_by)
}

// ---------------------------------------------------------------------------
// The forms of a key expression

/// The forms a key expression takes: what comes from the column `k`, and what is a literal.
#[derive(Debug, Clone, Copy, Default)]
enum Form {
    #[default]
    Column,
    Scalar,
    FirstRow,
    Literal,
    NullOfADtype,
    OpenLiteral,
}

fn forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("column", Form::Column),
            ("scalar of the column", Form::Scalar),
            ("first row of the column", Form::FirstRow),
            ("literal with a dtype", Form::Literal),
            ("null with a dtype", Form::NullOfADtype),
            ("literal without a dtype", Form::OpenLiteral),
        ],
    )
}

/// The expression of the form `form`, whose literals are of the dtype `word`.
fn expression_of(form: Form, word: &str) -> Value {
    let lit = |value: Value, dtype: Option<&str>| {
        let mut arguments = Map::new();
        arguments.insert("value".to_owned(), value);
        if let Some(dtype) = dtype {
            arguments.insert("dtype".to_owned(), doc::dtype(dtype));
        }
        doc::expression_from(
            doc::call("polars.lit", Value::Object(arguments)),
            Vec::new(),
        )
    };
    match form {
        Form::Column => doc::column("k"),
        Form::Scalar => doc::column_then("k", vec![doc::call("Expr.first", json!({}))]),
        Form::FirstRow => doc::column_then(
            "k",
            vec![doc::call(
                "Expr.head",
                json!({ "n": doc::expression_from(
                    doc::call("polars.lit", json!({ "value": doc::integer(1) })),
                    Vec::new(),
                ) }),
            )],
        ),
        Form::Literal => lit(doc::integer(1), Some(word)),
        Form::NullOfADtype => lit(json!({ "boolean": null }), Some(word)),
        Form::OpenLiteral => lit(doc::integer(1), None),
    }
}

/// Which side holds the key of the form, the other side reading the column `k`.
#[derive(Debug, Clone, Copy, Default)]
enum Side {
    #[default]
    On,
    Left,
    Right,
}

fn sides() -> Choices<Side> {
    Choices::of(
        "side",
        [
            ("on", Side::On),
            ("left_on", Side::Left),
            ("right_on", Side::Right),
        ],
    )
}

/// The dtypes of the key of a form, each with the word a literal of it is written with.
fn form_dtypes() -> Choices<(Series, &'static str)> {
    let dates = |dtype| {
        integers([1, 2, 3])
            .cast(&dtype)
            .expect("integers cast to a temporal dtype")
    };
    Choices::of(
        "dtype",
        [
            ("Int64", (integers([1, 2, 3]), "Int64")),
            (
                "Float64",
                (Series::new("f".into(), [1.0_f64, 2.0, 3.0]), "Float64"),
            ),
            (
                "String",
                (Series::new("s".into(), ["a", "b", "c"]), "String"),
            ),
            (
                "Boolean",
                (Series::new("b".into(), [false, false, true]), "Boolean"),
            ),
            ("Date", (dates(polars::prelude::DataType::Date), "Date")),
        ],
    )
    .leave_out(
        "every other dtype",
        "a literal of it is written in other forms, and the grids of the dtypes cross each dtype \
         as a column",
    )
}

#[derive(Default, Clone)]
struct OfForms {
    held: Option<(Series, &'static str)>,
    form: Form,
    side: Side,
    strategy: Option<&'static str>,
    tolerance: Tolerance,
    by: By,
    engine: Option<Engine>,
}

fn forms_verdicts() -> Verdicts<Outcome> {
    Grid::<OfForms>::new("asof-forms")
        .axis(form_dtypes(), |point, held| point.held = Some(held.clone()))
        .axis(forms(), |point, form| point.form = *form)
        .axis(sides(), |point, side| point.side = *side)
        .axis(
            Choices::of(
                "strategy",
                [("backward", Some("backward")), ("nearest", Some("nearest"))],
            ),
            |point, given| point.strategy = *given,
        )
        .axis(
            Choices::of(
                "tolerance",
                [
                    ("none", Tolerance::None),
                    ("integer 1", Tolerance::Integer(1)),
                    ("duration 1d", Tolerance::Text("1d")),
                ],
            ),
            |point, given| point.tolerance = *given,
        )
        .axis(with_by(), |point, by| point.by = *by)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let (series, word) = point.held.as_ref().expect("a dtype");
            let formed = expression_of(point.form, word);
            let column = doc::column("k");
            let keys = match point.side {
                Side::On => vec![("on", formed)],
                Side::Left => vec![("left_on", formed), ("right_on", column)],
                Side::Right => vec![("left_on", column), ("right_on", formed)],
            };
            let options = Options {
                strategy: point.strategy,
                tolerance: point.tolerance,
                by: point.by,
                ..Options::default()
            };
            judged(
                arguments(&keys, &options),
                keyed(series, &group(), "v"),
                keyed(series, &group(), "w"),
                point.engine,
            )
        })
}

// ---------------------------------------------------------------------------
// The keys and the names

/// The key parameters a step gives.
fn key_forms() -> Choices<Vec<(&'static str, Value)>> {
    let column = |name| doc::column(name);
    let doubled = || {
        doc::column_then(
            "k",
            vec![doc::call(
                "Expr.mul",
                json!({ "other": doc::expression_from(
                    doc::call("polars.lit", json!({ "value": doc::integer(2) })),
                    Vec::new(),
                ) }),
            )],
        )
    };
    let multiple = || {
        doc::expression_from(
            doc::call("polars.col", json!({ "name": columns(&["k", "j"]) })),
            Vec::new(),
        )
    };
    let aliased = || {
        doc::column_then(
            "k",
            vec![doc::call("Expr.alias", json!({ "name": doc::string("a") }))],
        )
    };
    let paired = |left, right| vec![("left_on", left), ("right_on", right)];
    Choices::of(
        "keys",
        [
            ("on k", vec![("on", column("k"))]),
            ("on r, which the first lacks", vec![("on", column("r"))]),
            ("on a name no table has", vec![("on", column("zz"))]),
            ("on k and j", vec![("on", multiple())]),
            ("on k twice as much", vec![("on", doubled())]),
            ("on an alias", vec![("on", aliased())]),
            ("left_on k, right_on k", paired(column("k"), column("k"))),
            ("left_on k, right_on r", paired(column("k"), column("r"))),
            ("left_on j, right_on k", paired(column("j"), column("k"))),
            (
                "left_on k times two, right_on k",
                paired(doubled(), column("k")),
            ),
            (
                "left_on k, right_on a name the second lacks",
                paired(column("k"), column("zz")),
            ),
            (
                "left_on a name the first lacks",
                paired(column("zz"), column("k")),
            ),
            (
                "left_on k and j, right_on k",
                paired(multiple(), column("k")),
            ),
            ("left_on alias, right_on k", paired(aliased(), column("k"))),
            (
                "on beside left_on",
                vec![("on", column("k")), ("left_on", column("k"))],
            ),
            (
                "on beside right_on",
                vec![("on", column("k")), ("right_on", column("k"))],
            ),
            (
                "on beside left_on and right_on",
                vec![
                    ("on", column("k")),
                    ("left_on", column("k")),
                    ("right_on", column("k")),
                ],
            ),
            ("left_on alone", vec![("left_on", column("k"))]),
            ("right_on alone", vec![("right_on", column("k"))]),
            ("none", Vec::new()),
        ],
    )
}

fn by_names() -> Choices<By> {
    let only_left = |left| By {
        by_left: Some(left),
        ..By::NONE
    };
    let only_right = |right| By {
        by_right: Some(right),
        ..By::NONE
    };
    let beside = |by,
                  by_left: Option<&'static [&'static str]>,
                  by_right: Option<&'static [&'static str]>| By {
        by: Some(by),
        by_left,
        by_right,
    };
    Choices::of(
        "by",
        [
            ("none", By::NONE),
            ("by g", By::shared(&["g"])),
            ("by g and h", By::shared(&["g", "h"])),
            ("by k, the key", By::shared(&["k"])),
            ("by g and k", By::shared(&["g", "k"])),
            ("by a name no table has", By::shared(&["zz"])),
            ("by ^g$", By::shared(&["^g$"])),
            ("by no name", By::shared(&[])),
            ("by_left g, by_right g", By::paired(&["g"], &["g"])),
            ("by_left g, by_right h", By::paired(&["g"], &["h"])),
            ("by_left h, by_right g", By::paired(&["h"], &["g"])),
            ("by_left g, by_right k", By::paired(&["g"], &["k"])),
            ("by_left k, by_right g", By::paired(&["k"], &["g"])),
            (
                "by_left g and h, by_right h and g",
                By::paired(&["g", "h"], &["h", "g"]),
            ),
            (
                "by_left g and g, by_right h and h",
                By::paired(&["g", "g"], &["h", "h"]),
            ),
            (
                "by_left g and g, by_right g and h",
                By::paired(&["g", "g"], &["g", "h"]),
            ),
            (
                "by_left g and h, by_right g and g",
                By::paired(&["g", "h"], &["g", "g"]),
            ),
            (
                "by_left g and h and g, by_right g and h and g",
                By::paired(&["g", "h", "g"], &["g", "h", "g"]),
            ),
            ("by_left no name, by_right no name", By::paired(&[], &[])),
            (
                "by_left g and h, by_right g",
                By::paired(&["g", "h"], &["g"]),
            ),
            (
                "by_left g, by_right g and h",
                By::paired(&["g"], &["g", "h"]),
            ),
            (
                "by_left a name the first lacks",
                By::paired(&["zz"], &["g"]),
            ),
            (
                "by_right a name the second lacks",
                By::paired(&["g"], &["zz"]),
            ),
            ("by_left alone", only_left(&["g"])),
            ("by_right alone", only_right(&["g"])),
            ("by beside by_left", beside(&["g"], Some(&["g"]), None)),
            ("by beside by_right", beside(&["g"], None, Some(&["g"]))),
            (
                "by beside by_left and by_right",
                beside(&["g"], Some(&["g"]), Some(&["g"])),
            ),
        ],
    )
}

/// The names of the columns of the two tables: whether the tables hold names that the suffix
/// makes.
#[derive(Debug, Clone, Copy, Default)]
struct Names {
    /// Whether the first table holds `h_right`, the name the suffix gives the second table's `h`.
    suffixed: bool,
}

fn names() -> Choices<Names> {
    Choices::of(
        "names",
        [
            ("k, j, g, h and a column of each", Names::default()),
            ("with h_right in the first table", Names { suffixed: true }),
        ],
    )
}

fn suffixes() -> Choices<Option<&'static str>> {
    Choices::of(
        "suffix",
        [("omitted", None), ("_x", Some("_x")), ("empty", Some(""))],
    )
}

fn coalesces() -> Choices<Option<bool>> {
    Choices::of(
        "coalesce",
        [
            ("omitted", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

#[derive(Default, Clone)]
struct OfNames {
    keys: Vec<(&'static str, Value)>,
    by: By,
    names: Names,
    coalesce: Option<bool>,
    suffix: Option<&'static str>,
    rows: Option<TableRows>,
    sorted: bool,
    engine: Option<Engine>,
}

fn named_tables(names: Names) -> (DataFrame, DataFrame) {
    let (keys, group_of_rows, other) = (integers([1, 2, 3]), group(), integers([10, 20, 30]));
    let mut left = vec![
        ("k", &keys),
        ("j", &keys),
        ("g", &group_of_rows),
        ("h", &group_of_rows),
        ("v", &other),
    ];
    if names.suffixed {
        left.push(("h_right", &other));
    }
    let right = [
        ("k", &keys),
        ("r", &keys),
        ("g", &group_of_rows),
        ("h", &group_of_rows),
        ("w", &other),
    ];
    (table(&left), table(&right))
}

fn names_verdicts() -> Verdicts<Outcome> {
    Grid::<OfNames>::new("asof-names")
        .axis(key_forms(), |point, keys| point.keys = keys.clone())
        .axis(by_names(), |point, by| point.by = *by)
        .axis(names(), |point, names| point.names = *names)
        .axis(coalesces(), |point, given| point.coalesce = *given)
        .axis(suffixes(), |point, given| point.suffix = *given)
        .axis(
            table_rows().keep_unless(|_, rows| {
                (*rows == TableRows::AllNull).then(|| {
                    "the grids of the dtypes cross tables of nulls, which name no column \
                     differently"
                        .to_owned()
                })
            }),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(known_as_sorted(), |point, sorted| point.sorted = *sorted)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let (left, right) = named_tables(point.names);
            let rows = point.rows.unwrap_or(TableRows::AsTheyAre);
            let options = Options {
                by: point.by,
                coalesce: point.coalesce,
                suffix: point.suffix,
                ..Options::default()
            };
            let (left, right) = known_tables(
                shaped(&left, rows),
                shaped(&right, rows),
                point.by,
                point.sorted,
            );
            judged(arguments(&point.keys, &options), left, right, point.engine)
        })
}

// ---------------------------------------------------------------------------
// The order of the rows

/// The keys of one table, in an order, and whether Polars is told they are sorted.
#[derive(Debug, Clone, Copy, Default)]
struct Order {
    values: [Option<i64>; 4],
    flagged: bool,
}

fn orders(name: &'static str) -> Choices<Order> {
    let order = |values| Order {
        values,
        flagged: false,
    };
    let flagged = |values| Order {
        values,
        flagged: true,
    };
    Choices::of(
        name,
        [
            ("sorted", order([Some(1), Some(2), Some(3), Some(5)])),
            ("unsorted", order([Some(3), Some(1), Some(5), Some(2)])),
            ("descending", order([Some(5), Some(3), Some(2), Some(1)])),
            ("nulls first", order([None, Some(1), Some(2), Some(5)])),
            ("nulls last", order([Some(1), Some(2), Some(5), None])),
            ("a null between", order([Some(1), None, Some(2), Some(5)])),
            ("all null", order([None, None, None, None])),
            (
                "unsorted, flagged sorted",
                flagged([Some(3), Some(1), Some(5), Some(2)]),
            ),
        ],
    )
}

/// The keys of `order`, as `Int64`, or as `Float64` where `float` says so.
fn ordered(order: Order, float: bool) -> Series {
    let mut key = if float {
        Series::new(
            "k".into(),
            order.values.map(|value| value.map(|value| value as f64)),
        )
    } else {
        Series::new("k".into(), order.values)
    };
    if order.flagged {
        key.set_sorted_flag(IsSorted::Ascending);
    }
    key
}

/// The `by` column of four rows, in two groups.
fn four_groups(flagged: bool) -> Series {
    let mut by = Series::new("g".into(), [1_i64, 1, 2, 2]);
    if flagged {
        by.set_sorted_flag(IsSorted::Ascending);
    }
    by
}

/// Whether the step gives `by`, and whether Polars is told its column is sorted.
#[derive(Debug, Clone, Copy, Default)]
struct Grouped {
    by: bool,
    flagged: bool,
}

fn grouped_by() -> Choices<Grouped> {
    Choices::of(
        "by",
        [
            (
                "no by",
                Grouped {
                    by: false,
                    flagged: false,
                },
            ),
            (
                "by g",
                Grouped {
                    by: true,
                    flagged: false,
                },
            ),
            (
                "by g, flagged sorted",
                Grouped {
                    by: true,
                    flagged: true,
                },
            ),
        ],
    )
}

fn check() -> Choices<Option<bool>> {
    Choices::of(
        "check_sortedness",
        [("omitted", None), ("false", Some(false))],
    )
}

#[derive(Default, Clone)]
struct OfOrder {
    left: Order,
    right: Order,
    float: bool,
    strategy: Option<&'static str>,
    check: Option<bool>,
    grouped: Grouped,
    engine: Option<Engine>,
}

fn order_verdicts() -> Verdicts<Outcome> {
    Grid::<OfOrder>::new("asof-order")
        .axis(orders("left order"), |point, order| point.left = *order)
        .axis(orders("right order"), |point, order| point.right = *order)
        .axis(
            Choices::of("dtype", [("Int64", false), ("Float64", true)]),
            |point, float| point.float = *float,
        )
        .axis(strategies(), |point, given| point.strategy = *given)
        .axis(check(), |point, given| point.check = *given)
        .axis(grouped_by(), |point, grouped| point.grouped = *grouped)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let numbers = Series::new("n".into(), [10_i64, 20, 30, 40]);
            let groups = four_groups(point.grouped.flagged);
            let left = ordered(point.left, point.float);
            let right = ordered(point.right, point.float);
            let options = Options {
                strategy: point.strategy,
                check_sortedness: point.check,
                by: if point.grouped.by {
                    By::shared(&["g"])
                } else {
                    By::NONE
                },
                ..Options::default()
            };
            judged(
                arguments(&on_k(), &options),
                table(&[("k", &left), ("g", &groups), ("v", &numbers)]),
                table(&[("k", &right), ("g", &groups), ("w", &numbers)]),
                point.engine,
            )
        })
}

// ---------------------------------------------------------------------------
// What differs

/// The rules by which the walk refuses a `tolerance` that Polars takes and reads as another than
/// the one written, on a grid whose axis of dtypes is `dtypes`.
fn known_of_the_keys(dtypes: &'static str) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is(dtypes, "Categorical")
                .is("engine", "in memory")
                .is("by", "no by"),
            "the in-memory engine ignores a numeric `tolerance` beside a `Categorical` key where \
             `by` is not given, and matches as though none were written, where the streaming \
             engine refuses it; the walk refuses it: stricter by design",
        )
        .saying("rule asof-tolerance-fits-the-key"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of(dtypes, ["Decimal("]),
            "Polars reads a numeric `tolerance` beside a `Decimal` key of a scale above 0 in units \
             of its scale, so that `1` is a hundredth beside a scale of 2; the walk refuses it: \
             stricter by design",
        )
        .saying("rule asof-tolerance-is-not-scaled"),
    ]
}

/// The cells of the grid of the pairs where the two keys have no common dtype.
fn keys_of_two_dtypes() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().starts("dtypes", UNEQUAL),
        "Polars refuses two keys of dtypes with no lossless supertype at schema resolution, and \
         the walk does not judge the dtypes of the keys of a join, as for `join`",
    )
    .saying("datatypes of join keys don't match")
}

fn known_of_the_tolerances() -> Vec<Known<Kind>> {
    let negative = |labels: [&'static str; 3]| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("tolerance", labels),
            "Polars takes the absolute value of a negative `tolerance`, so that the join matches \
             as though the sign were not written, and the in-memory engine ignores it beside a \
             `Categorical` key; the walk refuses it: stricter by design",
        )
        .saying("rule asof-tolerance-is-a-distance")
    };
    let mut known = known_of_the_keys("dtype");
    known.extend([
        negative(["integer -1", "integer i64 min", "float -1.5"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("tolerance", ["boolean true", "boolean false"]),
            "Polars reads `True` as a `tolerance` of 1 and `False` as one of 0, and the in-memory \
             engine ignores either beside a `Categorical` key; the walk refuses a Boolean: \
             stricter by design",
        )
        .saying("rule asof-tolerance-is-a-distance"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("tolerance", "duration -1d"),
            "Polars takes the absolute value of a negative duration string, so the join matches as \
             though the sign were not written; the walk refuses it: stricter by design",
        )
        .saying("a `tolerance` is not negative"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("tolerance", "duration of too many days"),
            "the walk refuses an amount that does not fit `Int64` nanoseconds, whatever the unit of \
             the key, as for every duration string: Polars adds up the amounts unchecked, so that \
             beside a key counted in nanoseconds or microseconds such an amount can wrap in a \
             release build and match the wrong rows: stricter by design beside the other keys",
        )
        .saying("Polars holds a `Duration`"),
    ]);
    known
}

fn known_of_the_by_pairs() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().one_of(
                "dtypes",
                [
                    pair_label("Enum", "Enum of other categories"),
                    pair_label("Enum of other categories", "Enum"),
                ],
            ),
            "Polars matches two `Enum` `by` columns of other categories by their stored numbers, \
             which gives wrong rows; the walk does not read the categories, and the builder \
             refuses the step by the schemas of the two tables (#237)",
        )
        .saying("which Polars would match by their stored values"),
    ]
}

/// The streaming engine, by either name the grids give it.
const STREAMING: [&str; 2] = ["streaming", "the one Polars picks"];

/// Whether both tables are known as sorted, as [`known_as_sorted`] labels it.
const KNOWN_SORTED: &str = "both by the by columns";

/// The dtypes of a `by` column that are nested, as part of the labels of the dtypes.
const NESTED: [&str; 3] = ["List(", "Array(", "Struct("];

/// What the walk says of one nested `by` column and Polars does not, and what Polars does of two
/// or more, on tables that it knows as sorted by the `by` columns, on a grid whose axis of dtypes
/// is `dtypes` and whose labels of two `by` columns are `two`.
fn known_of_the_sorted_by(dtypes: &'static str, two: &'static [&'static str]) -> [Known<Kind>; 2] {
    let sorted = move || {
        Pattern::new()
            .is("known as sorted", KNOWN_SORTED)
            .one_of("engine", STREAMING)
            .contains_one_of(dtypes, NESTED)
    };
    [
        Known::new(
            Kind::WalkRefusesOnly,
            sorted(),
            "where the sorted flag of each `DataFrame` alone, ascending with nulls first, marks \
             both tables as sorted by one nested `by` column, which a step can name twice, \
             Polars' streaming engine takes it where both tables have no rows, where both hold \
             nulls alone and where one has no rows and the other holds values, refuses it where \
             one holds nulls alone and the other no rows or values, and panics where both hold \
             values; where `sort` or `set_sorted` of the plan marks both tables as sorted alike, \
             it takes the calls it refuses here; the walk refuses the column whatever the rows \
             and the mark: stricter by design",
        )
        .saying("rule asof-by-column-is-not-nested-alone"),
        Known::new(
            Kind::PolarsPanicked,
            sorted().one_of("by", two),
            "where Polars knows both tables as sorted by two or more `by` columns, one of them a \
             `List`, an `Array` or a `Struct`, its streaming engine panics, `ordering for ... \
             dtype is not supported`, where it compares two values of the nested column, which \
             takes values in both tables, also where the other `by` column holds nulls alone in \
             both; the in-memory engine matches the rows, and the walk allows the call, which \
             Polars is meant to take: a Polars bug candidate (#292)",
        )
        .saying("dtype is not supported"),
    ]
}

fn known_of_the_forms() -> Vec<Known<Kind>> {
    vec![Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new()
            .is("form", "literal without a dtype")
            .one_of("side", ["left_on", "right_on"])
            .one_of("dtype", ["Float64", "String", "Boolean", "Date"]),
        "Polars gives an integer literal without an explicit dtype an integer dtype, which has no \
         lossless supertype with the key of the other side, and refuses the two at schema \
         resolution; the walk does not judge the dtypes of the keys of a join, as for `join`",
    )
    .saying("datatypes of join keys don't match")]
}

/// Why the streaming engine refuses a `by` column that has the name of a key.
const A_BY_COLUMN_OF_THE_NAME_OF_A_KEY: &str = "the streaming engine refuses a `by` column that has the name of a key, with \
     `ColumnNotFoundError` or `DuplicateError`, in two cases: it knows both tables as sorted by the \
     `by` columns, with rows or, for some of these columns, with none; or `by` is the key of both \
     tables, which have no rows and the key as their first column. The in-memory engine takes both: \
     a Polars bug candidate (#292)";

/// The names that `by` and the keys give that their table lacks.
const BY_NAMES_LACKING: [&str; 3] = [
    "by a name no table has",
    "by_left a name the first lacks",
    "by_right a name the second lacks",
];

fn known_of_the_names() -> Vec<Known<Kind>> {
    let by_polars = |pattern: Pattern, said: &'static str, reason: &'static str| {
        Known::new(Kind::PolarsRefusesOnly, pattern, reason).saying(said)
    };
    vec![
        by_polars(
            Pattern::new().is("suffix", "empty"),
            "duplicate: column",
            "the suffix `\"\"` gives a column of the second table the name of one of the first, \
             which Polars refuses at schema resolution; the walk does not judge the names a join \
             gives, as for `join`",
        ),
        by_polars(
            Pattern::new()
                .is("names", "with h_right in the first table")
                .is("suffix", "omitted"),
            "column with name 'h_right' already exists",
            "the suffix gives the second table's `h` the name of a column of the first, which \
             Polars refuses at schema resolution; the walk does not judge the names a join gives, \
             as for `join`",
        ),
        by_polars(
            Pattern::new().one_of("by", BY_NAMES_LACKING),
            "on column: 'zz' is invalid",
            "Polars refuses at schema resolution a `by` column that its table lacks; the walk does \
             not judge the names, as for the keys",
        ),
        by_polars(
            Pattern::new().is("by", "by ^g$"),
            "on column: '^g$' is invalid",
            "a `by` name is read as a name and not as a pattern, and Polars refuses at schema \
             resolution a name that its table lacks; the walk does not judge the names",
        ),
        by_polars(
            Pattern::new()
                .is("by", "by k, the key")
                .one_of("keys", ["on k", "left_on k, right_on k"])
                .is("table", "no rows")
                .is("known as sorted", "neither table")
                .one_of("engine", STREAMING),
            "\"k\" not found",
            A_BY_COLUMN_OF_THE_NAME_OF_A_KEY,
        ),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "by",
                    [
                        "by k, the key",
                        "by g and k",
                        "by_left g, by_right k",
                        "by_left k, by_right g",
                    ],
                )
                .is("known as sorted", KNOWN_SORTED)
                .one_of("engine", STREAMING),
            A_BY_COLUMN_OF_THE_NAME_OF_A_KEY,
        )
        .saying_one_of(&[
            "\"k\" not found",
            "column with name 'k' has more than one occurrence",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("by", ["by no name", "by_left no name, by_right no name"]),
            "the in-memory engine refuses an empty `by` on a table with rows, and the streaming \
             engine ignores it; the walk refuses it whatever the rows and the engine: stricter by \
             design",
        )
        .saying("rule asof-by-is-not-empty"),
    ]
}

/// The orders of a key that Polars does not take as sorted in ascending order, nulls first.
const NOT_IN_ORDER: [&str; 4] = ["unsorted", "descending", "nulls last", "a null between"];

/// [`NOT_IN_ORDER`] and the unsorted key that claims it is sorted.
const NOT_IN_ORDER_OR_FLAGGED: [&str; 5] = [
    "unsorted",
    "descending",
    "nulls last",
    "a null between",
    "unsorted, flagged sorted",
];

fn known_of_the_orders() -> Vec<Known<Kind>> {
    let not_sorted = |pattern: Pattern, reason: &'static str| {
        Known::new(Kind::PolarsRefusesOnly, pattern, reason).saying("is not sorted")
    };
    let in_memory = |side| {
        not_sorted(
            Pattern::new()
                .is("check_sortedness", "omitted")
                .is("engine", "in memory")
                .is("by", "no by")
                .one_of(side, NOT_IN_ORDER),
            "the in-memory engine checks that each key is sorted in ascending order with its nulls \
             first, unless the key claims it is sorted: the data decide it, so the walk allows \
             the step",
        )
    };
    // Which of the keys the streaming engine refuses depends on the order in which it reads the
    // rows and on how many threads Polars has, and it does not refuse every key that is not
    // sorted: each side's line names the cells in which that side is not.
    let streaming = |side| {
        not_sorted(
            Pattern::new()
                .is("check_sortedness", "omitted")
                .one_of("engine", STREAMING)
                .is("by", "no by")
                .one_of(side, NOT_IN_ORDER_OR_FLAGGED),
            "the streaming engine checks the rows it processes, a flagged key among them, and \
             refuses a key that is not sorted, which depends on the data, the engine and how many \
             threads Polars has: the walk allows the step",
        )
    };
    let streaming_by = |side| {
        not_sorted(
            Pattern::new()
                .is("check_sortedness", "omitted")
                .one_of("engine", STREAMING)
                .is("by", "by g, flagged sorted")
                .one_of(side, NOT_IN_ORDER),
            "where the `by` column claims it is sorted, the streaming engine checks the keys as it \
             matches them, and refuses a key that is not sorted in some cells, which depends on \
             the data and how many threads Polars has: the walk allows the step",
        )
    };
    vec![
        in_memory("left order"),
        in_memory("right order"),
        streaming("left order"),
        streaming("right order"),
        streaming_by("left order"),
        streaming_by("right order"),
    ]
}

#[test]
fn an_asof_join_by_keys_of_every_pair_of_dtypes_is_what_polars_says() {
    let mut known = known_of_the_keys("dtypes");
    known.push(keys_of_two_dtypes());
    key_pairs_verdicts().assert_agree(&known, 10_000);
}

#[test]
fn an_asof_join_by_every_dtype_of_key_on_each_table_is_what_polars_says() {
    key_dtypes_verdicts().assert_agree(&known_of_the_keys("dtype"), 10_000);
}

#[test]
fn an_asof_join_within_every_edge_of_a_tolerance_is_what_polars_says() {
    tolerance_verdicts().assert_agree(&known_of_the_tolerances(), 10_000);
}

#[test]
fn an_asof_join_with_each_option_is_what_polars_says() {
    options_verdicts().assert_agree(&[], 1_000);
}

#[test]
fn an_asof_join_matched_by_columns_of_every_pair_of_dtypes_is_what_polars_says() {
    let mut known = known_of_the_by_pairs();
    known.extend(known_of_the_sorted_by(
        "dtypes",
        &["by_left g and h, by_right g and h"],
    ));
    by_pairs_verdicts().assert_agree(&known, 10_000);
}

#[test]
fn an_asof_join_matched_by_columns_of_every_dtype_is_what_polars_says() {
    by_dtypes_verdicts().assert_agree(
        &known_of_the_sorted_by("dtype", &["by g and h", "by h and g"]),
        10_000,
    );
}

#[test]
fn an_asof_join_by_each_form_of_a_key_is_what_polars_says() {
    forms_verdicts().assert_agree(&known_of_the_forms(), 1_000);
}

#[test]
fn an_asof_join_by_each_form_of_its_keys_and_names_is_what_polars_says() {
    names_verdicts().assert_agree(&known_of_the_names(), 10_000);
}

#[test]
fn an_asof_join_of_keys_in_every_order_is_what_polars_says() {
    order_verdicts().assert_agree(&known_of_the_orders(), 1_000);
}
