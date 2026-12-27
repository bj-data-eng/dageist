//! The grids of this file hold `Expr.struct.json_encode` to Polars: it writes each row as a JSON
//! string, and Polars has no JSON form for `Binary`. They check that the walk and Polars both allow
//! or both refuse the step of each cell, and that the walk's dtype of the result is the one Polars
//! resolves.
//!
//! What Polars does, as `polars-json/src/json/write/serialize.rs` of the release reads: the writer
//! writes a `Struct`, a `List`, an `Array`, a `Map`, an extension dtype as its storage, and the
//! scalar dtypes but `Binary`, on which it panics. The writer is built for each chunk, so in a
//! `select` it panics on a table with no rows too.
//!
//! The grids are named `json-encode-` and what follows. What they cross, each in the in-memory and
//! the streaming engine, on a table of rows and a table of no rows:
//!
//! - `of-every-dtype`: each column of the world, and columns of a `Struct`, a `Map` and an
//!   extension dtype that hold `Binary` or not, as the receiver, as a field of a `Struct`, in a
//!   `List`, in an `Array`, and as a field of a `Struct` that the step makes, in a `select`;
//! - `through-calls`: a `Binary` column, a `Binary` field that is read from a `Struct`, a `Struct`
//!   that the step makes of a `Binary` or an `Int64` column, an `Int64` column, a condition of a
//!   `Date` and an integer literal without a dtype, for which Polars plans no dtype, and a
//!   condition, a `coalesce` and a `list.set_union` whose `Binary` Polars' planned dtype does not
//!   show, after the calls that give a value of the dtype they follow and after `implode`, in a
//!   `select` and in `agg`.
//!
//! A cell of a `Map` or an extension dtype is one that the walk cannot tell: the dtype that the
//! walk is given of either holds no inner dtype. The run refuses such a step by Polars' own dtype,
//! which the test `json_encode_of_a_hidden_binary_is_refused_by_the_run` of the `document` target
//! holds.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column_call, expression_from, integer_literal, many};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::prelude::{
    DataFrame, DataType, Engine, IntoColumn, IntoSeries, NamedFrom, Series, StructChunked,
};
use serde_json::{Value, json};

/// The column that the cell reads.
const HELD: &str = "s";

/// The helpers of the world's table that the contexts read.
const HELPERS: [&str; 4] = ["k", "n", "m", "f"];

/// A struct named `name` of the fields `fields`, three rows.
fn struct_of(name: &str, fields: Vec<Series>) -> Series {
    StructChunked::from_series(name.into(), 3, fields.iter())
        .expect("fields of one length")
        .into_series()
}

/// The table of the cell: the helpers of the world's table and the column `held`.
fn table_of(held: Series) -> DataFrame {
    let mut frame = World::get().frame().select(HELPERS).expect("the helpers");
    frame
        .with_column(held.into_column())
        .expect("a column of three rows");
    frame
}

/// The column of the world, under the name `name`.
fn column_of(held: &Column, name: &str) -> Series {
    World::get()
        .frame()
        .column(&held.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone()
        .with_name(name.into())
}

/// A `Binary` column, a value, a null and another.
fn binary(name: &str) -> Series {
    Series::new(name.into(), [Some("1"), None, Some("3")])
        .cast(&DataType::Binary)
        .expect("strings as bytes")
}

/// An `Int64` column, a value, a null and another.
fn integers(name: &str) -> Series {
    Series::new(name.into(), [Some(1_i64), None, Some(3)])
}

/// A `List` of one value in each row, the values of `values`. Each row is gathered apart and
/// appended, as no builder of Polars takes the values of an extension dtype.
fn lists_of(values: &Series) -> Result<Series, String> {
    let row = |row| {
        values
            .take_slice(&[row])
            .and_then(|value| value.implode())
            .map_err(|error| format!("no List of it can be made: {error}"))
    };
    let mut lists = row(0)?;
    for index in 1..3 {
        lists
            .append(&row(index)?)
            .map_err(|error| format!("no List of it can be made: {error}"))?;
    }
    Ok(lists.into_series())
}

/// A `Map` of strings to the values of `values`, an entry in each row.
fn map_of(values: Series) -> Series {
    let dtype = DataType::Map(Box::new(DataType::String), Box::new(values.dtype().clone()));
    let keys = Series::new("key".into(), ["a", "b", "c"]);
    let entries = struct_of("v", vec![keys, values.with_name("value".into())]);
    lists_of(&entries)
        .expect("a list of entries")
        .cast(&dtype)
        .expect("a list of entries as a map")
}

/// A column of an extension dtype that nothing registers, over the values of `storage`.
fn extension_of(storage: Series) -> Series {
    let extension = get_extension_type_or_generic("dageist.example", storage.dtype(), None);
    storage.into_extension(extension)
}

/// Each column of the world, and `Struct`, `Map` and extension columns, with and without
/// `Binary`, which the world does not hold.
fn dtypes() -> Choices<Series> {
    World::get()
        .columns_of_run("dtype")
        .map(|column| column_of(&column, "v"))
        .with("Struct(Binary)", struct_of("v", vec![binary("b")]))
        .with("Map(String, Binary)", map_of(binary("v")))
        .with("Map(String, Int64)", map_of(integers("v")))
        .with("Extension(Binary)", extension_of(binary("v")))
        .with("Extension(Int64)", extension_of(integers("v")))
}

/// Where the dtype of the cell is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holder {
    Itself,
    Field,
    List,
    Array,
    Made,
}

fn holders() -> Choices<Holder> {
    Choices::of(
        "holder",
        [
            ("the column itself", Holder::Itself),
            ("a field", Holder::Field),
            ("a List", Holder::List),
            ("an Array", Holder::Array),
            ("a field made in the step", Holder::Made),
        ],
    )
}

/// What the receiver of the grid through calls is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    BinaryColumn,
    BinaryFieldRead,
    MadeOfBinary,
    MadeOfInt64,
    Int64Column,
    ConditionOfADate,
    ConditionHidingBinary,
    CoalesceHidingBinary,
    SetUnionHidingBinary,
}

fn sources() -> Choices<Source> {
    Choices::of(
        "source",
        [
            ("a Binary column", Source::BinaryColumn),
            ("a Binary field read", Source::BinaryFieldRead),
            ("polars.struct of Binary", Source::MadeOfBinary),
            ("polars.struct of Int64", Source::MadeOfInt64),
            ("an Int64 column", Source::Int64Column),
            ("a condition of a Date", Source::ConditionOfADate),
            (
                "a condition that hides Binary",
                Source::ConditionHidingBinary,
            ),
            ("coalesce that hides Binary", Source::CoalesceHidingBinary),
            (
                "a set method that hides Binary",
                Source::SetUnionHidingBinary,
            ),
        ],
    )
}

fn before() -> Choices<Vec<Value>> {
    Choices::of(
        "before",
        [
            ("nothing", Vec::new()),
            ("first", vec![call("Expr.first", json!({}))]),
            ("last", vec![call("Expr.last", json!({}))]),
            (
                "head",
                vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
            ),
            ("implode", vec![call("Expr.implode", json!({}))]),
            ("item", vec![call("Expr.item", json!({}))]),
            (
                "tail",
                vec![call("Expr.tail", json!({ "n": integer_literal(2) }))],
            ),
        ],
    )
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

fn rows() -> Choices<bool> {
    Choices::of("table", [("three rows", true), ("no rows", false)])
}

#[derive(Default, Clone)]
struct Point {
    dtype: Option<Series>,
    holder: Option<Holder>,
    source: Option<Source>,
    before: Vec<Value>,
    context: Option<Context>,
    rows: bool,
    engine: Option<Engine>,
}

fn json_encode() -> Value {
    call("Expr.struct.json_encode", json!({}))
}

fn made_of(name: &str) -> Value {
    call(
        "polars.struct",
        json!({ "exprs": many(vec![expression_from(column_call(name), Vec::new())]) }),
    )
}

/// The dtype of the cell held as `holder` holds it, in the column the cell reads.
fn held(dtype: &Series, holder: Holder) -> Result<Series, String> {
    Ok(match holder {
        Holder::Itself | Holder::Made => dtype.clone(),
        Holder::Field => struct_of(
            "v",
            vec![dtype.clone().with_name("x".into()), integers("g")],
        ),
        Holder::List => lists_of(dtype)?,
        Holder::Array => lists_of(dtype)?
            .cast(&DataType::Array(Box::new(dtype.dtype().clone()), 1))
            .map_err(|error| format!("no Array of it can be made: {error}"))?,
    }
    .with_name(HELD.into()))
}

fn of_every_dtype(point: &Point) -> Result<(DataFrame, Value), String> {
    let holder = point.holder.expect("a holder");
    let table = table_of(held(point.dtype.as_ref().expect("a dtype"), holder)?);
    let root = if holder == Holder::Made {
        made_of(HELD)
    } else {
        column_call(HELD)
    };
    Ok((table, expression_from(root, vec![json_encode()])))
}

/// A `Date` column, a value, a null and another.
fn dates(name: &str) -> Series {
    integers(name)
        .cast(&DataType::Date)
        .expect("integers as dates")
}

/// `when(f).then(statement).otherwise(1)`, `f` a Boolean column of the table. Of a `Date`
/// `statement`, Polars plans no dtype.
fn chosen_or_one(statement: Value) -> Value {
    let root = call(
        "polars.when",
        json!({ "predicates": many(vec![expression_from(column_call("f"), Vec::new())]) }),
    );
    let methods = vec![
        call(
            "When.then",
            json!({ "statement": expression_from(statement, Vec::new()) }),
        ),
        call("Then.otherwise", json!({ "statement": integer_literal(1) })),
    ];
    json!({ "root": root, "methods": methods })
}

fn through_calls(point: &Point) -> Result<(DataFrame, Value), String> {
    let mut methods = Vec::new();
    let (held, root) = match point.source.expect("a source") {
        Source::BinaryColumn => (binary(HELD), column_call(HELD)),
        Source::BinaryFieldRead => {
            methods.push(call(
                "Expr.struct.field",
                json!({ "name": { "field": "x" } }),
            ));
            (
                struct_of(HELD, vec![binary("x"), integers("g")]),
                column_call(HELD),
            )
        }
        Source::MadeOfBinary => (binary(HELD), made_of(HELD)),
        Source::MadeOfInt64 => (integers(HELD), made_of(HELD)),
        Source::Int64Column => (integers(HELD), column_call(HELD)),
        Source::ConditionOfADate => {
            let chosen = chosen_or_one(column_call(HELD));
            methods.extend(chosen["methods"].as_array().expect("methods").clone());
            (dates(HELD), chosen["root"].clone())
        }
        // Polars plans `List(Unknown)` for the `list.concat` of a `Date` and an integer literal
        // without a dtype, and so for the condition, whose other value is a `List(Binary)`.
        Source::ConditionHidingBinary => {
            let concat = expression_from(
                column_call("d"),
                vec![call(
                    "Expr.list.concat",
                    json!({ "other": many(vec![integer_literal(1)]) }),
                )],
            );
            methods.push(call("When.then", json!({ "statement": concat })));
            methods.push(call(
                "Then.otherwise",
                json!({ "statement": expression_from(column_call(HELD), Vec::new()) }),
            ));
            let when = call(
                "polars.when",
                json!({ "predicates": many(vec![expression_from(column_call("f"), Vec::new())]) }),
            );
            (lists_of(&binary(HELD))?.with_name(HELD.into()), when)
        }
        // Polars plans `Unknown` for the `coalesce` of a `Struct` of a `Binary` and a condition
        // of a `Date`.
        Source::CoalesceHidingBinary => {
            let chosen = chosen_or_one(column_call("d"));
            let coalesce = call(
                "polars.coalesce",
                json!({
                    "exprs": expression_from(column_call(HELD), Vec::new()),
                    "more_exprs": many(vec![json!({ "expression": chosen })]),
                }),
            );
            (struct_of(HELD, vec![binary("x")]), coalesce)
        }
        // Polars plans the dtype of the first list, here `ls`, for `list.set_union`.
        Source::SetUnionHidingBinary => {
            methods.push(call(
                "Expr.list.set_union",
                json!({ "other": expression_from(column_call(HELD), Vec::new()) }),
            ));
            (lists_of(&binary(HELD))?, column_call("ls"))
        }
    };
    methods.extend(point.before.clone());
    methods.push(json_encode());
    let strings = Series::new("ls".into(), [Some("a"), None, Some("c")]);
    let mut table = table_of(held.with_name(HELD.into()));
    for column in [dates("d"), lists_of(&strings)?.with_name("ls".into())] {
        table
            .with_column(column.into_column())
            .map_err(|error| format!("no table holds the column: {error}"))?;
    }
    Ok((table, expression_from(root, methods)))
}

fn case(
    point: &Point,
    built: fn(&Point) -> Result<(DataFrame, Value), String>,
) -> Result<Case, String> {
    let (table, expression) = built(point)?;
    let table = if point.rows { table } else { table.clear() };
    let context = point
        .context
        .unwrap_or_else(|| Context::step(Outer::Select));
    contexts::at(context, expression, table)
}

fn question() -> Question {
    Question::any_refusal().at(Depth::Execution).with_dtypes()
}

fn judged(
    question: Question,
    point: &Point,
    built: fn(&Point) -> Result<(DataFrame, Value), String>,
) -> Judged<Outcome> {
    question
        .on(point.engine.expect("an engine"))
        .judge(case(point, built))
}

/// The words of what the walk cannot tell of a cell of such a dtype: of the value that
/// `json_encode` follows, of a field of the `Struct` it follows, and of the column that a `Struct`
/// is made of in the step, which the walk says first.
const NOT_TOLD: [&str; 3] = [
    "the dtype of the expression before `Expr.struct.json_encode` is not known",
    "the dtype of a field before `Expr.struct.json_encode` is not known",
    "the dtype of an argument of `polars.struct` is not known",
];

/// Whether the dtype of the cell is one whose inner dtype the walk is not given.
fn is_not_told(dtype: &Series) -> bool {
    matches!(dtype.dtype(), DataType::Map(..) | DataType::Extension(..))
}

fn dtype_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("json-encode-of-every-dtype")
        .axis(dtypes(), |point, dtype| point.dtype = Some(dtype.clone()))
        .axis(holders(), |point, holder| point.holder = Some(*holder))
        .axis(rows(), |point, rows| point.rows = *rows)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let question = if point.dtype.as_ref().is_some_and(is_not_told) {
                question().cannot_tell(|words| NOT_TOLD.iter().any(|not| words.contains(not)))
            } else {
                question()
            };
            judged(question, point, of_every_dtype)
        })
}

#[test]
fn json_encode_of_each_dtype_in_each_holder_is_what_polars_says() {
    dtype_grid().assert_agree(&known_dtypes(), 500);
}

fn calls_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("json-encode-through-calls")
        .axis(sources(), |point, source| point.source = Some(*source))
        .axis(before(), |point, before| point.before = before.clone())
        .axis(
            contexts::contexts("context").keep_unless(|_, context| {
                (![
                    Context::step(Outer::Select),
                    Context::step(Outer::Aggregate),
                ]
                .contains(context))
                .then(|| {
                    "the rule reads no context: the walk follows a receiver alike in each, and in \
                     `agg` it judges an expression of the rows of a group"
                        .to_owned()
                })
            }),
            |point, context| point.context = Some(*context),
        )
        .axis(rows(), |point, rows| point.rows = *rows)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(question(), point, through_calls))
}

#[test]
fn json_encode_after_a_call_is_what_polars_says() {
    calls_grid().assert_agree(&known_calls(), 100);
}

/// The cells that the grid of every dtype is known to differ in.
fn known_dtypes() -> Vec<Known<Kind>> {
    Vec::new()
}

/// The cells that the grid through calls is known to differ in.
fn known_calls() -> Vec<Known<Kind>> {
    Vec::new()
}
