//! The grids of this file hold to Polars the steps `polars.concat` and `polars.union`, which put
//! the table of the step together with the tables of `items`. They check that the walk and Polars
//! both allow or both refuse the step of each cell, with every word `how` offers.
//!
//! Polars resolves the schema of the tables as the catalogue's words say: the vertical forms take
//! tables of one width, the diagonal forms match columns by name, the relaxed forms cast each table
//! to the supertype of all of them, and the horizontal forms put the columns side by side. The walk
//! refuses, by rules, other column names or orders in `vertical`, two `Decimal` precisions or
//! scales of a column in `vertical` and `diagonal`, a column that does not cast to the supertype in
//! a relaxed form, `strict`, and in an align form tables with no column in common and a column of
//! two tables or more that some table lacks. It leaves every other refusal of Polars to Polars.
//!
//! What the grids cross, each on tables with rows and with none, in Polars' in-memory and streaming
//! engines:
//!
//! - every pair of the dtypes of two tables, in every `how` that reads a dtype;
//! - every triple of a set of dtypes, in every `how` that reads a dtype, for the supertype of a
//!   column in three tables can differ from those of its pairs;
//! - three tables of a `Boolean`, a number and a struct of one field, a cast that two tables do not
//!   give;
//! - three tables of which one lacks the column or has no columns, in the diagonal and the align
//!   forms, for every pair of that set of dtypes in the other two;
//! - two tables with a `Decimal` column inside a list, an array and a struct, of one scale and of
//!   two, in every `how` that reads a dtype;
//! - one to four tables that differ in the names, the order and the number of their columns, and in
//!   their heights, in every `how`;
//! - `rechunk`, `parallel` and `strict` of `concat`, and `strict` of `union`, in every `how`.
//!
//! The grids compare what is allowed and refused. The value tests of the builder hold the rows.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{TableRows, shaped};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::two_tables::{UNEQUAL, dtype_pairs, pair_label, table};
use polars::prelude::{
    Categories, DataFrame, DataType, Engine, FrozenCategories, IntoSeries, NamedFrom, Series,
    StructChunked, TimeUnit,
};
use serde_json::{Value, json};

/// Every refusal of the walk and of Polars answers, and each cell runs its rows.
fn question() -> Question {
    Question::any_refusal().at(Depth::Execution)
}

/// The steps that put several tables together.
fn entries() -> Choices<&'static str> {
    Choices::of(
        "entry",
        [("concat", "polars.concat"), ("union", "polars.union")],
    )
}

/// Every word the catalogue offers for `how`.
fn hows() -> Choices<&'static str> {
    let entry = dageist_catalog::entry("polars.concat").expect("an entry");
    let how = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == "how")
        .expect("a how");
    let dageist_catalog::Kind::Choice(words) = how.kind() else {
        panic!("how is a choice")
    };
    Choices::of("how", words.iter().map(|word| (*word, *word)))
}

/// The words of `how` that put columns side by side, which read no dtype.
fn is_horizontal(how: &str) -> bool {
    how.starts_with("horizontal")
}

/// The words of `how` that read the dtypes of a column.
fn hows_of_dtypes() -> Choices<&'static str> {
    hows().keep_unless(|_, how| {
        is_horizontal(how).then(|| {
            "it puts the columns side by side and reads no dtype; the grid of the schemas holds it"
                .to_owned()
        })
    })
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
    .leave_out(
        "the one Polars picks",
        "Polars picks the streaming engine for a lazy frame",
    )
}

/// The rows of the table of the step, and of the tables of `items`.
fn rows() -> Choices<(TableRows, TableRows)> {
    use TableRows::{AllNull, AsTheyAre, None};
    Choices::of(
        "rows",
        [
            ("rows in each", (AsTheyAre, AsTheyAre)),
            ("no rows in the first", (None, AsTheyAre)),
            ("no rows in the others", (AsTheyAre, None)),
            ("no rows", (None, None)),
            ("every column all null", (AllNull, AllNull)),
        ],
    )
}

fn arguments(tables: usize, how: &str) -> Value {
    let items: Vec<Value> = (1..tables)
        .map(|at| json!({ "table": format!("t{at}") }))
        .collect();
    json!({ "items": { "list": items }, "how": { "choice": how } })
}

/// The cell of `entry` given `arguments`, on the first of `tables` with the others connected as
/// `t1`, `t2` and on.
fn judged(entry: &str, arguments: Value, tables: &[DataFrame], engine: Engine) -> Judged<Outcome> {
    let (first, others) = tables.split_first().expect("the table of the step");
    let mut connections = Connections::new();
    for (at, other) in others.iter().enumerate() {
        connections = connections.table(&format!("t{}", at + 1), other.clone());
    }
    let built = Case::of_step(entry, arguments, first.clone(), connections);
    question().on(engine).judge(built)
}

/// The tables of the columns `c` of `held`, each beside an integer column `k`, with the rows
/// `rows` says.
fn beside_a_key(held: &[&Series], rows: (TableRows, TableRows)) -> Vec<DataFrame> {
    held.iter()
        .enumerate()
        .map(|(at, series)| {
            let key = Series::new("k".into(), [1_i64, 2, 3]);
            let held = table(&[("k", &key), ("c", series)]);
            shaped(&held, if at == 0 { rows.0 } else { rows.1 })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The dtypes of two tables

/// [`dtype_pairs`], with a pair for each arm of the walk's supertypes and casts that a quick run of
/// those pairs does not reach.
fn pairs_of_dtypes() -> Choices<(Series, Series)> {
    let numbers = |dtype: DataType| {
        Series::new("c".into(), [Some(1_i64), None, Some(3)])
            .cast(&dtype)
            .expect("a cast of the rows")
    };
    let structure = |name: &str, field: Series| {
        StructChunked::from_series(name.into(), 3, [field.with_name("x".into())].iter())
            .expect("a field of three rows")
            .into_series()
    };
    let nested = {
        let inner = numbers(DataType::Int64).with_name("z".into());
        let inner = StructChunked::from_series("x".into(), 3, [inner].iter())
            .expect("a field of three rows")
            .into_series();
        structure("c", inner)
    };
    let pairs = [
        (
            "UInt8",
            numbers(DataType::UInt8),
            "UInt32",
            numbers(DataType::UInt32),
        ),
        (
            "UInt32",
            numbers(DataType::UInt32),
            "UInt8",
            numbers(DataType::UInt8),
        ),
        (
            "Float16",
            numbers(DataType::Float16),
            "Float32",
            numbers(DataType::Float32),
        ),
        (
            "Float32",
            numbers(DataType::Float32),
            "Float64",
            numbers(DataType::Float64),
        ),
        (
            "Float16",
            numbers(DataType::Float16),
            "Int16",
            numbers(DataType::Int16),
        ),
        (
            "Float32",
            numbers(DataType::Float32),
            "Int8",
            numbers(DataType::Int8),
        ),
        (
            "Date",
            numbers(DataType::Date),
            "Int32",
            numbers(DataType::Int32),
        ),
        (
            "Struct{x: Boolean}",
            structure(
                "c",
                Series::new("x".into(), [Some(true), None, Some(false)]),
            ),
            "Struct{x: Date}",
            structure("c", numbers(DataType::Date)),
        ),
        (
            "Int64",
            numbers(DataType::Int64),
            "Struct{x: Struct{z}}",
            nested,
        ),
    ];
    pairs.into_iter().fold(
        dtype_pairs("dtypes"),
        |axis, (left, first, right, second)| {
            let label = format!("{}, for an arm of the walk", pair_label(left, right));
            axis.with(label, (first, second))
        },
    )
}

#[derive(Default, Clone)]
struct Pair {
    entry: &'static str,
    pair: Option<(Series, Series)>,
    how: &'static str,
    rows: Option<(TableRows, TableRows)>,
    engine: Option<Engine>,
}

fn pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<Pair>::new("concat-dtypes")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(pairs_of_dtypes(), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(hows_of_dtypes(), |point, how| point.how = how)
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
            let tables = beside_a_key(&[first, second], point.rows.expect("rows"));
            judged(
                point.entry,
                arguments(2, point.how),
                &tables,
                point.engine.expect("an engine"),
            )
        })
}

// ---------------------------------------------------------------------------
// The dtypes of three tables

/// Columns of three rows of the dtypes of the grids of three tables; a column of a scalar dtype but
/// `Null` holds a value, a null and a value.
fn three_dtypes(name: &'static str) -> Choices<Series> {
    let integers = Series::new("c".into(), [Some(1_i64), None, Some(2)]);
    let strings = Series::new("c".into(), [Some("a"), None, Some("b")]);
    let cast = |series: &Series, dtype: DataType| series.cast(&dtype).expect("a cast of the rows");
    let structure = |names: &[&str]| {
        let fields: Vec<Series> = names
            .iter()
            .map(|name| integers.clone().with_name((*name).into()))
            .collect();
        StructChunked::from_series("c".into(), 3, fields.iter())
            .expect("fields of three rows")
            .into_series()
    };
    let lists = |inner: &Series| {
        inner
            .implode()
            .expect("a list")
            .into_series()
            .new_from_index(0, 3)
    };
    let enumeration = FrozenCategories::new(["a", "b"]).expect("distinct categories");
    let held: [(&str, Series); 19] = [
        ("Null", Series::new_null("c".into(), 3)),
        (
            "Boolean",
            Series::new("c".into(), [Some(true), None, Some(false)]),
        ),
        ("Int8", cast(&integers, DataType::Int8)),
        ("Int64", integers.clone()),
        ("Float64", cast(&integers, DataType::Float64)),
        ("Decimal(5, 1)", cast(&integers, DataType::Decimal(5, 1))),
        ("Decimal(12, 1)", cast(&integers, DataType::Decimal(12, 1))),
        ("String", strings.clone()),
        ("Binary", cast(&strings, DataType::Binary)),
        (
            "Categorical",
            cast(&strings, DataType::from_categories(Categories::global())),
        ),
        (
            "Enum",
            cast(&strings, DataType::from_frozen_categories(enumeration)),
        ),
        ("Date", cast(&integers, DataType::Date)),
        ("Time", cast(&integers, DataType::Time)),
        (
            "Datetime",
            cast(&integers, DataType::Datetime(TimeUnit::Microseconds, None)),
        ),
        (
            "Duration",
            cast(&integers, DataType::Duration(TimeUnit::Microseconds)),
        ),
        ("List(Int64)", lists(&integers)),
        ("Struct{x}", structure(&["x"])),
        ("Struct{x, y}", structure(&["x", "y"])),
        ("Struct{z}", structure(&["z"])),
    ];
    let mut axis = Choices::of(name, held);
    for label in [
        "every other dtype, such as an unsigned integer, `Float32` or a temporal dtype of another \
         unit or zone",
        "`Array`, and `List` of another dtype",
    ] {
        axis = axis.leave_out(
            label,
            "the axis is kept small, as the grid of the triples grows with its cube",
        );
    }
    axis
}

#[derive(Default, Clone)]
struct Triple {
    entry: &'static str,
    held: [Option<Series>; 3],
    how: &'static str,
    rows: Option<(TableRows, TableRows)>,
    engine: Option<Engine>,
}

/// The rows of the grids of three tables: a cast that fails does so on a value, and succeeds on a
/// null and on a table with no rows.
fn rows_of_three() -> Choices<(TableRows, TableRows)> {
    use TableRows::{AsTheyAre, None};
    Choices::of(
        "rows",
        [
            ("rows in each", (AsTheyAre, AsTheyAre)),
            ("no rows", (None, None)),
        ],
    )
    .leave_out(
        "no rows in one table, and every column all null",
        "the walk reads no rows, and the two choices kept give a cast a value to fail on and none",
    )
}

fn triples_verdicts() -> Verdicts<Outcome> {
    Grid::<Triple>::new("concat-three-dtypes")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(three_dtypes("first"), |point, series| {
            point.held[0] = Some(series.clone());
        })
        .axis(three_dtypes("second"), |point, series| {
            point.held[1] = Some(series.clone());
        })
        .axis(three_dtypes("third"), |point, series| {
            point.held[2] = Some(series.clone());
        })
        .axis(hows_of_dtypes(), |point, how| point.how = how)
        .axis(rows_of_three(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let held: Vec<&Series> = point.held.iter().flatten().collect();
            let tables = beside_a_key(&held, point.rows.expect("rows"));
            judged(
                point.entry,
                arguments(3, point.how),
                &tables,
                point.engine.expect("an engine"),
            )
        })
}

// ---------------------------------------------------------------------------
// A table that lacks the column, in the diagonal and the align forms

#[derive(Default, Clone)]
struct Lacking {
    entry: &'static str,
    held: [Option<Series>; 2],
    at: usize,
    columns: bool,
    how: &'static str,
    rows: Option<(TableRows, TableRows)>,
    engine: Option<Engine>,
}

fn lacking_verdicts() -> Verdicts<Outcome> {
    Grid::<Lacking>::new("concat-lacking-a-column")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(three_dtypes("first"), |point, series| {
            point.held[0] = Some(series.clone());
        })
        .axis(three_dtypes("second"), |point, series| {
            point.held[1] = Some(series.clone());
        })
        .axis(
            Choices::of(
                "lacking",
                [("the first", 0), ("the second", 1), ("the third", 2)],
            ),
            |point, at| point.at = *at,
        )
        .axis(
            Choices::of("it has", [("the key alone", true), ("no columns", false)]),
            |point, columns| point.columns = *columns,
        )
        .axis(
            hows_of_dtypes().keep_unless(|_, how| {
                how.starts_with("vertical").then(|| {
                    "it takes no table that lacks a column; the grid of the schemas holds it"
                        .to_owned()
                })
            }),
            |point, how| point.how = how,
        )
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let held: Vec<&Series> = point.held.iter().flatten().collect();
            let mut tables = beside_a_key(&held, (TableRows::AsTheyAre, TableRows::AsTheyAre));
            let key = Series::new("k".into(), [1_i64, 2, 3]);
            let lacking = if point.columns {
                table(&[("k", &key)])
            } else {
                DataFrame::empty_with_height(3)
            };
            tables.insert(point.at, lacking);
            let (first, others) = point.rows.expect("rows");
            for (at, held) in tables.iter_mut().enumerate() {
                *held = shaped(held, if at == 0 { first } else { others });
            }
            judged(
                point.entry,
                arguments(3, point.how),
                &tables,
                point.engine.expect("an engine"),
            )
        })
}

// ---------------------------------------------------------------------------
// The names, the order and the number of the columns, and the heights

/// The columns of each table of a cell.
type Shape = &'static [&'static [&'static str]];

fn shapes() -> Choices<Shape> {
    let shapes: [(&str, Shape); 20] = [
        ("one table", &[&["k", "v"]]),
        ("the same", &[&["k", "v"], &["k", "v"]]),
        ("another order", &[&["k", "v"], &["v", "k"]]),
        ("another order of one dtype", &[&["v", "w"], &["w", "v"]]),
        ("another name", &[&["k", "v"], &["k", "w"]]),
        ("other names", &[&["k", "v"], &["x", "y"]]),
        ("a column more", &[&["k", "v"], &["k", "v", "w"]]),
        ("a column fewer", &[&["k", "v"], &["k"]]),
        ("no column in the other", &[&["k", "v"], &[]]),
        ("no column in the first", &[&[], &["k", "v"]]),
        ("no column in either", &[&[], &[]]),
        ("three, the same", &[&["k", "v"], &["k", "v"], &["k", "v"]]),
        (
            "three, the third in another order",
            &[&["k", "v"], &["k", "v"], &["v", "k"]],
        ),
        (
            "three, a column in two of them",
            &[&["k", "v"], &["k", "w"], &["k", "w"]],
        ),
        (
            "three, a column in the first and the third",
            &[&["k", "v"], &["k"], &["k", "v"]],
        ),
        ("three, names apart", &[&["k"], &["v"], &["w"]]),
        ("three, one of no column", &[&["k"], &[], &["v"]]),
        ("three, two of no column", &[&["k", "v"], &[], &[]]),
        ("a name of the form ^...$", &[&["k", "^k$"], &["k", "^k$"]]),
        (
            "four, the same",
            &[&["k", "v"], &["k", "v"], &["k", "v"], &["k", "v"]],
        ),
    ];
    Choices::of("shape", shapes)
}

/// The rows of the tables: three in each, unless a choice says which have fewer.
#[derive(Clone, Copy, Debug)]
enum Heights {
    Three,
    OneInTheOthers,
    NoneInTheOthers,
    NoneInTheFirst,
    NoneAnywhere,
}

fn heights() -> Choices<Heights> {
    Choices::of(
        "heights",
        [
            ("three in each", Heights::Three),
            ("one row in the others", Heights::OneInTheOthers),
            ("no rows in the others", Heights::NoneInTheOthers),
            ("no rows in the first", Heights::NoneInTheFirst),
            ("no rows", Heights::NoneAnywhere),
        ],
    )
}

/// The table of the columns `columns`, `k` integers and every other column strings, of `height`
/// rows.
fn held(columns: &[&str], height: usize) -> DataFrame {
    let series: Vec<(&str, Series)> = columns
        .iter()
        .map(|name| {
            let series = if *name == "k" {
                Series::new((*name).into(), [1_i64, 2, 3])
            } else {
                Series::new((*name).into(), ["a", "b", "c"])
            };
            (*name, series.head(Some(height)))
        })
        .collect();
    let columns: Vec<(&str, &Series)> = series.iter().map(|(name, held)| (*name, held)).collect();
    if columns.is_empty() {
        return DataFrame::empty_with_height(height);
    }
    table(&columns)
}

fn of_shape(shape: Shape, heights: Heights) -> Vec<DataFrame> {
    shape
        .iter()
        .enumerate()
        .map(|(at, columns)| {
            let height = match (heights, at == 0) {
                (Heights::NoneAnywhere | Heights::NoneInTheFirst, true)
                | (Heights::NoneAnywhere | Heights::NoneInTheOthers, false) => 0,
                (Heights::OneInTheOthers, false) => 1,
                _ => 3,
            };
            held(columns, height)
        })
        .collect()
}

#[derive(Default, Clone)]
struct Shaped {
    entry: &'static str,
    shape: Shape,
    heights: Option<Heights>,
    how: &'static str,
    engine: Option<Engine>,
}

fn schemas_verdicts() -> Verdicts<Outcome> {
    Grid::<Shaped>::new("concat-schemas")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(shapes(), |point, shape| point.shape = shape)
        .axis(heights(), |point, heights| point.heights = Some(*heights))
        .axis(hows(), |point, how| point.how = how)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                point.entry,
                arguments(point.shape.len(), point.how),
                &of_shape(point.shape, point.heights.expect("heights")),
                point.engine.expect("an engine"),
            )
        })
}

// ---------------------------------------------------------------------------
// The options

#[derive(Default, Clone)]
struct Options {
    entry: &'static str,
    /// `rechunk`, `parallel` and `strict`, where the call gives them.
    given: [Option<bool>; 3],
    shape: Shape,
    heights: Option<Heights>,
    how: &'static str,
    engine: Option<Engine>,
}

/// A Boolean option left out, `True` or `False`.
fn option(name: &'static str) -> Choices<Option<bool>> {
    Choices::of(
        name,
        [
            ("omitted", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

/// The tables of the grids of the options: one, two of the same columns, and two apart.
fn shapes_of_the_options() -> Choices<Shape> {
    let shapes: [(&str, Shape); 3] = [
        ("one table", &[&["k", "v"]]),
        ("the same columns", &[&["k", "v"], &["k", "v"]]),
        ("columns apart", &[&["k"], &["v"]]),
    ];
    Choices::of("shape", shapes)
}

/// The cell of a grid of the options.
fn judged_options(point: &Options) -> Judged<Outcome> {
    let mut given = arguments(point.shape.len(), point.how);
    for (name, value) in ["rechunk", "parallel", "strict"].iter().zip(point.given) {
        if let Some(value) = value {
            given[*name] = json!({ "boolean": value });
        }
    }
    judged(
        point.entry,
        given,
        &of_shape(point.shape, point.heights.expect("heights")),
        point.engine.expect("an engine"),
    )
}

/// The options of `concat`, which takes `rechunk` and `parallel` besides `strict`.
fn concat_options_verdicts() -> Verdicts<Outcome> {
    Grid::<Options>::new("concat-options")
        .axis(option("rechunk"), |point, given| point.given[0] = *given)
        .axis(option("parallel"), |point, given| point.given[1] = *given)
        .axis(option("strict"), |point, given| point.given[2] = *given)
        .axis(shapes_of_the_options(), |point, shape| point.shape = shape)
        .axis(heights(), |point, heights| point.heights = Some(*heights))
        .axis(hows(), |point, how| point.how = how)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged_options(&Options {
                entry: "polars.concat",
                ..point.clone()
            })
        })
}

/// The one option of `union`.
fn union_options_verdicts() -> Verdicts<Outcome> {
    Grid::<Options>::new("union-options")
        .axis(option("strict"), |point, given| point.given[2] = *given)
        .axis(shapes_of_the_options(), |point, shape| point.shape = shape)
        .axis(heights(), |point, heights| point.heights = Some(*heights))
        .axis(hows(), |point, how| point.how = how)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged_options(&Options {
                entry: "polars.union",
                ..point.clone()
            })
        })
}

/// The words of `how` that take the columns as they are.
const AS_THEY_ARE: [&str; 2] = ["vertical", "diagonal"];

/// The words of `how` that cast each column to its supertype.
const RELAXED: [&str; 2] = ["vertical_relaxed", "diagonal_relaxed"];

/// The words of `how` that align the rows by the columns every table has.
const ALIGN: [&str; 5] = [
    "align",
    "align_full",
    "align_inner",
    "align_left",
    "align_right",
];

/// The cells Polars refuses because the dtypes of a key of an alignment differ, under `pattern`.
fn keys_of_two_dtypes(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.one_of("how", ALIGN),
        "Polars refuses a join of a key of two dtypes that it does not cast to one another, at \
         schema resolution, and the walk leaves the dtypes of the keys of an alignment to Polars",
    )
    .saying("datatypes of join keys don't match")
}

/// The cells the walk refuses for a column of two tables that some table lacks, under `pattern`.
fn a_column_is_no_key(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.one_of("how", ALIGN),
        "stricter by design: Polars joins the tables on the columns every table has, and keeps of \
         a column that two of the three tables have the values of the earlier one alone, with no \
         error (a Polars bug candidate, #292)",
    )
    .saying("align-shared-columns-are-keys")
}

/// The cells Polars refuses because the dtypes of a column differ, under `pattern`.
fn dtypes_differ(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.one_of("how", AS_THEY_ARE),
        "Polars refuses these two dtypes of one column in `vertical` and `diagonal` at schema \
         resolution, and the walk leaves the schemas to Polars",
    )
    .saying("should all have the same schema")
}

/// The cells Polars refuses because it finds no supertype of a column, under `pattern`.
fn no_supertype(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.one_of("how", RELAXED),
        "Polars refuses a column of dtypes with no supertype in the relaxed forms at schema \
         resolution, and the walk leaves the supertypes that Polars does not find to Polars",
    )
    .saying("failed to determine supertype")
}

/// Whether the two dtypes are a `Categorical` or an `Enum` each, of other categories, at the same
/// depth of lists and arrays. The walk refuses such a column by `categories-are-the-same`, so no
/// line of [`no_supertype`] on a pair names a cell that holds two of them.
fn of_other_categories(first: &DataType, second: &DataType) -> bool {
    match (first, second) {
        (DataType::List(first), DataType::List(second))
        | (DataType::Array(first, _), DataType::Array(second, _)) => {
            of_other_categories(first, second)
        }
        (
            DataType::Categorical(..) | DataType::Enum(..),
            DataType::Categorical(..) | DataType::Enum(..),
        ) => first != second,
        _ => false,
    }
}

/// The pairs of unequal dtypes that [`no_supertype`] may name.
fn unequal_pairs_of_one_set_of_categories() -> Pattern {
    let pairs = pairs_of_dtypes();
    let labels = pairs
        .iter()
        .filter(|(label, (first, second))| {
            label.starts_with(UNEQUAL) && !of_other_categories(first.dtype(), second.dtype())
        })
        .map(|(label, _)| label);
    Pattern::new().one_of("dtypes", labels)
}

/// The words of Polars' refusal of a supertype where one of the two dtypes it names is a dtype of
/// [`three_dtypes`] other than `Categorical` and `Enum`: it names the first two that have none, so
/// a refusal of a `Categorical` and an `Enum` holds none of these.
const OF_ANOTHER_DTYPE: [&str; 39] = [
    "supertype of binary",
    "supertype of bool",
    "supertype of date",
    "supertype of decimal[",
    "supertype of duration[",
    "supertype of f64",
    "supertype of i64",
    "supertype of i8",
    "supertype of list[",
    "supertype of null",
    "supertype of str",
    "supertype of struct[",
    "supertype of time",
    "supertype of cat and binary",
    "supertype of cat and bool",
    "supertype of cat and date",
    "supertype of cat and decimal[",
    "supertype of cat and duration[",
    "supertype of cat and f64",
    "supertype of cat and i64",
    "supertype of cat and i8",
    "supertype of cat and list[",
    "supertype of cat and null",
    "supertype of cat and str",
    "supertype of cat and struct[",
    "supertype of cat and time",
    "supertype of enum and binary",
    "supertype of enum and bool",
    "supertype of enum and date",
    "supertype of enum and decimal[",
    "supertype of enum and duration[",
    "supertype of enum and f64",
    "supertype of enum and i64",
    "supertype of enum and i8",
    "supertype of enum and list[",
    "supertype of enum and null",
    "supertype of enum and str",
    "supertype of enum and struct[",
    "supertype of enum and time",
];

/// The cells the walk refuses for a column that does not cast, where Polars allows them because no
/// value is cast, under `pattern`.
fn no_value_is_cast(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.one_of("how", RELAXED),
        "stricter by design: the rule refuses a column that does not cast to the supertype \
         whatever its values, and Polars fails only where it casts a value, so that it takes a \
         table with no rows or with nulls alone in that column",
    )
    .saying("concat-casts-to-the-supertype")
}

/// The cells the walk refuses for two `Decimal` dtypes of a column, under `pattern`.
fn decimals_of_two_dtypes(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern.one_of("how", AS_THEY_ARE),
        "stricter by design: the rule refuses two precisions or scales of a `Decimal` column in \
         `vertical` and `diagonal`, in either order. Polars casts a later column to the dtype of \
         the first table that has it, with no error, and changes a value where that dtype cannot \
         hold it, such as by rounding off a digit past its scale (a Polars bug candidate, #292)",
    )
    .saying("concat-decimals-are-one-dtype")
}

#[test]
fn a_concat_of_every_pair_of_dtypes_is_what_polars_says() {
    let unequal = || Pattern::new().starts("dtypes", UNEQUAL);
    pairs_verdicts().assert_agree(
        &[
            dtypes_differ(unequal()),
            no_supertype(unequal_pairs_of_one_set_of_categories()),
            keys_of_two_dtypes(unequal()),
            no_value_is_cast(unequal().one_of(
                "rows",
                [
                    "no rows in the first",
                    "no rows in the others",
                    "no rows",
                    "every column all null",
                ],
            )),
            decimals_of_two_dtypes(unequal()),
        ],
        5_000,
    );
}

#[test]
fn a_concat_of_three_dtypes_is_what_polars_says() {
    triples_verdicts().assert_agree(
        &[
            dtypes_differ(Pattern::new()),
            no_supertype(Pattern::new()).saying_one_of(&OF_ANOTHER_DTYPE),
            keys_of_two_dtypes(Pattern::new()),
            no_value_is_cast(Pattern::new().is("rows", "no rows")),
            decimals_of_two_dtypes(Pattern::new()),
        ],
        5_000,
    );
}

#[test]
fn a_concat_of_tables_that_lack_a_column_is_what_polars_says() {
    lacking_verdicts().assert_agree(
        &[
            dtypes_differ(Pattern::new()),
            no_supertype(Pattern::new()).saying_one_of(&OF_ANOTHER_DTYPE),
            decimals_of_two_dtypes(Pattern::new()),
            a_column_is_no_key(Pattern::new().is("it has", "the key alone")),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("how", "diagonal")
                    .is("second", "Null")
                    .is("lacking", "the third")
                    .is("it has", "the key alone")
                    .is("rows", "no rows in the first")
                    .is("engine", "in memory"),
                "the grid asks for a `head` of the result. Under it, where the first table, with a \
                 column of another dtype, has no rows, the in-memory engine gives the column the \
                 `Null` dtype of the second table \
                 and then refuses the third, which fills it with nulls of the dtype that the \
                 schema says. A collect of the whole result takes the tables (a Polars bug \
                 candidate, #292)",
            )
            .saying("is incompatible with expected type Null"),
            no_value_is_cast(Pattern::new().one_of(
                "rows",
                [
                    "no rows in the first",
                    "no rows in the others",
                    "no rows",
                    "every column all null",
                ],
            )),
        ],
        1_000,
    );
}

// ---------------------------------------------------------------------------
// A `Decimal` column inside another dtype

/// What holds the `Decimal` values of a column.
#[derive(Clone, Copy, Debug, Default)]
enum Around {
    #[default]
    List,
    Array,
    Field,
    ListOfField,
}

/// A column of three rows whose `Decimal` values of the scale `scale` stand inside `around`.
fn decimals_inside(around: Around, scale: usize) -> Series {
    let integers = Series::new("c".into(), [Some(1_i64), None, Some(2)]);
    let dtype = DataType::Decimal(5, scale);
    let decimals = integers.cast(&dtype).expect("a cast of the rows");
    let listed = |inner: &Series| {
        inner
            .implode()
            .expect("a list")
            .into_series()
            .new_from_index(0, 3)
    };
    let field = || {
        let field = decimals.clone().with_name("x".into());
        StructChunked::from_series("c".into(), 3, [field].iter())
            .expect("a field of three rows")
            .into_series()
    };
    match around {
        Around::List => listed(&decimals),
        Around::Array => listed(&decimals)
            .cast(&DataType::Array(Box::new(dtype.clone()), 3))
            .expect("lists of three"),
        Around::Field => field(),
        Around::ListOfField => listed(&field()),
    }
}

/// The rows of the grid of the nested `Decimal` columns, with rows and with none.
fn rows_of_nested() -> Choices<(TableRows, TableRows)> {
    use TableRows::{AsTheyAre, None};
    Choices::of(
        "rows",
        [
            ("rows in each", (AsTheyAre, AsTheyAre)),
            ("no rows", (None, None)),
        ],
    )
    .leave_out(
        "no rows in one table, and every column all null",
        "the rule of the `Decimal` columns reads no rows. A full run of the grid of the pairs \
         crosses these for `List` and `Array` columns of two scales, and no grid crosses them for \
         a field of a `Struct`",
    )
}

#[derive(Default, Clone)]
struct Nested {
    entry: &'static str,
    around: Around,
    scales: (usize, usize),
    how: &'static str,
    rows: Option<(TableRows, TableRows)>,
    engine: Option<Engine>,
}

fn nested_verdicts() -> Verdicts<Outcome> {
    Grid::<Nested>::new("concat-nested-decimals")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(
            Choices::of(
                "inside",
                [
                    ("a `List`", Around::List),
                    ("an `Array`", Around::Array),
                    ("a field of a `Struct`", Around::Field),
                    ("a field of a `List` of `Struct`", Around::ListOfField),
                ],
            )
            .leave_out(
                "a column of its own",
                "the grid of the pairs crosses two `Decimal` columns as they are",
            ),
            |point, around| point.around = *around,
        )
        .axis(
            Choices::of(
                "scales",
                [
                    ("0 then 1", (0, 1)),
                    ("1 then 0", (1, 0)),
                    ("1 in both", (1, 1)),
                ],
            ),
            |point, scales| point.scales = *scales,
        )
        .axis(hows_of_dtypes(), |point, how| point.how = how)
        .axis(rows_of_nested(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let (first, second) = point.scales;
            let held = [
                decimals_inside(point.around, first),
                decimals_inside(point.around, second),
            ];
            let tables = beside_a_key(&[&held[0], &held[1]], point.rows.expect("rows"));
            judged(
                point.entry,
                arguments(2, point.how),
                &tables,
                point.engine.expect("an engine"),
            )
        })
}

#[test]
fn a_concat_of_decimals_inside_another_dtype_is_what_polars_says() {
    nested_verdicts().assert_agree(
        &[
            decimals_of_two_dtypes(Pattern::new()),
            keys_of_two_dtypes(Pattern::new()),
        ],
        150,
    );
}

// ---------------------------------------------------------------------------
// A cast that three tables give and two do not

#[derive(Default, Clone)]
struct Through {
    entry: &'static str,
    how: &'static str,
    rows: Option<(TableRows, TableRows)>,
    engine: Option<Engine>,
}

/// The tables of a `Boolean`, an `Int64` and a struct of one `Decimal` field. The supertype of the
/// first two is `Int64`, and that of the three the struct. Polars casts the `Boolean` to it as to
/// its field, which fails on a value.
fn through_verdicts() -> Verdicts<Outcome> {
    Grid::<Through>::new("concat-casts-through-three")
        .axis(entries(), |point, entry| point.entry = entry)
        .axis(hows_of_dtypes(), |point, how| point.how = how)
        .axis(rows_of_three(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let numbers = Series::new("c".into(), [Some(1_i64), None, Some(2)]);
            let field = numbers
                .cast(&DataType::Decimal(5, 1))
                .expect("a cast of the rows")
                .with_name("x".into());
            let structure = StructChunked::from_series("c".into(), 3, [field].iter())
                .expect("a field of three rows")
                .into_series();
            let booleans = Series::new("c".into(), [Some(true), None, Some(false)]);
            let tables = beside_a_key(
                &[&booleans, &numbers, &structure],
                point.rows.expect("rows"),
            );
            judged(
                point.entry,
                arguments(3, point.how),
                &tables,
                point.engine.expect("an engine"),
            )
        })
}

#[test]
fn a_concat_of_a_boolean_a_number_and_a_struct_is_what_polars_says() {
    through_verdicts().assert_agree(
        &[
            dtypes_differ(Pattern::new()),
            keys_of_two_dtypes(Pattern::new()),
            no_value_is_cast(Pattern::new().is("rows", "no rows")),
        ],
        16,
    );
}

/// The words of `how` that put the columns side by side.
const HORIZONTAL: [&str; 2] = ["horizontal", "horizontal_extend"];

/// The cells Polars refuses for a column name that two tables have, side by side.
fn a_name_stands_twice(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.one_of("how", HORIZONTAL),
        "Polars refuses a column name of two tables put side by side at schema resolution, and \
         the walk leaves the names of the horizontal forms to Polars",
    )
    .saying("has more than one occurrence")
}

/// The cells Polars refuses for other names or another width in `vertical_relaxed`.
fn relaxed_schemas_differ(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.is("how", "vertical_relaxed"),
        "Polars refuses tables of other column names or another number of columns in \
         `vertical_relaxed` at schema resolution, and the walk leaves them to Polars",
    )
    .saying_one_of(&["schema lengths differ", "schema names differ"])
}

/// The cells Polars refuses for two heights side by side, in the shapes of `pattern`.
fn heights_differ(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.is("how", "horizontal").one_of(
            "heights",
            [
                "one row in the others",
                "no rows in the others",
                "no rows in the first",
            ],
        ),
        "the rows decide, which the walk does not read. Side by side, `horizontal` refuses a \
         shorter table that has columns. One with rows and no column is refused too, except that \
         the streaming engine takes it where it has a single row",
    )
    .saying("lengths don't match")
}

#[test]
fn a_concat_of_each_pair_of_schemas_is_what_polars_says() {
    let of_other_names = [
        "other names",
        "no column in the other",
        "no column in the first",
        "three, names apart",
        "three, one of no column",
        "three, two of no column",
    ];
    schemas_verdicts().assert_agree(
        &[
            a_name_stands_twice(Pattern::new()),
            relaxed_schemas_differ(Pattern::new()),
            a_column_is_no_key(Pattern::new().one_of(
                "shape",
                [
                    "three, a column in two of them",
                    "three, a column in the first and the third",
                ],
            )),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("how", ALIGN)
                    .is("shape", "a name of the form ^...$"),
                "Polars reads a key named as the form `^...$` as a pattern, as Python's join of \
                 that name does, so that the key `^k$` stands for `k` a second time, which Polars \
                 refuses at schema resolution; the walk reads names as they are written",
            )
            .saying("joining with repeated key names"),
            heights_differ(Pattern::new().one_of("shape", of_other_names)),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .is("how", "horizontal")
                    .is("shape", "no column in either")
                    .is("heights", "one row in the others")
                    .is("engine", "in memory"),
                "the rows decide, which the walk does not read: of two tables with no column, the \
                 in-memory engine refuses a shorter one of one row, which the streaming engine \
                 takes (a Polars bug candidate, #292)",
            )
            .saying("lengths don't match"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .is("how", "vertical")
                    .is("engine", "in memory")
                    .one_of(
                        "heights",
                        ["no rows in the others", "no rows in the first", "no rows"],
                    )
                    .one_of(
                        "shape",
                        [
                            "another name",
                            "another order of one dtype",
                            "three, a column in two of them",
                        ],
                    ),
                "stricter by design: the grid asks for a `head` of the result. Under it the \
                 in-memory engine takes other column names of one dtype where the tables that give \
                 its rows have the same names, as where one table alone has rows. The streaming \
                 engine refuses the step, and so does a collect of the whole result (a Polars \
                 bug candidate, #292)",
            )
            .saying("vertical-concat-columns-match"),
        ],
        500,
    );
}

/// What the walk and Polars say of the options, of either step.
fn known_of_the_options() -> [Known<Kind>; 4] {
    [
        heights_differ(Pattern::new().is("shape", "columns apart")),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("strict", ["true", "false"]),
            "stricter by design: the catalogue omits `strict`, which Polars deprecates and takes \
             in these cells, with a warning or with no notice",
        )
        .saying("concat-takes-no-strict"),
        a_name_stands_twice(Pattern::new().is("shape", "the same columns")),
        relaxed_schemas_differ(Pattern::new().is("shape", "columns apart")),
    ]
}

#[test]
fn a_concat_with_each_option_is_what_polars_says() {
    concat_options_verdicts().assert_agree(&known_of_the_options(), 100);
}

#[test]
fn a_union_with_each_option_is_what_polars_says() {
    union_options_verdicts().assert_agree(&known_of_the_options(), 50);
}
