//! The grids of this file hold the frame steps `LazyFrame.cast`, `explode`, `unnest` and `unpivot`
//! to Polars. They check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads:
//!
//! - `cast` turns a mapping into the native `cast` of each pair, which is `with_columns` of
//!   `col(name).strict_cast(dtype)` where `strict` is true and `col(name).cast(dtype)` where it is
//!   not, and a dtype that is no mapping into the native `cast_all`, which is the same of
//!   `col("*")`: each column is cast as the method of an expression casts it, so a step is judged
//!   for each pair by what the tables say of `Expr.cast` of that column to that dtype. The pairs
//!   are collected in one mapping, so that a column given two pairs is cast by the last of them. A
//!   key that is a dtype or a selector expands to the columns it picks before the native method is
//!   asked;
//! - `explode` is the native step over the columns it names, as the union of the selectors of
//!   `columns` and `more_columns`, and its two Boolean parameters;
//! - `unnest` is the native step over the struct columns it names, as the union of the selectors of
//!   `columns` and `more_columns`, or over every struct column where it names none, and its
//!   separator;
//! - `unpivot` is the native step over `on` and `index`, each a union of selectors of names, with
//!   the names of the two columns it adds.
//!
//! What the grids cross:
//!
//! - `cast`'s pairs for a column of every class and every dtype word a document writes, a datetime
//!   and a duration in each time unit and a datetime in a second time zone among them, with
//!   `strict` unset, true and false, on three tables (three rows with a null among them, no rows,
//!   every column all null) and in each of Polars' engines; the same for a dtype that every column
//!   is cast to; two pairs and a column given two pairs, of which the last is the one that casts
//!   it, each with `strict` unset, true and false;
//! - `explode`'s columns for a column of every class, with `empty_as_null` and `keep_nulls` unset,
//!   true and false each; every column of the world exploded, with both Boolean parameters; two
//!   columns exploded together, with both Boolean parameters, given in `columns` or the second in
//!   `more_columns`, a column named twice, and a list of no column;
//! - `unnest` of a column of every class, of a struct whose fields meet another column, its own
//!   name, the fields of another struct or the name another field is given with a separator, with
//!   and without a separator, of a struct named twice, in `columns`, in `more_columns` and in both,
//!   of a list of no column, and of a struct of one field of every class;
//! - `unpivot` of a column of every class as `on` beside an index, of one as the `index` beside
//!   another `on`, of two columns of every pair of classes as `on`, given or left to every column
//!   but the index, of three columns of the dtypes the fold of the values reads apart, an integer
//!   beside a decimal among them, which the walk cannot tell the dtype of (#413), and of four of
//!   those that the fold treats differently, in the order they are named, of three datetimes,
//!   durations and decimals of the time units, time zones, precisions and scales whose supertype
//!   Polars finds in an order of their own, of two of every time unit, time zone, precision and
//!   scale, and with the names it adds given, left to their defaults, meeting a column or each
//!   other;
//! - a name written as a pattern for the columns of each step, which Polars reads as the columns it
//!   picks;
//! - the dtype each column is given and the rows each step gives, at schema resolution and in the
//!   result of its execution, held to what the native methods Python calls give;
//! - a select after each step, judged on the table the step gives, in each of Polars' engines;
//! - a table of no column.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - a column that is not in the table, a selector or a dtype as a key of `cast`'s mapping, a
//!   `Schema` or a dtype expression as its dtype, and a selector as the columns of the other steps:
//!   the step names its columns, as `drop` does, and the walk does not check that a name is a
//!   column of the table for any step;
//! - a pattern that picks a column the step refuses, an `explode` of a pattern that picks no
//!   column, and a pattern that picks the columns of an unpivot that have no supertype: the walk
//!   does not read which columns a pattern picks (#412), and leaves them to Polars, which refuses
//!   an `explode` of a column that is no list or array, an `explode` of a pattern that picks no
//!   column and an `unnest` of a column that is no struct, and panics at schema resolution of an
//!   `unpivot` of columns with no supertype; Polars keeps the table for an `unnest` of a pattern
//!   that picks no column, which no cell crosses, since the walk does not read what a pattern picks
//!   (#412); the patterns the grids hold pick what the step takes;
//! - an array or a struct as the dtype of a pair and a decimal, for which a document has no word, a
//!   list of another inner dtype than integers and strings, which the tables hold no cast to, and a
//!   datetime or a duration in a time zone or time unit the targets do not hold, which the grammar
//!   writes as the others and the walk claims as the dtype it is written with;
//! - a quick run keeps one column of each dtype group of class (`Column::dtype_group`) for the
//!   grids that cross the classes, as the axis says, which holds where the time unit, time zone,
//!   precision or scale of a column does not change what a step does. An unpivot casts its values
//!   to the supertype of the dtypes of its columns, which reads them, so its grid of datetimes,
//!   durations and decimals crosses every time unit, time zone, precision and scale; the grids
//!   named for every column cross the whole world, and the grids of the casts keep every dtype word
//!   at every scale, but for the second pair of two and the last of two pairs of one column, which
//!   keep a float, a string and a Boolean;
//! - the second column of the grids of two pairs, of two columns exploded and of a column unpivoted
//!   as `on` or `index`: a fixed one, the world's integers `n` or its list of integers, which the
//!   axis of one choice that carries it names, where the other grids of the step cross the second
//!   column with the classes, since the step reads the second column only as a column of its own
//!   dtype;
//! - the steps a select reads in the grids of a select after a step: a cast to string of the
//!   column, a cast of every column to string, an explode, an unnest and an unpivot of the column,
//!   where the other forms of each give their dtypes in the grids of the step, and a select reads
//!   the dtype the table of the step has.

use dageist_catalog::allowed::Representative;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{boolean, call, column, column_then, columns, dtype, many, string};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::{Column, DTYPE_GROUP_OF_COLUMN, World, dtypes_without_a_class};
use polars::prelude::{
    DataFrame, DataType, Engine, ExplodeOptions, IntoLazy, IntoSeries, NamedFrom, PlHashMap,
    Series, StructChunked, TimeUnit, TimeZone, UnpivotArgsDSL, by_name,
};
use serde_json::{Map, Value, json};

use super::rolling::known_unbuildable;
use super::update::{a_binary, nested_without_a_class};

const CAST: &str = "LazyFrame.cast";
const EXPLODE: &str = "LazyFrame.explode";
const UNNEST: &str = "LazyFrame.unnest";
const UNPIVOT: &str = "LazyFrame.unpivot";

/// The table a cell runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    NoRows,
    AllNull,
}

fn tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", Table::Rows),
            ("no rows", Table::NoRows),
            ("every column all null", Table::AllNull),
        ],
    )
}

fn shaped(frame: &DataFrame, table: Table) -> DataFrame {
    match table {
        Table::Rows => frame.clone(),
        Table::NoRows => frame.clear(),
        Table::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| Series::full_null(held.name().clone(), held.len(), held.dtype()).into())
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
    }
}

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

/// A column a grid fixes beside the one it crosses, as an axis of the one choice, which names what
/// it leaves out and why, so that the tally says it.
fn fixed(
    axis: &'static str,
    held: &'static str,
    left_out: &'static str,
    why: &'static str,
) -> Choices<()> {
    Choices::of(axis, [(held, ())]).leave_out(left_out, why)
}

/// The helper `n` of integers, which a grid of a step fixes as the other column where the step
/// reads it only as a column of its own dtype.
fn helper_n(axis: &'static str, grid_of_every_class: &'static str) -> Choices<()> {
    fixed(
        axis,
        "the helper n of integers",
        "every other column",
        grid_of_every_class,
    )
}

/// What the native method Python calls is given, which a cell holds beside the arguments of the
/// step to hold the dtypes and the rows to.
#[derive(Debug, Clone)]
enum Native {
    /// Pairs of a column and its dtype, or one dtype for every column, and `strict`.
    Cast {
        pairs: Vec<(String, DataType)>,
        all: Option<DataType>,
        strict: bool,
    },
    Explode {
        names: Vec<String>,
        empty_as_null: bool,
        keep_nulls: bool,
    },
    Unnest {
        names: Vec<String>,
        separator: Option<String>,
    },
    Unpivot {
        on: Option<Vec<String>>,
        index: Vec<String>,
        variable_name: Option<String>,
        value_name: Option<String>,
    },
}

#[derive(Default, Clone)]
struct Point {
    entry: Option<&'static str>,
    /// The table before it is given its rows.
    base: Option<DataFrame>,
    column: Option<Column>,
    table: Option<Table>,
    arguments: Map<String, Value>,
    engine: Option<Engine>,
    native: Option<Native>,
    /// The select that follows the step, which a cell asks of instead of the step itself.
    then: Option<Option<&'static str>>,
    /// The table and the arguments a step of the column of the cell is given, for the grid of the
    /// select after a step.
    build: Option<Build>,
}

/// What a step is given of the column of a cell: its table and its arguments.
type Build = fn(&Column) -> (DataFrame, Value);

impl Point {
    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true)
}

fn question_of(point: &Point) -> Question {
    point
        .engine
        .map_or_else(question, |engine| question().on(engine))
}

fn held(entry: &str) -> Result<(), String> {
    dageist_catalog::entry(entry)
        .map(|_| ())
        .ok_or_else(|| format!("the catalogue holds no entry {entry}"))
}

fn working(point: &Point) -> Result<DataFrame, String> {
    let table = point.table.ok_or("no table")?;
    let base = point.base.as_ref().ok_or("no table to start from")?;
    Ok(shaped(base, table))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(then) = point.then {
        return select_after(point, then);
    }
    let entry = point.entry.ok_or("no step")?;
    held(entry)?;
    Case::of_step(
        entry,
        Value::Object(point.arguments.clone()),
        working(point)?,
        Connections::new(),
    )
}

/// The column of the cell alone, as the table a cell of the cast, the explode and the unnest reads.
fn only(column: &Column) -> DataFrame {
    World::get()
        .of(&[column.label.as_str()])
        .select([column.name.as_str()])
        .expect("the world holds the column")
}

/// The column of the cell and the helper `n` of integers beside it.
fn beside_n(column: &Column) -> DataFrame {
    World::get()
        .of(&[column.label.as_str()])
        .select([column.name.as_str(), "n"])
        .expect("the world holds the column and the helper")
}

fn classes() -> Choices<Column> {
    World::get().columns_of_run("column")
}

fn every_column() -> Choices<Column> {
    World::get().columns("column")
}

/// The names as the arguments of a step hold them: the first parameter a list of names, and the
/// starred one that follows it a list of lists of one name each, as a call of several is written.
fn name_arguments(point: &mut Point, first: &str, names: &[&str], more: &[&str]) {
    point.set(first, columns(names));
    if !more.is_empty() {
        let each: Vec<Value> = more.iter().map(|name| columns(&[name])).collect();
        point.set("more_columns", many(each));
    }
}

/// A Boolean given as the axis says, which leaves it to the step's default where it is unset.
fn set_boolean_parameter(point: &mut Point, parameter: &str, value: Option<bool>) {
    if let Some(value) = value {
        point.set(parameter, boolean(value));
    }
}

fn separators() -> Choices<Option<&'static str>> {
    Choices::of(
        "separator",
        [
            ("unset", None),
            ("an underscore", Some("_")),
            ("an empty string", Some("")),
        ],
    )
}

fn set_separator(point: &mut Point, separator: Option<&str>) {
    if let Some(separator) = separator {
        point.set("separator", string(separator));
        if let Some(Native::Unnest {
            separator: held, ..
        }) = &mut point.native
        {
            *held = Some(separator.to_owned());
        }
    }
}

// ---------------------------------------------------------------------------
// The dtypes a column is cast to

/// A dtype a step casts to: the word a document writes and the dtype Polars is given.
#[derive(Debug, Clone)]
struct Target {
    word: String,
    dtype: DataType,
}

/// The second time zone of the datetimes the grids hold, beside UTC, which the grid of datetimes
/// makes of the world's column in UTC.
const SECOND_ZONE: &str = "Asia/Tokyo";

/// The dtype words a document writes, with the label of each: those of the measured classes that
/// have a word, which are the scalar ones and a list of integers and of strings, and the other time
/// units of a datetime and of a duration, with and without UTC, which the world gives, and a
/// datetime in a second time zone, which the document grammar writes as `Datetime(time_unit='ms',
/// time_zone=...)` and `Duration(time_unit='ns')`: the walk claims each exact dtype it casts to, so
/// each is a target. What has no word is left out on the axis.
fn dtype_words() -> Vec<(String, Target)> {
    let policy = dageist_polars_fuzz::asked_policy();
    let written = |dtype: &DataType| {
        dageist_engine_contract::DocumentDtype::new(from_polars_dtype(dtype), policy)
            .ok()
            .map(|word| word.to_string())
    };
    let mut words = Vec::new();
    for class in Representative::MEASURED {
        let dtype = polars_example_dtype(class);
        // A struct, an array and a decimal have no word, which the document dtype refuses.
        if let Some(word) = written(&dtype) {
            words.push((class.name().to_owned(), Target { word, dtype }));
        }
    }
    // The time units and the time zones the world holds, which the measured classes stand for with
    // one.
    let mut others = dtypes_without_a_class();
    let zone = TimeZone::opt_try_new(Some(SECOND_ZONE)).expect("a zone Polars knows");
    others.push((
        format!("Datetime(us, {SECOND_ZONE})"),
        DataType::Datetime(TimeUnit::Microseconds, zone),
    ));
    for (label, dtype) in others {
        if let Some(word) = written(&dtype) {
            words.push((label, Target { word, dtype }));
        }
    }
    words
}

/// Every dtype word a document writes, as an axis named `name`, at every scale: a wrong dtype for
/// one target would pass a grid that kept some, as one given a float of 32 bits does, so no run
/// thins it. An array and a struct are left out: a document has no word for either, since the
/// grammar writes `List(...)` and the scalar words alone.
fn targets_named(name: &'static str) -> Choices<Target> {
    let mut axis = Choices::new(name);
    for (label, target) in dtype_words() {
        axis = axis.with(label, target);
    }
    axis.leave_out(
        "an array or a struct",
        "a document has no word for either, since the grammar writes the scalar words and \
         `List(...)` alone",
    )
    .leave_out(
        "Decimal",
        "a document holds no word for a decimal, so a step cannot cast to one",
    )
    .leave_out(
        "a list of another inner dtype than integers and strings, or of a list",
        "the tables measured a cast to these two lists and hold no line for a cast to another, so \
         the walk says of another only what it says of these two",
    )
    .leave_out(
        "a datetime or a duration in another time zone or time unit than these",
        "the walk claims the dtype a cast gives as the one it is written with, so the grid holds \
         each time unit of a datetime, naive and in UTC, and of a duration, and one other time \
         zone in the time unit the tables measured: a time zone and a time unit are read as the \
         rest of the dtype is, and the time zones the grids of the datetimes cross beside these \
         are those of the world's column in UTC",
    )
}

fn targets() -> Choices<Target> {
    targets_named("target")
}

fn stricts() -> Choices<Option<bool>> {
    Choices::of(
        "strict",
        [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn pair(name: &str, target: &Target) -> Value {
    json!([columns(&[name]), dtype(&target.word)])
}

fn cast_native(
    pairs: Vec<(String, DataType)>,
    all: Option<DataType>,
    strict: Option<bool>,
) -> Native {
    Native::Cast {
        pairs,
        all,
        strict: strict.unwrap_or(true),
    }
}

fn set_strict(point: &mut Point, strict: Option<bool>) {
    set_boolean_parameter(point, "strict", strict);
    if let (Some(strict), Some(Native::Cast { strict: held, .. })) = (strict, &mut point.native) {
        *held = strict;
    }
}

fn cast_pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-cast-pairs")
        .axis(classes(), |point, held| {
            point.entry = Some(CAST);
            point.column = Some(held.clone());
            point.base = Some(only(held));
        })
        .axis(targets(), |point, target| {
            let name = point.column.as_ref().expect("a column").name.clone();
            point.set("dtypes", json!({ "pairs": [pair(&name, target)] }));
            point.native = Some(cast_native(vec![(name, target.dtype.clone())], None, None));
        })
        .axis(stricts(), |point, strict| set_strict(point, *strict))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn every_pair_of_a_cast_is_what_polars_says() {
    cast_pairs_verdicts().assert_agree(&known(), 22_000);
}

fn cast_all_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-cast-all")
        .axis(classes(), |point, held| {
            point.entry = Some(CAST);
            point.column = Some(held.clone());
            point.base = Some(only(held));
        })
        .axis(targets(), |point, target| {
            point.set("dtypes", dtype(&target.word));
            point.native = Some(cast_native(Vec::new(), Some(target.dtype.clone()), None));
        })
        .axis(stricts(), |point, strict| set_strict(point, *strict))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn a_cast_of_every_column_to_one_dtype_is_what_polars_says() {
    cast_all_verdicts().assert_agree(&known(), 22_000);
}

/// The dtypes the second pair of a step casts a column to: a float, a string and a Boolean, which
/// every integer casts to. A cast of the integers of the helper `n` to another dtype is judged as
/// the first pair of the grid of one pair judges it, since the walk judges each pair on its own.
fn second_targets() -> Choices<Target> {
    targets_named("second target").keep_unless(|label, _| {
        (!matches!(label, "Float64" | "String" | "Boolean")).then(|| {
            "the walk judges each pair as the cast of its own column, so the second pair needs one \
             dtype of each class that every integer casts to: a float, a string and a Boolean; the \
             grid of one pair crosses every dtype word"
                .to_owned()
        })
    })
}

fn cast_several_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-cast-several")
        .axis(classes(), |point, held| {
            point.entry = Some(CAST);
            point.column = Some(held.clone());
            point.base = Some(beside_n(held));
        })
        .axis(targets(), |point, target| {
            let name = point.column.as_ref().expect("a column").name.clone();
            point.set("dtypes", json!({ "pairs": [pair(&name, target)] }));
            point.native = Some(cast_native(vec![(name, target.dtype.clone())], None, None));
        })
        .axis(second_targets(), |point, second| {
            if let Some(Value::Object(held)) = point.arguments.get_mut("dtypes")
                && let Some(Value::Array(pairs)) = held.get_mut("pairs")
            {
                pairs.push(pair("n", second));
            }
            if let Some(Native::Cast { pairs, .. }) = &mut point.native {
                pairs.push(("n".to_owned(), second.dtype.clone()));
            }
        })
        .axis(
            helper_n(
                "second column",
                "the walk judges each pair as the cast of its own column, so the second pair needs \
                 one column of integers, which every dtype of the second target is cast from; the \
                 grid of one pair crosses a column of every class",
            ),
            |_, ()| {},
        )
        .axis(stricts(), |point, strict| set_strict(point, *strict))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn two_pairs_of_a_cast_are_what_polars_says() {
    cast_several_verdicts().assert_agree(&known(), 22_000);
}

/// The dtypes the last of two pairs of one column casts it to: a float, a string and a Boolean,
/// each crossed with a first pair of every dtype word, a dtype the column casts to as well as one
/// it does not.
fn last_targets() -> Choices<Target> {
    targets_named("last target").keep_unless(|label, _| {
        (!matches!(label, "Float64" | "String" | "Boolean")).then(|| {
            "the last pair is the one that casts the column, so the grid needs one dtype of each \
             class that most columns cast to, beside the first pair of every dtype word; the grid \
             of one pair crosses every dtype word"
                .to_owned()
        })
    })
}

/// A column given two pairs: Python collects the pairs in one mapping, so that the last pair of a
/// column is the one that casts it, whatever the first would have done.
fn cast_repeated_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-cast-repeated")
        .axis(classes(), |point, held| {
            point.entry = Some(CAST);
            point.column = Some(held.clone());
            point.base = Some(only(held));
        })
        .axis(targets_named("first target"), |point, first| {
            let name = point.column.as_ref().expect("a column").name.clone();
            point.set("dtypes", json!({ "pairs": [pair(&name, first)] }));
            point.native = Some(cast_native(vec![(name, first.dtype.clone())], None, None));
        })
        .axis(last_targets(), |point, last| {
            let name = point.column.as_ref().expect("a column").name.clone();
            if let Some(Value::Object(held)) = point.arguments.get_mut("dtypes")
                && let Some(Value::Array(pairs)) = held.get_mut("pairs")
            {
                pairs.push(pair(&name, last));
            }
            if let Some(Native::Cast { pairs, .. }) = &mut point.native {
                pairs.push((name, last.dtype.clone()));
            }
        })
        .axis(stricts(), |point, strict| set_strict(point, *strict))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn a_column_given_two_pairs_is_cast_by_the_last_as_polars_says() {
    cast_repeated_verdicts().assert_agree(&known(), 22_000);
}

// ---------------------------------------------------------------------------
// explode

fn booleans(name: &'static str) -> Choices<Option<bool>> {
    Choices::of(
        name,
        [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn set_explode_boolean_parameter(point: &mut Point, parameter: &str, value: Option<bool>) {
    set_boolean_parameter(point, parameter, value);
    let Some(Native::Explode {
        empty_as_null,
        keep_nulls,
        ..
    }) = &mut point.native
    else {
        return;
    };
    match (parameter, value) {
        ("empty_as_null", Some(value)) => *empty_as_null = value,
        ("keep_nulls", Some(value)) => *keep_nulls = value,
        _ => {}
    }
}

fn explode_of(names: &[&str]) -> Native {
    Native::Explode {
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        empty_as_null: false,
        keep_nulls: true,
    }
}

fn explode_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-explode")
        .axis(classes(), |point, held| {
            point.entry = Some(EXPLODE);
            point.column = Some(held.clone());
            point.base = Some(only(held));
            point.set("columns", columns(&[held.name.as_str()]));
            point.native = Some(explode_of(&[held.name.as_str()]));
        })
        .axis(booleans("empty_as_null"), |point, value| {
            set_explode_boolean_parameter(point, "empty_as_null", *value);
        })
        .axis(booleans("keep_nulls"), |point, value| {
            set_explode_boolean_parameter(point, "keep_nulls", *value);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn every_column_of_an_explode_is_what_polars_says() {
    explode_verdicts().assert_agree(&known(), 3_200);
}

/// Every column of the world exploded, whatever its dtype, so that a quick run holds the lists and
/// the arrays of every element class and every scalar class, the column of empty lists among them,
/// with both Boolean parameters.
fn explode_every_column_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-explode-every-column")
        .axis(every_column(), |point, held| {
            point.entry = Some(EXPLODE);
            point.column = Some(held.clone());
            point.base = Some(only(held));
            point.set("columns", columns(&[held.name.as_str()]));
            point.native = Some(explode_of(&[held.name.as_str()]));
        })
        .axis(booleans("empty_as_null"), |point, value| {
            set_explode_boolean_parameter(point, "empty_as_null", *value);
        })
        .axis(booleans("keep_nulls"), |point, value| {
            set_explode_boolean_parameter(point, "keep_nulls", *value);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn every_column_of_the_world_exploded_is_what_polars_says() {
    explode_every_column_verdicts().assert_agree(&known(), 7_400);
}

/// How the two columns of an explode are written: where each is given, and a name written twice.
fn written() -> Choices<(&'static str, usize, usize)> {
    // Of the names `[list, held]`: how many go in `columns` and how many in `more_columns`, and
    // which of them: the first alone twice and the first again are written by the cell.
    Choices::of(
        "how the names are written",
        [
            ("both in columns", (0, 0)),
            ("the second in more_columns", (1, 0)),
            ("the first twice in columns", (2, 0)),
            ("the first in columns and again in more_columns", (3, 0)),
            ("the second twice in more_columns", (4, 0)),
        ]
        .map(|(label, (form, _))| (label, (label, form, 0))),
    )
}

/// A second column exploded with the first: a column of every class beside the list of integers.
fn explode_several_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-explode-several")
        .axis(classes(), |point, held| {
            point.entry = Some(EXPLODE);
            point.column = Some(held.clone());
            let list = World::get().column("List(Int64)");
            let mut names = vec![list.name.as_str()];
            if held.name != list.name {
                names.push(held.name.as_str());
            }
            let both = World::get()
                .of(&[list.label.as_str(), held.label.as_str()])
                .select(names)
                .expect("both columns");
            point.base = Some(both);
        })
        .axis(written(), |point, (_, form, _)| {
            let held = point.column.clone().expect("a column");
            let list = World::get().column("List(Int64)");
            let (first, second) = (list.name.as_str(), held.name.as_str());
            let alone = first == second;
            match form {
                0 => {
                    let names: Vec<&str> = if alone {
                        vec![first]
                    } else {
                        vec![first, second]
                    };
                    name_arguments(point, "columns", &names, &[]);
                    point.native = Some(explode_of(&names));
                }
                1 => {
                    let more: Vec<&str> = if alone { vec![] } else { vec![second] };
                    name_arguments(point, "columns", &[first], &more);
                    point.native = Some(explode_of(&[vec![first], more].concat()));
                }
                2 => {
                    name_arguments(point, "columns", &[first, first], &[]);
                    point.native = Some(explode_of(&[first]));
                }
                3 => {
                    name_arguments(point, "columns", &[first], &[first]);
                    point.native = Some(explode_of(&[first]));
                }
                _ => {
                    let more: Vec<&str> = if alone { vec![] } else { vec![second, second] };
                    name_arguments(point, "columns", &[first], &more);
                    point.native = Some(explode_of(
                        &[vec![first], if alone { vec![] } else { vec![second] }].concat(),
                    ));
                }
            }
        })
        .axis(booleans("empty_as_null"), |point, value| {
            set_explode_boolean_parameter(point, "empty_as_null", *value);
        })
        .axis(booleans("keep_nulls"), |point, value| {
            set_explode_boolean_parameter(point, "keep_nulls", *value);
        })
        .axis(
            fixed(
                "first column",
                "the world's list of integers",
                "every other list or array as the first column",
                "the step reads each column as a column of its own dtype and compares the number \
                 of values each holds on a row, so the first column is the one list whose rows \
                 hold two values, zero and one, which the grid pairs with the second column of \
                 every class; a list of another inner dtype, or an array with its width on every \
                 row, is the second column, and the grid of one column crosses every list and \
                 array alone",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn two_columns_of_an_explode_are_what_polars_says() {
    explode_several_verdicts().assert_agree(&known(), 5_400);
}

/// How an explode is given no column: an empty list, and an empty list beside a column in
/// `more_columns`, a list and one that is empty, which Python reads as a union of selectors.
fn explode_empty_forms() -> Choices<(&'static str, Vec<&'static str>, Vec<&'static str>)> {
    Choices::of(
        "how the columns are written",
        [
            ("a list of no column", (vec![], vec![])),
            (
                "a list of no column, a list in more_columns",
                (vec![], vec!["l"]),
            ),
            (
                "a list of no column, a column that is no list in more_columns",
                (vec![], vec!["n"]),
            ),
            ("a list in columns", (vec!["l"], vec![])),
        ]
        .map(|(label, (names, more))| (label, (label, names, more))),
    )
}

fn explode_empty_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-explode-empty")
        .axis(explode_empty_forms(), |point, (_, names, more)| {
            point.entry = Some(EXPLODE);
            let list = World::get().column("List(Int64)");
            let base = World::get()
                .of(&[list.label.as_str()])
                .select([list.name.as_str(), "n"])
                .expect("the list and the helper")
                .lazy()
                .rename([list.name.as_str()], ["l"], true)
                .collect()
                .expect("a renamed column");
            point.base = Some(base);
            name_arguments(point, "columns", names, more);
            let held: Vec<&str> = names.iter().chain(more.iter()).copied().collect();
            point.native = Some(explode_of(&held));
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn an_explode_of_no_column_is_what_polars_says() {
    explode_empty_verdicts().assert_agree(&known(), 36);
}

// ---------------------------------------------------------------------------
// unnest

fn field(name: &str, values: &[Option<i64>]) -> Series {
    Series::new(name.into(), values)
}

fn structs(name: &str, fields: &[Series]) -> Series {
    StructChunked::from_series(name.into(), fields[0].len(), fields.iter())
        .expect("a struct of fields of one length")
        .into_series()
}

/// A table of the structs and the columns beside them, then the helper `n`.
fn table_of(held: Vec<Series>) -> DataFrame {
    let mut all: Vec<_> = held.into_iter().map(Into::into).collect();
    all.push(Series::new("n".into(), [1_i64, 1, 2]).into());
    DataFrame::new(3, all).expect("columns of one height")
}

const VALUES: [Option<i64>; 3] = [Some(1), None, Some(3)];

/// A table `unnest` is asked of, with the struct columns the step is given by name.
struct Names {
    label: &'static str,
    frame: DataFrame,
    names: Vec<&'static str>,
}

fn names_of(label: &'static str, held: Vec<Series>, names: &[&'static str]) -> Names {
    Names {
        label,
        frame: table_of(held),
        names: names.to_vec(),
    }
}

/// The tables `unnest` is asked of, whose fields meet the other columns: no field does, a field
/// meets the column `n` beside, a field meets the name of its own struct, two structs share a
/// field, a field meets a column once the separator is joined to the name of its struct, the joined
/// names of two structs meet, and a field meets the name of a struct that is unnested too or kept.
fn name_tables() -> Choices<Names> {
    let tables = vec![
        names_of(
            "fields meet no column",
            vec![structs("s", &[field("x", &VALUES), field("y", &VALUES)])],
            &["s"],
        ),
        names_of(
            "a field meets the column n",
            vec![structs("s", &[field("n", &VALUES)])],
            &["s"],
        ),
        names_of(
            "a field meets its own struct",
            vec![structs("s", &[field("s", &VALUES)])],
            &["s"],
        ),
        names_of(
            "two structs share a field",
            vec![
                structs("s", &[field("x", &VALUES)]),
                structs("t", &[field("x", &VALUES)]),
            ],
            &["s", "t"],
        ),
        names_of(
            "two structs of distinct fields",
            vec![
                structs("s", &[field("x", &VALUES)]),
                structs("t", &[field("z", &VALUES)]),
            ],
            &["s", "t"],
        ),
        names_of(
            "a kept column s_x beside the struct s of the field x",
            vec![structs("s", &[field("x", &VALUES)]), field("s_x", &VALUES)],
            &["s"],
        ),
        names_of(
            "a kept column sx beside the struct s of the field x",
            vec![structs("s", &[field("x", &VALUES)]), field("sx", &VALUES)],
            &["s"],
        ),
        names_of(
            "two structs whose joined names meet",
            vec![
                structs("a_x", &[field("b_c", &VALUES)]),
                structs("a_x_b", &[field("c", &VALUES)]),
            ],
            &["a_x", "a_x_b"],
        ),
        names_of(
            "a field named as a struct that is unnested too",
            vec![
                structs("s", &[field("t", &VALUES)]),
                structs("t", &[field("x", &VALUES)]),
            ],
            &["s", "t"],
        ),
        names_of(
            "a field named as a struct that is kept",
            vec![
                structs("s", &[field("t", &VALUES)]),
                structs("t", &[field("x", &VALUES)]),
            ],
            &["s"],
        ),
    ];
    tables
        .into_iter()
        .fold(Choices::new("table of structs"), |axis, held| {
            axis.with(held.label, held)
        })
}

/// The struct columns of a table, in the order it holds them.
fn struct_names(frame: &DataFrame) -> Vec<String> {
    frame
        .columns()
        .iter()
        .filter(|held| matches!(held.dtype(), DataType::Struct(_)))
        .map(|held| held.name().to_string())
        .collect()
}

fn unnest_names_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unnest-names")
        .axis(name_tables(), |point, held| {
            point.entry = Some(UNNEST);
            point.base = Some(held.frame.clone());
            point.set("columns", columns(&held.names));
            point.native = Some(Native::Unnest {
                names: held.names.iter().map(|name| (*name).to_owned()).collect(),
                separator: None,
            });
        })
        .axis(separators(), |point, separator| {
            set_separator(point, *separator);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_fields_an_unnest_meets_other_columns_with_are_what_polars_says() {
    unnest_names_verdicts().assert_agree(&known(), 270);
}

/// An unnest that names no column, which takes every struct column.
fn unnest_all_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unnest-all")
        .axis(name_tables(), |point, held| {
            point.entry = Some(UNNEST);
            point.base = Some(held.frame.clone());
            point.native = Some(Native::Unnest {
                names: struct_names(&held.frame),
                separator: None,
            });
        })
        .axis(separators(), |point, separator| {
            set_separator(point, *separator);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn an_unnest_of_no_named_column_is_what_polars_says() {
    unnest_all_verdicts().assert_agree(&known(), 270);
}

/// How an unnest is given its columns: a struct named twice in `columns`, in `columns` and in
/// `more_columns`, in `more_columns` alone, an empty list, and a second column in `more_columns`
/// that is no struct or is a struct whose field meets the first's.
struct Written {
    label: &'static str,
    frame: DataFrame,
    /// `columns`, or `None` where the parameter is left out.
    columns: Option<Vec<&'static str>>,
    more: Vec<&'static str>,
    /// The struct columns Polars unnests, each once.
    unnested: Vec<&'static str>,
}

fn written_unnests() -> Choices<Written> {
    let apart = || {
        table_of(vec![
            structs("s", &[field("x", &VALUES)]),
            structs("t", &[field("z", &VALUES)]),
        ])
    };
    let meeting = || {
        table_of(vec![
            structs("s", &[field("x", &VALUES)]),
            structs("t", &[field("x", &VALUES)]),
        ])
    };
    let forms = vec![
        Written {
            label: "a struct in columns",
            frame: apart(),
            columns: Some(vec!["s"]),
            more: vec![],
            unnested: vec!["s"],
        },
        Written {
            label: "a struct twice in columns",
            frame: apart(),
            columns: Some(vec!["s", "s"]),
            more: vec![],
            unnested: vec!["s"],
        },
        Written {
            label: "a struct in columns and again in more_columns",
            frame: apart(),
            columns: Some(vec!["s"]),
            more: vec!["s"],
            unnested: vec!["s"],
        },
        Written {
            label: "two structs in columns",
            frame: apart(),
            columns: Some(vec!["s", "t"]),
            more: vec![],
            unnested: vec!["s", "t"],
        },
        Written {
            label: "a struct in columns and another in more_columns",
            frame: apart(),
            columns: Some(vec!["s"]),
            more: vec!["t"],
            unnested: vec!["s", "t"],
        },
        Written {
            label: "a struct in more_columns, columns left out",
            frame: apart(),
            columns: None,
            more: vec!["t"],
            unnested: vec!["t"],
        },
        Written {
            label: "a list of no column",
            frame: apart(),
            columns: Some(vec![]),
            more: vec![],
            unnested: vec![],
        },
        Written {
            label: "a list of no column, two structs whose fields meet",
            frame: meeting(),
            columns: Some(vec![]),
            more: vec![],
            unnested: vec![],
        },
        Written {
            label: "no columns, two structs whose fields meet",
            frame: meeting(),
            columns: None,
            more: vec![],
            unnested: vec!["s", "t"],
        },
        Written {
            label: "a list of no column and a struct in more_columns",
            frame: apart(),
            columns: Some(vec![]),
            more: vec!["t"],
            unnested: vec!["t"],
        },
        Written {
            label: "a struct in columns and a second column that is no struct in more_columns",
            frame: apart(),
            columns: Some(vec!["s"]),
            more: vec!["n"],
            unnested: vec!["s"],
        },
        Written {
            label: "a struct in columns and another twice in more_columns",
            frame: apart(),
            columns: Some(vec!["s"]),
            more: vec!["t", "t"],
            unnested: vec!["s", "t"],
        },
        Written {
            label: "a struct in columns and a second whose field meets its own in more_columns",
            frame: meeting(),
            columns: Some(vec!["s"]),
            more: vec!["t"],
            unnested: vec!["s", "t"],
        },
        Written {
            label: "a struct twice in columns, a second whose field meets its own in more_columns",
            frame: meeting(),
            columns: Some(vec!["s", "s"]),
            more: vec!["t"],
            unnested: vec!["s", "t"],
        },
    ];
    forms
        .into_iter()
        .fold(Choices::new("how the columns are written"), |axis, form| {
            axis.with(form.label, form)
        })
}

fn unnest_written_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unnest-written")
        .axis(written_unnests(), |point, form| {
            point.entry = Some(UNNEST);
            point.base = Some(form.frame.clone());
            if let Some(names) = &form.columns {
                point.set("columns", columns(names));
            }
            if !form.more.is_empty() {
                let each: Vec<Value> = form.more.iter().map(|name| columns(&[name])).collect();
                point.set("more_columns", many(each));
            }
            point.native = Some(Native::Unnest {
                names: form
                    .unnested
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect(),
                separator: None,
            });
        })
        .axis(separators(), |point, separator| {
            set_separator(point, *separator);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_columns_an_unnest_is_written_with_are_what_polars_says() {
    unnest_written_verdicts().assert_agree(&known(), 370);
}

/// An unnest of a column of every class: only a struct is one.
fn unnest_classes_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unnest-classes")
        .axis(every_column(), |point, held| {
            point.entry = Some(UNNEST);
            point.column = Some(held.clone());
            point.base = Some(only(held));
            point.set("columns", columns(&[held.name.as_str()]));
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| question_of(point).judge(case(point)))
}

#[test]
fn an_unnest_of_a_column_of_every_class_is_what_polars_says() {
    unnest_classes_verdicts().assert_agree(&known(), 820);
}

/// The struct of one field of the dtype of a column of every class, unnested: the field keeps its
/// dtype at schema resolution and in the result Polars gives.
fn unnest_fields_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unnest-fields")
        .axis(every_column(), |point, held| {
            point.entry = Some(UNNEST);
            point.column = Some(held.clone());
            let values = World::get()
                .of(&[held.label.as_str()])
                .column(held.name.as_str())
                .expect("the column")
                .as_materialized_series()
                .clone()
                .with_name("v".into());
            let wrapped = structs("s", &[values]);
            point.base = Some(DataFrame::new(3, vec![wrapped.into()]).expect("one column"));
            point.set("columns", columns(&["s"]));
            point.native = Some(Native::Unnest {
                names: vec!["s".to_owned()],
                separator: None,
            });
        })
        .axis(separators(), |point, separator| {
            set_separator(point, *separator);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_field_of_an_unnest_keeps_the_dtype_polars_gives() {
    unnest_fields_verdicts().assert_agree(&known(), 2_400);
}

// ---------------------------------------------------------------------------
// unpivot

/// What a column of the cell is to an unpivot: the values, or the index beside the values `n`.
#[derive(Debug, Clone, Copy)]
enum Role {
    On,
    Index,
}

fn roles() -> Choices<Role> {
    Choices::of("role", [("on", Role::On), ("index", Role::Index)])
}

fn name_list(names: &[String]) -> Value {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    columns(&names)
}

fn set_unpivot(point: &mut Point, on: Option<Vec<String>>, index: Vec<String>) {
    if let Some(on) = &on {
        point.set("on", name_list(on));
    }
    if !index.is_empty() {
        point.set("index", name_list(&index));
    }
    let (variable_name, value_name) = match &point.native {
        Some(Native::Unpivot {
            variable_name,
            value_name,
            ..
        }) => (variable_name.clone(), value_name.clone()),
        _ => (None, None),
    };
    point.native = Some(Native::Unpivot {
        on,
        index,
        variable_name,
        value_name,
    });
}

fn unpivot_roles_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-roles")
        .axis(classes(), |point, held| {
            point.entry = Some(UNPIVOT);
            point.column = Some(held.clone());
            point.base = Some(beside_n(held));
        })
        .axis(roles(), |point, role| {
            let name = point.column.as_ref().expect("a column").name.clone();
            match role {
                Role::On => set_unpivot(point, Some(vec![name]), vec!["n".to_owned()]),
                Role::Index => set_unpivot(point, Some(vec!["n".to_owned()]), vec![name]),
            }
        })
        .axis(
            helper_n(
                "other column",
                "the step reads the other column only as a column of its own dtype: the grid of \
                 pairs crosses every class as the second column of `on`, and this grid the column \
                 of every class as `on` and as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn a_column_of_every_class_unpivoted_is_what_polars_says() {
    unpivot_roles_verdicts().assert_agree(&known(), 720);
}

/// Whether the columns an unpivot turns into rows are named, or left to every column that is not an
/// index.
fn on_written() -> Choices<bool> {
    Choices::of(
        "on",
        [
            ("given", true),
            ("left to every column but the index", false),
        ],
    )
}

/// Two columns as `on`, whose dtypes Polars resolves to a common supertype for the value column,
/// given or left to every column but the index. The two are the columns `a` and `b`, so that one
/// class may stand twice.
fn unpivot_pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-pairs")
        .axis(classes(), |point, held| {
            point.entry = Some(UNPIVOT);
            point.column = Some(held.clone());
        })
        .axis(
            World::get().columns_of_run("second column"),
            |point, second| {
                let first = point.column.clone().expect("a column");
                let base =
                    table_of_picks(&[&pick_of_world(&first.label), &pick_of_world(&second.label)]);
                point.base = Some(base);
            },
        )
        .axis(on_written(), |point, given| {
            let on = vec!["a".to_owned(), "b".to_owned()];
            set_unpivot(point, given.then_some(on), vec!["n".to_owned()]);
        })
        .axis(
            helper_n(
                "index",
                "the step keeps the index column as it is: the grid of roles crosses a column of \
                 every class as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn two_columns_unpivoted_are_what_polars_says() {
    unpivot_pairs_verdicts().assert_agree(&known(), 28_000);
}

/// A `Binary` beside each of the dtypes without a class that are a `List` or an `Array`, as the
/// two columns of `on`, in either order. Polars finds no supertype of them and panics, so the walk
/// must refuse each: a cell it cannot tell is a difference here.
#[test]
fn an_unpivot_of_a_binary_beside_a_dtype_without_a_class_is_what_polars_says() {
    let beside = nested_without_a_class()
        .into_iter()
        .map(|(label, series)| (label, Pick { series }));
    Grid::<Point>::new("frame-unpivot-binary-beside-nested")
        .axis(Choices::of("beside", beside), |point, pick| {
            point.entry = Some(UNPIVOT);
            point.base = Some(table_of_picks(&[pick]));
        })
        .axis(
            Choices::of("order", [("Binary first", true), ("Binary second", false)]),
            |point, binary_first| {
                let other = point.base.take().expect("the column beside");
                let pick = |series: &polars::prelude::Column| Pick {
                    series: series.as_materialized_series().clone(),
                };
                let other = pick(&other.columns()[0]);
                let binary = Pick { series: a_binary() };
                point.base = Some(if *binary_first {
                    table_of_picks(&[&binary, &other])
                } else {
                    table_of_picks(&[&other, &binary])
                });
            },
        )
        .axis(on_written(), |point, given| {
            let on = vec!["a".to_owned(), "b".to_owned()];
            set_unpivot(point, given.then_some(on), vec!["n".to_owned()]);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let question = Question::any_refusal()
                .at(Depth::Execution)
                .on(point.engine.expect("an engine"));
            judged_with_dtypes(point, &question)
        })
        .assert_agree(&[], 140);
}

/// A column the grids of the supertype of an unpivot's values hold, as a series named by its
/// position.
#[derive(Debug, Clone)]
struct Pick {
    series: Series,
}

fn pick_of_world(label: &str) -> Pick {
    let column = World::get().column(label);
    Pick {
        series: World::get()
            .of(&[label])
            .column(column.name.as_str())
            .expect("the column")
            .as_materialized_series()
            .clone(),
    }
}

/// The table of the picks as the columns `a`, `b`, `c`, and the helper `n`.
fn table_of_picks(picks: &[&Pick]) -> DataFrame {
    let mut held: Vec<_> = picks
        .iter()
        .zip(["a", "b", "c"])
        .map(|(pick, name)| pick.series.clone().with_name(name.into()).into())
        .collect();
    held.push(Series::new("n".into(), [1_i64, 1, 2]).into());
    DataFrame::new(3, held).expect("columns of one height")
}

/// The columns the fold of an unpivot's values reads apart: the dtype Null, a string, a binary, a
/// categorical and an enum, which the rule of the values reads, and an integer of each signedness,
/// a decimal, a date, a datetime naive and time-zone-aware, a list and an array, which the tables
/// read as `polars.coalesce` of two columns of them, and for which Polars finds the supertype of
/// three columns in an order of their own. An integer beside a decimal, in either order, among them
/// is a pair that the tables answer by class alone, which the walk cannot tell the dtype of (#413).
fn supertype_picks(name: &'static str) -> Choices<Pick> {
    let mut axis = Choices::new(name);
    for label in [
        "Null",
        "String",
        "Int64",
        "UInt64",
        "Date",
        "Datetime(us)",
        "Datetime(us, UTC)",
        "List(Int64)",
        "Array(Int64, 2)",
        "Binary",
        "Categorical",
        "Enum",
        "Decimal(10, 2)",
    ] {
        axis = axis.with(label, pick_of_world(label));
    }
    axis.leave_out(
        "every other dtype",
        "the fold reads whether a column is a binary, a categorical, an enum, a string, the dtype \
         Null or another dtype, and the tables read each other by its class: the grid of pairs \
         crosses every dtype of the world, the grid of datetimes the time units, time zones and \
         precisions, the grid of three datetimes the order in which Polars finds their supertype, \
         and the grid of four a fourth position. A float, a time, a duration, a list of another \
         inner dtype and a datetime of another time unit combine as the pairs say, and a decimal \
         of another precision or scale as the grid of datetimes says; an integer of another width \
         beside a decimal combines as an Int64 does, since the tables read the class of \
         the integer and the walk cannot tell the dtype of any (#413)",
    )
    .leave_out(
        "an array of another width than the world's, a struct of other fields than the world's",
        "the tables measured arrays of one width and a struct of two fields, and say nothing of \
         the supertype of arrays of two widths or of structs of other fields, which the walk does \
         not know and marks the step not known for, as it does for a coalesce of them, and Polars \
         resolves the arrays at schema resolution and panics at schema resolution of structs whose \
         fields have no supertype; the world holds one width and one struct, so no cell crosses \
         them, and an editor test holds the walk saying so",
    )
    .leave_out(
        "a struct of one field beside a numeric column",
        "Polars finds the struct as the supertype of a struct of one field and a numeric column, \
         and resolves a struct of two fields or more beside a numeric column to the struct too, \
         refusing it only at execution on a row (`'unpivot' not supported for dtype`); the tables \
         hold a refusal at execution for the world's two-field struct beside a numeric column \
         (`must specify one field in the struct`), so the walk refuses the class whatever the \
         fields, which is stricter by design",
    )
    .leave_out(
        "an enum beside an enum of other categories, a categorical beside a categorical of other categories",
        "Polars finds no supertype of two enums whose categories differ, or of two \
         categoricals of different categories, and panics at schema resolution, which the rule \
         of the values refuses; the grid of pairs crosses the categorical columns of the world",
    )
}

/// The pick `pick` as the column at position `at` of the table of a cell, the positions `a`, `b`,
/// `c` and `d` in turn, beside the helper `n`.
fn with_pick(point: &mut Point, at: usize, pick: &Pick) {
    let mut held: Vec<polars::prelude::Column> = point
        .base
        .as_ref()
        .map(|base| base.columns().to_vec())
        .unwrap_or_default();
    held.retain(|column| column.name().as_str() != "n");
    held.push(
        pick.series
            .clone()
            .with_name(["a", "b", "c", "d"][at].into())
            .into(),
    );
    held.push(Series::new("n".into(), [1_i64, 1, 2]).into());
    point.base = Some(DataFrame::new(3, held).expect("columns of one height"));
}

/// `on` as the positions `a`, `b`, `c`, `d` up to the `count`th.
fn on_columns(count: usize) -> Vec<String> {
    ["a", "b", "c", "d"][..count]
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}

/// Three columns as `on`, which Polars takes one after another with the dtype it found for the ones
/// before, in the order they are named: the first two may have a supertype with which the third has
/// none, and the order decides some.
fn unpivot_three_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-three")
        .axis(supertype_picks("first column"), |point, first| {
            point.entry = Some(UNPIVOT);
            point.base = None;
            with_pick(point, 0, first);
        })
        .axis(supertype_picks("second column"), |point, second| {
            with_pick(point, 1, second);
        })
        .axis(supertype_picks("third column"), |point, third| {
            with_pick(point, 2, third);
            set_unpivot(point, Some(on_columns(3)), vec!["n".to_owned()]);
        })
        .axis(
            helper_n(
                "index",
                "the step keeps the index column as it is: the grid of roles crosses a column of \
                 every class as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn three_columns_unpivoted_are_what_polars_says() {
    unpivot_three_verdicts().assert_agree(&known(), 15_000);
}

/// The columns of the grid of four: one of each of the dtypes that the fold of the others may take
/// in a position of its own.
fn four_picks(name: &'static str) -> Choices<Pick> {
    let mut axis = Choices::new(name);
    for label in ["String", "Int64", "UInt64", "Date", "List(Int64)", "Binary"] {
        axis = axis.with(label, pick_of_world(label));
    }
    axis.leave_out(
        "every other dtype",
        "the grid of three crosses more dtypes in three positions, and this grid holds that the \
         fold finds the supertype of a fourth column and of what it found for the first three, as \
         Polars does one column after another, with a dtype of each class that the fold treats \
         differently: a string, an integer of each signedness, a date, a list and a binary",
    )
}

/// Four columns as `on`, which Polars folds in the order they are named as it does three.
fn unpivot_four_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-four")
        .axis(four_picks("first column"), |point, first| {
            point.entry = Some(UNPIVOT);
            point.base = None;
            with_pick(point, 0, first);
        })
        .axis(four_picks("second column"), |point, second| {
            with_pick(point, 1, second);
        })
        .axis(four_picks("third column"), |point, third| {
            with_pick(point, 2, third);
        })
        .axis(four_picks("fourth column"), |point, fourth| {
            with_pick(point, 3, fourth);
            set_unpivot(point, Some(on_columns(4)), vec!["n".to_owned()]);
        })
        .axis(
            helper_n(
                "index",
                "the step keeps the index column as it is: the grid of roles crosses a column of \
                 every class as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn four_columns_unpivoted_are_what_polars_says() {
    unpivot_four_verdicts().assert_agree(&known(), 10_000);
}

/// A `Date`, a `Time`, a `Datetime`, a `Duration` or a `Decimal` of a time unit, time zone,
/// precision or scale: those of the world and some it holds none of, made of the world's columns.
fn parameterised_list() -> Vec<(String, Pick)> {
    let world = World::get();
    let mut picks = Vec::new();
    for (label, column) in world.columns("column").iter() {
        if matches!(
            column.dtype,
            DataType::Date
                | DataType::Time
                | DataType::Datetime(..)
                | DataType::Duration(_)
                | DataType::Decimal(..)
        ) {
            picks.push((label.to_owned(), pick_of_world(label)));
        }
    }
    let utc = pick_of_world("Datetime(us, UTC)").series;
    for (label, unit, zone) in [
        (
            "Datetime(us, Asia/Tokyo)",
            TimeUnit::Microseconds,
            SECOND_ZONE,
        ),
        (
            "Datetime(ms, Europe/Paris)",
            TimeUnit::Milliseconds,
            "Europe/Paris",
        ),
    ] {
        let zone = TimeZone::opt_try_new(Some(zone)).expect("a zone Polars knows");
        let moved = utc
            .cast(&DataType::Datetime(unit, zone))
            .expect("a datetime in another zone");
        picks.push((label.to_owned(), Pick { series: moved }));
    }
    let integer = Series::new("n".into(), [Some(1_i64), None, Some(3)]);
    for (label, precision, scale) in [
        ("Decimal(5, 1)", 5, 1),
        ("Decimal(20, 6)", 20, 6),
        ("Decimal(38, 0)", 38, 0),
    ] {
        let made = integer
            .cast(&DataType::Decimal(precision, scale))
            .expect("a decimal of the integers");
        picks.push((label.to_owned(), Pick { series: made }));
    }
    picks
}

fn parameterised_picks(name: &'static str) -> Choices<Pick> {
    let mut axis = Choices::new(name);
    for (label, pick) in parameterised_list() {
        axis = axis.with(label, pick);
    }
    axis.leave_out(
        "every dtype that is no `Date`, `Time`, `Datetime`, `Duration` or decimal",
        "the grid of pairs of the world's columns crosses them, and this grid holds the time \
         units, time zones, precisions and scales that a quick run of that one keeps one of",
    )
}

/// The datetimes, durations and decimals for which Polars finds the supertype of three columns in
/// an order of their own: one of each time unit, a datetime in each of two time zones and a naive
/// one, and a decimal of two precisions and scales.
fn three_parameterised_picks(name: &'static str) -> Choices<Pick> {
    let kept = [
        "Date",
        "Datetime(us)",
        "Datetime(ms)",
        "Datetime(us, UTC)",
        "Datetime(us, Asia/Tokyo)",
        "Duration(us)",
        "Duration(ms)",
        "Decimal(5, 1)",
        "Decimal(20, 6)",
    ];
    let mut axis = Choices::new(name);
    for (label, pick) in parameterised_list() {
        if kept.contains(&label.as_str()) {
            axis = axis.with(label, pick);
        }
    }
    axis.leave_out(
        "the other units, zones, precisions and scales, and every dtype that is no `Date`, \
         `Time`, `Datetime`, `Duration` or decimal",
        "the grid of datetimes crosses every one of them as two, and this grid holds the \
         supertype of a third column and of what Polars found for the two: a time unit that is \
         coarser or finer, a time zone and a naive one and two time zones, and a decimal that is \
         wider or has a larger scale than another",
    )
}

/// Two datetimes, durations or decimals of every time unit, time zone, precision and scale as `on`,
/// which Polars reads the dtype of the value column of by the supertype of the two.
fn unpivot_parameterised_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-parameterised")
        .axis(parameterised_picks("first column"), |point, first| {
            point.entry = Some(UNPIVOT);
            point.base = Some(table_of_picks(&[first, first]));
        })
        .axis(parameterised_picks("second column"), |point, second| {
            let base = point.base.clone().expect("a table");
            let held = vec![
                base.column("a").expect("a").clone(),
                second.series.clone().with_name("b".into()).into(),
                Series::new("n".into(), [1_i64, 1, 2]).into(),
            ];
            point.base = Some(DataFrame::new(3, held).expect("columns of one height"));
            set_unpivot(
                point,
                Some(vec!["a".to_owned(), "b".to_owned()]),
                vec!["n".to_owned()],
            );
        })
        .axis(
            helper_n(
                "index",
                "the step keeps the index column as it is: the grid of roles crosses a column of \
                 every class as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn datetimes_and_decimals_of_every_time_unit_and_time_zone_unpivoted_are_what_polars_says() {
    unpivot_parameterised_verdicts().assert_agree(&known(), 2_900);
}

/// Three datetimes, durations or decimals as `on`, whose time zone, time unit and precision the
/// fold keeps from one supertype to the next.
fn unpivot_three_parameterised_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-three-parameterised")
        .axis(three_parameterised_picks("first column"), |point, first| {
            point.entry = Some(UNPIVOT);
            point.base = None;
            with_pick(point, 0, first);
        })
        .axis(
            three_parameterised_picks("second column"),
            |point, second| {
                with_pick(point, 1, second);
            },
        )
        .axis(three_parameterised_picks("third column"), |point, third| {
            with_pick(point, 2, third);
            set_unpivot(point, Some(on_columns(3)), vec!["n".to_owned()]);
        })
        .axis(
            helper_n(
                "index",
                "the step keeps the index column as it is: the grid of roles crosses a column of \
                 every class as `index`",
            ),
            |_, ()| {},
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn three_datetimes_and_decimals_unpivoted_are_what_polars_says() {
    unpivot_three_parameterised_verdicts().assert_agree(&known(), 5_000);
}

/// What an unpivot is given of `on` and `index`, on a table of the columns `a`, `b` and `c` and the
/// two names the step adds by default.
fn on_and_index() -> Choices<(Option<Vec<&'static str>>, Vec<&'static str>)> {
    Choices::of(
        "on and index",
        [
            ("on a and b, index c", (Some(vec!["a", "b"]), vec!["c"])),
            ("on b and a, index c", (Some(vec!["b", "a"]), vec!["c"])),
            ("on none, index c", (None, vec!["c"])),
            ("on none, no index", (None, vec![])),
            ("on a, no index", (Some(vec!["a"]), vec![])),
            ("on none given as an empty list", (Some(vec![]), vec!["c"])),
            ("on a and a", (Some(vec!["a", "a"]), vec!["c"])),
            ("on a, index a", (Some(vec!["a"]), vec!["a"])),
            ("on a, index c and c", (Some(vec!["a"]), vec!["c", "c"])),
            ("on none, index every column", (None, vec!["a", "b", "c"])),
        ],
    )
}

/// The names the step adds: the defaults, each given, both, both the same, and each one a column's.
fn added_names() -> Choices<(Option<&'static str>, Option<&'static str>)> {
    Choices::of(
        "names",
        [
            ("the defaults", (None, None)),
            ("a variable name", (Some("v"), None)),
            ("a value name", (None, Some("w"))),
            ("both", (Some("v"), Some("w"))),
            ("both the same", (Some("v"), Some("v"))),
            ("an empty variable name", (Some(""), None)),
            ("an empty value name", (None, Some(""))),
            ("a variable name that is a column", (Some("c"), None)),
            ("a value name that is a column", (None, Some("a"))),
            ("both names that are columns", (Some("a"), Some("b"))),
            (
                "the variable name that is the default value name",
                (Some("value"), None),
            ),
            (
                "the value name that is the default variable name",
                (None, Some("variable")),
            ),
        ],
    )
}

/// The tables the names are asked of: the columns `a`, `b` and `c`, and the same with a column
/// called as a default name.
fn name_columns() -> Choices<DataFrame> {
    let base = || {
        vec![
            Series::new("a".into(), [1_i64, 2, 3]).into(),
            Series::new("b".into(), [4_i64, 5, 6]).into(),
            Series::new("c".into(), ["p", "q", "r"]).into(),
        ]
    };
    let mut with_variable = base();
    with_variable.push(Series::new("variable".into(), [7_i64, 8, 9]).into());
    let mut with_value = base();
    with_value.push(Series::new("value".into(), [7_i64, 8, 9]).into());
    Choices::of(
        "table of columns",
        [
            ("a, b and c", DataFrame::new(3, base()).expect("a table")),
            (
                "a, b, c and variable",
                DataFrame::new(3, with_variable).expect("a table"),
            ),
            (
                "a, b, c and value",
                DataFrame::new(3, with_value).expect("a table"),
            ),
        ],
    )
}

fn unpivot_names_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-unpivot-names")
        .axis(name_columns(), |point, frame| {
            point.entry = Some(UNPIVOT);
            point.base = Some(frame.clone());
        })
        .axis(on_and_index(), |point, (on, index)| {
            set_unpivot(
                point,
                on.as_ref()
                    .map(|on| on.iter().map(|name| (*name).to_owned()).collect()),
                index.iter().map(|name| (*name).to_owned()).collect(),
            );
        })
        .axis(added_names(), |point, (variable_name, value_name)| {
            if let Some(name) = variable_name {
                point.set("variable_name", string(name));
            }
            if let Some(name) = value_name {
                point.set("value_name", string(name));
            }
            if let Some(Native::Unpivot {
                variable_name: held_variable,
                value_name: held_value,
                ..
            }) = &mut point.native
            {
                *held_variable = variable_name.map(str::to_owned);
                *held_value = value_name.map(str::to_owned);
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_names_an_unpivot_adds_are_what_polars_says() {
    unpivot_names_verdicts().assert_agree(&known(), 3_200);
}

// ---------------------------------------------------------------------------
// A name written as a pattern

/// A step given a column by a pattern, which Polars reads as the columns it picks.
struct Patterned {
    entry: &'static str,
    base: DataFrame,
    arguments: Vec<(&'static str, Value)>,
    native: Native,
}

fn pattern_of(name: &str) -> String {
    format!("^{name}$")
}

/// A pattern for the column of each class the step takes, so that each cell is one the walk and
/// Polars are both to allow: the walk reads no column a pattern picks, so a pattern that picks a
/// column the step refuses is left out of the axis.
fn patterned() -> Choices<Patterned> {
    let mut axis = Choices::new("step and the column a pattern picks");
    for (label, held) in every_column().iter() {
        if matches!(held.dtype, DataType::List(_) | DataType::Array(..)) {
            let pattern = pattern_of(&held.name);
            axis = axis.with(
                format!("explode of {label}"),
                Patterned {
                    entry: EXPLODE,
                    base: only(held),
                    arguments: vec![("columns", columns(&[pattern.as_str()]))],
                    native: explode_of(&[pattern.as_str()]),
                },
            );
        }
        if matches!(held.dtype, DataType::Struct(_)) {
            let pattern = pattern_of(&held.name);
            axis = axis.with(
                format!("unnest of {label}"),
                Patterned {
                    entry: UNNEST,
                    base: only(held),
                    arguments: vec![("columns", columns(&[pattern.as_str()]))],
                    native: Native::Unnest {
                        names: vec![pattern],
                        separator: None,
                    },
                },
            );
        }
    }
    for (label, held) in classes().iter() {
        let pattern = pattern_of(&held.name);
        let on = vec!["n".to_owned()];
        axis = axis.with(
            format!("unpivot with {label} as the index"),
            Patterned {
                entry: UNPIVOT,
                base: beside_n(held),
                arguments: vec![("index", columns(&[pattern.as_str()]))],
                native: Native::Unpivot {
                    on: None,
                    index: vec![pattern.clone()],
                    variable_name: None,
                    value_name: None,
                },
            },
        );
        axis = axis.with(
            format!("unpivot with {label} as on"),
            Patterned {
                entry: UNPIVOT,
                base: beside_n(held),
                arguments: vec![
                    ("on", columns(&[pattern.as_str()])),
                    ("index", columns(&["n"])),
                ],
                native: Native::Unpivot {
                    on: Some(vec![pattern]),
                    index: on,
                    variable_name: None,
                    value_name: None,
                },
            },
        );
        if let Some((_, target)) = dtype_words().into_iter().find(|(own, _)| own == label) {
            let pattern = pattern_of(&held.name);
            axis = axis.with(
                format!("cast of {label} to its own dtype"),
                Patterned {
                    entry: CAST,
                    base: only(held),
                    arguments: vec![("dtypes", json!({ "pairs": [pair(&pattern, &target)] }))],
                    native: cast_native(vec![(pattern, target.dtype.clone())], None, None),
                },
            );
        }
    }
    axis.leave_out(
        "a pattern that picks a column the step refuses, an explode or an unnest of a pattern that picks none, or columns of an unpivot with no supertype",
        "the walk does not read which columns a pattern picks (#412), so it allows the step where \
         Polars refuses it: an `explode` of a pattern that picks a column that is no list or \
         array, or picks no column, and an `unnest` of one that picks a column that is no struct, \
         which Polars refuses, and an `unpivot` whose `on`, or whose `index` where `on` is left \
         out, picks columns that have no supertype, which Polars panics on at schema \
         resolution; Polars keeps the table for an `unnest` of a pattern that picks no column, and \
         no cell crosses that case, since the walk does not read what a pattern picks; the cells \
         of the axis are the patterns that pick a column the step takes",
    )
}

fn patterns_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-reshape-patterns")
        .axis(patterned(), |point, held| {
            point.entry = Some(held.entry);
            point.base = Some(held.base.clone());
            for (parameter, value) in &held.arguments {
                point.set(parameter, value.clone());
            }
            point.native = Some(held.native.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn a_column_named_by_a_pattern_is_what_polars_says() {
    patterns_verdicts().assert_agree(&known(), 1_300);
}

// ---------------------------------------------------------------------------
// The dtype each column is given

fn native(point: &Point, frame: &DataFrame) -> Result<Option<DataFrame>, String> {
    let Some(native) = &point.native else {
        return Ok(None);
    };
    let lazy = frame.clone().lazy();
    let made = match native {
        Native::Cast { pairs, all, strict } => match all {
            Some(all) => lazy.cast_all(all.clone(), *strict),
            None => {
                let map: PlHashMap<&str, DataType> = pairs
                    .iter()
                    .map(|(name, dtype)| (name.as_str(), dtype.clone()))
                    .collect();
                lazy.cast(map, *strict)
            }
        },
        Native::Explode {
            names,
            empty_as_null,
            keep_nulls,
        } => lazy.explode(
            by_name(names.iter().map(String::as_str), true, true),
            ExplodeOptions {
                empty_as_null: *empty_as_null,
                keep_nulls: *keep_nulls,
            },
        ),
        Native::Unnest { names, separator } => lazy.unnest(
            by_name(names.iter().map(String::as_str), true, true),
            separator.as_deref().map(Into::into),
        ),
        Native::Unpivot {
            on,
            index,
            variable_name,
            value_name,
        } => lazy.unpivot(UnpivotArgsDSL {
            on: on
                .as_ref()
                .map(|on| by_name(on.iter().map(String::as_str), true, true)),
            index: by_name(index.iter().map(String::as_str), true, true),
            variable_name: variable_name.as_deref().map(Into::into),
            value_name: value_name.as_deref().map(Into::into),
        }),
    };
    let collected = panics::watch(|| made.clone().collect())
        .map_err(|panic| format!("Polars panicked in its own method: {panic}"))?;
    collected
        .map(Some)
        .map_err(|error| format!("Polars' own method refuses: {error}"))
}

fn same_dtypes(point: &Point) -> Result<(), String> {
    let case = case(point)?;
    // Where Polars' own method refuses, the cell is agreed on by the refusals, not held to dtypes.
    let Some(expected) = native(point, &case.working)? else {
        return Ok(());
    };
    let one = &case.document.steps()[0];
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let planned = panics::watch(|| ask::schema_of(one, 0, &case.working, connected))
        .map_err(|panic| format!("Polars panicked at schema resolution of the step: {panic}"))?
        .ok_or("the step cannot be asked")?
        .map_err(|refused| format!("Polars refused at schema resolution: {}", refused.reason))?;
    let ran = panics::watch(|| ask::collect(one, 0, &case.working, connected, 100))
        .map_err(|panic| format!("Polars panicked at execution of the step: {panic}"))??;
    let expected_schema = expected.schema();
    if planned.len() != expected_schema.len() || ran.width() != expected.width() {
        return Err(format!(
            "the step gives {} columns at schema resolution and {} at execution, where Polars' \
             own method gives {}",
            planned.len(),
            ran.width(),
            expected_schema.len()
        ));
    }
    for (index, (name, dtype)) in expected_schema.iter().enumerate() {
        let planned_here = planned.get_at_index(index);
        if planned_here.map(|(held, dtype)| (held.as_str(), dtype)) != Some((name.as_str(), dtype))
        {
            return Err(format!(
                "the schema of the step gives {planned_here:?} as the column {index}, where \
                 Polars' own method gives {name}: {dtype}"
            ));
        }
        if ran
            .schema()
            .get_at_index(index)
            .map(|(held, dtype)| (held.as_str(), dtype))
            != Some((name.as_str(), dtype))
        {
            return Err(format!(
                "the step runs to {:?} as the column {index}, where Polars' own method gives \
                 {name}: {dtype}",
                ran.schema().get_at_index(index)
            ));
        }
    }
    if ran.height() != expected.height() {
        return Err(format!(
            "the step runs to {} rows, where Polars' own method gives {}",
            ran.height(),
            expected.height()
        ));
    }
    for (name, _) in expected_schema.iter() {
        let (Some(wanted), Some(got)) = (expected.column(name).ok(), ran.column(name).ok()) else {
            return Err(format!("the step runs to no column {name}"));
        };
        if !got
            .as_materialized_series()
            .equals_missing(wanted.as_materialized_series())
        {
            return Err(format!(
                "the step runs to {:?} for {name}, where Polars' own method gives {:?}",
                got.as_materialized_series(),
                wanted.as_materialized_series(),
            ));
        }
    }
    Ok(())
}

/// A cell the walk and Polars both allow is held to the dtypes and the rows Polars' own method
/// gives.
fn judged_with_dtypes(point: &Point, question: &Question) -> Judged<Outcome> {
    let judged = question.judge(case(point));
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match same_dtypes(point) {
        Ok(()) => judged,
        Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
    }
}

// ---------------------------------------------------------------------------
// A select after each step, on the table the step gives

/// A step whose result a select reads: the step, and what it is given of a column.
struct Reshape {
    /// What the step leaves out of its forms, and why, named on the axis of the grid that holds
    /// it.
    left_out: (&'static str, &'static str),
    label: &'static str,
    entry: &'static str,
    build: Build,
}

fn reshapes() -> Vec<Reshape> {
    vec![
        Reshape {
            left_out: (
                "a cast to another dtype, with strict false, of several columns or of a column given two pairs",
                "a select reads the dtypes of the table the step gives, which the grids of the step hold equal to those of Polars' own method, and each dtype it takes is held by the grids of its calls",
            ),
            label: "cast to string",
            entry: CAST,
            build: |held| {
                (
                    only(held),
                    json!({ "dtypes": { "pairs": [[columns(&[held.name.as_str()]), dtype("String")]] } }),
                )
            },
        },
        Reshape {
            left_out: (
                "a cast of every column to another dtype, with strict false",
                "a select reads the dtypes of the table the step gives, which the grids of the step hold equal to those of Polars' own method, and each dtype it takes is held by the grids of its calls",
            ),
            label: "cast every column to string",
            entry: CAST,
            build: |held| (only(held), json!({ "dtypes": dtype("String") })),
        },
        Reshape {
            left_out: (
                "an explode with its Boolean parameters, of several columns or of a name written \
                 twice",
                "a select reads the dtypes of the table the step gives, which the grids of the step hold equal to those of Polars' own method, and each dtype it takes is held by the grids of its calls",
            ),
            label: "explode",
            entry: EXPLODE,
            build: |held| {
                (
                    only(held),
                    json!({ "columns": columns(&[held.name.as_str()]) }),
                )
            },
        },
        Reshape {
            left_out: (
                "an unnest with a separator, of several columns or of every struct",
                "a select reads the dtypes of the table the step gives, which the grids of the step hold equal to those of Polars' own method, and each dtype it takes is held by the grids of its calls",
            ),
            label: "unnest",
            entry: UNNEST,
            build: |held| {
                (
                    only(held),
                    json!({ "columns": columns(&[held.name.as_str()]) }),
                )
            },
        },
        Reshape {
            left_out: (
                "an unpivot of several columns, with an index left out or the names it adds given",
                "a select reads the dtypes of the table the step gives, which the grids of the step hold equal to those of Polars' own method, and each dtype it takes is held by the grids of its calls",
            ),
            label: "unpivot",
            entry: UNPIVOT,
            build: |held| {
                (
                    beside_n(held),
                    json!({ "on": columns(&[held.name.as_str()]), "index": columns(&["n"]) }),
                )
            },
        },
    ]
}

/// The calls a select after a step makes of a column: no call, one that every dtype takes, one that
/// reads the value, and one that only numeric dtypes take.
fn selects() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("select").with("the column alone", None);
    for entry in ["Expr.is_null", "Expr.first", "Expr.max", "Expr.abs"] {
        axis = axis.with(entry, Some(entry));
    }
    axis.leave_out(
        "every other call",
        "the grids of the calls hold each on a column of every dtype; a select after a step reads \
         the dtype the step gives, which these four calls tell apart: one every dtype takes, one \
         that reads a value, one that reads the order of the values and one that only numeric \
         dtypes take",
    )
}

/// The table a step gives, as the table the select after it reads.
fn table_of_step(point: &Point) -> Result<DataFrame, String> {
    let entry = point.entry.ok_or("no step")?;
    held(entry)?;
    let step = Case::of_step(
        entry,
        Value::Object(point.arguments.clone()),
        working(point)?,
        Connections::new(),
    )?;
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    let engine = point.engine.unwrap_or(Engine::Auto);
    panics::watch(|| {
        ask::collect_on(
            engine,
            &step.document.steps()[0],
            0,
            &step.working,
            connected,
            100,
        )
    })
    .map_err(|panic| format!("Polars panicked making the table of the step: {panic}"))?
    .map_err(|refused| format!("Polars cannot make the table of the step: {refused}"))
}

fn select_after(point: &Point, then: Option<&'static str>) -> Result<Case, String> {
    let table = table_of_step(point)?;
    // The first column the step gives, which is the column of the cell where the step keeps it and
    // the column that stands instead of it where it does not.
    let name = table
        .get_column_names()
        .first()
        .map(|name| name.to_string())
        .ok_or("the step gives no column")?;
    let expression = match then {
        None => column(&name),
        Some(entry) => column_then(&name, vec![call(entry, json!({}))]),
    };
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        table,
        Connections::new(),
    )
}

/// The point of a step of a column on a table, in an engine.
fn step_point(step: &Reshape, held: &Column, table: Table, engine: Engine) -> Point {
    let (base, arguments) = (step.build)(held);
    let mut point = Point {
        entry: Some(step.entry),
        base: Some(base),
        column: Some(held.clone()),
        table: Some(table),
        engine: Some(engine),
        ..Point::default()
    };
    if let Value::Object(map) = arguments {
        point.arguments = map;
    }
    point
}

/// The columns a step takes on every table and in every engine: only for those has the step a table
/// for the select after it to read. A column the step is refused for or panics on makes no table,
/// so no cell is made of it. Where the catalogue holds no entry for the step, every column is kept,
/// and each cell says so.
fn taken_by(step: &Reshape) -> Choices<Column> {
    let all = every_column();
    let mut axis = Choices::new("column");
    for (label, own) in all.iter() {
        let takes = held(step.entry).is_err()
            || [Table::Rows, Table::NoRows, Table::AllNull]
                .into_iter()
                .all(|table| {
                    [Engine::Auto, Engine::InMemory, Engine::Streaming]
                        .into_iter()
                        .all(|engine| table_of_step(&step_point(step, own, table, engine)).is_ok())
                });
        if takes {
            axis = axis.with(label, own.clone());
        }
    }
    for left in all.left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis.leave_out(
        "a column the step is refused or panics on",
        "Polars refuses the step at execution or at schema resolution, or panics on it, so the \
         step gives no table for a select to read",
    )
    .one_of_each(Scale::of_run(), DTYPE_GROUP_OF_COLUMN, |_, column| {
        column.dtype_group()
    })
}

fn then_verdicts(step: &'static Reshape, name: &'static str) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(
            Choices::of("step", [(step.label, (step.entry, step.build))])
                .leave_out(step.left_out.0, step.left_out.1),
            |point, (entry, build)| {
                point.entry = Some(entry);
                point.build = Some(*build);
            },
        )
        .axis(taken_by(step), |point, own| {
            point.column = Some(own.clone())
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(selects(), |point, then| point.then = Some(*then))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut point = point.clone();
            let held = point.column.clone().expect("a column");
            let build = point.build.expect("a step");
            let (base, arguments) = build(&held);
            point.base = Some(base);
            if let Value::Object(map) = arguments {
                point.arguments = map;
            }
            question_of(&point)
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(case(&point))
        })
}

fn step_of(label: &str) -> &'static Reshape {
    static STEPS: std::sync::LazyLock<Vec<Reshape>> = std::sync::LazyLock::new(reshapes);
    STEPS
        .iter()
        .find(|step| step.label == label)
        .expect("a step of the grids")
}

#[test]
fn a_select_after_a_cast_to_string_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts(step_of("cast to string"), "frame-reshape-then-cast").assert_agree(&known(), 630);
}

#[test]
fn a_select_after_a_cast_of_every_column_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts(
        step_of("cast every column to string"),
        "frame-reshape-then-cast-all",
    )
    .assert_agree(&known(), 630);
}

#[test]
fn a_select_after_an_explode_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts(step_of("explode"), "frame-reshape-then-explode").assert_agree(&known(), 1_080);
}

#[test]
fn a_select_after_an_unnest_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts(step_of("unnest"), "frame-reshape-then-unnest").assert_agree(&known(), 45);
}

#[test]
fn a_select_after_an_unpivot_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts(step_of("unpivot"), "frame-reshape-then-unpivot").assert_agree(&known(), 1_800);
}

// ---------------------------------------------------------------------------
// A table of no column

fn no_columns() -> Choices<DataFrame> {
    Choices::of(
        "table",
        [
            (
                "three rows of no column",
                DataFrame::new(3, Vec::new()).expect("a table of three rows and no column"),
            ),
            (
                "no row of no column",
                DataFrame::new(0, Vec::new()).expect("a table of no row and no column"),
            ),
        ],
    )
}

fn no_column_steps() -> Choices<(&'static str, Value)> {
    Choices::new("step")
        .with(
            "cast every column",
            (CAST, json!({ "dtypes": dtype("Int64") })),
        )
        .with("cast no pair", (CAST, json!({ "dtypes": { "pairs": [] } })))
        .with("unnest every struct", (UNNEST, json!({})))
        .with("unpivot", (UNPIVOT, json!({})))
        .with(
            "unpivot on no column",
            (UNPIVOT, json!({ "on": columns(&[]) })),
        )
        .with(
            "cast every column to string",
            (CAST, json!({ "dtypes": dtype("String") })),
        )
        .with(
            "unpivot with names",
            (
                UNPIVOT,
                json!({ "variable_name": string("which"), "value_name": string("what") }),
            ),
        )
}

fn no_columns_verdicts() -> Verdicts<Outcome> {
    Grid::<(
        Option<(&'static str, Value)>,
        Option<DataFrame>,
        Option<Engine>,
    )>::new("frame-reshape-no-columns")
    .axis(no_column_steps(), |point, step| {
        point.0 = Some((step.0, step.1.clone()));
    })
    .axis(no_columns(), |point, table| point.1 = Some(table.clone()))
    .axis(engines(), |point, engine| point.2 = Some(*engine))
    .judge(|(step, table, engine)| {
        let (entry, arguments) = step.clone().expect("a step");
        let table = table.clone().expect("a table");
        let asked = engine.map_or_else(question, |engine| question().on(engine));
        asked.judge(held(entry).and_then(|()| {
            Case::of_step(entry, arguments.clone(), table.clone(), Connections::new())
        }))
    })
}

#[test]
fn every_reshaping_step_over_a_table_of_no_column_is_what_polars_says() {
    no_columns_verdicts().assert_agree(&known(), 42);
}

// ---------------------------------------------------------------------------
// What the grids know of where the walk and Polars part

/// What the grids leave apart. Each line is shared: a grid that crosses no cell it names does not
/// fail for it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(known_by_design());
    known.extend(known_where_the_rows_decide());
    known.extend(known_polars_bugs());
    known.extend(known_integer_beside_a_decimal());
    known.extend(known_third_column_beside_an_integer_and_a_decimal());
    known.into_iter().map(Known::shared).collect()
}

const ROWS: &str = "three rows, a null among them";

/// The dtypes of the third column of an unpivot that have no supertype with a `Decimal`.
const NO_SUPERTYPE_WITH_A_DECIMAL: [&str; 8] = [
    "Array(Int64, 2)",
    "Binary",
    "Categorical",
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Enum",
    "List(Int64)",
];

/// A third column with no supertype after an integer and a decimal, on which Polars panics.
fn known_third_column_beside_an_integer_and_a_decimal() -> Vec<Known<Kind>> {
    let integers = ["Int64", "UInt64"];
    let decimal = ["Decimal(10, 2)"];
    [
        (integers.as_slice(), decimal.as_slice()),
        (&decimal, &integers),
    ]
    .into_iter()
    .map(|(first, second)| {
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("first column", first)
                .one_of("second column", second)
                .one_of("third column", NO_SUPERTYPE_WITH_A_DECIMAL),
            "the walk cannot tell the dtype that an integer and a decimal meet in (#413), so \
                 it does not refuse a third column that has no supertype with it, and Polars \
                 panics where it plans the unpivot (a Polars bug candidate, #292)",
        )
        .saying("failed to determine supertype of decimal")
    })
    .collect()
}

/// The world's struct, which is the one column of its dtype.
const STRUCT: &str = "Struct(x: Int64, y: String)";

/// What the walk refuses and Polars allows on purpose.
fn known_by_design() -> Vec<Known<Kind>> {
    let element = "the tables do not measure the method on a list or an array of that inner dtype, \
                   which Polars may panic on, so the rule element-dtype-is-measured leaves it out: \
                   stricter by design";
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("column", ["List(", "Array("]),
            element,
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("second column", ["List(", "Array("]),
            element,
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("table", ["no rows", "every column all null"]),
            "Polars casts a value to the dtype it is given only where a row holds one, and \
             resolves and executes the same step on a table of no row, or of nulls alone, without \
             a cast that fails; the tables were measured on a column that holds values: stricter \
             by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: cannot cast ",
            "tables of Polars at Execution: casting from ",
            "tables of Polars at Execution: conversion from ",
            "tables of Polars at Execution: must specify one field in the struct",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["List(Struct", "Array(Struct"])
                .one_of("table", ["no rows", "every column all null"]),
            "the rule refuses a cast of a `List` or an `Array` of `Struct` to any dtype but a list \
             or an array of `String`, whatever the rows; Polars casts no value of a table of no \
             rows or of nulls alone, and gives the dtype it plans: stricter by design",
        )
        .saying("rule cast-gives-the-named-dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["List(Struct", "Array(Struct"])
                .is("table", ROWS)
                .is("strict", "false")
                .is("engine", "in memory"),
            "a cast that is not strict to a list of numbers gives `Struct` values in the in-memory \
             engine where the schema says the numbers, which this judge, comparing what each \
             accepts, does not see",
        )
        .saying("rule cast-gives-the-named-dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("table", "no rows"),
            "Polars refuses a column that is no list or array of an explode only at execution on a \
             row, and resolves and executes the same step on a table of no row, which the rule \
             refuses all the same: stricter by design",
        )
        .saying("rule explode-takes-lists-and-arrays"),
    ]
    .into_iter()
    .chain(known_of_struct_casts("target"))
    .chain(known_of_struct_casts("last target"))
    .collect()
}

/// What the rule of a cast refuses of the world's struct, where the axis `target` names the dtype
/// that decides the cast.
fn known_of_struct_casts(target: &'static str) -> [Known<Kind>; 2] {
    let but_string = || {
        dtype_words()
            .into_iter()
            .map(|(label, _)| label)
            .filter(|label| label != "String")
    };
    let cast = || {
        Pattern::new()
            .is("column", STRUCT)
            .one_of(target, but_string())
    };
    [
        Known::new(
            Kind::WalkRefusesOnly,
            cast().one_of("table", ["no rows", "every column all null"]),
            "the rule refuses a cast of a `Struct` to a dtype other than `String`, whatever the \
             rows; Polars casts no value of a table of no rows or of nulls alone, and gives the \
             dtype it plans, where with a row it refuses the cast or gives a `Struct`: stricter \
             by design",
        )
        .saying("rule cast-gives-the-named-dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            cast().is("table", ROWS),
            "the rule refuses a cast of a `Struct` to a dtype other than `String`; Polars accepts \
             these cells and gives a `Struct` of the fields cast under the dtype that it plans, \
             which this judge, comparing what each accepts, does not see",
        )
        .saying("rule cast-gives-the-named-dtype"),
    ]
}

/// The numeric dtypes and the `Duration` dtypes that a string of digits, which the world's string
/// is, is cast to.
const DIGITS_CAST_TO: [&str; 16] = [
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "Int128",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "UInt128",
    "Float16",
    "Float32",
    "Float64",
    "Duration(us)",
    "Duration(ms)",
    "Duration(ns)",
];

/// The cast of the world's string to a numeric dtype or a `Duration`, which the tables refuse at
/// execution because they measured the string `1d`, and Polars allows because the world's string is
/// of digits.
fn digits_cast(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("column", "String")
            .is("table", ROWS)
            .one_of(axis, DIGITS_CAST_TO),
        "the tables were measured with the string 1d, which is not numeric, and the world's \
         string is of digits, which Polars parses as the numeric value or the duration it casts \
         it to (#226)",
    )
    .saying("tables of Polars at Execution: conversion from `str`")
}

/// The same of the world's list or array of strings cast to a list of integers: Polars casts each
/// element as it casts the string, and the tables measured a list and an array of a string that is
/// not numeric.
fn digits_cast_in_a_list(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .one_of("column", ["List(String)", "Array(String, 2)"])
            .is("table", ROWS)
            .is(axis, "List(Int64)"),
        "the tables were measured with a list and an array of a string that is not numeric, and \
         the elements of the world's lists of strings are of digits, which Polars parses as the \
         numeric value it casts each to (#226)",
    )
    .saying("tables of Polars at Execution: conversion from `str`")
}

/// What the rows decide, which the walk does not read.
fn known_where_the_rows_decide() -> Vec<Known<Kind>> {
    let text = "the tables record a cast of the world's struct to string as refused, which it is \
                where the cast is strict and a row holds a struct whose fields are all null; the \
                cast an unpivot makes of the values to their supertype is not strict, and \
                writes that row as the other rows: the rows decide";
    vec![
        digits_cast("target"),
        digits_cast("last target"),
        digits_cast_in_a_list("target"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["Array("])
                .is("table", ROWS),
            "exploded columns hold as many values on each row as each other, which the rows \
             decide: the third row of the world's list holds one value, and an array holds its \
             width on every row; the walk reads no count of a column's rows",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", STRUCT)
                .is("second column", "String")
                .is("table", ROWS),
            text,
        )
        .saying("tables of Polars at Execution: conversion from `struct"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .is("second column", STRUCT)
                .is("table", ROWS),
            text,
        )
        .saying("tables of Polars at Execution: conversion from `struct"),
    ]
}

/// A cell where Polars resolves the values of an unpivot to a binary, which it takes a string
/// beside, and cannot cast the values of another column to it where it executes the step on a table
/// that holds a value of it. A list or an array beside a string gets the same deliberate error of
/// the cast an unpivot makes of its values, which only execution gives, but the walk refuses that
/// pair: it reads a binary, a categorical and an enum by a rule of the supertype of the values,
/// which models the schema resolution, and a list or an array beside a string through the tables,
/// which hold no measurement of how Polars executes one, and which refuse the pair on every table,
/// as a stricter walk than Polars where the table has no row.
fn schema_resolves_a_binary(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern.is("table", ROWS),
        "Polars resolves the values of a string beside a binary to a binary, and at execution \
         cannot cast the non-null values of a date, a time, a datetime, a duration, a decimal, a \
         categorical, an enum, a list or an array to it, where a table of no row or of nulls alone \
         executes: its schema and its result disagree, and the walk models the schema, as its rule \
         of the supertype of the values reads a binary, where it reads a list or an array beside \
         a string through the tables, which hold no measurement of how Polars executes one (a \
         Polars bug candidate, #292)",
    )
    .saying("'unpivot' not supported for dtype")
}

/// The words of what the walk cannot tell where an unpivot combines an integer column and a
/// decimal column.
const SUPERTYPE_NOT_KNOWN: &str =
    "the supertype of the two columns `unpivot` combines is not known";

/// The labels of the world's columns whose dtype `keep` takes.
fn labels_of(keep: fn(&DataType) -> bool) -> Vec<String> {
    World::get()
        .columns("column")
        .iter()
        .filter(|(_, column)| keep(&column.dtype))
        .map(|(label, _)| label.to_owned())
        .collect()
}

fn integers() -> Vec<String> {
    labels_of(DataType::is_integer)
}

fn decimals() -> Vec<String> {
    labels_of(|dtype| matches!(dtype, DataType::Decimal(..)))
}

/// What the walk cannot tell of an unpivot where the supertype of two columns, or of a column and
/// those before it, is that of an integer beside a decimal, and Polars resolves a dtype and allows
/// it.
///
/// The tables answer an integer beside a decimal by their class alone, which says the result is a
/// decimal and gives no precision or scale, so the walk marks the step not known from that pair on
/// and leaves the columns after it unread (#413). Polars refuses the columns that have no dtype in
/// common with the decimal it resolves, a panic at schema resolution, which the tally counts among
/// the cells that agree: a step the walk cannot tell is not a step it allows, and a cell where the
/// walk cannot tell and Polars refuses is the one answer both give.
fn known_integer_beside_a_decimal() -> Vec<Known<Kind>> {
    let (integer, decimal) = (integers(), decimals());
    let with_null: Vec<String> = integer.iter().cloned().chain(["Null".to_owned()]).collect();
    // The supertype of an integer and a decimal is a decimal. Beside it, Polars resolves a decimal
    // still for an integer, the dtype Null and a decimal. A string is not among them, for Polars
    // resolves a string for the three.
    let takes: Vec<String> = integer
        .iter()
        .cloned()
        .chain(["Null".to_owned()])
        .chain(decimal.iter().cloned())
        .collect();
    let temporals = ["Date", "Datetime(us)", "Datetime(us, UTC)"];
    let pair = "the tables answer an integer beside a decimal by their class alone, which says the \
                result is a decimal and gives no precision or scale, so the walk cannot tell what \
                the step gives; Polars resolves their supertype, a decimal (#413)";
    let after = "the tables answer an integer beside a decimal by their class alone, which says \
                 the result is a decimal and gives no precision or scale, so the walk cannot tell \
                 what the step gives from that pair on and leaves the column after it unread; \
                 Polars resolves a decimal as their supertype and takes an integer, the dtype \
                 Null or a decimal after it beside that (#413)";
    let text_after = "the tables answer an integer beside a decimal by their class alone, which \
                      says the result is a decimal and gives no precision or scale, so the walk \
                      cannot tell what the step gives from that pair on and leaves the column \
                      after it unread; a string after the pair makes Polars resolve a string, \
                      String, for the three, where it resolves the decimal for an integer, the \
                      dtype Null or a decimal after them, which the walk, having stopped at the \
                      pair, cannot tell (#413)";
    let whole_then = "two columns whose supertype is an integer, two integers or an integer and \
                      the dtype Null, are followed by a decimal, which the tables answer beside an \
                      integer by their class alone, which says the result is a decimal and gives \
                      no precision or scale, so the walk cannot tell what the step gives; Polars \
                      resolves a decimal as their supertype and takes an integer or a decimal \
                      after it beside that (#413)";
    let decimal_then = "a decimal, alone or with the dtype Null or another decimal, is followed by \
                        an integer, which the tables answer beside a decimal by their class alone, \
                        which says the result is a decimal and gives no precision or scale, so the \
                        walk cannot tell what the step gives; Polars resolves their supertype, a \
                        decimal (#413)";
    let temporal = "the supertype of a date or a datetime and an integer is, as the tables say, an \
                  integer, which they answer beside a decimal by their class alone, which says the \
                  result is a decimal and gives no precision or scale, so the walk cannot tell \
                  what the step gives; Polars resolves their supertype, a decimal, and refuses the \
                  step where a row holds a date or a datetime (`'unpivot' not supported for \
                  dtype`), which a table of no row or of nulls alone does not hold, so its schema \
                  and its result disagree (a Polars bug candidate, #292, and #413)";
    let line = |pattern: Pattern, reason: &'static str| {
        Known::new(Kind::CannotTellPolarsAllows, pattern, reason).saying(SUPERTYPE_NOT_KNOWN)
    };
    vec![
        line(
            Pattern::new()
                .one_of("column", &integer)
                .one_of("second column", &decimal),
            pair,
        ),
        line(
            Pattern::new()
                .one_of("column", &decimal)
                .one_of("second column", &integer),
            pair,
        ),
        line(
            Pattern::new()
                .one_of("first column", &integer)
                .one_of("second column", &decimal)
                .one_of("third column", &takes),
            after,
        ),
        line(
            Pattern::new()
                .one_of("first column", &decimal)
                .one_of("second column", &integer)
                .one_of("third column", &takes),
            after,
        ),
        line(
            Pattern::new()
                .one_of("first column", &integer)
                .one_of("second column", &decimal)
                .is("third column", "String"),
            text_after,
        ),
        line(
            Pattern::new()
                .one_of("first column", &decimal)
                .one_of("second column", &integer)
                .is("third column", "String"),
            text_after,
        ),
        line(
            Pattern::new()
                .one_of("first column", &integer)
                .one_of("second column", &with_null)
                .one_of("third column", &decimal),
            whole_then,
        ),
        line(
            Pattern::new()
                .is("first column", "Null")
                .one_of("second column", &integer)
                .one_of("third column", &decimal),
            whole_then,
        ),
        line(
            Pattern::new()
                .one_of("first column", &decimal)
                .one_of("second column", decimal.iter().chain(&["Null".to_owned()]))
                .one_of("third column", &integer),
            decimal_then,
        ),
        line(
            Pattern::new()
                .is("first column", "Null")
                .one_of("second column", &decimal)
                .one_of("third column", &integer),
            decimal_then,
        ),
        line(
            Pattern::new()
                .one_of("first column", temporals)
                .one_of("second column", &integer)
                .one_of("third column", &decimal),
            temporal,
        ),
        line(
            Pattern::new()
                .one_of("first column", &integer)
                .one_of("second column", temporals)
                .one_of("third column", &decimal),
            temporal,
        ),
    ]
}

/// What Polars gives that its own schema does not say.
fn known_polars_bugs() -> Vec<Known<Kind>> {
    let three = [
        "String",
        "Date",
        "Datetime(us)",
        "Datetime(us, UTC)",
        "Decimal(10, 2)",
        "Categorical",
        "Enum",
    ];
    vec![
        schema_resolves_a_binary(
            Pattern::new()
                .is("third column", "Binary")
                .one_of("first column", three)
                .one_of("second column", three),
        ),
        schema_resolves_a_binary(
            Pattern::new()
                .is("fourth column", "Binary")
                .one_of("first column", ["String", "Int64", "UInt64", "Date"])
                .one_of("second column", ["String", "Int64", "UInt64", "Date"])
                .one_of("third column", ["String", "Int64", "UInt64", "Date"]),
        ),
        schema_resolves_a_binary(
            Pattern::new()
                .is("third column", "Binary")
                .one_of("fourth column", ["String", "Binary"])
                .one_of("first column", ["String", "Int64", "UInt64", "Date"])
                .one_of("second column", ["String", "Int64", "UInt64", "Date"]),
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", STRUCT)
                .is("strict", "false")
                .is("table", ROWS),
            "Polars resolves a cast that is not strict of a struct to a dtype that is no struct to \
             that dtype, and its in-memory engine gives a struct of its fields cast to it where \
             the table has rows, so the dtype of its schema is not that of its result; the tables \
             record it as a refusal, which the walk keeps (a Polars bug candidate, #292)",
        )
        .saying("the schema says"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", STRUCT)
                .is("strict", "false")
                .one_of("table", ["no rows", "every column all null"]),
            "the tables record the cast that is not strict of a struct to a dtype that is no struct \
             as refused, because execution gives a struct for the rows of the world's struct where \
             the schema says the dtype; for a table of no row or of nulls alone, execution gives \
             the dtype the schema says, which Polars allows: stricter by design",
        )
        .saying("the schema says"),
    ]
}
