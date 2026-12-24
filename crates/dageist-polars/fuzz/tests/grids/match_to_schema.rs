//! The grids of this file hold to Polars the step `LazyFrame.match_to_schema`. They check that the
//! walk and Polars both allow or both refuse the step of each cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` and the binding of the release
//! read: a mapping becomes a `Schema`, so that a name stands once, and a policy given as a word
//! is given for every column of it. What Polars does, as `dsl_to_ir` reads: a table whose columns,
//! their order and their dtypes are those of the schema is given back. Otherwise each column of the
//! schema is taken in its order: a column of the table of another dtype is cast where the cast
//! policy takes the pair, and refused at once where it does not; a column the table lacks is
//! inserted or collected. After them the collected columns are refused, and then the columns of the
//! table the schema lacks where `extra_columns` is `raise`.
//!
//! What the grids cross:
//!
//! - a column of every dtype of the world, and of datetimes in time zones other than UTC, of
//!   `Etc/UTC` among them, and of lists of lists, matched to every dtype word a document writes and
//!   to words the casts read apart, with `integer_cast` and `float_cast` each unset, `forbid` and
//!   `upcast`, on three rows with a null among them, no rows and every column all null, in each of
//!   Polars' engines;
//! - each shape of the schema beside a table of two columns and beside a table of none, with
//!   `missing_columns` and `extra_columns` each unset and each of their words, the two policies on
//!   struct fields unset and set, on the same tables and in each of Polars' engines;
//! - a column the table lacks, inserted with every dtype word.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: what a document
//! cannot write, a policy for one column and an expression for a missing column.
//!
//! The grids compare what is allowed and refused. The value tests of the builder hold the columns,
//! their order and their values.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Judged, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes::{TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::doc::{choice, columns, dtype};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Outcome, Question};
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::{Column, World, dtypes_without_a_class, name_of};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoSeries, ListChunked, NamedFrom, PlSmallStr, Series, TimeUnit,
    TimeZone,
};
use serde_json::{Map, Value, json};

const MATCH: &str = "LazyFrame.match_to_schema";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, and a step that the
/// walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true)
}

/// The dtype word a document writes for `dtype`, where it writes one.
fn word_of(dtype: &DataType) -> Option<String> {
    dageist_engine_contract::DocumentDtype::new(
        from_polars_dtype(dtype),
        dageist_polars_fuzz::asked_policy(),
    )
    .ok()
    .map(|word| word.to_string())
}

fn zoned(unit: TimeUnit, zone: &str) -> DataType {
    DataType::Datetime(
        unit,
        TimeZone::opt_try_new(Some(zone)).expect("a zone Polars knows"),
    )
}

fn list(inner: DataType) -> DataType {
    DataType::List(Box::new(inner))
}

/// The dtypes beside those of the world that the cast policy reads apart: time zones other than
/// UTC, `Etc/UTC` among them, which Polars does not take for UTC, and lists of other inner dtypes
/// and depths.
fn dtypes_the_casts_read_apart() -> Vec<(String, DataType)> {
    vec![
        (
            "Datetime(us, Asia/Tokyo)".to_owned(),
            zoned(TimeUnit::Microseconds, "Asia/Tokyo"),
        ),
        (
            "Datetime(ms, Asia/Tokyo)".to_owned(),
            zoned(TimeUnit::Milliseconds, "Asia/Tokyo"),
        ),
        (
            "Datetime(us, Etc/UTC)".to_owned(),
            zoned(TimeUnit::Microseconds, "Etc/UTC"),
        ),
        ("List(List(Int8))".to_owned(), list(list(DataType::Int8))),
        ("List(List(Int64))".to_owned(), list(list(DataType::Int64))),
    ]
}

/// A column of `dtype`, named for `label`: one value, a null and another.
fn column_of(label: &str, dtype: &DataType) -> Column {
    Column {
        label: label.to_owned(),
        name: name_of(label),
        dtype: dtype.clone(),
        class: Representative::of(&from_polars_dtype(dtype)),
    }
}

/// The table of the one column: that of the world, or the three rows of a dtype of this file.
fn table_of(column: &Column) -> DataFrame {
    let world = World::get().frame();
    if world.column(&column.name).is_ok() {
        return world
            .select([column.name.as_str()])
            .expect("the world holds the column");
    }
    // Each integer is put in as many lists as the dtype nests, and the column is cast to it.
    let name: PlSmallStr = column.name.as_str().into();
    let mut rows = [Some(1_i64), None, Some(3)]
        .map(|row| row.map(|row| Series::new(PlSmallStr::EMPTY, [row])));
    for _ in 1..column.depth() {
        rows = rows.map(|row| row.map(|row| ListChunked::from_iter([Some(row)]).into_series()));
    }
    let values = if column.depth() == 0 {
        Series::new(name, [Some(1_i64), None, Some(3)])
    } else {
        ListChunked::from_iter(rows).into_series().with_name(name)
    };
    let values = values
        .cast(&column.dtype)
        .unwrap_or_else(|error| panic!("no column of {}: {error}", column.label));
    DataFrame::new(3, vec![values.into()]).expect("a table of one column")
}

/// The columns a table of one column holds: every column of the world, and those of the dtypes the
/// cast policy reads apart.
fn receivers() -> Choices<Column> {
    let mut axis = World::get().columns("column");
    for (label, dtype) in dtypes_the_casts_read_apart() {
        axis = axis.with(label.clone(), column_of(&label, &dtype));
    }
    axis
}

/// Every dtype word the schema of a cell gives a column, each labelled.
fn words() -> Vec<(String, String)> {
    let mut dtypes: Vec<(String, DataType)> = Representative::MEASURED
        .into_iter()
        .map(|class| (class.name().to_owned(), polars_example_dtype(class)))
        .collect();
    dtypes.extend(dtypes_without_a_class());
    dtypes.extend(dtypes_the_casts_read_apart());
    for inner in [
        DataType::Int8,
        DataType::Int32,
        DataType::UInt64,
        DataType::Float32,
        DataType::Float64,
        DataType::Null,
        DataType::Datetime(TimeUnit::Milliseconds, None),
        DataType::Datetime(TimeUnit::Microseconds, Some(TimeZone::UTC)),
        DataType::Duration(TimeUnit::Milliseconds),
    ] {
        let dtype = list(inner);
        dtypes.push((format!("{dtype}"), dtype));
    }
    // A struct, an array and a decimal have no word, which the document dtype refuses.
    dtypes
        .into_iter()
        .filter_map(|(label, dtype)| word_of(&dtype).map(|word| (label, word)))
        .collect()
}

fn targets() -> Choices<String> {
    let mut axis = Choices::new("target");
    for (label, word) in words() {
        axis = axis.with(label, word);
    }
    axis.leave_out(
        "an array, a struct, a decimal, a binary, a categorical or an enum",
        "a document holds no word for the dtype, so no schema gives a column it",
    )
}

fn casts(name: &'static str) -> Choices<Option<&'static str>> {
    Choices::of(
        name,
        [
            ("unset", None),
            ("forbid", Some("forbid")),
            ("upcast", Some("upcast")),
        ],
    )
    .leave_out(
        "a policy for one column",
        "a step gives each policy one word, for every column",
    )
}

/// The pair of the schema that gives the column `name` the dtype `word`.
fn pair(name: &str, word: &str) -> Value {
    json!([columns(&[name]), dtype(word)])
}

fn judged(
    arguments: Map<String, Value>,
    working: DataFrame,
    engine: Option<Engine>,
) -> Judged<Outcome> {
    let built = Case::of_step(MATCH, Value::Object(arguments), working, Connections::new());
    question().on(engine.unwrap_or(Engine::Auto)).judge(built)
}

/// Sets `parameter` to the word `word`, or leaves it to its default.
fn set_word(arguments: &mut Map<String, Value>, parameter: &str, word: Option<&str>) {
    if let Some(word) = word {
        arguments.insert(parameter.to_owned(), choice(word));
    }
}

// ---------------------------------------------------------------------------
// The casts

#[derive(Default, Clone)]
struct OfCasts {
    column: Option<Column>,
    target: Option<String>,
    integer_cast: Option<&'static str>,
    float_cast: Option<&'static str>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_casts(point: &OfCasts) -> Judged<Outcome> {
    let column = point.column.as_ref().expect("a column");
    let target = point.target.as_ref().expect("a dtype");
    let table = table_of(column);
    let mut arguments = Map::new();
    arguments.insert(
        "schema".to_owned(),
        json!({ "pairs": [pair(&column.name, target)] }),
    );
    set_word(&mut arguments, "integer_cast", point.integer_cast);
    set_word(&mut arguments, "float_cast", point.float_cast);
    judged(
        arguments,
        shaped(&table, point.rows.unwrap_or(TableRows::AsTheyAre)),
        point.engine,
    )
}

fn casts_verdicts() -> Verdicts<Outcome> {
    Grid::<OfCasts>::new("match-to-schema-casts")
        .axis(receivers(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(casts("integer_cast"), |point, word| {
            point.integer_cast = *word;
        })
        .axis(casts("float_cast"), |point, word| point.float_cast = *word)
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_casts)
}

#[test]
fn every_cast_of_match_to_schema_is_what_polars_says() {
    casts_verdicts().assert_agree(&[], 100_000);
}

// ---------------------------------------------------------------------------
// The columns of the schema

/// The pairs of a schema, each a column and its dtype word.
type Pairs = &'static [(&'static str, &'static str)];

/// The shapes of the schema beside a table of `a`, `Int64`, and `b`, `String`.
fn shapes() -> Choices<Pairs> {
    Choices::of(
        "schema",
        [
            (
                "the columns of the table",
                &[("a", "Int64"), ("b", "String")] as Pairs,
            ),
            ("in another order", &[("b", "String"), ("a", "Int64")]),
            ("without the first column", &[("b", "String")]),
            ("without the last column", &[("a", "Int64")]),
            ("of no column", &[]),
            (
                "with a column the table lacks, last",
                &[("a", "Int64"), ("b", "String"), ("c", "Int64")],
            ),
            (
                "with a column the table lacks, first",
                &[("c", "Int64"), ("a", "Int64"), ("b", "String")],
            ),
            (
                "with two columns the table lacks",
                &[
                    ("a", "Int64"),
                    ("c", "Int64"),
                    ("b", "String"),
                    ("d", "Date"),
                ],
            ),
            ("of a column the table lacks alone", &[("c", "Int64")]),
            (
                "with a column the table lacks and without one of the table",
                &[("a", "Int64"), ("c", "Int64")],
            ),
            (
                "with a dtype the casts refuse",
                &[("a", "String"), ("b", "String")],
            ),
            (
                "with a column the table lacks before a dtype the casts refuse",
                &[("c", "Int64"), ("a", "Int64"), ("b", "Int64")],
            ),
            (
                "with a dtype the casts refuse and without a column of the table",
                &[("a", "String")],
            ),
            (
                "with a column given twice with one dtype",
                &[("a", "Int64"), ("b", "String"), ("a", "Int64")],
            ),
            (
                "with a column given a refused dtype and then its own",
                &[("a", "String"), ("b", "String"), ("a", "Int64")],
            ),
            (
                "with a column given its own dtype and then a refused one",
                &[("a", "Int64"), ("b", "String"), ("a", "String")],
            ),
            (
                "with a column of a name Polars reads as a pattern",
                &[("a", "Int64"), ("b", "String"), ("^a$", "Int64")],
            ),
            (
                "with a column of the name of the wildcard",
                &[("a", "Int64"), ("b", "String"), ("*", "Int64")],
            ),
        ],
    )
}

fn policy(name: &'static str, words: &[&'static str]) -> Choices<Option<&'static str>> {
    let mut axis = Choices::new(name).with("unset", None);
    for word in words {
        axis = axis.with(*word, Some(*word));
    }
    axis
}

#[derive(Default, Clone)]
struct OfColumns {
    schema: Option<Pairs>,
    no_columns: bool,
    missing: Option<&'static str>,
    extra: Option<&'static str>,
    struct_fields: bool,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn two_columns() -> DataFrame {
    DataFrame::new(
        3,
        vec![
            Series::new("a".into(), [Some(1_i64), None, Some(3)]).into(),
            Series::new("b".into(), [Some("x"), None, Some("y")]).into(),
        ],
    )
    .expect("columns of one height")
}

fn judged_columns(point: &OfColumns) -> Judged<Outcome> {
    let pairs: Vec<Value> = point
        .schema
        .expect("a schema")
        .iter()
        .map(|(name, word)| pair(name, word))
        .collect();
    let mut arguments = Map::new();
    arguments.insert("schema".to_owned(), json!({ "pairs": pairs }));
    set_word(&mut arguments, "missing_columns", point.missing);
    set_word(&mut arguments, "extra_columns", point.extra);
    if point.struct_fields {
        set_word(&mut arguments, "missing_struct_fields", Some("insert"));
        set_word(&mut arguments, "extra_struct_fields", Some("ignore"));
    }
    let table = if point.no_columns {
        DataFrame::new(3, Vec::new()).expect("a table of no column")
    } else {
        two_columns()
    };
    judged(
        arguments,
        shaped(&table, point.rows.unwrap_or(TableRows::AsTheyAre)),
        point.engine,
    )
}

fn columns_verdicts() -> Verdicts<Outcome> {
    Grid::<OfColumns>::new("match-to-schema-columns")
        .axis(shapes(), |point, schema| point.schema = Some(*schema))
        .axis(
            Choices::of("columns of the table", [("a and b", false), ("none", true)]),
            |point, none| point.no_columns = *none,
        )
        .axis(
            policy("missing_columns", &["insert", "raise"]).leave_out(
                "a policy for one column, and an expression",
                "a step gives the policy one word, for every column",
            ),
            |point, word| point.missing = *word,
        )
        .axis(
            policy("extra_columns", &["ignore", "raise"]),
            |point, word| point.extra = *word,
        )
        .axis(
            Choices::of(
                "policies on struct fields",
                [("unset", false), ("insert and ignore", true)],
            )
            .leave_out(
                "a struct column",
                "a document has no word for a struct, so no schema keeps one, and the grid of the \
                 casts holds a struct column matched to each dtype",
            ),
            |point, set| point.struct_fields = *set,
        )
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_columns)
}

#[test]
fn every_shape_of_the_schema_of_match_to_schema_is_what_polars_says() {
    columns_verdicts().assert_agree(&[], 1_000);
}

// ---------------------------------------------------------------------------
// The dtype of an inserted column

fn inserted_verdicts() -> Verdicts<Outcome> {
    Grid::<OfCasts>::new("match-to-schema-inserted")
        .axis(targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let target = point.target.as_ref().expect("a dtype");
            let mut arguments = Map::new();
            arguments.insert(
                "schema".to_owned(),
                json!({ "pairs": [pair("a", "Int64"), pair("b", "String"), pair("c", target)] }),
            );
            set_word(&mut arguments, "missing_columns", Some("insert"));
            judged(
                arguments,
                shaped(&two_columns(), point.rows.unwrap_or(TableRows::AsTheyAre)),
                point.engine,
            )
        })
}

#[test]
fn a_column_match_to_schema_inserts_of_each_dtype_is_what_polars_says() {
    inserted_verdicts().assert_agree(&[], 200);
}
