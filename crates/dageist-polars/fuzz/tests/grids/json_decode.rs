//! The grids of this file hold to Polars `Expr.str.json_decode`. They check that the walk and
//! Polars both allow or both refuse the call of each cell, and that they give it the same dtype,
//! with its time unit and time zone.
//!
//! Python builds the call as the native method, given the dtype as a dtype expression. Polars
//! takes a `String` alone, which it refuses of another dtype at execution. At execution it joins
//! the strings of a column, a null as `null`, into one JSON array and reads that array, so that the
//! strings are one value each only where each holds exactly one JSON value.
//!
//! What the grids cross:
//!
//! - a receiver of every dtype of the world, the `String` one a column of the JSON `null`, and a
//!   column of the `Null` dtype among them, decoded into every dtype word a document writes, on
//!   three rows with a null among them, no rows and every column all null, in each of Polars'
//!   engines;
//! - the same receivers in every context, decoded into a Boolean, an integer, a string and a list;
//! - columns of short strings that each hold one JSON value, of the dtype or of another kind, a
//!   datetime with and without an offset, a null, no value, two values or parts of one, and strings
//!   that are no JSON, and literals of one such string, decoded into every dtype word a document
//!   writes, in every context, on rows and on none, in each of Polars' engines. Where both allow
//!   the step, the table it gives is held to the one that reading each string alone gives. Where
//!   the values cannot be held, as of a string or a literal of no value or of two, or of a literal
//!   on a table of no row, the count of rows is held on a table of no row, for `Null`, which has
//!   one value, and in the contexts that `holds_the_count` names, which are not the same for a
//!   column and a literal. A context is left out where the count depends on the values for some
//!   dtype word of more than one value: the grid does not look for single cells of such a context
//!   whose count does not depend on them. A control checks the split both ways. A `select` also
//!   holds the rows of a column whose own string is one value. In a `sort`, the order of the rows
//!   is held where the keys differ. A key of a window reaches no output, so no value is held there.
//!   The tally counts the cells of each, and those that are not compared, with why;
//! - a `Datetime` decoded into every dtype word of one a document writes, followed by the calls
//!   that read its time unit and time zone, or given to them as an argument: fills, the branches of
//!   a condition, comparisons, a difference, `dt` methods and `reshape`, beside a `Datetime` of the
//!   same time unit in UTC, in another time zone and in none;
//! - a `Duration` decoded into every dtype word of one a document writes, followed by the calls
//!   that take a `Duration`, or given to them as an argument: fills, the branches of a condition,
//!   comparisons, a difference, sums, `append` without `upcast`, `dt.cast_time_unit` and `reshape`,
//!   beside a `Duration` of the same time unit and of another.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: a dtype a document
//! has no word for, and the pivot's aggregate, whose root is `element()`.

use dageist_catalog::allowed::{Context, Nested, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes::{TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::contexts::{at_with, contexts};
use dageist_polars_fuzz::doc::{
    boolean, call, choice, column, column_then, dtype, expression_from, integer, many,
    string_literal, then,
};
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::{Column, World, dtypes_without_a_class};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoLazy, NamedFrom, PlSmallStr, Series, TimeUnit, TimeZone, col,
    concat,
};
use polars_core::query_result::QueryResult;
use serde_json::{Value, json};

use super::rolling::NO_CLASS;

const DECODE: &str = "Expr.str.json_decode";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, the class the walk
/// gives is held to Polars', and a step that the walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|_| true)
}

/// The dtype words a document writes, each labelled: those of the measured classes that have one,
/// the other time units of a `Datetime` and a `Duration`, a `Datetime` in a second time zone, and
/// lists of other inner dtypes and depths.
fn words() -> Vec<(String, String)> {
    let mut dtypes: Vec<(String, DataType)> = Representative::MEASURED
        .into_iter()
        .map(|class| (class.name().to_owned(), polars_example_dtype(class)))
        .collect();
    dtypes.extend(dtypes_without_a_class());
    let zone = TimeZone::opt_try_new(Some("Asia/Tokyo")).expect("a zone Polars knows");
    dtypes.push((
        "Datetime(us, Asia/Tokyo)".to_owned(),
        DataType::Datetime(TimeUnit::Microseconds, zone),
    ));
    for inner in [
        DataType::Float64,
        DataType::Datetime(TimeUnit::Milliseconds, None),
        DataType::List(Box::new(DataType::Int64)),
    ] {
        let list = DataType::List(Box::new(inner));
        dtypes.push((format!("{list}"), list));
    }
    let policy = dageist_polars_fuzz::asked_policy();
    // A struct, an array and a decimal have no word, which the document dtype refuses.
    dtypes
        .into_iter()
        .filter_map(|(label, dtype)| {
            dageist_engine_contract::DocumentDtype::new(from_polars_dtype(&dtype), policy)
                .ok()
                .map(|word| (label, word.to_string()))
        })
        .collect()
}

fn targets_named(labels: Option<&[&str]>) -> Choices<String> {
    let mut axis = Choices::new("target");
    for (label, word) in words() {
        if labels.is_none_or(|labels| labels.contains(&label.as_str())) {
            axis = axis.with(label, word);
        }
    }
    axis
}

fn targets() -> Choices<String> {
    targets_named(None).leave_out(
        "an array, a struct, a decimal, a categorical or an enum",
        "a document holds no word for the dtype, so no call gives it",
    )
}

/// The call of `json_decode` into `word`.
fn decoding(word: &str) -> Value {
    call(DECODE, json!({ "dtype": dtype(word) }))
}

/// The call of `json_decode` into `word` after the column `column`.
fn decode(column: &str, word: &str) -> Value {
    column_then(column, vec![decoding(word)])
}

/// The other table of a join: the columns of `table` under the names a join's right key reads.
fn other_of(table: &DataFrame) -> DataFrame {
    let mut other = table.clone();
    let names: Vec<PlSmallStr> = table
        .get_column_names()
        .iter()
        .map(|name| format!("r{name}").into())
        .collect();
    other.set_column_names(&names).expect("names that differ");
    other
}

/// The case of `expression` at `context` on `table`, or of the step that reads it there.
fn case_at(context: Context, expression: Value, table: &DataFrame) -> Result<Case, String> {
    at_with(context, expression, table.clone(), other_of(table))
}

/// The helpers that the contexts read beside the column of a cell: `k`, `n`, `m` and `f`.
fn with_helpers(column: Series) -> DataFrame {
    let helpers = World::get()
        .frame()
        .select(["k", "n", "m", "f"])
        .expect("the world holds its helpers");
    let mut columns = vec![column.into()];
    columns.extend(helpers.columns().iter().cloned());
    DataFrame::new(3, columns).expect("columns of three rows")
}

fn strings(values: [Option<&str>; 3]) -> Series {
    Series::new("s".into(), values)
}

/// The outcome of the step that holds `expression` at `context`, with the full dtype of its
/// last call held to Polars'.
fn judged(
    context: Context,
    expression: &Value,
    table: &DataFrame,
    engine: Engine,
) -> Judged<Outcome> {
    let built = || case_at(context, expression.clone(), table);
    let judged = question().on(engine).judge(built());
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match built().ok().as_ref().and_then(exact_end_dtype_difference) {
        Some(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
        None => judged,
    }
}

// ---------------------------------------------------------------------------
// The receivers

/// The receivers: the column of every dtype of the world, but the `String` one, which is a column
/// of the JSON `null`, as every dtype reads it, so that the rows decide nothing.
fn receivers() -> Choices<Column> {
    World::get().columns("receiver")
}

fn receiver_table(column: &Column) -> DataFrame {
    let held = if column.dtype == DataType::String {
        strings([Some("null"), None, Some("null")]).with_name(column.name.as_str().into())
    } else {
        World::get()
            .frame()
            .column(&column.name)
            .expect("the world holds the column")
            .as_materialized_series()
            .clone()
    };
    with_helpers(held)
}

#[derive(Default, Clone)]
struct OfReceivers {
    receiver: Option<Column>,
    target: Option<String>,
    context: Option<Context>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_receiver(point: &OfReceivers) -> Judged<Outcome> {
    let column = point.receiver.as_ref().expect("a receiver");
    let table = shaped(
        &receiver_table(column),
        point.rows.unwrap_or(TableRows::AsTheyAre),
    );
    judged(
        point.context.expect("a context"),
        &decode(&column.name, point.target.as_ref().expect("a dtype")),
        &table,
        point.engine.expect("an engine"),
    )
}

/// The context of a select, which the grid of every dtype word asks in.
fn select_alone() -> Choices<Context> {
    contexts("context").keep_unless(|label, _| {
        (label != "select").then(|| {
            "the grid of the receivers in every context crosses them, with an integer, a string \
             and a list as the dtype"
                .to_owned()
        })
    })
}

fn receiver_verdicts() -> Verdicts<Outcome> {
    Grid::<OfReceivers>::new("json-decode-receivers")
        .axis(receivers(), |point, column| {
            point.receiver = Some(column.clone());
        })
        .axis(targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(select_alone(), |point, context| {
            point.context = Some(*context)
        })
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_receiver)
}

fn receiver_context_verdicts() -> Verdicts<Outcome> {
    Grid::<OfReceivers>::new("json-decode-receivers-in-contexts")
        .axis(receivers(), |point, column| {
            point.receiver = Some(column.clone());
        })
        .axis(
            targets_named(Some(&["Boolean", "Int64", "String", "List(Int64)"])).leave_out(
                "every other dtype word",
                "the grid of the receivers crosses every dtype word in a select; a context takes \
                 the call by its dtype, a predicate a `Boolean` and another position a value of \
                 any dtype, of which these hold an integer, a string and a list",
            ),
            |point, target| point.target = Some(target.clone()),
        )
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_receiver)
}

// ---------------------------------------------------------------------------
// The strings

/// What a call reads: a column of the strings of three rows, or a literal of one string.
#[derive(Clone, Copy)]
enum Strings {
    Column([Option<&'static str>; 3]),
    Literal(&'static str),
}

impl Strings {
    /// The strings that are read, each as one value or not.
    fn read(self) -> Vec<&'static str> {
        match self {
            Self::Column(held) => held.into_iter().flatten().collect(),
            Self::Literal(held) => vec![held],
        }
    }

    /// The column `s` of the table of a cell. A call of a literal reads none of it.
    fn column(self) -> Series {
        match self {
            Self::Column(held) => strings(held),
            Self::Literal(_) => strings([Some("1"), None, Some("3")]),
        }
    }

    /// The call of `json_decode` into `word` that reads them.
    fn decoded(self, word: &str) -> Value {
        match self {
            Self::Column(_) => decode("s", word),
            Self::Literal(held) => then(string_literal(held), [decoding(word)]),
        }
    }
}

fn string_shapes() -> Choices<Strings> {
    let columns = [
        ("integers", [Some("1"), None, Some("3")]),
        ("the JSON null", [Some("null"), None, Some("null")]),
        ("JSON strings", [Some(r#""a""#), None, Some(r#""b""#)]),
        (
            "datetime strings with and without an offset",
            [
                Some(r#""2024-01-02T03:04:05""#),
                None,
                Some(r#""2024-06-07T08:09:10+09:00""#),
            ],
        ),
        ("arrays", [Some("[1]"), None, Some("[2, 3]")]),
        ("values of two kinds", [Some("true"), None, Some("1")]),
        ("a string of no value", [Some("1"), Some(""), Some("3")]),
        ("a string of two values", [Some("1,2"), None, Some("3")]),
        (
            "a string of no value and one of two",
            [Some(""), Some("1,2"), Some("3")],
        ),
        (
            "strings of parts of one value",
            [Some(r#""x"#), Some(r#"y""#), Some("1,2")],
        ),
        ("strings of no value", [Some(""), Some(""), Some("")]),
        (TWO_THEN_ONE_THEN_NONE, [Some("1,2"), Some("3"), Some("")]),
        ("a string that is no JSON", [Some("x"), None, Some("3")]),
    ];
    let literals = [
        ("a literal of one value", "1"),
        ("a literal of the JSON null", "null"),
        ("a literal of a JSON string", r#""a""#),
        (
            "a literal of a datetime string",
            r#""2024-01-02T03:04:05+09:00""#,
        ),
        ("a literal of an array", "[1, 2]"),
        ("a literal of no value", ""),
        ("a literal of two values", "1,2"),
        ("a literal that is no JSON", "x"),
    ];
    let mut axis = Choices::new("strings");
    for (label, held) in columns {
        axis = axis.with(label, Strings::Column(held));
    }
    for (label, held) in literals {
        axis = axis.with(label, Strings::Literal(held));
    }
    axis
}

/// The dtype of Polars that `word` writes.
fn dtype_of(word: &str) -> Option<DataType> {
    let dtype =
        dageist_engine_contract::DocumentDtype::parse(word, dageist_polars_fuzz::asked_policy())
            .ok()?;
    dageist_polars::polars_types::try_to_polars_dtype(dtype.as_dtype()).ok()
}

/// The value each string gives where it is read alone, as `word`, or `None` where a string is not
/// read as the dtype.
fn read_alone(strings_held: Strings, word: &str) -> Option<Series> {
    let dtype = dtype_of(word)?;
    let held = match strings_held {
        Strings::Column(held) => held.to_vec(),
        Strings::Literal(held) => vec![Some(held); 3],
    };
    let frames: Vec<_> = held
        .into_iter()
        .map(|string| {
            DataFrame::new(1, vec![Series::new("s".into(), [string]).into()])
                .expect("one row")
                .lazy()
                .select([col("s").str().json_decode(dtype.clone())])
        })
        .collect();
    let joined = concat(frames, Default::default()).ok()?;
    let read = panics::watch(|| joined.clone().collect_with_engine(Engine::InMemory))
        .ok()?
        .ok()?;
    let QueryResult::Single(read) = read else {
        return None;
    };
    Some(read.column("s").ok()?.as_materialized_series().clone())
}

/// The table the step of `case` gives on `engine`, its columns named by their positions.
fn given(case: &Case, engine: Engine) -> Result<DataFrame, String> {
    let step = &case.document.steps()[0];
    // The one table a case connects is the other table of a join.
    let tables = |name: &str| (name == "other").then(|| other_of(&case.working).lazy());
    let connected = dageist_polars_fuzz::ask::Connected::tables(&tables);
    let mut out = panics::watch(|| {
        dageist_polars_fuzz::ask::collect_on(engine, step, 0, &case.working, connected, 100)
    })
    .map_err(|panic| format!("Polars panicked: {panic}"))??;
    let names: Vec<PlSmallStr> = (0..out.width()).map(|at| format!("c{at}").into()).collect();
    out.set_column_names(&names)
        .map_err(|error| error.to_string())?;
    Ok(out)
}

/// The rows of `table`, each as its values are written.
fn rows_written(table: &DataFrame) -> Vec<String> {
    (0..table.height())
        .map(|row| {
            table
                .columns()
                .iter()
                .map(|column| format!("{}", column.get(row).expect("a row of the table")))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect()
}

/// Whether two tables of one step hold the same values at the same rows, or, where the rows are
/// not `ordered`, the same rows in any order. The values are read and ordered here and not by
/// Polars, whose comparison and sort panic on the list of `Datetime` values that a condition gives.
fn same_table(got: &DataFrame, wanted: &DataFrame, ordered: bool) -> bool {
    let (mut got_rows, mut wanted_rows) = (rows_written(got), rows_written(wanted));
    if !ordered {
        got_rows.sort();
        wanted_rows.sort();
    }
    got.schema() == wanted.schema() && got_rows == wanted_rows
}

/// Whether the keys of the `sort` of `context` that reads `expression` differ in every row of
/// `table`, so that the sort gives its rows in one order.
fn sort_keys_differ(
    context: Context,
    expression: &Value,
    table: &DataFrame,
    engine: Engine,
) -> bool {
    let select = context.name().replacen("sort", "select", 1);
    let keys = Context::from_name(&select)
        .ok_or_else(String::new)
        .and_then(|select| case_at(select, expression.clone(), table))
        .and_then(|case| given(&case, engine));
    keys.is_ok_and(|keys| {
        let mut rows = rows_written(&keys);
        rows.sort();
        rows.dedup();
        rows.len() == table.height()
    })
}

/// Whether the expression of `context` is a key of a window of no aggregation: the step gives the
/// column beside it, which no value of the key reaches.
fn is_a_window_key(context: Context) -> bool {
    matches!(
        context.nested(),
        Some(Nested::PartitionBy | Nested::OrderBy)
    )
}

/// Whether the grid holds the count of rows of a step at `context`, on `rows`, where the values
/// cannot be held: of a literal where `literal` is true and of a column where it is not, of a
/// dtype of one value where `one_value_dtype` is true.
///
/// It holds the count:
///
/// - on a table of no row, where no value gives a row or takes one away;
/// - for `Null`, which has one value;
/// - in a `select` and a `sort`, which give a row for each row, and in an aggregate, which gives a
///   row for each group of another column;
/// - in a `filter` or a group key that reads a key of a window, which reaches no output;
/// - for a literal, which gives one value for every row, in a group key, which then gives one
///   group, and where a condition of it is the predicate of a `filter`, which takes the column `f`
///   or its negation, each of which keeps one row of the table.
///
/// Elsewhere the count of rows can depend on the values. Polars refuses a key of a window in a
/// `join`, and the walk refuses a `having` predicate of several values, so no `having` step of a
/// key of a window is compared.
fn holds_the_count(
    literal: bool,
    one_value_dtype: bool,
    context: Context,
    rows: TableRows,
) -> bool {
    if rows == TableRows::None || one_value_dtype {
        return true;
    }
    match context.outer() {
        Outer::Select | Outer::Sort | Outer::Aggregate => true,
        Outer::Filter => {
            is_a_window_key(context)
                || (literal && context.nested() == Some(Nested::ConditionPredicate))
        }
        Outer::GroupKey => is_a_window_key(context) || (literal && context.nested().is_none()),
        _ => false,
    }
}

/// Whether the dtype `word` writes has one value: `Null`.
fn has_one_value(word: &str) -> bool {
    dtype_of(word) == Some(DataType::Null)
}

/// Why a count of rows is not held.
const ROWS_BY_VALUES: &str =
    "rows not compared: the values cannot be held, and the count of rows can depend on them";

/// Why no value is held where the expression is a key of a window.
const NO_VALUE_OUT: &str = "values not compared: a key of a window reaches no output";

/// What comparing the table of a step both allow with the one that reading each string alone gives
/// says.
enum Compared {
    Same,
    /// The words of how they differ.
    Differs(String),
    /// Why the two are not compared, as the tally counts it.
    Not(&'static str),
}

/// Compares Polars' table for a step both allow with the one that reading each string alone
/// gives. Both steps run on the table of the strings and of a column `d`, the one decoding the
/// strings and the other reading `d`, cast to its own dtype so that no join takes it for a column
/// key that it coalesces. `d` holds the values read alone, and a literal is compared with its
/// first value. Where the values cannot be held, as of a literal of no value or of two, or of a
/// literal on a table of no row, `d` holds only nulls, on no row where the table has none, and the
/// rows of the two tables are counted where the grid holds their count.
fn compared(
    context: Context,
    strings_held: Strings,
    word: &str,
    rows: TableRows,
    engine: Engine,
) -> Compared {
    let read_as_json = |string: &str| serde_json::from_str::<Value>(string).is_ok();
    let one_value_each = strings_held
        .read()
        .iter()
        .all(|string| read_as_json(string));
    let literal = match strings_held {
        // A column of no row holds no string.
        Strings::Column(held) if !one_value_each && rows == TableRows::AsTheyAre => {
            return compared_where_values_are_not_one(context, held, word, engine);
        }
        // Polars allows the step only where it does not read the literal.
        Strings::Literal(held) if !read_as_json(&format!("[{held}]")) => {
            return Compared::Not("rows not compared: a literal that is no JSON is not read");
        }
        Strings::Literal(_) => true,
        Strings::Column(_) => false,
    };
    let values_held = !literal || (one_value_each && rows == TableRows::AsTheyAre);
    // A table of no row holds no value to read, only a column of the dtype, and a literal of no
    // value or of two gives none to read.
    let read = if values_held && rows == TableRows::AsTheyAre {
        read_alone(strings_held, word)
    } else {
        dtype_of(word).map(|dtype| Series::full_null("s".into(), 3, &dtype))
    };
    let Some(read) = read else {
        return Compared::Not("rows not compared: a string is not read as the dtype alone");
    };
    let mut table = with_helpers(strings_held.column());
    table
        .with_column(read.with_name("d".into()).into())
        .expect("a column of three rows");
    let table = shaped(&table, rows);
    let Ok(decoded) = case_at(context, strings_held.decoded(word), &table) else {
        return Compared::Not("rows not compared: the step is not built");
    };
    let mut read_again = Vec::new();
    if literal {
        read_again.push(call("Expr.first", json!({})));
    }
    read_again.push(call("Expr.cast", json!({ "dtype": dtype(word) })));
    let Ok(wanted) = case_at(context, column_then("d", read_again), &table) else {
        return Compared::Not("rows not compared: the step of the values read is not built");
    };
    let got = match given(&decoded, engine) {
        Ok(got) => got,
        Err(error) => {
            return Compared::Differs(format!("Polars gives no table of the step: {error}"));
        }
    };
    let Ok(wanted) = given(&wanted, engine) else {
        return Compared::Not("rows not compared: Polars refuses the step of the values read");
    };
    if !values_held {
        return if !holds_the_count(literal, has_one_value(word), context, rows) {
            Compared::Not(ROWS_BY_VALUES)
        } else if got.height() != wanted.height() {
            Compared::Differs(format!(
                "Polars gives {} rows, where the first value of the column d gives {}",
                got.height(),
                wanted.height()
            ))
        } else if is_a_window_key(context) {
            Compared::Not(NO_VALUE_OUT)
        } else if one_value_each {
            Compared::Not("values not compared: a literal on a table of no row")
        } else {
            Compared::Not("rows counted alone: a literal of no value or of two")
        };
    }
    let name = context.name();
    let sorts = name.starts_with("sort");
    // A group and a join keep no order of the rows.
    let grouped = ["aggregate", "group_key", "having", "join"]
        .iter()
        .any(|unordered| name.starts_with(unordered));
    let read_again = {
        let mut read_again = vec![call("Expr.cast", json!({ "dtype": dtype(word) }))];
        if literal {
            read_again.insert(0, call("Expr.first", json!({})));
        }
        column_then("d", read_again)
    };
    let keys_differ = sorts && sort_keys_differ(context, &read_again, &table, engine);
    if !same_table(&got, &wanted, keys_differ || !(sorts || grouped)) {
        Compared::Differs(format!(
            "Polars gives {got:?}, where reading each string alone gives {wanted:?}"
        ))
    } else if is_a_window_key(context) {
        Compared::Not(NO_VALUE_OUT)
    } else if sorts && !keys_differ {
        Compared::Not("order not compared: the sort keys do not differ in every row")
    } else {
        Compared::Same
    }
}

/// Compares Polars' table for a step both allow over a column of strings that are not one JSON
/// value each, on rows. No value of a string of no value or of two can be held. The column `d`
/// holds the value of each string of one value and a null for each other one. Where the grid holds
/// the count of rows, it is held to the one that `d` gives, and in a `select`, which keeps each
/// row, the rows whose own string is one value are held too.
fn compared_where_values_are_not_one(
    context: Context,
    held: [Option<&'static str>; 3],
    word: &str,
    engine: Engine,
) -> Compared {
    let read_as_json = |string: &str| serde_json::from_str::<Value>(string).is_ok();
    let one_value = held.map(|string| string.is_none_or(read_as_json));
    let readable = held.map(|string| string.filter(|string| read_as_json(string)));
    let Some(read) = read_alone(Strings::Column(readable), word) else {
        return Compared::Not("rows not compared: a string is not read as the dtype alone");
    };
    let mut table = with_helpers(strings(held));
    table
        .with_column(read.with_name("d".into()).into())
        .expect("a column of three rows");
    let Ok(decoded) = case_at(context, decode("s", word), &table) else {
        return Compared::Not("rows not compared: the step is not built");
    };
    let read_again = column_then(
        "d",
        vec![call("Expr.cast", json!({ "dtype": dtype(word) }))],
    );
    let Ok(wanted) = case_at(context, read_again, &table) else {
        return Compared::Not("rows not compared: the step of the values read is not built");
    };
    let got = match given(&decoded, engine) {
        Ok(got) => got,
        Err(error) => {
            return Compared::Differs(format!("Polars gives no table of the step: {error}"));
        }
    };
    let Ok(wanted) = given(&wanted, engine) else {
        return Compared::Not("rows not compared: Polars refuses the step of the values read");
    };
    if !holds_the_count(false, has_one_value(word), context, TableRows::AsTheyAre) {
        return Compared::Not(ROWS_BY_VALUES);
    }
    if got.height() != wanted.height() {
        return Compared::Differs(format!(
            "Polars gives {} rows, where the column of the values read gives {}",
            got.height(),
            wanted.height()
        ));
    }
    if is_a_window_key(context) {
        return Compared::Not(NO_VALUE_OUT);
    }
    if !context.name().starts_with("select") {
        return Compared::Not(
            "rows counted alone: strings that are not one value each, where no row is kept as it is",
        );
    }
    let differs = one_value
        .iter()
        .zip(rows_written(&got).iter().zip(&rows_written(&wanted)))
        .any(|(one_value, (got, wanted))| *one_value && got != wanted);
    if differs || got.schema() != wanted.schema() {
        Compared::Differs(format!(
            "Polars gives {got:?}, where reading each string of one value gives {wanted:?} at its \
             row"
        ))
    } else if one_value.contains(&true) {
        Compared::Not("rows of one value held, the other rows counted alone")
    } else {
        Compared::Not("rows counted alone: no string is one value")
    }
}

#[derive(Default, Clone)]
struct OfStrings {
    strings: Option<Strings>,
    target: Option<String>,
    context: Option<Context>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_strings(point: &OfStrings) -> Judged<Outcome> {
    let held = point.strings.expect("strings");
    let word = point.target.as_ref().expect("a dtype");
    let context = point.context.expect("a context");
    let engine = point.engine.expect("an engine");
    let rows = point.rows.unwrap_or(TableRows::AsTheyAre);
    let table = shaped(&with_helpers(held.column()), rows);
    let judged = judged(context, &held.decoded(word), &table, engine);
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match compared(context, held, word, rows, engine) {
        Compared::Same => judged.note("rows held to the strings read alone"),
        Compared::Differs(words) => {
            Judged::new(Outcome::DtypeDiffers(words)).decided_by("the rows read")
        }
        Compared::Not(why) => judged.note(why),
    }
}

fn string_verdicts() -> Verdicts<Outcome> {
    Grid::<OfStrings>::new("json-decode-strings")
        .axis(string_shapes(), |point, held| point.strings = Some(*held))
        .axis(targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(
            table_rows().keep_unless(|label, rows| {
                (*rows == TableRows::AllNull).then(|| {
                    format!(
                        "{label}: a table of nulls holds no string, as the grid of receivers holds"
                    )
                })
            }),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_strings)
}

// ---------------------------------------------------------------------------
// The calls that follow

/// A call that reads the time unit or the time zone of the decoded value: after it, or given it
/// as an argument.
#[derive(Clone, Copy)]
enum Follower {
    FillNull,
    FillNullOfTheOther,
    Then,
    Otherwise,
    Equals,
    EqualsOfTheOther,
    Subtract,
    OffsetBy,
    Truncate,
    OffsetByThenFillNull,
    Add,
    AddOfTheOther,
    Append,
    AppendOfTheOther,
    CastTimeUnit,
    ReshapeThenFillNull,
    ReshapeThenOffsetBy,
    ReshapeThenAppend,
}

/// The expression of `follower` around the decoded value and the column `other`.
fn followed(follower: Follower, decoded: Value, other: &str) -> Value {
    let fill_null = |value: Value| call("Expr.fill_null", json!({ "value": value }));
    let condition = |statement: Value, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": statement })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    let offset_by = || call("Expr.dt.offset_by", json!({ "by": string_literal("1d") }));
    let append = |other: Value| {
        call(
            "Expr.append",
            json!({ "other": other, "upcast": boolean(false) }),
        )
    };
    let reshape = || {
        call(
            "Expr.reshape",
            json!({ "dimensions": many(vec![integer(-1)]) }),
        )
    };
    match follower {
        Follower::FillNull => then(decoded, [fill_null(column(other))]),
        Follower::FillNullOfTheOther => column_then(other, vec![fill_null(decoded)]),
        Follower::Then => condition(decoded, column(other)),
        Follower::Otherwise => condition(column(other), decoded),
        Follower::Equals => then(
            decoded,
            [call("Expr.eq", json!({ "other": column(other) }))],
        ),
        Follower::EqualsOfTheOther => {
            column_then(other, vec![call("Expr.eq", json!({ "other": decoded }))])
        }
        Follower::Subtract => then(
            decoded,
            [call("Expr.sub", json!({ "other": column(other) }))],
        ),
        Follower::OffsetBy => then(decoded, [offset_by()]),
        Follower::Truncate => then(
            decoded,
            [call(
                "Expr.dt.truncate",
                json!({ "every": string_literal("1d") }),
            )],
        ),
        Follower::OffsetByThenFillNull => then(decoded, [offset_by(), fill_null(column(other))]),
        Follower::Add => then(
            decoded,
            [call("Expr.add", json!({ "other": column(other) }))],
        ),
        Follower::AddOfTheOther => {
            column_then(other, vec![call("Expr.add", json!({ "other": decoded }))])
        }
        Follower::Append => then(decoded, [append(column(other))]),
        Follower::AppendOfTheOther => column_then(other, vec![append(decoded)]),
        Follower::CastTimeUnit => then(
            decoded,
            [call(
                "Expr.dt.cast_time_unit",
                json!({ "time_unit": choice("ms") }),
            )],
        ),
        Follower::ReshapeThenFillNull => then(decoded, [reshape(), fill_null(column(other))]),
        Follower::ReshapeThenOffsetBy => then(decoded, [reshape(), offset_by()]),
        Follower::ReshapeThenAppend => then(decoded, [reshape(), append(column(other))]),
    }
}

/// The calls that stand in either position beside another value of the decoded dtype.
const BESIDE: [(&str, Follower); 7] = [
    ("fill_null of the other", Follower::FillNull),
    ("the other's fill_null of it", Follower::FillNullOfTheOther),
    ("then it, otherwise the other", Follower::Then),
    ("then the other, otherwise it", Follower::Otherwise),
    ("eq the other", Follower::Equals),
    ("the other's eq of it", Follower::EqualsOfTheOther),
    ("sub the other", Follower::Subtract),
];

/// The calls that follow a decoded `Datetime`.
fn followers() -> Choices<Follower> {
    Choices::of(
        "follower",
        BESIDE.into_iter().chain([
            ("dt.offset_by", Follower::OffsetBy),
            ("dt.truncate", Follower::Truncate),
            (
                "dt.offset_by, then fill_null of the other",
                Follower::OffsetByThenFillNull,
            ),
            ("dt.cast_time_unit", Follower::CastTimeUnit),
            (
                "reshape to (-1), then fill_null of the other",
                Follower::ReshapeThenFillNull,
            ),
            (
                "reshape to (-1), then dt.offset_by",
                Follower::ReshapeThenOffsetBy,
            ),
        ]),
    )
}

/// The calls that follow a decoded `Duration`.
fn duration_followers() -> Choices<Follower> {
    Choices::of(
        "follower",
        BESIDE.into_iter().chain([
            ("add the other", Follower::Add),
            ("the other's add of it", Follower::AddOfTheOther),
            ("append of the other, no upcast", Follower::Append),
            (
                "the other's append of it, no upcast",
                Follower::AppendOfTheOther,
            ),
            ("dt.cast_time_unit", Follower::CastTimeUnit),
            (
                "reshape to (-1), then append of the other, no upcast",
                Follower::ReshapeThenAppend,
            ),
        ]),
    )
}

/// The strings a `Datetime` reads, and beside them the column `o`: a `Datetime` in the time unit
/// of `word` and in the time zone `zone`.
fn followed_table(word: &str, zone: Option<&str>) -> DataFrame {
    let dtype =
        dageist_engine_contract::DocumentDtype::parse(word, dageist_polars_fuzz::asked_policy())
            .expect("a dtype word");
    let dtype = dageist_polars::polars_types::try_to_polars_dtype(dtype.as_dtype())
        .expect("a dtype of Polars");
    let DataType::Datetime(unit, _) = dtype else {
        panic!("{word} is no `Datetime`");
    };
    let zone = TimeZone::opt_try_new(zone).expect("a zone Polars knows");
    let other = Series::new("o".into(), [Some(0_i64), None, Some(86_400_000)])
        .cast(&DataType::Datetime(unit, zone))
        .expect("a column of the dtype");
    let mut table = with_helpers(strings([
        Some(r#""2024-01-02T03:04:05""#),
        None,
        Some(r#""2024-06-07T08:09:10""#),
    ]));
    table
        .with_column(other.into())
        .expect("a column of three rows");
    table
}

/// The strings a `Duration` reads, and beside them the column `o`: a `Duration` in the time unit
/// of `word`, or, where `same` is false, in another.
fn duration_table(word: &str, same: bool) -> DataFrame {
    let Some(DataType::Duration(unit)) = dtype_of(word) else {
        panic!("{word} is no `Duration`");
    };
    let unit = match (same, unit) {
        (true, unit) => unit,
        (false, TimeUnit::Microseconds) => TimeUnit::Milliseconds,
        (false, _) => TimeUnit::Microseconds,
    };
    let other = Series::new("o".into(), [Some(0_i64), None, Some(86_400_000)])
        .cast(&DataType::Duration(unit))
        .expect("a column of the dtype");
    let mut table = with_helpers(strings([Some("3600000"), None, Some("7200000")]));
    table
        .with_column(other.into())
        .expect("a column of three rows");
    table
}

#[derive(Default, Clone)]
struct OfDurations {
    target: Option<String>,
    follower: Option<Follower>,
    same: Option<bool>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

/// The select of `follower` around the column `s` of `table` decoded into `word`.
fn judged_follower_of(
    follower: Follower,
    word: &str,
    table: &DataFrame,
    engine: Engine,
) -> Judged<Outcome> {
    let expression = followed(follower, decode("s", word), "o");
    let select = Context::from_name("select").expect("the context of a select");
    judged(select, &expression, table, engine)
}

fn judged_duration(point: &OfDurations) -> Judged<Outcome> {
    let word = point.target.as_ref().expect("a dtype");
    let table = shaped(
        &duration_table(word, point.same.expect("a time unit")),
        point.rows.unwrap_or(TableRows::AsTheyAre),
    );
    judged_follower_of(
        point.follower.expect("a call"),
        word,
        &table,
        point.engine.expect("an engine"),
    )
}

/// The rows of the tables of the grids of the calls that follow.
fn rows_of_followers() -> Choices<TableRows> {
    table_rows().keep_unless(|label, rows| {
        (*rows == TableRows::AllNull)
            .then(|| format!("{label}: the time unit and the time zone are read from the dtype"))
    })
}

fn duration_verdicts() -> Verdicts<Outcome> {
    let others = Choices::of(
        "other",
        [("of its time unit", true), ("of another time unit", false)],
    );
    Grid::<OfDurations>::new("json-decode-followed-durations")
        .axis(duration_targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(duration_followers(), |point, follower| {
            point.follower = Some(*follower);
        })
        .axis(others, |point, same| point.same = Some(*same))
        .axis(rows_of_followers(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_duration)
}

/// The time zones of the column beside the decoded one.
fn zones_beside() -> Choices<Option<&'static str>> {
    Choices::of(
        "other",
        [
            ("in UTC", Some("UTC")),
            ("in Asia/Tokyo", Some("Asia/Tokyo")),
            ("in no time zone", None),
        ],
    )
}

#[derive(Default, Clone)]
struct OfFollowers {
    target: Option<String>,
    follower: Option<Follower>,
    zone: Option<Option<&'static str>>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_follower(point: &OfFollowers) -> Judged<Outcome> {
    let word = point.target.as_ref().expect("a dtype");
    let table = shaped(
        &followed_table(word, point.zone.expect("a time zone")),
        point.rows.unwrap_or(TableRows::AsTheyAre),
    );
    judged_follower_of(
        point.follower.expect("a call"),
        word,
        &table,
        point.engine.expect("an engine"),
    )
}

/// The dtype words of a `Datetime`.
fn datetime_targets() -> Choices<String> {
    targets().keep_unless(|label, _| {
        if label.starts_with("Duration") {
            Some(format!(
                "{label}: the grid of the calls that follow a decoded `Duration` crosses it"
            ))
        } else {
            (!label.starts_with("Datetime"))
                .then(|| format!("{label}: it has no time unit and no time zone"))
        }
    })
}

/// The dtype words of a `Duration`.
fn duration_targets() -> Choices<String> {
    targets().keep_unless(|label, _| {
        if label.starts_with("Datetime") {
            Some(format!(
                "{label}: the grid of the calls that follow a decoded `Datetime` crosses it"
            ))
        } else {
            (!label.starts_with("Duration")).then(|| format!("{label}: it has no time unit"))
        }
    })
}

fn follower_verdicts() -> Verdicts<Outcome> {
    Grid::<OfFollowers>::new("json-decode-followed")
        .axis(datetime_targets(), |point, target| {
            point.target = Some(target.clone());
        })
        .axis(followers(), |point, follower| {
            point.follower = Some(*follower);
        })
        .axis(zones_beside(), |point, zone| point.zone = Some(*zone))
        .axis(rows_of_followers(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_follower)
}

/// The shape in which Polars gives a string of one value a value of the string before it.
const TWO_THEN_ONE_THEN_NONE: &str = "a string of two values, then one of one and one of none";

/// The shapes of the strings in which a string holds no JSON value or more than one.
const NOT_ONE_VALUE: [&str; 6] = [
    TWO_THEN_ONE_THEN_NONE,
    "a string of no value",
    "a string of two values",
    "a string of no value and one of two",
    "strings of parts of one value",
    "strings of no value",
];

/// The shapes of the strings in which a value that is no `null` can be read as another kind than
/// the dtype's.
const HOLDING_A_VALUE: [&str; 11] = [
    TWO_THEN_ONE_THEN_NONE,
    "integers",
    "JSON strings",
    "datetime strings with and without an offset",
    "arrays",
    "values of two kinds",
    "a string of no value",
    "a string of two values",
    "a string of no value and one of two",
    "strings of parts of one value",
    "a string that is no JSON",
];

/// The literals of the strings axis.
const LITERALS: [&str; 8] = [
    "a literal of one value",
    "a literal of the JSON null",
    "a literal of a JSON string",
    "a literal of a datetime string",
    "a literal of an array",
    "a literal of no value",
    "a literal of two values",
    "a literal that is no JSON",
];

/// The literals that hold no JSON value or more than one.
const LITERALS_NOT_ONE_VALUE: [&str; 2] = ["a literal of no value", "a literal of two values"];

/// The literals in which a value that is no `null` can be read as another kind than the dtype's.
const LITERALS_HOLDING_A_VALUE: [&str; 6] = [
    "a literal of one value",
    "a literal of a JSON string",
    "a literal of a datetime string",
    "a literal of an array",
    "a literal of two values",
    "a literal that is no JSON",
];

/// The dtype word that has no class: a `List` of lists.
const LIST_OF_LISTS: &str = "list[list[i64]]";

/// What the walk says of a call given a dtype that has no class.
const OF_NO_CLASS: &str = "the dtype of an argument of `Expr.str.json_decode` is not known";

/// What the walk cannot tell of a dtype that has no class.
fn known_of_a_list_of_lists() -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().is("target", LIST_OF_LISTS),
        "the walk reads the dtype a call is given by its class, and a `List` of lists has none, so \
         it cannot tell what the call gives, where Polars gives it (#237)",
    )
    .saying(OF_NO_CLASS)
}

/// What the walk refuses of a `having` predicate on a table of no row, which has no group.
fn known_of_having() -> [Known<Kind>; 2] {
    let no_group = || {
        Pattern::new()
            .is("table", "no rows")
            .starts("context", "having")
    };
    [
        Known::new(
            Kind::WalkRefusesOnly,
            no_group(),
            "Polars refuses a `having` predicate of several values only where a group holds them, \
             and a table of no row has no group: the rule refuses it whatever the rows, stricter by \
             design",
        )
        .saying("rule having-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            no_group(),
            "Polars casts a `having` predicate that is no `Boolean` only where a group holds a \
             value, and a table of no row has no group: the rule refuses it whatever the rows, \
             stricter by design",
        )
        .saying("rule having-casts-to-boolean"),
    ]
}

/// What the walk refuses of a condition that gives the predicate of a filter.
fn known_of_a_condition_of_a_filter() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new()
            .is("context", "filter > condition.value")
            .is("target", "Boolean"),
        "the walk refuses a condition that gives the predicate of a filter and a null for the \
         other rows by the rule filter-predicate-is-boolean, whatever the call and its receiver \
         are: Polars takes the condition as a `Boolean` where it takes the receiver or does not \
         evaluate the call",
    )
    .saying("rule filter-predicate-is-boolean")
}

/// The receivers that are no `String`: what the walk refuses of them and Polars takes.
fn known_of_receivers_in_contexts() -> Vec<Known<Kind>> {
    let mut known = known_of_having().to_vec();
    known.push(known_of_a_condition_of_a_filter());
    let refused = "invalid series dtype: expected `String`, got";
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("table", ["no rows", "every column all null"])
                .contains_one_of("context", ["condition.value"]),
            "Polars refuses a receiver that is no `String` only where it evaluates the call, which \
             it does not in a value of a condition that no row takes: the walk refuses the \
             receiver whatever the rows, stricter by design",
        )
        .saying(refused),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("table", "no rows")
                .contains_one_of("context", ["over.order_by", "over.partition_by"]),
            "Polars refuses a receiver that is no `String` only where it evaluates the call, which \
             it does not in a key of a window on a table of no row: the walk refuses the receiver \
             whatever the rows, stricter by design",
        )
        .saying(refused),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("receiver", NO_CLASS),
            "the tables have no class for `Categorical` or `Enum`, so the walk cannot \
             tell what a call gives of one or whether it takes it, where Polars does not evaluate \
             the call and takes it (#237)",
        )
        .saying("is not known"),
    );
    known
}

/// What the walk and Polars say of strings that are not one JSON value each, and what only the
/// rows decide. The outcomes of a column of strings that are not one value each depend on the
/// Polars engine and on how many threads Polars has, so that the cells of a line move from one run
/// to another.
fn known_of_strings() -> Vec<Known<Kind>> {
    let mut known = known_of_having().to_vec();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("target", LIST_OF_LISTS),
            "the walk reads the dtype a call is given by its class, and a `List` of lists has none, \
             so it cannot tell what the call gives, where Polars gives it. The cells and their count \
             depend on how many threads Polars has (#237)",
        )
        .saying(OF_NO_CLASS),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter > condition.value")
                .is("target", "Boolean"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars takes \
             the condition as a `Boolean`. The cells and their count depend on how many threads \
             Polars has, as the strings decide which of them Polars refuses",
        )
        .saying("rule filter-predicate-is-boolean"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("target", "Binary"),
            "Polars reads no JSON into a `Binary` and says so where it evaluates the call; where it \
             does not, such as in a value of a condition that no row takes, it allows the step: the \
             walk refuses the call whatever the rows and the context, stricter by design",
        )
        .saying("deserialization from JSON is not implemented for `BinaryView`"),
    );
    let strings = |shapes: &[&'static str]| Pattern::new().one_of("strings", shapes.to_vec());
    let mut holding = HOLDING_A_VALUE.to_vec();
    holding.extend(LITERALS_HOLDING_A_VALUE);
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            strings(&holding),
            "a string holds a value of another JSON kind than the dtype, such as a string where the \
             dtype is numeric, which Polars refuses at execution: the walk reads no string, so the \
             values decide it. The cells and their count depend on how many threads Polars has",
        )
        .saying("error deserializing JSON: error deserializing value"),
    );
    let mut no_array = NOT_ONE_VALUE.to_vec();
    no_array.extend(["a string that is no JSON", "a literal that is no JSON"]);
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            strings(&no_array),
            "the strings joined are no JSON array, such as where a string is no JSON or a string of \
             no value stands between two others, which Polars refuses at execution: the walk reads \
             no string, so the values decide it. The cells and their count depend on how many \
             threads Polars has",
        )
        .saying("error deserializing JSON: json parsing error"),
    );
    let another_count = ["lengths don't match", "output length of `map`"];
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            strings(&NOT_ONE_VALUE),
            "Polars reads the joined strings of a column, or of a part of it, as one array and does \
             not hold the count of its values to the count of the rows, so that a string of no value \
             or of two values gives another count, which Polars refuses where another column, a group \
             or a key holds the rows. The cells and their count depend on how many threads Polars \
             has: a Polars bug candidate (#292)",
        )
        .saying_one_of(&another_count)
        .shared(),
    );
    // A release build does not check the assertion, and gives the step with every row.
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("strings", "strings of no value")
                    .one_of("engine", ["streaming", "the one Polars picks"])
                    .contains_one_of("context", ["over.order_by", "over.partition_by"]),
                "a debug build of Polars asserts, where it decodes a column of strings of no value \
                 that it holds as a constant, such as a key of a window, that the call gives one \
                 value, in the streaming engine; a release build does not check it and gives the \
                 step with every row, the decoded values null, and no error, where the in-memory \
                 engine refuses these strings. The cells and their count depend on how many threads \
                 Polars has: a Polars bug candidate (#292)",
            )
            .saying("assertion `left == right` failed")
            .shared(),
        );
    }
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            strings(&NOT_ONE_VALUE),
            "Polars reads the joined strings of a column, or of a part of it, as one array and does \
             not hold the count of its values to the count of the rows, so that a step gives another \
             count of rows than of a column of the value of each string of one value and a null for \
             each other, with no error, where the count does not depend on the values. The cells and \
             their count depend on how many threads Polars has: a Polars bug candidate (#292)",
        )
        .saying("where the column of the values read gives")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("strings", TWO_THEN_ONE_THEN_NONE)
                .one_of("engine", ["streaming", "the one Polars picks"])
                .starts("context", "select"),
            "in a select, the string of one value is given a value of the string of two values \
             before it, with no error, where the streaming engine gives three values for the three \
             rows: Polars does not hold the values of a string to its row. The cells depend on how \
             many threads Polars has, none at one thread: a Polars bug candidate (#292)",
        )
        .saying("where reading each string of one value gives")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            strings(&LITERALS_NOT_ONE_VALUE),
            "Polars reads a literal as the joined array too, so that a literal of no value or of two \
             values gives another count of values than the one the walk claims of a literal, which \
             Polars refuses where the rows or the groups take it: the value is wrong whatever the \
             rows. The cells and their count depend on how many threads Polars has (#292)",
        )
        .saying_one_of(&another_count),
    );
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            strings(&LITERALS_NOT_ONE_VALUE),
            "Polars reads a literal as the joined array too, so that a step gives another count of \
             rows than it gives of one value, with no error, where the count does not depend on the \
             values and the walk claims one value of a literal of no value or of two: the value is \
             wrong whatever the rows. The cells and their count depend on how many threads Polars \
             has (#292)",
        )
        .saying("where the first value of the column d gives"),
    );
    known.extend(known_of_literals());
    known
}

/// What the walk refuses of a literal, and Polars takes because it reads no value of it.
fn known_of_literals() -> [Known<Kind>; 3] {
    let literals = |shapes: &[&'static str]| Pattern::new().one_of("strings", shapes.to_vec());
    let no_value_read = [
        "a literal of a JSON string",
        "a literal of a datetime string",
        "a literal of no value",
        "a literal of the JSON null",
    ];
    [
        Known::new(
            Kind::WalkRefusesOnly,
            literals(&LITERALS).is("table", "no rows").contains_one_of(
                "context",
                [
                    "aggregate > condition.predicate",
                    "having > condition.predicate",
                ],
            ),
            "Polars takes a predicate of `when` of a literal that is no `Boolean` in an aggregate \
             or a `having` on a table of no row, which has no group: the rule refuses it whatever \
             the rows, stricter by design",
        )
        .saying("rule condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            literals(&no_value_read)
                .is("table", "three rows, a null among them")
                .is("context", "having"),
            "Polars casts a `having` predicate that is no `Boolean` only where it holds a value, \
             and a literal that decodes to a null or to no value holds none: the rule refuses it \
             whatever the values, stricter by design",
        )
        .saying("rule having-casts-to-boolean"),
        Known::new(
            Kind::PolarsPanicked,
            literals(&["a literal of the JSON null"])
                .is("target", "list[datetime[ms]]")
                .one_of(
                    "context",
                    [
                        "group_key > condition.value",
                        "join_left > condition.value",
                        "sort > condition.value",
                    ],
                ),
            "Polars gives a condition that holds a `List` of `Datetime` that is null alone an \
             array of the wrong physical dtype, which it panics on where it encodes it as a key of \
             a group, a join or a sort (`entered unreachable code`), in its in-memory engine, and \
             with one or two threads in its streaming engine too: a Polars bug candidate (#292)",
        )
        .saying("entered unreachable code"),
    ]
}

/// The dtype words of a naive `Datetime`, and of a `Datetime` in a time zone.
const NAIVE_TARGETS: [&str; 3] = ["Datetime(us)", "Datetime(ms)", "Datetime(ns)"];
const ZONED_TARGETS: [&str; 4] = [
    "Datetime(us, UTC)",
    "Datetime(ms, UTC)",
    "Datetime(ns, UTC)",
    "Datetime(us, Asia/Tokyo)",
];

/// What the walk says of a decoded `Datetime` and of the calls that follow it, where it says of
/// it what it says of a column of that dtype.
fn known_of_followed() -> Vec<Known<Kind>> {
    let conditions = [
        "then it, otherwise the other",
        "then the other, otherwise it",
    ];
    let mixed_zones = |pattern: Pattern| {
        Known::new(
            Kind::PolarsRefusesOnly,
            pattern.one_of("follower", conditions),
            "a condition whose branches are a naive `Datetime` and one in a time zone has no \
             supertype, which Polars refuses at schema resolution: the walk refuses two time zones \
             that differ by the rule moments-share-a-zone, and not a naive `Datetime` beside one in \
             a time zone (#121)",
        )
        .saying("failed to determine supertype of datetime[")
    };
    vec![
        mixed_zones(
            Pattern::new()
                .one_of("target", NAIVE_TARGETS)
                .one_of("other", ["in UTC", "in Asia/Tokyo"]),
        ),
        mixed_zones(
            Pattern::new()
                .one_of("target", ZONED_TARGETS)
                .is("other", "in no time zone"),
        ),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .one_of(
                    "target",
                    [
                        "Datetime(ms)",
                        "Datetime(ns)",
                        "Datetime(ms, UTC)",
                        "Datetime(ns, UTC)",
                    ],
                )
                .one_of(
                    "follower",
                    [
                        "fill_null of the other",
                        "the other's fill_null of it",
                        "then it, otherwise the other",
                        "then the other, otherwise it",
                        "sub the other",
                        "dt.offset_by, then fill_null of the other",
                        "reshape to (-1), then fill_null of the other",
                    ],
                ),
            "what a fill, a condition or a difference gives, the walk claims as the example of its \
             class, a `Datetime(us)` or a `Duration(us)`, where Polars keeps the time unit of the \
             decoded value (#425)",
        )
        .saying_one_of(&[
            "the walk gives Datetime(us), Polars resolves Datetime(ms)",
            "the walk gives Datetime(us), Polars resolves Datetime(ns)",
            "the walk gives Datetime(us, UTC), Polars resolves Datetime(ms, UTC)",
            "the walk gives Datetime(us, UTC), Polars resolves Datetime(ns, UTC)",
            "the walk gives Duration(us), Polars resolves Duration(ms)",
            "the walk gives Duration(us), Polars resolves Duration(ns)",
        ]),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("target", "Datetime(us, Asia/Tokyo)")
                .one_of(
                    "follower",
                    [
                        "fill_null of the other",
                        "the other's fill_null of it",
                        "then it, otherwise the other",
                        "then the other, otherwise it",
                        "dt.offset_by",
                        "dt.truncate",
                        "dt.offset_by, then fill_null of the other",
                        "dt.cast_time_unit",
                        "reshape to (-1), then fill_null of the other",
                        "reshape to (-1), then dt.offset_by",
                    ],
                ),
            "what a call after a `Datetime` in Asia/Tokyo gives, the walk claims as the example of \
             its class, a `Datetime` in UTC, where Polars keeps Asia/Tokyo: the rules read the time \
             zone of the decoded value, and the dtype the walk claims does not (#425)",
        )
        .saying_one_of(&[
            "the walk gives Datetime(us, UTC), Polars resolves Datetime(us, Asia/Tokyo)",
            "the walk gives Datetime(ms, UTC), Polars resolves Datetime(ms, Asia/Tokyo)",
        ]),
    ]
}

/// What the walk says of a decoded `Duration` and of the calls that follow it, where it says of
/// it what it says of a column of that dtype.
fn known_of_followed_durations() -> [Known<Kind>; 1] {
    [Known::new(
        Kind::DtypeDiffers,
        Pattern::new().one_of(
            "follower",
            [
                "fill_null of the other",
                "the other's fill_null of it",
                "then it, otherwise the other",
                "then the other, otherwise it",
                "sub the other",
                "add the other",
                "the other's add of it",
                "append of the other, no upcast",
                "the other's append of it, no upcast",
                "reshape to (-1), then append of the other, no upcast",
            ],
        ),
        "what a fill, a condition, a difference, a sum or an append gives, the walk claims as the \
         example of its class, a `Duration(us)`, where Polars gives it the time unit of its \
         operands (#425)",
    )
    .saying_one_of(&[
        "the walk gives Duration(us), Polars resolves Duration(ms)",
        "the walk gives Duration(us), Polars resolves Duration(ns)",
    ])]
}

/// What each of the three rows of `read` holds, as it is written.
fn written(read: &Series) -> Vec<String> {
    (0..read.len())
        .map(|row| format!("{}", read.get(row).expect("a row of the column")))
        .collect()
}

/// The columns that the control of a split reads as `word`. The first is three strings of one
/// value each, which are read as three values that differ, two of them for `Boolean`, which has two
/// only, and which hold no null. Then the first of them and the second of them three times, and
/// three nulls. Three nulls alone where `word` reads no such strings.
fn control_columns(word: &str) -> Vec<Series> {
    // A `Boolean` has two values, and so have these `Enum`s, of two categories.
    let two_values = matches!(dtype_of(word), Some(DataType::Boolean | DataType::Enum(..)));
    let distinct = [
        ["1", "2", "3"],
        [r#""1""#, r#""3""#, r#""1""#],
        ["true", "false", "true"],
        [r#""a""#, r#""b""#, r#""c""#],
        [
            r#""2024-01-02T03:04:05""#,
            r#""2024-06-07T08:09:10""#,
            r#""2024-07-08T09:10:11""#,
        ],
        ["[1]", "[2]", "[3]"],
        [r#"["a"]"#, r#"["b"]"#, r#"["c"]"#],
        [
            r#"["2024-01-02T03:04:05"]"#,
            r#"["2024-06-07T08:09:10"]"#,
            r#"["2024-07-08T09:10:11"]"#,
        ],
        ["[[1]]", "[[2]]", "[[3]]"],
    ]
    .into_iter()
    .find_map(|held| {
        let read = read_alone(Strings::Column(held.map(Some)), word)?;
        let mut values = written(&read);
        let no_null = !values.iter().any(|value| value.contains("null"));
        values.sort();
        values.dedup();
        (no_null && (values.len() == 3 || (two_values && values.len() == 2)))
            .then_some((held, read))
    });
    let mut columns = Vec::new();
    if let Some(([first, second, _], read)) = distinct {
        columns.push(read);
        for repeated in [first, second] {
            columns.extend(read_alone(Strings::Column([Some(repeated); 3]), word));
        }
    }
    let dtype = dtype_of(word).expect("a dtype word");
    columns.push(Series::full_null("s".into(), 3, &dtype));
    columns
}

/// The literals that the control of a split decodes into `word`: strings of one value that `word`
/// reads as values that differ and hold no null, and the JSON `null`.
fn control_literals(word: &str) -> Vec<&'static str> {
    let mut values = Vec::new();
    [
        "1",
        "true",
        "false",
        r#""a""#,
        r#""1""#,
        r#""2024-01-02T03:04:05""#,
        "[1]",
        r#"["a"]"#,
        r#"["2024-01-02T03:04:05"]"#,
        "[[1]]",
    ]
    .into_iter()
    .filter(|held| {
        let Some(read) = read_alone(Strings::Literal(held), word) else {
            return false;
        };
        let value = written(&read).swap_remove(0);
        let new = !value.contains("null") && !values.contains(&value);
        if new {
            values.push(value);
        }
        new
    })
    .chain(["null"])
    .collect()
}

/// The control of the split of the contexts that hold a count of rows, both ways. It judges each
/// context that runs for `Null`, which has one value, and for the dtypes of more than one, apart.
/// Where the grid holds the count, a column of values, or a literal of one value and a null
/// literal, give the same count of rows. Where the grid leaves the count out, some of them give
/// another. The contexts in which no step runs are named. A column on a table of no row holds no
/// value to try.
#[test]
fn the_contexts_that_hold_a_count_of_rows_give_it_whatever_the_values() {
    // Polars refuses a key of a window in a `join`, and a `having` predicate of several values.
    let refused_on_rows = [
        "join_left > over.partition_by",
        "join_left > over.order_by",
        "having > over.partition_by",
        "having > over.order_by",
        "having > condition.predicate",
        "having > condition.value",
    ];
    for (literal, rows) in [
        (false, TableRows::AsTheyAre),
        (true, TableRows::AsTheyAre),
        (true, TableRows::None),
    ] {
        let mut runs_nothing = Vec::new();
        for context in Context::all()
            .into_iter()
            .filter(|context| !matches!(context.outer(), Outer::JoinRight | Outer::PivotAggregate))
        {
            // For the words of more than one value and for `Null`, whether a step runs and a
            // word of which the count differs.
            let (mut ran, mut differs) = ([false; 2], [None, None]);
            // Polars reads no JSON into a `Binary`, which the walk refuses as the tables say, so
            // there is no value of one to count.
            for (label, word) in words().into_iter().filter(|(label, _)| label != "Binary") {
                let read_again = column_then(
                    "d",
                    vec![call("Expr.cast", json!({ "dtype": dtype(&word) }))],
                );
                // Each step, and the column `d` of the table it runs on.
                let steps: Vec<(Value, Series)> = if literal {
                    let nulls =
                        Series::full_null("s".into(), 3, &dtype_of(&word).expect("a dtype word"));
                    let first = column_then(
                        "d",
                        vec![
                            call("Expr.first", json!({})),
                            call("Expr.cast", json!({ "dtype": dtype(&word) })),
                        ],
                    );
                    let literals = control_literals(&word);
                    assert!(
                        has_one_value(&word) || literals.len() > 1,
                        "no literal of another value than null of {label}"
                    );
                    literals
                        .into_iter()
                        .map(|held| (Strings::Literal(held).decoded(&word), nulls.clone()))
                        .chain([(first, nulls.clone())])
                        .collect()
                } else {
                    let columns = control_columns(&word);
                    assert!(
                        has_one_value(&word) || columns.len() > 1,
                        "no values that differ of {label}"
                    );
                    let mut steps: Vec<(Value, Series)> = columns
                        .into_iter()
                        .map(|column| (read_again.clone(), column))
                        .collect();
                    // `Null` has one value: the column `d` of nulls, and the decoded strings.
                    if has_one_value(&word) {
                        steps.push((decode("s", &word), steps[0].1.clone()));
                    }
                    steps
                };
                for engine in [Engine::InMemory, Engine::Streaming, Engine::Auto] {
                    let counts: Vec<usize> = steps
                        .iter()
                        .filter_map(|(expression, d)| {
                            let mut table = with_helpers(strings([None, None, None]));
                            table
                                .with_column(d.clone().with_name("d".into()).into())
                                .expect("a column of three rows");
                            let table = shaped(&table, rows);
                            let case = case_at(context, expression.clone(), &table).ok()?;
                            Some(given(&case, engine).ok()?.height())
                        })
                        .collect();
                    if counts.len() > 1 {
                        let class = usize::from(has_one_value(&word));
                        ran[class] = true;
                        if counts.iter().any(|count| *count != counts[0]) {
                            differs[class] = Some(format!("{word}: {counts:?}"));
                        }
                    }
                }
            }
            let cell = format!(
                "{} of a {} on {rows:?}",
                context.name(),
                if literal { "literal" } else { "column" }
            );
            if ran == [false; 2] {
                runs_nothing.push(context.name());
            }
            for (one_value_dtype, (ran, differs)) in
                [false, true].into_iter().zip(ran.into_iter().zip(differs))
            {
                if !ran {
                    continue;
                }
                let of = if one_value_dtype {
                    "of `Null`"
                } else {
                    "of a dtype of more than one value"
                };
                if holds_the_count(literal, one_value_dtype, context, rows) {
                    assert_eq!(
                        differs, None,
                        "the grid holds a count {of} that differs: {cell}"
                    );
                } else {
                    assert!(
                        differs.is_some(),
                        "the grid leaves out a count {of} that is one: {cell}"
                    );
                }
            }
        }
        let refused: Vec<&str> = match (literal, rows) {
            (false, _) => refused_on_rows.iter().copied().chain(["having"]).collect(),
            (true, TableRows::None) => refused_on_rows[..2].to_vec(),
            (true, _) => refused_on_rows.to_vec(),
        };
        runs_nothing.sort();
        let mut refused: Vec<String> = refused.into_iter().map(str::to_owned).collect();
        refused.sort();
        assert_eq!(runs_nothing, refused, "a literal: {literal}, on {rows:?}");
    }
}

#[test]
fn every_receiver_of_json_decode_is_what_polars_says() {
    receiver_verdicts().assert_agree(&[known_of_a_list_of_lists()], 10_000);
}

#[test]
fn json_decode_of_every_receiver_in_every_context_is_what_polars_says() {
    receiver_context_verdicts().assert_agree(&known_of_receivers_in_contexts(), 10_000);
}

#[test]
fn every_shape_of_the_strings_of_json_decode_is_what_polars_says() {
    string_verdicts().assert_agree(&known_of_strings(), 10_000);
}

#[test]
fn every_call_that_follows_a_decoded_datetime_is_what_polars_says() {
    follower_verdicts().assert_agree(&known_of_followed(), 1_000);
}

#[test]
fn every_call_that_follows_a_decoded_duration_is_what_polars_says() {
    duration_verdicts().assert_agree(&known_of_followed_durations(), 300);
}
