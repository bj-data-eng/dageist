//! The grids of this file hold `polars.row_index`, `ones`, `zeros`, `first`, `last` and `nth` to
//! Polars. They check that the walk and Polars both allow or both refuse the step of each cell.
//! They also compare the name and the dtype that each function resolves to.
//!
//! What Python does before it asks Polars, as `functions/lazy.py`, `functions/repeat.py` and
//! `selectors.py` of the release read:
//!
//! - `row_index(name)` is `int_range(len(), dtype=<the index dtype>)` under the name it is given,
//!   `index` by default, so it is a `UInt32` and Polars refuses it, as it does any alias, in a
//!   join's key, and `name.keep` after it, for it reads no column;
//! - `ones(n, dtype)` and `zeros(n, dtype)` are `repeat` of the one or the zero
//!   `_one_or_zero_by_dtype` makes for the dtype, under the name `ones` or `zeros`: `1` or `0` for
//!   an integer, a float and a decimal, whether it is non-zero for `Boolean`, its digit for a
//!   string, and a list of the value of the inner dtype, as wide as the array is, for a list and an
//!   array, which is a null where the inner dtype has no value of its own. Python refuses every
//!   other dtype with a `TypeError`. A decimal whose scale is its precision cannot hold `1`, which
//!   Polars refuses where it casts `1` to it: a builder test of `dageist-polars` holds it, for no
//!   document writes the word of a decimal;
//! - `first()` and `last()` are the selectors of the first and the last column of the table, and
//!   given names they are `col(*names).first()` and `col(*names).last()`; `nth(*indices, strict)`
//!   is the selector of the columns at the indices, in the order written, counted from the end
//!   where an index is negative, which Polars resolves against the schema of the table the
//!   expression is resolved on and refuses an index out of bounds where `strict` is set, and an
//!   index written twice as a duplicate.
//!
//! The grids are named `named-and-indexed-` and what follows. What they cross, each on the tables
//! of three rows with a null among them, of zero rows and of every column all null, and of zero
//! columns where a cell can be built on it, and in the in-memory and the streaming engine, where
//! the grid says no other:
//!
//! - `row-index`: the index with each name it is given (none, the name of a column of the table,
//!   and each string at the edges of the strings a document writes, the empty one among them), and
//!   each method after it;
//! - `ones-and-zeros-dtypes`: each dtype a document writes a word for, and the lists of lists that
//!   nest, on the tables of rows and of zero rows: a table of columns all null or of zero columns
//!   decides nothing the dtype does not;
//! - `ones-and-zeros-counts`: the count in every form, an integer literal without and with an
//!   explicit dtype, a null, a float, a string, a Boolean, the count of the rows, the first row of
//!   a column and a column, each crossed with no dtype, an integer dtype and `String`; the grid
//!   `repeat-count` crosses an integer literal without an explicit dtype, a sum of two and the
//!   first row of columns of integers, floats and strings with the contexts of the framework, for
//!   each entry the catalogue counts as a repeat;
//! - `ones-and-zeros-followed`: each method and `name` method after `ones` and `zeros`;
//! - `columns-of-every-class`: `first`, `last` and `nth` on a column of every class standing at
//!   each index of a table of five columns, read from the front and from the back, with a method
//!   and a `name` method after, on the tables of columns;
//! - `first-and-last-of-names`: `first` and `last` given one name, several, the name twice, a name
//!   no column has, and a pattern that picks the column, on the tables of columns;
//! - `units-and-zones` and `units-after-a-call`: the columns that hold a time unit, a time zone or
//!   a precision, each of its own, read by `first()`, `last()`, `nth(2)`, `nth(-3)` and by
//!   `polars.col` as a control, with no method after and with `alias` and `first` after, the dtype
//!   compared in full;
//! - `nth-indices`: the indices of `nth` counted from the width of the table (inside it, its two
//!   ends, out of bounds at each end, written twice, none, in each order, mixed with indices out of
//!   bounds) and the integers at the edges of the integer dtypes, with `strict` unset, true and
//!   false, on tables of five, two and one columns;
//! - `starts-on-every-table`: each function with each form of the parameters that decides what it
//!   gives, on every table, the table of zero columns included;
//! - `contexts` and `contexts-of-no-column`: each function in every context, with no method after,
//!   a method that keeps the dtype, an aggregation, a `name` method and `name.keep`, on the tables
//!   of columns, and for the contexts that read no column of the table, on the table of zero
//!   columns;
//! - `beside-other-items` and `beside-other-items-of-no-column`: each function beside other items
//!   of a select and of `with_columns`, on the tables of columns, and for the items that read no
//!   column, on the table of zero columns;
//! - `pivot-aggregate`: each function in a pivot's aggregate;
//! - `step-parameters`: each function (`first`, `last`, `nth` at each index of `nth-indices` with
//!   `strict` unset, true and false, `row_index` and `ones(len())`) in each parameter of a step of
//!   the list that takes an expression, alone, in a list or in pairs under a name, a join's key and
//!   a sort's further keys among them, taken from the catalogue; the parameters a grid of the
//!   contexts builds are left out by name on the axis;
//! - `what-gives-none`: each method that combines its predicates and constraints but the `when`
//!   after a second `then`, each function that flattens its inputs, `list.concat`, the keys of a
//!   window, a having, and controls that do neither, given inputs that select no column alone,
//!   beside a column, beside a constraint and beside a function of several columns, as an item, as
//!   an operand, as the value of a condition, as the value of a condition with `is_null` after the
//!   holder, the same in a condition with no `otherwise` that is the first value of a second
//!   condition, and with a method after; a function that flattens its inputs given only inputs that
//!   select no column is built in no cell, and a step or a having is asked once for every choice of
//!   where it stands; the inputs also hold a method given what selects no column, beside a column,
//!   an unnest of a struct of zero fields, alone and before a column, and `polars.struct` is given
//!   a named input after them, alone and with a read of its field, beside `polars.arg_sort_by`
//!   among the controls;
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `eager` of `ones` and `zeros`, which the editor never offers: the test of the ranges of
//!   `tests/document/ranges.rs` holds that no function with a keyword-only `eager` offers it, and
//!   that `repeat`, `ones` and `zeros` refuse a step that sets it, with the builder's words; the
//!   text form reads and writes it;
//! - a struct, a decimal and an array are left out of the dtypes of `ones` and `zeros`, and so are
//!   the dtypes the tables have no class of: a document holds no word for the dtype, which the axis
//!   says as `DocumentDtype` does; the builder tests of `dageist-polars` hold the arms of a decimal
//!   and of an array;
//! - the names a pivot's aggregate gives are those of the columns the pivot makes, which no name of
//!   an expression decides, so the grid of the pivot compares no name, which its tally says;
//! - the table of columns all null is left out of the grids of the units, where the time unit and
//!   the time zone are the schema's, which the rows do not change;
//! - a cast to `String` after a function is crossed by the grids of the index and of `ones` and
//!   `zeros` only, a cast of a list, an array or a struct to `String` being what the grids of the
//!   casts hold; a method that tests for a null, a `name` method that changes the case and a window
//!   are crossed by the grids of the index, of `ones` and `zeros`, of the classes and of the
//!   functions, and the grids of the contexts, of the names and of the units keep the methods their
//!   axis names;
//! - a quick run keeps one column of each group of classes for the grids that cross the classes,
//!   and one of each sign and class of integer for the far indices of `nth`, which holds where the
//!   time unit, time zone, precision or width of a column, or the size of an integer far out of
//!   bounds of the table, changes nothing the functions do: they read the index and the dtype in
//!   full;
//! - the context `join_right` is left out of the grids of the contexts, where a join's left key
//!   stands on both sides: the right table of the case holds the same columns under other names, in
//!   the same order;
//! - the indices `nth` is given as a list, `nth([2, 0])`, which Python flattens to the indices a
//!   document writes one by one.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    boolean, call, column, column_call, columns, dtype, expression_from, integer, integer_literal,
    many, string,
};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, DataType, Engine, Series};
use serde_json::{Value, json};

use super::rolling::known_unbuildable;

/// The table a cell runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    NoRows,
    AllNull,
    NoColumns,
}

fn tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", Table::Rows),
            ("no rows", Table::NoRows),
            ("every column all null", Table::AllNull),
            ("no column", Table::NoColumns),
        ],
    )
}

/// The tables with a column to read: where a cell needs none to exist, the grid keeps the table of
/// zero columns as a choice of its own.
fn tables_of_columns() -> Choices<Table> {
    tables().keep_unless(|_, table| {
        (*table == Table::NoColumns)
            .then(|| "a table of zero columns has no column to read by its index".to_owned())
    })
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
        Table::NoColumns => DataFrame::new(0, Vec::new()).expect("a table of no column"),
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

// ---------------------------------------------------------------------------
// the root functions of the expressions

/// `polars.row_index`, named or not.
fn row_index(name: Option<&str>) -> Value {
    let arguments = match name {
        Some(name) => json!({ "name": string(name) }),
        None => json!({}),
    };
    call("polars.row_index", arguments)
}

/// `polars.ones` or `polars.zeros` of `count`, of the dtype `word` or of no explicit dtype.
fn made_of(entry: &str, count: Value, word: Option<&str>) -> Value {
    let mut arguments = json!({ "n": count });
    if let Some(word) = word {
        arguments["dtype"] = dtype(word);
    }
    call(entry, arguments)
}

/// `polars.first` or `polars.last`, given the names `names`, which Python reads as `col` of them.
fn of_the_table(entry: &str, names: &[&str]) -> Value {
    let arguments = if names.is_empty() {
        json!({})
    } else {
        json!({ "columns": many(names.iter().map(|name| columns(&[name])).collect()) })
    };
    call(entry, arguments)
}

/// `polars.nth` of the indices, with `strict` as it is given.
fn nth(indices: &[i64], strict: Option<bool>) -> Value {
    let mut arguments =
        json!({ "indices": many(indices.iter().map(|index| integer(*index)).collect()) });
    if let Some(strict) = strict {
        arguments["strict"] = boolean(strict);
    }
    call("polars.nth", arguments)
}

/// The number of columns of the table that the grids of the columns read: the held column and the
/// four helpers `k`, `n`, `m` and `f`.
const WIDTH: i64 = 5;

/// Where the column of a cell stands in a table of five columns: the helpers `k`, `n`, `m` and `f`
/// are the four others, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    First,
    Middle,
    Last,
}

impl Position {
    /// The index that counts the column from the front.
    const fn index_from_the_front(self) -> i64 {
        match self {
            Self::First => 0,
            Self::Middle => WIDTH / 2,
            Self::Last => WIDTH - 1,
        }
    }

    /// The index that counts the column from the end.
    const fn index_from_the_end(self) -> i64 {
        self.index_from_the_front() - WIDTH
    }

    /// The table of five columns that holds `held` at this index.
    fn table_of(self, held: &Column) -> DataFrame {
        let helpers = ["k", "n", "m", "f"];
        let mut names: Vec<String> = helpers.iter().map(|name| (*name).to_owned()).collect();
        names.insert(
            usize::try_from(self.index_from_the_front()).expect("an index"),
            held.name.clone(),
        );
        World::get()
            .frame()
            .select(names)
            .expect("the world holds every column it names")
    }
}

/// A function that reads the column of the cell at an index of the table of five columns.
#[derive(Clone)]
struct Reading {
    position: Position,
    /// The function; `None` where it is `polars.col` of the name of the column, as a control.
    receiver: Option<Value>,
}

fn readings() -> Choices<Reading> {
    let at = |position, receiver| Reading {
        position,
        receiver: Some(receiver),
    };
    let mut axis = Choices::new("reading");
    for (position, from_the_front, from_the_end) in [
        (Position::First, "first()", "nth(-5)"),
        (Position::Middle, "nth(2)", "nth(-3)"),
        (Position::Last, "last()", "nth(-1)"),
    ] {
        let front = match position {
            Position::First => of_the_table("polars.first", &[]),
            Position::Middle => nth(&[position.index_from_the_front()], None),
            Position::Last => of_the_table("polars.last", &[]),
        };
        axis = axis.with(from_the_front, at(position, front)).with(
            from_the_end,
            at(position, nth(&[position.index_from_the_end()], None)),
        );
        // The index from the front, where `first` or `last` does not select it.
        match position {
            Position::First => {
                axis = axis.with(
                    "nth(0)",
                    at(position, nth(&[position.index_from_the_front()], None)),
                );
            }
            Position::Last => {
                axis = axis.with(
                    "nth(4)",
                    at(position, nth(&[position.index_from_the_front()], None)),
                );
            }
            Position::Middle => {}
        }
    }
    axis.with(
        "nth(0, strict=False)",
        at(Position::First, nth(&[0], Some(false))),
    )
    .with(
        "nth(4, 9, strict=False)",
        at(Position::Last, nth(&[WIDTH - 1, WIDTH + 4], Some(false))),
    )
}

/// The control of the grids of the units: `polars.col` of the name of the column, at the middle.
fn column_by_its_name() -> Choices<Reading> {
    Choices::of(
        "reading",
        [(
            "col(the column's name)",
            Reading {
                position: Position::Middle,
                receiver: None,
            },
        )],
    )
}

// ---------------------------------------------------------------------------
// what a cell holds

/// The names `first` and `last` are given, as they stand to the table of the cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    /// The column of the cell.
    Held,
    /// The column of the cell and the helper `k`.
    HeldAndK,
    /// The helper `k` and the column of the cell, in this order.
    KAndHeld,
    /// The column of the cell twice.
    HeldTwice,
    /// A name no column of the table has.
    Missing,
    /// A pattern, `^` and the name of the column and `$`, which picks the column.
    Pattern,
}

impl Names {
    fn receiver(self, entry: &str, held: &Column) -> Value {
        let name = held.name.as_str();
        match self {
            Self::Held => of_the_table(entry, &[name]),
            Self::HeldAndK => of_the_table(entry, &[name, "k"]),
            Self::KAndHeld => of_the_table(entry, &["k", name]),
            Self::HeldTwice => of_the_table(entry, &[name, name]),
            Self::Missing => of_the_table(entry, &["zz_missing"]),
            Self::Pattern => of_the_table(entry, &[&format!("^{name}$")]),
        }
    }
}

/// What a cell holds.
#[derive(Default, Clone)]
struct Point {
    /// The column of the cell, where a grid crosses the classes.
    held: Option<Column>,
    /// Where the column of the cell stands in the table, and the function that reads that index.
    reading: Option<Reading>,
    /// A function the grid gives whole.
    receiver: Option<Value>,
    /// The indices `nth` is given, counted from the width of the table, and whether it is strict.
    indices: Option<Vec<At>>,
    strict: Option<Option<bool>>,
    /// The parameter of a step of the list that holds the expression.
    param: Option<Param>,
    /// `ones` or `zeros`, the dtype word it is given and its count.
    entry: Option<&'static str>,
    word: Option<String>,
    count: Option<Value>,
    /// `first` or `last`, and the names it is given.
    of: Option<&'static str>,
    names: Option<Names>,
    /// The table before it is given its rows, where a grid builds its own.
    base: Option<DataFrame>,
    /// What follows the function.
    after: Vec<Value>,
    /// The items that stand beside the function in a step that takes several, and the step.
    beside: Vec<Value>,
    step: Option<&'static str>,
    table: Option<Table>,
    engine: Option<Engine>,
    context: Option<Context>,
    /// A step that holds what gives no expression, where the holder is a step.
    whole_step: Option<StepOfEmptySelection>,
    /// What the grid of what gives no expression crosses.
    holds: Option<Holder>,
    given: Option<Given>,
    nesting: Option<Nesting>,
}

/// The table of three rows that most cells run on: the column of integers and the helpers.
fn the_table() -> DataFrame {
    World::get().of(&["Int64"])
}

fn working_of(point: &Point) -> DataFrame {
    let base = match (&point.base, &point.reading, &point.held) {
        (Some(base), _, _) => base.clone(),
        (None, Some(reading), Some(held)) => reading.position.table_of(held),
        (None, None, Some(held)) if point.of.is_some() => Position::First.table_of(held),
        _ => the_table(),
    };
    shaped(&base, point.table.unwrap_or(Table::Rows))
}

/// The root function of the cell.
fn receiver_of(point: &Point) -> Result<Value, String> {
    if let Some(receiver) = &point.receiver {
        return Ok(receiver.clone());
    }
    if let Some(indices) = &point.indices {
        let width = working_of(point).width();
        let resolved: Vec<i64> = indices.iter().map(|index| index.of(width)).collect();
        return Ok(nth(&resolved, point.strict.flatten()));
    }
    if let Some(reading) = &point.reading {
        return match (&reading.receiver, &point.held) {
            (Some(receiver), _) => Ok(receiver.clone()),
            (None, Some(held)) => Ok(column_call(&held.name)),
            (None, None) => Err("no column".to_owned()),
        };
    }
    if let (Some(entry), Some(names)) = (point.of, point.names) {
        let held = point.held.as_ref().ok_or("no column")?;
        return Ok(names.receiver(entry, held));
    }
    let entry = point.entry.ok_or("no receiver")?;
    Ok(made_of(
        entry,
        point.count.clone().unwrap_or_else(|| integer_literal(2)),
        point.word.as_deref(),
    ))
}

fn expression_of(point: &Point) -> Result<Value, String> {
    Ok(expression_from(receiver_of(point)?, point.after.clone()))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(step) = &point.whole_step {
        return match step {
            StepOfEmptySelection::Step(entry, arguments) => Case::of_step(
                entry,
                arguments.clone(),
                working_of(point),
                dageist_polars_fuzz::judge::Connections::new(),
            ),
            StepOfEmptySelection::Having(predicates) => Case::of_grouping(
                json!({ "by": many(vec![column("k")]) }),
                vec![
                    call("LazyGroupBy.having", json!({ "predicates": predicates })),
                    call("LazyGroupBy.len", json!({})),
                ],
                working_of(point),
                dageist_polars_fuzz::judge::Connections::new(),
            ),
        };
    }
    let expression = expression_of(point)?;
    let context = point
        .context
        .unwrap_or_else(|| Context::step(Outer::Select));
    if point.step == Some("LazyFrame.pivot") {
        // The aggregate of a pivot, whose root is `element()` where a context reads the table.
        return Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["c_Int64"] },
                "aggregate_function": expression,
            }),
            working_of(point),
            dageist_polars_fuzz::judge::Connections::new().table(
                "on_k",
                polars::prelude::df!("k" => ["a", "b"]).expect("the values"),
            ),
        );
    }
    if let Some(param) = &point.param {
        let held = World::get().column("Int64");
        let working = working_of(point);
        let connections = dageist_polars_fuzz::judge::Connections::new();
        return match (param.entry.id().as_str(), param.name()) {
            // A join's `on` is the key of both tables, which hold the same columns here: a join of
            // tables of other columns is left out, for the judge has one trace for the two sides
            // the walk tells and Polars' trace of `on` reads the left table alone, so the editor's
            // test of the keys of a join holds what a key gives on each of two tables that differ.
            ("LazyFrame.join", "on") => Case::of_step(
                "LazyFrame.join",
                json!({ "other": { "table": "other" }, "on": many(vec![expression]) }),
                working.clone(),
                connections.table("other", working),
            ),
            ("LazyFrame.join_asof", "on") => Case::of_step(
                "LazyFrame.join_asof",
                json!({ "other": { "table": "other" }, "on": expression }),
                working.clone(),
                connections.table("other", working),
            ),
            ("LazyFrame.sort", "more_by") => Case::of_step(
                "LazyFrame.sort",
                json!({ "by": many(vec![column("k")]), "more_by": many(vec![expression]) }),
                working,
                connections,
            ),
            ("LazyFrame.group_by", "named_by") => Case::of_grouping(
                json!({ "named_by": dageist_polars_fuzz::doc::named(vec![("x", expression)]) }),
                vec![call("LazyGroupBy.len", json!({}))],
                working,
                connections,
            ),
            (_, name) if holds_pairs_of_expressions(param.parameter) => Case::of_step(
                param.method(),
                // A constraint is named for a column, and an expression for a name made up.
                json!({ name: dageist_polars_fuzz::doc::named(vec![(
                    if name == "constraints" { "n" } else { "x" },
                    expression,
                )]) }),
                working,
                connections,
            ),
            _ => Case::of_step(
                param.method(),
                axes::arguments(param, &expression, held)?,
                working,
                connections,
            ),
        };
    }
    if let Some(step) = point.step {
        // A step that takes several items: the expression stands among those beside it.
        let mut items = point.beside.clone();
        items.push(expression);
        return Case::of_step(
            step,
            json!({ "exprs": many(items) }),
            working_of(point),
            dageist_polars_fuzz::judge::Connections::new(),
        );
    }
    let working = working_of(point);
    let other = prefixed(&working);
    contexts::at_with(context, expression, working, other)
}

/// The table a join takes, which holds the columns of `frame` in their order under the names that
/// [`contexts::on_the_other_table`] gives them: `r` and the name.
fn prefixed(frame: &DataFrame) -> DataFrame {
    let columns: Vec<_> = frame
        .columns()
        .iter()
        .map(|held| held.clone().with_name(format!("r{}", held.name()).into()))
        .collect();
    DataFrame::new(frame.height(), columns).expect("columns of one height")
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
}

/// The question a cell asks: the names of what a pivot's aggregate gives are those of the columns
/// the pivot makes, which no name of an expression decides, so a pivot compares none.
fn question_of(point: &Point) -> Question {
    let asked = if point.holds.is_some() {
        question().holding_none()
    } else {
        question()
    };
    if point.step == Some("LazyFrame.pivot") {
        Question {
            names: false,
            ..asked
        }
    } else {
        asked
    }
}

/// Judges the cell, and holds the dtype in full that the walk gives to what Polars resolves where
/// the expression stands in a select and both allow it.
fn judged(point: &Point) -> Judged<Outcome> {
    let built = case(point);
    let select = point.step.is_none()
        && point
            .context
            .is_none_or(|context| context == Context::step(Outer::Select));
    let in_full = built
        .as_ref()
        .ok()
        .filter(|_| select)
        .map(dageist_polars_fuzz::judge::exact_end_dtype_difference);
    let question = point.engine.map_or_else(
        || question_of(point),
        |engine| question_of(point).on(engine),
    );
    let judged = question.judge(built);
    match (judged.outcome(), in_full.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn set_held(point: &mut Point, held: &Column) {
    point.held = Some(held.clone());
}

fn classes() -> Choices<Column> {
    World::get().columns_of_run("column")
}

/// The methods that follow a function: one that reads the value, an aggregation, a `name` method,
/// `alias`, `name.keep` and a window, and a cast to `String` where `with_a_cast` says: a cast of a
/// list, an array or a struct to `String` is what the walk and Polars disagree on, whatever the
/// root function of the expression, which the grids of the casts hold, so the functions of such a
/// dtype are not followed by one.
fn followers(with_a_cast: bool) -> Choices<Vec<Value>> {
    let mut axis = Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            ("is_null", vec![call("Expr.is_null", json!({}))]),
            ("first", vec![call("Expr.first", json!({}))]),
            (
                "alias",
                vec![call("Expr.alias", json!({ "name": string("z") }))],
            ),
            (
                "prefix",
                vec![call("Expr.name.prefix", json!({ "prefix": string("p_") }))],
            ),
            ("keep", vec![call("Expr.name.keep", json!({}))]),
            (
                "to_uppercase",
                vec![call("Expr.name.to_uppercase", json!({}))],
            ),
            (
                "over a column",
                vec![call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column("k")]) }),
                )],
            ),
        ],
    );
    if with_a_cast {
        axis = axis.with(
            "a cast to `String`",
            vec![call("Expr.cast", json!({ "dtype": dtype("String") }))],
        );
    } else {
        axis = axis.leave_out(
            "a cast to `String`",
            "a cast of a list, an array or a struct to String is held by the grids of the casts, and what the walk and Polars disagree on there does not depend on the root function of the expression",
        );
    }
    axis
}

fn engine_axis() -> Choices<Engine> {
    engines()
}

// ---------------------------------------------------------------------------
// row_index

/// The names `row_index` is given: none, so `index`, the name of a column of the table, and each
/// string at the edges of the strings a document writes, the empty string among them.
fn index_names() -> Choices<Option<String>> {
    let mut axis = Choices::new("name").with("none, so index", None).with(
        "the name of a column of the table",
        Some(
            the_table()
                .get_column_names()
                .first()
                .expect("the table holds a column")
                .to_string(),
        ),
    );
    for (label, written) in literals::edge_strings().iter() {
        if let Written::String(string) = written {
            axis = axis.with(format!("the string {label}"), Some(string.clone()));
        }
    }
    axis
}

fn row_index_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-row-index")
        .axis(index_names(), |point, name| {
            point.receiver = Some(row_index(name.as_deref()));
        })
        .axis(followers(true), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_index_of_the_rows_is_named_and_typed_as_polars_resolves_it() {
    row_index_verdicts().assert_agree(&known(), 200);
}

// ---------------------------------------------------------------------------
// ones and zeros

/// The words of every dtype a document writes, and the lists of them that nest, after no explicit
/// dtype.
fn made_dtypes() -> Choices<Option<String>> {
    use dageist_engine_contract::Dtype;
    let policy = dageist_polars_fuzz::asked_policy();
    let mut axis = Choices::new("dtype").with("none, so Float64", None);
    for class in Representative::ALL {
        match DocumentDtype::new(class.example_dtype(), policy) {
            Ok(word) => axis = axis.with(class.name(), Some(word.to_string())),
            Err(error) => {
                axis = axis.leave_out(
                    class.name(),
                    format!("a document holds no dtype word for it: {error}"),
                );
            }
        }
    }
    // A document holds no word for a decimal or an array, which the loop above leaves out with the
    // reason a document gives, so the extras are the lists that nest and that hold a dtype Python
    // has no one for.
    let extras = [
        (
            "a list of lists of strings",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::String)))),
        ),
        (
            "a list of lists of dates",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Date)))),
        ),
        ("a list of nulls", Dtype::List(Box::new(Dtype::Null))),
    ];
    for (label, dtype) in extras {
        match DocumentDtype::new(dtype, policy) {
            Ok(word) => axis = axis.with(label, Some(word.to_string())),
            Err(error) => {
                axis = axis.leave_out(
                    label,
                    format!("a document holds no dtype word for it: {error}"),
                );
            }
        }
    }
    axis
}

/// The group of dtypes a quick run keeps one of: the group of its class, as the run says it, a list
/// or an array by the group of its inner dtype, and each extra of its own.
fn dtype_group_of(label: &str, _: &Option<String>) -> String {
    match Representative::from_name(label) {
        Some(Representative::List(inner)) => format!(
            "a list of {}",
            dageist_polars_fuzz::axes::dtype_group_of_run(inner.class())
        ),
        Some(Representative::Array(inner)) => format!(
            "an array of {}",
            dageist_polars_fuzz::axes::dtype_group_of_run(inner.class())
        ),
        Some(class) => dageist_polars_fuzz::axes::dtype_group_of_run(class).to_owned(),
        None => label.to_owned(),
    }
}

fn made_dtypes_of_run() -> Choices<Option<String>> {
    made_dtypes().one_of_each(
        Scale::of_run(),
        "dtype group of class, each Datetime class its own, of the elements of a list or an array, and each list of lists",
        dtype_group_of,
    )
}

/// The entries that make a column of ones or zeros.
fn made_by() -> Choices<&'static str> {
    Choices::of("root", [("ones", "polars.ones"), ("zeros", "polars.zeros")])
}

fn ones_and_zeros_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-ones-and-zeros-dtypes")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(made_dtypes_of_run(), |point, word| point.word = word.clone())
        .axis(
            tables().keep_unless(|_, table| {
                matches!(table, Table::AllNull | Table::NoColumns).then(|| {
                    "the dtype decides a function that reads no column: a table of rows and of zero rows hold the choices"
                        .to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_ones_and_the_zeros_of_every_dtype_are_what_python_and_polars_say() {
    ones_and_zeros_verdicts().assert_agree(&known(), 300);
}

/// The counts a column of ones or zeros is given: an integer literal without an explicit dtype, one
/// with an explicit dtype, a null, a float, a string, a Boolean, the count of the rows, the first
/// row of a column and a column. The grid `repeat-count` crosses an integer literal without an
/// explicit dtype, the sum of two and the first row of a column of each dtype in every context, on
/// zero rows and on three, with no dtype word; here each is crossed with the dtypes, the four
/// tables and the engines.
fn counts() -> Choices<Value> {
    let literal_with_dtype = |number: i64, word: &str| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": number }, "dtype": dtype(word) }),
            ),
            Vec::new(),
        )
    };
    let mut axis = Choices::new("count");
    for (label, number) in [
        ("the literal 2", 2),
        ("the literal 0", 0),
        ("the literal 1", 1),
        ("the literal 3", 3),
        ("the literal -1", -1),
    ] {
        axis = axis.with(label, integer_literal(number));
    }
    axis.with("the literal 2 as `UInt8`", literal_with_dtype(2, "UInt8"))
        .with(
            "the literal 2 as `Float64`",
            literal_with_dtype(2, "Float64"),
        )
        .with("the literal -1 as `Int8`", literal_with_dtype(-1, "Int8"))
        .with(
            "a null of integers",
            expression_from(
                call(
                    "polars.lit",
                    json!({ "value": { "boolean": null }, "dtype": dtype("Int64") }),
                ),
                Vec::new(),
            ),
        )
        .with(
            "a null literal",
            expression_from(
                call("polars.lit", json!({ "value": { "boolean": null } })),
                Vec::new(),
            ),
        )
        .with("a float", dageist_polars_fuzz::doc::float_literal(2.5))
        .with("a string", dageist_polars_fuzz::doc::string_literal("2"))
        .with(
            "a Boolean",
            expression_from(
                call("polars.lit", json!({ "value": { "boolean": true } })),
                Vec::new(),
            ),
        )
        .with(
            "the count of the rows",
            expression_from(call("polars.len", json!({})), Vec::new()),
        )
        .with(
            "the first row of a column of integers",
            expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.first", json!({}))],
            ),
        )
        .with("a column of integers", column("n"))
        .with("a column of strings", column("k"))
}

fn counts_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-ones-and-zeros-counts")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(
            Choices::of(
                "dtype",
                [
                    ("none, so Float64", None),
                    ("integers", Some("Int8".to_owned())),
                    ("strings", Some("String".to_owned())),
                ],
            ),
            |point, word| point.word = word.clone(),
        )
        .axis(counts(), |point, count| point.count = Some(count.clone()))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_count_of_the_ones_and_the_zeros_is_what_polars_says_of_a_repeat() {
    counts_verdicts().assert_agree(&known_counts(), 400);
}

fn after_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-ones-and-zeros-followed")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(
            Choices::of(
                "dtype",
                [
                    ("none, so Float64", None),
                    ("integers", Some("Int8".to_owned())),
                    ("strings", Some("String".to_owned())),
                    ("a list of integers", Some("List(Int64)".to_owned())),
                ],
            ),
            |point, word| point.word = word.clone(),
        )
        .axis(followers(true), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_call_after_the_ones_and_the_zeros_is_what_polars_says() {
    after_verdicts().assert_agree(&known_followed(), 300);
}

// ---------------------------------------------------------------------------
// first, last and nth on every class

fn reading_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-columns-of-every-class")
        .axis(classes(), set_held)
        .axis(readings(), |point, reading| {
            point.reading = Some(reading.clone());
        })
        .axis(followers(false), |point, after| point.after = after.clone())
        .axis(tables_of_columns(), |point, table| {
            point.table = Some(*table)
        })
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_column_selected_by_its_index_is_named_and_typed_as_polars_resolves_it() {
    reading_verdicts().assert_agree(&known_with_classes(), 400);
}

fn names_axis() -> Choices<Names> {
    Choices::of(
        "names",
        [
            ("the column", Names::Held),
            ("the column and k", Names::HeldAndK),
            ("k and the column", Names::KAndHeld),
            ("the column twice", Names::HeldTwice),
            ("a name no column has", Names::Missing),
            ("a pattern that picks the column", Names::Pattern),
        ],
    )
}

fn named_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-first-and-last-of-names")
        .axis(classes(), set_held)
        .axis(
            Choices::of(
                "root",
                [("first", "polars.first"), ("last", "polars.last")],
            ),
            |point, entry| point.of = Some(entry),
        )
        .axis(names_axis(), |point, names| point.names = Some(*names))
        .axis(
            followers(false).keep_unless(|label, _| {
                (!matches!(label, "nothing" | "alias" | "keep" | "first"))
                    .then(|| "what follows the first or the last value of columns is held by the reading grid".to_owned())
            }),
            |point, after| point.after = after.clone(),
        )
        .axis(tables_of_columns(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_first_and_the_last_value_of_columns_are_what_polars_says() {
    named_verdicts().assert_agree(&known_names_given(), 300);
}

/// Whether the dtype of a column holds a time unit, a time zone, a width or a precision, which the
/// dtype in full holds and a class does not: a `Datetime`, a `Duration`, a decimal, and a list, an
/// array or a struct of one.
fn holds_a_unit(dtype: &DataType) -> bool {
    match dtype {
        DataType::Datetime(..) | DataType::Duration(_) | DataType::Decimal(..) => true,
        DataType::List(inner) | DataType::Array(inner, _) => holds_a_unit(inner),
        DataType::Struct(fields) => fields.iter().any(|field| holds_a_unit(field.dtype())),
        _ => false,
    }
}

/// The columns that hold a time unit, a time zone or a precision, each of its own, which the walk
/// gives in full where it gives a dtype: a quick run keeps one column of each group of classes,
/// which holds no two time units, so this axis keeps them all.
fn columns_with_units() -> Choices<Column> {
    World::get().columns("column").keep_unless(|_, column| {
        (!holds_a_unit(&column.dtype)).then(|| {
            "a column with no time unit, time zone or precision is held by the grid of every class".to_owned()
        })
    })
}

/// The readings of the table that stand for the indices: one at each position of the column.
fn readings_that_stand_for_the_indices() -> Choices<Reading> {
    readings().keep_unless(|label, _| {
        (!matches!(label, "first()" | "nth(2)" | "last()" | "nth(-3)")).then(|| {
            "the index decides which column is read, and each position of the table has a reading that stands for the others"
                .to_owned()
        })
    })
}

fn units_verdicts(
    name: &'static str,
    columns: Choices<Column>,
    after: Choices<Vec<Value>>,
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(columns, set_held)
        .axis(
            readings_that_stand_for_the_indices().and(column_by_its_name()),
            |point, reading| {
                point.reading = Some(reading.clone());
            },
        )
        .axis(after, |point, after| point.after = after.clone())
        .axis(
            tables_of_columns().keep_unless(|_, table| {
                (*table == Table::AllNull).then(|| {
                    "the time unit and the time zone are the schema's, which the rows do not change"
                        .to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_column_with_a_time_unit_time_zone_or_precision_is_given_in_full_when_selected_by_index() {
    let nothing = followers(false).keep_unless(|label, _| {
        (label != "nothing").then(|| {
            "what follows the function is held by the grid of every class, and by the grid of the units after a call"
                .to_owned()
        })
    });
    units_verdicts(
        "named-and-indexed-units-and-zones",
        columns_with_units(),
        nothing,
    )
    .assert_agree(&known_units(), 200);
}

#[test]
fn a_column_with_a_time_unit_time_zone_or_precision_is_given_in_full_after_a_method() {
    // The methods that keep the dtype of the column and the aggregation: what the walk gives after
    // them is the dtype in full of the column, or an example of its class.
    let after = followers(false).keep_unless(|label, _| {
        (!matches!(label, "alias" | "first")).then(|| {
            "a method that keeps or aggregates the column is crossed; what else follows is held by the grid of every class"
                .to_owned()
        })
    });
    units_verdicts(
        "named-and-indexed-units-after-a-call",
        columns_with_units(),
        after,
    )
    .assert_agree(&known_units_after_a_call(), 1_000);
}

// ---------------------------------------------------------------------------
// the indices of nth

/// An index of `nth`, as the table it is resolved against decides what it is: the table's width is
/// not written in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    /// The index `index` counted from the front.
    Front(i64),
    /// The last index of the table.
    Last,
    /// The index `index` counted from the end, `-1` the last.
    Back(i64),
    /// The first index of the table, counted from the end.
    FirstFromTheEnd,
    /// The index one after the last: out of bounds at the end.
    OutOfBoundsAfterLast,
    /// The index one before the first, counted from the end: out of bounds at the front.
    OutOfBoundsBeforeFirst,
    /// An integer the table's width does not decide, from the edges of the integer dtypes.
    Far(i64),
}

impl At {
    fn of(self, width: usize) -> i64 {
        let width = i64::try_from(width).expect("a width");
        match self {
            Self::Front(index) | Self::Far(index) => index,
            Self::Last => width - 1,
            Self::Back(index) => -index,
            Self::FirstFromTheEnd => -width,
            Self::OutOfBoundsAfterLast => width,
            Self::OutOfBoundsBeforeFirst => -width - 1,
        }
    }
}

/// The indices `nth` is given: inside the table, at its two ends, out of bounds at each end,
/// written twice, none, in another order, and mixed with an index out of bounds, each counted from
/// the table's width, and the integers at the edges of the integer dtypes, which the width does not
/// decide.
fn indices_given() -> Choices<Vec<At>> {
    let relative = Choices::of(
        "indices",
        [
            ("the first index", vec![At::Front(0)]),
            ("the second index", vec![At::Front(1)]),
            ("the third index", vec![At::Front(2)]),
            ("the last index", vec![At::Last]),
            ("the last, from the end", vec![At::Back(1)]),
            ("the first, from the end", vec![At::FirstFromTheEnd]),
            (
                "the third and the fourth index",
                vec![At::Front(2), At::Front(3)],
            ),
            ("the two ends", vec![At::Front(0), At::Back(1)]),
            (
                "out of bounds after the last",
                vec![At::OutOfBoundsAfterLast],
            ),
            (
                "out of bounds before the first",
                vec![At::OutOfBoundsBeforeFirst],
            ),
            ("the second index twice", vec![At::Front(1), At::Front(1)]),
            (
                "the first index and the first from the end",
                vec![At::Front(0), At::FirstFromTheEnd],
            ),
            (
                "the last index and the last from the end",
                vec![At::Last, At::Back(1)],
            ),
            ("none", Vec::new()),
            (
                "the fourth, the second, the third index",
                vec![At::Front(3), At::Front(1), At::Front(2)],
            ),
            (
                "the last from the end, then the first index",
                vec![At::Back(1), At::Front(0)],
            ),
            (
                "the first index, then out of bounds after the last",
                vec![At::Front(0), At::OutOfBoundsAfterLast],
            ),
            (
                "out of bounds after the last, then the first index",
                vec![At::OutOfBoundsAfterLast, At::Front(0)],
            ),
            (
                "the first index, then out of bounds before the first",
                vec![At::Front(0), At::OutOfBoundsBeforeFirst],
            ),
        ],
    );
    let far = literals::edge_integers().map(|written| match written {
        Written::Integer(index) => vec![At::Far(index)],
        _ => Vec::new(),
    });
    relative.and(far).one_of_each(
        Scale::of_run(),
        "sign and smallest class of integers for the far indices, each index counted from the width of its own",
        |label, indices| match indices.as_slice() {
            [At::Far(index)] => format!("{:?}", literals::sign_and_dtype_of_integer(*index)),
            _ => label.to_owned(),
        },
    )
}

fn stricts() -> Choices<Option<bool>> {
    Choices::of(
        "strict",
        [
            ("unset, so true", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

/// How many columns the table holds: the five of the world's table, the first two and the first.
fn widths() -> Choices<Vec<&'static str>> {
    Choices::of(
        "columns",
        [
            ("five", vec!["c_Int64", "k", "n", "m", "f"]),
            ("two", vec!["c_Int64", "k"]),
            ("one", vec!["c_Int64"]),
        ],
    )
}

fn nth_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-nth-indices")
        .axis(indices_given(), |point, indices| {
            point.indices = Some(indices.clone());
        })
        .axis(stricts(), |point, strict| point.strict = Some(*strict))
        .axis(widths(), |point, names| {
            point.base = Some(
                World::get()
                    .frame()
                    .select(names.iter().copied())
                    .expect("the world holds every column it names"),
            );
        })
        .axis(
            tables().keep_unless(|_, table| {
                (*table == Table::NoColumns).then(|| {
                    "a table of zero columns is a width of its own, and the grid of the tables holds it"
                        .to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_indices_of_nth_are_what_polars_says() {
    nth_verdicts().assert_agree(&known_nth(), 500);
}

// ---------------------------------------------------------------------------
// the functions alone, on every table

/// Every function, with each form of its parameters that decides what it gives.
fn receivers() -> Choices<Value> {
    Choices::of(
        "root",
        [
            ("row_index()", row_index(None)),
            ("row_index('x')", row_index(Some("x"))),
            ("ones(2)", made_of("polars.ones", integer_literal(2), None)),
            (
                "ones(len())",
                made_of(
                    "polars.ones",
                    expression_from(call("polars.len", json!({})), Vec::new()),
                    None,
                ),
            ),
            ("ones(3)", made_of("polars.ones", integer_literal(3), None)),
            (
                "ones(3, UInt8)",
                made_of("polars.ones", integer_literal(3), Some("UInt8")),
            ),
            (
                "zeros(2)",
                made_of("polars.zeros", integer_literal(2), None),
            ),
            (
                "zeros(2, String)",
                made_of("polars.zeros", integer_literal(2), Some("String")),
            ),
            (
                "zeros(0, List(Int64))",
                made_of("polars.zeros", integer_literal(0), Some("List(Int64)")),
            ),
            ("first()", of_the_table("polars.first", &[])),
            ("last()", of_the_table("polars.last", &[])),
            (
                "first('c_Int64')",
                of_the_table("polars.first", &["c_Int64"]),
            ),
            (
                "last('c_Int64', 'k')",
                of_the_table("polars.last", &["c_Int64", "k"]),
            ),
            ("nth(1)", nth(&[1], None)),
            ("nth(0, 2)", nth(&[0, 2], None)),
            ("nth(-1, 0)", nth(&[-1, 0], None)),
            ("nth()", nth(&[], None)),
            ("nth(9)", nth(&[9], None)),
            ("nth(9, strict=False)", nth(&[9], Some(false))),
        ],
    )
}

fn receiver_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-starts-on-every-table")
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone())
        })
        .axis(followers(false), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_function_is_what_polars_says_on_every_table() {
    receiver_verdicts().assert_agree(&known_receivers(), 600);
}

// ---------------------------------------------------------------------------
// the context an expression stands in

/// The functions that stand in every context: one of each form that decides what is asked of the
/// context.
fn receivers_of_the_contexts() -> Choices<Value> {
    receivers().keep_unless(|label, _| {
        (!matches!(
            label,
            "row_index()"
                | "ones(2)"
                | "ones(3)"
                | "ones(len())"
                | "zeros(2, String)"
                | "first()"
                | "last()"
                | "first('c_Int64')"
                | "nth(1)"
                | "nth(0, 2)"
                | "nth()"
                | "nth(9, strict=False)"
        ))
        .then(|| {
            "the context an expression stands in decides what is asked of it, not the form of a parameter, which the grid of the functions holds"
                .to_owned()
        })
    })
}

/// What follows the function where it stands in a context: no method, a method that keeps the
/// dtype, an aggregation, a `name` method, and `name.keep`.
fn followers_in_a_context() -> Choices<Vec<Value>> {
    followers(false).keep_unless(|label, _| {
        (!matches!(label, "nothing" | "alias" | "first" | "prefix" | "keep")).then(|| {
            "what else follows a function is held by the grids of the functions and of the classes, and the context decides what a method that keeps, aggregates or names is asked"
                .to_owned()
        })
    })
}

/// The tables the functions stand on in a context that reads a column of the table: the grid of the
/// contexts that need no column holds the table of zero columns.
fn context_verdicts(
    name: &'static str,
    contexts: Choices<Context>,
    tables: Choices<Table>,
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(receivers_of_the_contexts(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(contexts, |point, context| point.context = Some(*context))
        .axis(followers_in_a_context(), |point, after| {
            point.after = after.clone();
        })
        .axis(tables, |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_function_in_every_context_is_what_polars_says() {
    context_verdicts(
        "named-and-indexed-contexts",
        contexts::contexts("context"),
        tables_of_columns(),
    )
    .assert_agree(&known_contexts(false), 500);
}

/// The contexts that stand on a table of zero columns: an expression of a select, a filter, a sort,
/// a join's key and a group's key read no column of the table; the contexts that nest it in a
/// column of the world, and the aggregate and the having of a group by on a column `k`, need one.
fn contexts_of_no_column() -> Choices<Context> {
    contexts::contexts("context").keep_unless(|_, context| {
        (context.nested().is_some() || matches!(context.outer(), Outer::Aggregate | Outer::Having))
            .then(|| {
                "the context is built around a column of the world, which a table of zero columns lacks"
                    .to_owned()
            })
    })
}

#[test]
fn every_function_in_a_context_that_needs_no_column_is_what_polars_says_on_zero_columns() {
    context_verdicts(
        "named-and-indexed-contexts-of-no-column",
        contexts_of_no_column(),
        Choices::of("table", [("no column", Table::NoColumns)]),
    )
    .assert_agree(&known_contexts(true), 200);
}

// ---------------------------------------------------------------------------
// beside other items

/// What stands beside the function in a step that takes several items.
fn beside() -> Choices<Vec<Value>> {
    Choices::of(
        "beside",
        [
            ("nothing", Vec::new()),
            ("a column", vec![column("c_Int64")]),
            ("the column k", vec![column("k")]),
            (
                "an index named c_Int64",
                vec![expression_from(row_index(Some("c_Int64")), Vec::new())],
            ),
            (
                "an index",
                vec![expression_from(row_index(None), Vec::new())],
            ),
            (
                "ones that are not the rows",
                vec![expression_from(
                    made_of("polars.ones", integer_literal(2), None),
                    Vec::new(),
                )],
            ),
            (
                "ones",
                vec![expression_from(
                    made_of("polars.ones", integer_literal(3), None),
                    Vec::new(),
                )],
            ),
            (
                "zeros",
                vec![expression_from(
                    made_of("polars.zeros", integer_literal(3), None),
                    Vec::new(),
                )],
            ),
            (
                "the first column",
                vec![expression_from(
                    of_the_table("polars.first", &[]),
                    Vec::new(),
                )],
            ),
        ],
    )
}

/// What stands beside the function where the table holds zero columns: what reads no column.
fn beside_of_no_column() -> Choices<Vec<Value>> {
    beside().keep_unless(|label, _| {
        matches!(label, "a column" | "the column k").then(|| {
            "a column the table lacks is no cell on a table of zero columns: the walk looks up no name of a column, as the grid of the names says"
                .to_owned()
        })
    })
}

fn step_verdicts(
    name: &'static str,
    beside: Choices<Vec<Value>>,
    tables: Choices<Table>,
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(
            Choices::of(
                "step",
                [
                    ("select", "LazyFrame.select"),
                    ("with_columns", "LazyFrame.with_columns"),
                ],
            ),
            |point, step| point.step = Some(step),
        )
        .axis(
            receivers().keep_unless(|label, _| {
                (!matches!(
                    label,
                    "row_index()" | "ones(2)" | "zeros(2, String)" | "first()" | "last()" | "nth(1)" | "nth(0, 2)"
                ))
                .then(|| "the step and what stands beside the function decide the names, not the form of a parameter".to_owned())
            }),
            |point, receiver| point.receiver = Some(receiver.clone()),
        )
        .axis(beside, |point, items| point.beside = items.clone())
        .axis(tables, |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_function_beside_other_items_is_named_as_polars_names_it() {
    step_verdicts(
        "named-and-indexed-beside-other-items",
        beside(),
        tables_of_columns(),
    )
    .assert_agree(&known_beside(false), 200);
}

#[test]
fn a_function_beside_items_that_read_no_column_is_named_as_polars_names_it_on_zero_columns() {
    step_verdicts(
        "named-and-indexed-beside-other-items-of-no-column",
        beside_of_no_column(),
        Choices::of("table", [("no column", Table::NoColumns)]),
    )
    .assert_agree(&known_beside(true), 100);
}

// ---------------------------------------------------------------------------
// a pivot's aggregate

/// The functions of a pivot's aggregate: every function of the tables, and `element()`, which
/// stands for the values of a cell of the pivot there and in no other context.
fn pivot_receivers() -> Choices<Value> {
    receivers().with("element()", call("polars.element", json!({})))
}

/// What follows a function in a pivot's aggregate: no method, or the first value of what it gives,
/// which the pivot takes for each cell, and a `name` method after that, which `keep` is also given
/// at once.
fn pivot_followers() -> Choices<Vec<Value>> {
    let first = || call("Expr.first", json!({}));
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            ("keep", vec![call("Expr.name.keep", json!({}))]),
            ("first", vec![first()]),
            (
                "first, then alias",
                vec![first(), call("Expr.alias", json!({ "name": string("z") }))],
            ),
            (
                "first, then prefix",
                vec![
                    first(),
                    call("Expr.name.prefix", json!({ "prefix": string("p_") })),
                ],
            ),
            (
                "first, then keep",
                vec![first(), call("Expr.name.keep", json!({}))],
            ),
        ],
    )
}

fn pivot_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-pivot-aggregate")
        .axis(pivot_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(pivot_followers(), |point, after| point.after = after.clone())
        .axis(
            Choices::of("step", [("a pivot's aggregate", "LazyFrame.pivot")]),
            |point, step| point.step = Some(step),
        )
        .axis(
            Choices::of("compared", [("the dtypes and what Polars refuses", ())])
                .leave_out(
                    "the names",
                    "the names of what a pivot's aggregate gives are those of the columns the pivot makes, which no name of an expression decides",
                ),
            |_, ()| {},
        )
        .axis(
            tables().keep_unless(|_, table| {
                (*table == Table::NoColumns).then(|| {
                    "a pivot takes its values from a column of the table, which a table of zero columns lacks".to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_function_in_a_pivots_aggregate_is_what_polars_says() {
    pivot_verdicts().assert_agree(&known_pivot(), 100);
}

// ---------------------------------------------------------------------------
// the parameters of the steps of the list that hold an expression

/// The parameters of the steps that the grids of the contexts, of the items beside one another and
/// of a pivot's aggregate build themselves: the context of a select, `with_columns`, a filter, a
/// sort, a join's two keys, a group's key and a pivot's aggregate. The two keys of `join_asof`
/// that `on` stands for are built as its `on` is.
const BUILT_ELSEWHERE: [(&str, &str); 12] = [
    ("LazyFrame.select", "exprs"),
    ("LazyFrame.with_columns", "exprs"),
    ("LazyFrame.filter", "predicates"),
    ("LazyFrame.sort", "by"),
    ("LazyFrame.join", "left_on"),
    ("LazyFrame.join", "right_on"),
    ("LazyFrame.join_asof", "left_on"),
    ("LazyFrame.join_asof", "right_on"),
    ("LazyFrame.group_by", "by"),
    ("LazyFrame.pivot", "aggregate_function"),
    ("LazyFrame.rolling", "group_by"),
    ("LazyFrame.group_by_dynamic", "group_by"),
];

/// Whether the parameter holds expressions in pairs, each under a name that is made up:
/// `named_exprs` and `named_by`.
fn holds_pairs_of_expressions(parameter: &dageist_catalog::Parameter) -> bool {
    matches!(
        parameter.kind(),
        dageist_catalog::Kind::Pairs(
            dageist_catalog::Kind::Column,
            dageist_catalog::Kind::Expression(_)
        )
    )
}

/// Every parameter of a step of the list that takes an expression, alone or in pairs under a name,
/// from the catalogue, that no other grid builds.
fn step_parameters() -> Choices<Param> {
    let mut axis = Choices::new("parameter");
    let held = World::get().column("Int64");
    for entry in dageist_catalog::entries() {
        if entry.applies() != dageist_catalog::Applies::Frame {
            continue;
        }
        for parameter in entry.parameters() {
            let pairs = holds_pairs_of_expressions(parameter);
            if !pairs && !matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)) {
                continue;
            }
            let param = Param { entry, parameter };
            if BUILT_ELSEWHERE.contains(&(entry.id().as_str(), parameter.name())) {
                let built = if entry.id().as_str() == "LazyFrame.join_asof" {
                    "`on`, which this grid builds, gives the same key of both tables"
                } else if entry.groups_by_windows() {
                    "the grids of the window groupings build the keys beside the index"
                } else {
                    "the grids of the contexts, of the items beside one another or of a pivot's aggregate build this parameter"
                };
                axis = axis.leave_out(param.label(), built);
                continue;
            }
            // These are built by hand: the `on` of a join and of `join_asof` keys both tables,
            // which hold the same columns, and `more_by` stands beside the `by` of a sort.
            if pairs
                || matches!(
                    (entry.id().as_str(), parameter.name()),
                    ("LazyFrame.join" | "LazyFrame.join_asof", "on")
                        | ("LazyFrame.sort", "more_by")
                )
            {
                axis = axis.with(param.label(), param);
                continue;
            }
            // A step that needs a parameter no grid gives a value of cannot be built.
            match axes::arguments(&param, &Value::Null, held) {
                Ok(_) => axis = axis.with(param.label(), param),
                Err(reason) => {
                    axis = axis.leave_out(param.label(), format!("no cell can be built: {reason}"));
                }
            }
        }
    }
    axis
}

/// The functions that read the table by index, and the other root functions of the six entries,
/// as the parameters of a step hold them: `first`, `last`, `nth` at each index of the grid of the
/// indices counted from the table's width, with `strict` set or not, the index of the rows, and a
/// count of ones that is the rows.
fn receivers_of_the_steps() -> Choices<Value> {
    let mut axis = Choices::new("root")
        .with("first()", of_the_table("polars.first", &[]))
        .with("last()", of_the_table("polars.last", &[]))
        .with("row_index()", row_index(None))
        .with(
            "ones(len())",
            made_of(
                "polars.ones",
                expression_from(call("polars.len", json!({})), Vec::new()),
                None,
            ),
        );
    let width = the_table().width();
    for (label, indices) in indices_given().iter() {
        let resolved: Vec<i64> = indices.iter().map(|index| index.of(width)).collect();
        for (strict_label, strict) in stricts().iter() {
            axis = axis.with(
                format!("nth({label}), strict {strict_label}"),
                nth(&resolved, *strict),
            );
        }
    }
    axis
}

fn step_parameter_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-step-parameters")
        .axis(receivers_of_the_steps(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(step_parameters(), |point, param| point.param = Some(*param))
        .axis(tables_of_columns(), |point, table| {
            point.table = Some(*table);
        })
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_function_in_a_parameter_of_a_step_of_the_list_is_what_polars_says() {
    let held: Vec<String> = step_parameters().labels().map(str::to_owned).collect();
    eprintln!(
        "the parameters of the steps the grid holds: {}",
        held.join(", ")
    );
    step_parameter_verdicts().assert_agree(&known_step_parameters(), 500);
}

// ---------------------------------------------------------------------------
// what gives no expression

/// A step that holds what gives no expression: a filter or a remove, which take predicates and
/// constraints, and a having, which takes predicates alone.
#[derive(Clone)]
enum StepOfEmptySelection {
    Step(&'static str, Value),
    Having(Value),
}

/// What an input of a column is: numeric, Boolean or a list, which the method it is given to asks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    Numeric,
    Boolean,
    List,
}

/// What holds the inputs, each from the catalogue.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// `polars.when`, whose predicates and constraints Python combines.
    Condition,
    /// The `when` after a `then`.
    ThenWhen,
    /// `Expr.filter`.
    ExprFilter,
    /// The steps that take predicates and constraints.
    StepFilter(&'static str),
    /// A method that takes predicates and no constraint.
    Having,
    /// A function that flattens its inputs, by its entry.
    Flattens(&'static str),
    /// `list.concat` with the input as its receiver, and as its argument.
    ListConcatReceiver,
    ListConcatArgument,
    /// `over` with the inputs as the keys of its order, and of its partition.
    OverOrder,
    OverPartition,
    /// Controls that neither flatten nor combine their inputs.
    Operator,
    FillNull,
    SortBy,
    Format,
    ArgSortBy,
    /// `polars.struct` given the inputs, and then a named input, alone and with a read of its
    /// field.
    StructNamed,
    StructNamedField,
}

impl Holder {
    fn of(self) -> Of {
        match self {
            Self::Condition
            | Self::ThenWhen
            | Self::ExprFilter
            | Self::StepFilter(_)
            | Self::Having
            | Self::Flattens("polars.all_horizontal" | "polars.any_horizontal") => Of::Boolean,
            Self::ListConcatReceiver | Self::ListConcatArgument => Of::List,
            _ => Of::Numeric,
        }
    }

    /// Whether it takes constraints beside its predicates, from the parameters of its entry.
    fn takes_constraints(self) -> bool {
        let id = match self {
            Self::Condition => "polars.when",
            Self::ThenWhen => "Then.when",
            Self::ExprFilter => "Expr.filter",
            Self::StepFilter(id) => id,
            _ => return false,
        };
        dageist_catalog::entry(id)
            .is_some_and(|entry| entry.parameters().iter().any(|p| p.name() == "constraints"))
    }

    fn flattens(self) -> bool {
        matches!(self, Self::Flattens(_))
    }
}

/// The entries of the catalogue that flatten their inputs, which the catalogue does not say: the
/// list of the grids of `output_names.rs` and `horizontal.rs`, each looked up in the catalogue.
const FLATTENING: [&str; 13] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.min_horizontal",
    "polars.max_horizontal",
    "polars.sum_horizontal",
    "polars.mean_horizontal",
    "polars.coalesce",
    "polars.concat_str",
    "polars.concat_list",
    "polars.concat_arr",
    "polars.list",
    "polars.struct",
    "polars.cum_sum_horizontal",
];

fn holders() -> Choices<Holder> {
    let mut axis = Choices::new("holder");
    for entry in dageist_catalog::entries() {
        let takes = |name: &str| entry.parameters().iter().any(|p| p.name() == name);
        if !takes("predicates") {
            continue;
        }
        let id = entry.id().as_str();
        axis = match id {
            "polars.when" => axis.with(id, Holder::Condition),
            "Then.when" => axis.with(id, Holder::ThenWhen),
            "Expr.filter" => axis.with(id, Holder::ExprFilter),
            "LazyFrame.filter" => axis.with(id, Holder::StepFilter("LazyFrame.filter")),
            "LazyFrame.remove" => axis.with(id, Holder::StepFilter("LazyFrame.remove")),
            "LazyGroupBy.having" => axis.with(id, Holder::Having),
            "ChainedThen.when" => axis.leave_out(
                id,
                "the `when` after a second `then` is the method `Then.when`, which the cells of that holder hold",
            ),
            other => axis.leave_out(other, "no cell builds a method that takes predicates here"),
        };
    }
    for id in FLATTENING {
        assert!(
            dageist_catalog::entry(id).is_some(),
            "the catalogue holds {id}"
        );
        axis = axis.with(id, Holder::Flattens(id));
    }
    axis.with(
        "Expr.list.concat, the input its receiver",
        Holder::ListConcatReceiver,
    )
    .with(
        "Expr.list.concat, the input its argument",
        Holder::ListConcatArgument,
    )
    .with("Expr.over, the keys of its order", Holder::OverOrder)
    .with(
        "Expr.over, the keys of its partition",
        Holder::OverPartition,
    )
    .with("Expr.add (an operator), a control", Holder::Operator)
    .with("Expr.fill_null(value), a control", Holder::FillNull)
    .with("Expr.sort_by(by), a control", Holder::SortBy)
    .with("polars.format, a control", Holder::Format)
    // Polars panics where it builds `arg_sort_by` whose first key has no root column name for it to
    // take ("unable to find root column name for expr ...", a Polars bug candidate, #292): of the
    // keys this grid gives it, one that selects no column, one that selects several, and an unnest
    // of a struct of zero fields. Where the first key is a column and a later key selects no
    // column, it gives no expression. The grid meets the panic in process: the tally counts it as
    // `Polars panicked` among the cells the walk cannot tell and Polars refuses, which agree, so no
    // `Known` line names it.
    .with("polars.arg_sort_by, a control", Holder::ArgSortBy)
    .with("polars.struct, then named inputs", Holder::StructNamed)
    .with(
        "polars.struct, then named inputs, a field read",
        Holder::StructNamedField,
    )
}

/// What the holder is given.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Given {
    EmptyAlone,
    EmptyStrictFalse,
    EmptyThenColumn,
    ColumnThenEmpty,
    TwoEmpty,
    EmptyBesideConstraint,
    EmptyBesideSeveral,
    ColumnAlone,
    /// A method that keeps the dtype of its receiver, given what selects no column, then a column.
    CallGivenEmptyThenColumn,
    /// An unnest of a struct of zero fields, alone and before a column.
    UnnestAlone,
    UnnestThenColumn,
}

impl Given {
    const ALL: [(&'static str, Self); 11] = [
        ("one that picks none, nth()", Self::EmptyAlone),
        (
            "one that picks none, nth(9, strict=False)",
            Self::EmptyStrictFalse,
        ),
        ("none then a column", Self::EmptyThenColumn),
        ("a column then none", Self::ColumnThenEmpty),
        ("two that pick none", Self::TwoEmpty),
        ("none beside a constraint", Self::EmptyBesideConstraint),
        (
            "none beside a function of several columns",
            Self::EmptyBesideSeveral,
        ),
        ("a column alone, the control", Self::ColumnAlone),
        (
            "a call given none, then a column",
            Self::CallGivenEmptyThenColumn,
        ),
        ("an unnest of a struct of no field", Self::UnnestAlone),
        (
            "an unnest of a struct of no field, then a column",
            Self::UnnestThenColumn,
        ),
    ];

    /// Whether every input gives no expression.
    fn only_empty(self) -> bool {
        matches!(
            self,
            Self::EmptyAlone
                | Self::EmptyStrictFalse
                | Self::TwoEmpty
                | Self::EmptyBesideConstraint
                | Self::UnnestAlone
        )
    }

    /// Whether the table the cell runs on holds the column of structs that the input reads.
    const fn reads_a_struct(self) -> bool {
        matches!(self, Self::UnnestAlone | Self::UnnestThenColumn)
    }

    fn inputs(self, of: Of) -> Vec<Value> {
        let column = || match of {
            Of::Numeric => column("n"),
            Of::Boolean => column("f"),
            Of::List => expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.implode", json!({}))],
            ),
        };
        let none = || expression_from(nth(&[], None), Vec::new());
        // A column of another name than the one the holder reads, so that the name of what is left
        // tells which input it comes from.
        let other = || match of {
            Of::Numeric => dageist_polars_fuzz::doc::column("m"),
            Of::Boolean => expression_from(
                dageist_polars_fuzz::doc::column_call("m"),
                vec![call("Expr.is_null", json!({}))],
            ),
            Of::List => expression_from(
                dageist_polars_fuzz::doc::column_call("m"),
                vec![call("Expr.implode", json!({}))],
            ),
        };
        // A struct with every field dropped and unnested, which expands to no expression.
        let unnest_of_none = || {
            expression_from(
                dageist_polars_fuzz::doc::column_call(
                    &World::get().column("Struct(x: Int64, y: String)").name,
                ),
                vec![
                    call(
                        "Expr.struct.drop",
                        json!({ "names": many(vec![json!({ "field": "x" }), json!({ "field": "y" })]) }),
                    ),
                    call("Expr.struct.unnest", json!({})),
                ],
            )
        };
        match self {
            Self::EmptyAlone | Self::EmptyBesideConstraint => vec![none()],
            Self::EmptyStrictFalse => vec![expression_from(nth(&[9], Some(false)), Vec::new())],
            Self::EmptyThenColumn => vec![none(), column()],
            Self::ColumnThenEmpty => vec![column(), none()],
            Self::TwoEmpty => vec![none(), expression_from(nth(&[9], Some(false)), Vec::new())],
            Self::EmptyBesideSeveral => vec![
                expression_from(
                    call("polars.col", json!({ "name": columns(&["n", "m"]) })),
                    Vec::new(),
                ),
                none(),
            ],
            Self::ColumnAlone => vec![column()],
            Self::CallGivenEmptyThenColumn => {
                let mut receiver = column();
                receiver = with_method(
                    &receiver,
                    call("Expr.fill_null", json!({ "value": none() })),
                );
                vec![receiver, other()]
            }
            Self::UnnestAlone => vec![unnest_of_none()],
            Self::UnnestThenColumn => vec![unnest_of_none(), column()],
        }
    }
}

/// Where the holder stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nesting {
    Itself,
    OperandOfAnOperator,
    ValueOfACondition,
    /// The value of a condition, with a method after the holder that keeps its name and gives a
    /// Boolean.
    ValueOfAConditionAfterACall,
    /// The same as the first value of a condition that is the first value of a condition, the inner
    /// one with no `otherwise`.
    ValueOfAConditionInASecond,
    WithACallAfter,
}

/// The expression `expression` with the method `method` after it.
fn with_method(expression: &Value, method: Value) -> Value {
    let mut methods = expression["expression"]["methods"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    methods.push(method);
    expression_from(expression["expression"]["root"].clone(), methods)
}

/// The inputs as the arguments a function that flattens them takes: `exprs`, one or a list, and
/// `more_exprs` where the entry takes both.
fn flattened_arguments(entry: &str, inputs: Vec<Value>) -> Value {
    let parameters = dageist_catalog::entry(entry)
        .expect("a flattening function is in the catalogue")
        .parameters();
    let first = parameters
        .iter()
        .find(|p| p.name() == "exprs")
        .expect("a function that flattens takes `exprs`");
    if first.shape() == dageist_catalog::Shape::Many {
        json!({ "exprs": many(inputs) })
    } else {
        let mut rest = inputs;
        let head = rest.remove(0);
        if rest.is_empty() {
            json!({ "exprs": head })
        } else {
            json!({ "exprs": head, "more_exprs": many(rest) })
        }
    }
}

/// What holds the inputs, as an expression, or a step. A step and a having take no context and
/// stand nowhere, so the axes `nesting` and `index` do not change their cells, and each is asked
/// once for every choice of them.
fn held(
    holder: Holder,
    given: Given,
) -> Result<(Option<Value>, Option<StepOfEmptySelection>), String> {
    let inputs = given.inputs(holder.of());
    let constraints = if given == Given::EmptyBesideConstraint {
        if !holder.takes_constraints() {
            return Err("the holder takes no constraint".to_owned());
        }
        Some(dageist_polars_fuzz::doc::named(vec![(
            "n",
            integer_literal(1),
        )]))
    } else {
        None
    };
    if holder.flattens() && given.only_empty() {
        return Err(
            "Polars answers it function by function, with a literal for `all_horizontal` and `any_horizontal` and with \"expected at least 1 input\" for the others, which the walk does not model (#419)"
                .to_owned(),
        );
    }
    let joined = |predicates: Vec<Value>| {
        let mut arguments = json!({ "predicates": many(predicates) });
        if let Some(constraints) = &constraints {
            arguments["constraints"] = constraints.clone();
        }
        arguments
    };
    let number = || column("n");
    let other = || column("m");
    Ok(match holder {
        Holder::Condition => (
            Some(expression_from(
                call("polars.when", joined(inputs)),
                vec![
                    call("When.then", json!({ "statement": number() })),
                    call("Then.otherwise", json!({ "statement": other() })),
                ],
            )),
            None,
        ),
        Holder::ThenWhen => (
            Some(expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": number() })),
                    call("Then.when", joined(inputs)),
                    call("ChainedWhen.then", json!({ "statement": other() })),
                    call(
                        "ChainedThen.otherwise",
                        json!({ "statement": integer_literal(1) }),
                    ),
                ],
            )),
            None,
        ),
        Holder::ExprFilter => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.filter", joined(inputs))],
            )),
            None,
        ),
        Holder::StepFilter(entry) => (
            None,
            Some(StepOfEmptySelection::Step(entry, joined(inputs))),
        ),
        Holder::Having => (None, Some(StepOfEmptySelection::Having(many(inputs)))),
        Holder::Flattens(entry) => (
            Some(expression_from(
                call(entry, flattened_arguments(entry, inputs)),
                Vec::new(),
            )),
            None,
        ),
        Holder::ListConcatReceiver => {
            let mut inputs = inputs;
            let receiver = inputs.remove(0);
            let other = if inputs.is_empty() {
                vec![expression_from(
                    dageist_polars_fuzz::doc::column_call("n"),
                    vec![call("Expr.implode", json!({}))],
                )]
            } else {
                inputs
            };
            (
                Some(with_method(
                    &receiver,
                    call("Expr.list.concat", json!({ "other": many(other) })),
                )),
                None,
            )
        }
        Holder::ListConcatArgument => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.implode", json!({})),
                    call("Expr.list.concat", json!({ "other": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::OverOrder => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.cum_sum", json!({})),
                    call("Expr.over", json!({ "order_by": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::OverPartition => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.sum", json!({})),
                    call("Expr.over", json!({ "partition_by": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::Operator => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.add", json!({ "other": inputs[0].clone() }))],
            )),
            None,
        ),
        Holder::FillNull => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": inputs[0].clone() }),
                )],
            )),
            None,
        ),
        Holder::SortBy => (
            Some(expression_from(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.sort_by", json!({ "by": many(inputs) }))],
            )),
            None,
        ),
        Holder::ArgSortBy => (
            Some(expression_from(
                call(
                    "polars.arg_sort_by",
                    flattened_arguments("polars.arg_sort_by", inputs),
                ),
                Vec::new(),
            )),
            None,
        ),
        Holder::StructNamed | Holder::StructNamedField => {
            let named = dageist_polars_fuzz::doc::named(vec![("a", other())]);
            let methods = if holder == Holder::StructNamedField {
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "a" } }),
                )]
            } else {
                Vec::new()
            };
            (
                Some(expression_from(
                    call(
                        "polars.struct",
                        json!({ "exprs": many(inputs), "named_exprs": named }),
                    ),
                    methods,
                )),
                None,
            )
        }
        Holder::Format => {
            let braces = vec!["{}"; inputs.len()].join(" ");
            (
                Some(expression_from(
                    call(
                        "polars.format",
                        json!({ "f_string": string(&braces), "args": many(inputs) }),
                    ),
                    Vec::new(),
                )),
                None,
            )
        }
    })
}

/// The expression the cell holds, standing as `nesting` says.
fn nested(expression: Value, nesting: Nesting) -> Value {
    match nesting {
        Nesting::Itself => expression,
        Nesting::OperandOfAnOperator => expression_from(
            dageist_polars_fuzz::doc::column_call("m"),
            vec![call("Expr.add", json!({ "other": expression }))],
        ),
        Nesting::ValueOfACondition => expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": expression })),
                call(
                    "Then.otherwise",
                    json!({ "statement": expression_from(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        Vec::new(),
                    ) }),
                ),
            ],
        ),
        Nesting::ValueOfAConditionAfterACall => expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": with_method(&expression, call("Expr.is_null", json!({}))) }),
                ),
                call(
                    "Then.otherwise",
                    json!({ "statement": expression_from(
                        call("polars.lit", json!({ "value": { "boolean": null } })),
                        Vec::new(),
                    ) }),
                ),
            ],
        ),
        Nesting::ValueOfAConditionInASecond => {
            // The inner condition has no `otherwise`: it is the value of the outer one as it is,
            // which the walk carries as a condition that is not finished.
            let inner = expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![call(
                    "When.then",
                    json!({ "statement": with_method(&expression, call("Expr.is_null", json!({}))) }),
                )],
            );
            expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": inner })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": expression_from(
                            call("polars.lit", json!({ "value": { "boolean": null } })),
                            Vec::new(),
                        ) }),
                    ),
                ],
            )
        }
        Nesting::WithACallAfter => with_method(
            &expression,
            call("Expr.alias", json!({ "name": string("z") })),
        ),
    }
}

/// The contexts of the grid of what gives no expression: a select, `with_columns` and an aggregate.
fn contexts_of_empty_selections() -> Choices<(&'static str, Context)> {
    Choices::of(
        "context",
        [
            ("select", ("LazyFrame.select", Context::step(Outer::Select))),
            (
                "with_columns",
                ("LazyFrame.with_columns", Context::step(Outer::Select)),
            ),
            ("aggregate", ("", Context::step(Outer::Aggregate))),
        ],
    )
}

fn empty_selection_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-indexed-what-gives-none")
        .axis(holders(), |point, holder| point.holds = Some(*holder))
        .axis(
            Choices::of("given", Given::ALL.map(|(label, given)| (label, given))),
            |point, given| point.given = Some(*given),
        )
        .axis(
            Choices::of(
                "nesting",
                [
                    ("the item itself", Nesting::Itself),
                    ("the operand of an operator", Nesting::OperandOfAnOperator),
                    ("the value of a condition", Nesting::ValueOfACondition),
                    (
                        "the value of a condition, a call after the holder",
                        Nesting::ValueOfAConditionAfterACall,
                    ),
                    (
                        "the value of a condition with no otherwise inside a second condition, a call after the holder",
                        Nesting::ValueOfAConditionInASecond,
                    ),
                    ("with a call after it", Nesting::WithACallAfter),
                ],
            )
            .leave_out(
                "the value of a condition that has its otherwise inside a second condition, a call after the holder",
                "the walk reads a finished condition as it reads any other value that carries a name, which the \
                 value of a condition with a call after the holder holds, and the editor's tests of a \
                 condition's name hold it for a condition in a condition",
            ),
            |point, nesting| point.nesting = Some(*nesting),
        )
        .axis(contexts_of_empty_selections(), |point, (step, context)| {
            if step.is_empty() {
                point.context = Some(*context);
            } else if *step == "LazyFrame.with_columns" {
                point.step = Some(step);
            } else {
                point.context = Some(*context);
            }
        })
        .axis(tables_of_columns(), |point, table| {
            point.table = Some(*table)
        })
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut point = point.clone();
            let (Some(holder), Some(given), Some(nesting)) =
                (point.holds, point.given, point.nesting)
            else {
                return Judged::new(Outcome::Unbuildable("a cell holds no choice".to_owned()));
            };
            if given.reads_a_struct() {
                point.base = Some(World::get().of(&["Int64", "Struct(x: Int64, y: String)"]));
            }
            match held(holder, given) {
                Err(reason) => return Judged::new(Outcome::Unbuildable(reason)),
                Ok((None, Some(step))) => point.whole_step = Some(step),
                Ok((Some(expression), _)) => {
                    let expression = nested(expression, nesting);
                    point.receiver = Some(expression["expression"]["root"].clone());
                    point.after = expression["expression"]["methods"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                }
                Ok((None, None)) => unreachable!("a holder is an expression or a step"),
            }
            judged(&point)
        })
}

#[test]
fn what_gives_no_expression_is_what_polars_resolves_to_no_column() {
    empty_selection_verdicts().assert_agree(&known_empty_selections(), 500);
}

/// The cells no grid can build.
fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}

/// What `known` names, and the calls on a dtype the tables have no class of, for the grids that
/// cross every dtype of the world's columns.
fn known_with_classes() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("column", ["Binary", "Categorical", "Enum"]),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
             what a method on one of them gives, where Polars allows the methods it can call on \
             them (#237)",
        )
        .saying("is not known"),
    );
    known
}

/// The words the walk says where a function gives several columns, or none, and so no dtype.
const NO_DTYPE: [&str; 4] = [
    "the dtype of the expression before",
    "the dtype of the root of the expression is not known",
    "the names the expression gives are not known",
    "gives no expression",
];

/// A function that selects other than one column, which the walk names where it reads them and
/// gives no dtype.
fn several_columns(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        pattern,
        "a function that reads the table by index gives the walk the name of each column it \
         selects, where it selects several, and no dtype, and no name where it selects no column, \
         so it asks no method from there on, where Polars resolves the method on each column it \
         gives, or makes no expression of what gives none (#419)",
    )
    .saying_one_of(&NO_DTYPE)
}

/// A name `first` or `last` is given that the table has no column of, which the walk does not look
/// up.
fn a_name_the_table_lacks(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "the walk looks up no name that `first` or `last` is given in the table, as it looks up none that \
         `polars.col` is given outside a join's `on`: the editor picks the columns of the table, so the \
         walk is not asked for one it lacks, which Polars refuses as not found, whatever the rows",
    )
    .saying("unable to find column")
}

/// A count a window is given that is made of values the walk does not hold to the rows of a table
/// of zero rows.
fn a_window_over_a_count_of_no_rows(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "the walk refuses a window over a count of values by `window-input-is-not-counted`, \
         whatever the table, and a table of zero rows has no group to give the window, so Polars \
         accepts it: stricter by design",
    )
    .saying("window-input-is-not-counted")
}

/// A window over a count of values that is as many as the rows of each group of the window, which
/// Polars accepts.
fn a_window_over_the_rows_as_a_count(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "the walk refuses a window over a count of values by `window-input-is-not-counted`, and \
         Polars accepts a count that is as many as the rows of each group of the window: `len()` \
         is the rows of the group there, and a count of three is the rows of the one group that a \
         table of three rows whose key is all null makes: stricter by design",
    )
    .saying("window-input-is-not-counted")
}

/// A count the arguments make, which Polars accepts where it is the rows of the table and the walk
/// does not know it is.
fn a_count_that_is_the_rows(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "a count of ones or zeros that the arguments make is not known to be the table's rows, \
         though `len()` and a count of three on a table of three rows are, so the walk refuses it \
         where it is an operand beside the rows or stands for them, which Polars accepts because \
         the two counts are equal: stricter by design",
    )
    .saying_one_of(&[
        "values-meet-in-count",
        "neither 1 nor the height of the table",
    ])
}

fn known_counts() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("count", "the literal -1 as `Int8`"),
            "the walk reads the count of a repeat as a literal only where it is an integer literal \
             without an explicit dtype, so it accepts a count of -1 with one for a count that the \
             rows decide, where Polars refuses a negative count whatever the rows (#254)",
        )
        .saying("could not parse value '-1' as a size"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("count", "a null of integers"),
            "the walk judges a null with an explicit dtype as the value of that dtype, where \
             Polars reads it as a count that is no number of values and refuses it, whatever the \
             rows (#228)",
        )
        .saying("could not parse value 'null' as a size"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("count", "the first row of a column of integers")
                .one_of("table", ["every column all null", "no rows"]),
            "the first row of a column is an integer that the rows decide. It is a null where \
             every row is null and on a table of zero rows. Polars refuses that null as a \
             count, and the walk cannot know it",
        )
        .saying("could not parse value 'null' as a size"),
    ]);
    known
}

fn known_followed() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(a_window_over_a_count_of_no_rows(
        Pattern::new()
            .is("after", "over a column")
            .is("table", "no rows"),
    ));
    known
}

fn known_names_given() -> Vec<Known<Kind>> {
    let mut known = known_with_classes();
    known.push(several_columns(
        Pattern::new().one_of("names", ["k and the column", "the column and k"]),
    ));
    known.push(a_name_the_table_lacks(
        Pattern::new().is("names", "a name no column has"),
    ));
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("names", "a pattern that picks the column"),
            "the walk does not read which columns a pattern given to `first` or `last` selects, so \
             it gives the expression no name and no dtype, where Polars selects the column the \
             pattern names and resolves it (#419)",
        )
        .saying_one_of(&NO_DTYPE),
    );
    known
}

/// The columns the indices select of a table of `width` columns, each once, as the indices of `nth`
/// are counted: `None` where an index out of bounds is refused (`strict` is not false) or two
/// indices are one column, for Polars refuses both and the cell agrees.
fn columns_picked(indices: &[At], width: usize, strict: Option<bool>) -> Option<Vec<i64>> {
    let held = i64::try_from(width).expect("a width");
    let resolved: Vec<i64> = indices.iter().map(|index| index.of(width)).collect();
    let inside: Vec<i64> = resolved
        .iter()
        .copied()
        .filter(|index| (-held..held).contains(index))
        .collect();
    if strict != Some(false) && inside.len() != resolved.len() {
        return None;
    }
    let columns: Vec<i64> = inside.iter().map(|index| index.rem_euclid(held)).collect();
    let distinct: std::collections::BTreeSet<i64> = columns.iter().copied().collect();
    (distinct.len() == columns.len()).then_some(columns)
}

/// The labels of the indices `nth` is given that select no column or several columns of a table of
/// one of the widths of the grid, where the cell is not one that Polars refuses.
fn indices_that_pick_other_than_one() -> Vec<String> {
    let widths: Vec<usize> = widths().iter().map(|(_, names)| names.len()).collect();
    indices_given()
        .iter()
        .filter(|(_, indices)| {
            widths.iter().any(|width| {
                stricts().iter().any(|(_, strict)| {
                    columns_picked(indices, *width, *strict).is_some_and(|picked| picked.len() != 1)
                })
            })
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The labels of the indices `nth` is given that are one index out of bounds of a table of one of
/// the widths of the grid: which `strict` set to false leaves out, so that no column is selected.
fn single_indices_a_table_lacks() -> Vec<String> {
    let widths: Vec<usize> = widths().iter().map(|(_, names)| names.len()).collect();
    indices_given()
        .iter()
        .filter(|(_, indices)| indices.len() == 1)
        .filter(|(_, indices)| {
            widths.iter().any(|width| {
                columns_picked(indices, *width, Some(false)).is_some_and(|picked| picked.is_empty())
            })
        })
        .map(|(label, _)| label.to_owned())
        .collect()
}

fn known_nth() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(several_columns(
        Pattern::new().one_of("indices", indices_that_pick_other_than_one()),
    ));
    known.push(several_columns(
        Pattern::new()
            .one_of("indices", single_indices_a_table_lacks())
            .is("strict", "false"),
    ));
    known
}

/// The functions that select other than one column.
const OTHER_THAN_ONE: [&str; 5] = [
    "last('c_Int64', 'k')",
    "nth()",
    "nth(-1, 0)",
    "nth(0, 2)",
    "nth(9, strict=False)",
];

fn known_receivers() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(several_columns(
        Pattern::new().one_of("root", OTHER_THAN_ONE),
    ));
    known.push(a_name_the_table_lacks(
        Pattern::new()
            .is("root", "first('c_Int64')")
            .is("table", "no column"),
    ));
    known.push(a_window_over_a_count_of_no_rows(
        Pattern::new()
            .is("after", "over a column")
            .is("table", "no rows"),
    ));
    known.push(a_window_over_the_rows_as_a_count(
        Pattern::new()
            .is("after", "over a column")
            .one_of("root", ["ones(3)", "ones(3, UInt8)", "ones(len())"])
            .one_of(
                "table",
                ["every column all null", "three rows, a null among them"],
            ),
    ));
    known
}

/// The words the walk says of what it refuses by a rule or by what the tables record at the rows,
/// which a table of zero rows has no row to evaluate.
const REFUSED_BY_THE_ROWS: [&str; 5] = [
    "rule condition-predicate-is-boolean",
    "rule having-gives-one-value",
    "rule having-casts-to-boolean",
    "rule values-meet-in-count",
    "tables of Polars at Execution",
];

/// A part of an expression that Polars does not evaluate where the table holds no row, which the
/// walk refuses as it does where the table holds rows.
fn a_subexpression_no_row_evaluates(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "a table of zero rows has no row and no group for Polars to evaluate a condition's \
         predicate, a having's predicate, a window's key or the values of a condition for, so \
         the engine that does not evaluate the part accepts the expression; the walk refuses it by \
         the rule or by the tables as it does on a table of rows, where Polars refuses the same \
         expression as well, unless the expression is a count of three ones, which is as many as \
         the rows of the table of three rows: stricter by design, where Polars skips a part",
    )
    .saying_one_of(&REFUSED_BY_THE_ROWS)
}

/// A count of values that is not the table's rows as the key of a sort, which Polars's streaming
/// engine accepts on a table of zero columns.
fn a_count_as_the_key_of_a_sort_on_no_column(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "the walk refuses a count of values as the key of a sort by the tables, not knowing it to \
         be the table's rows, and here it is not: Polars's in-memory engine refuses it on a table \
         of zero columns, as the in-memory and the streaming engine do on a table of zero rows, \
         and its streaming engine accepts it there (a Polars bug candidate, #292)",
    )
    .saying("tables of Polars at Execution")
}

/// A string column that is all null, or of zero rows, has no value to cast to a Boolean that is not
/// a null.
fn a_string_of_nulls_as_a_having(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "the walk refuses a having's predicate of dtype String by the rule \
         having-casts-to-boolean, and whether a string casts to a Boolean is what the rows decide: \
         a column that is all null casts, as a null does to every dtype, so Polars accepts it \
         where the three rows of strings it is refused for do not",
    )
    .saying("rule having-casts-to-boolean")
}

/// A condition whose predicate is all null takes the value of no row.
fn a_value_no_row_takes(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "a count of values that is not the table's rows is refused as a value of a condition, as \
         the walk refuses it by the rule values-meet-in-count and by the tables, and a table whose \
         columns are all null has a predicate that is null for every row, so no row takes the \
         count as its value and Polars's in-memory engine does not check its length: decided by \
         data, which the walk does not read",
    )
    .saying_one_of(&["rule values-meet-in-count", "tables of Polars at Execution"])
}

/// A key of the group by that is a count of values, which the table's rows decide the fit of.
fn a_key_of_a_count_the_rows_decide(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        pattern,
        "a key of a count that is not the table's rows is a key whose fit the rows decide, which \
         the walk does not know, so it allows the expression, where Polars is meant to refuse it \
         by the rows, as the build of Polars main does in the in-memory and the streaming engine \
         and Polars 2.2.0 does beside a column, and its streaming engine unwraps a `None` where it \
         lowers the group by instead (a Polars bug candidate, #292)",
    )
    .saying("Polars panicked")
}

/// The lines of the grids of the contexts: `no_column` is the grid of the contexts that stand on a
/// table of zero columns, whose cells are those of that table alone.
fn known_contexts(no_column: bool) -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(several_columns(Pattern::new().one_of(
        "root",
        if no_column {
            vec!["nth()", "nth(9, strict=False)"]
        } else {
            vec!["nth()", "nth(0, 2)", "nth(9, strict=False)"]
        },
    )));
    if no_column {
        known.push(a_name_the_table_lacks(
            Pattern::new()
                .is("root", "first('c_Int64')")
                .is("table", "no column"),
        ));
        known.push(a_count_as_the_key_of_a_sort_on_no_column(
            Pattern::new()
                .is("context", "sort")
                .one_of("root", ["ones(2)", "ones(3)", "zeros(2, String)"])
                .is("table", "no column")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of("after", ["nothing", "alias", "prefix"]),
        ));
        known.push(a_count_that_is_the_rows(
            Pattern::new()
                .is("root", "ones(len())")
                .is("table", "no column"),
        ));
        known.push(a_key_of_a_count_the_rows_decide(
            Pattern::new()
                .is("context", "group_key")
                .one_of("root", ["ones(2)", "ones(3)", "zeros(2, String)"])
                .is("table", "no column"),
        ));
        return known;
    }
    known.push(a_count_that_is_the_rows(
        Pattern::new().is("root", "ones(len())"),
    ));
    known.push(a_count_that_is_the_rows(
        Pattern::new().is("root", "ones(3)").one_of(
            "table",
            ["three rows, a null among them", "every column all null"],
        ),
    ));
    known.push(a_subexpression_no_row_evaluates(
        Pattern::new().is("table", "no rows"),
    ));
    known.push(a_string_of_nulls_as_a_having(
        Pattern::new()
            .is("root", "nth(1)")
            .is("table", "every column all null"),
    ));
    known.push(a_value_no_row_takes(
        Pattern::new()
            .one_of("root", ["ones(2)", "zeros(2, String)"])
            .contains_one_of("context", ["condition.value"])
            .is("table", "every column all null")
            .is("engine", "in memory"),
    ));
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("root", "row_index()")
                .is("after", "first")
                .is("context", "aggregate > over.order_by"),
            "the tables record `row_index` followed by a method at the key of a window in an \
             aggregate as refused, which is the line the walk asks whatever method follows the \
             function, where `first` makes the key a scalar, which Polars accepts at the order \
             key (#426)",
        )
        .saying("tables of Polars at Execution"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("root", "last()")
                .is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the method is: Polars \
             accepts the condition as a Boolean, and the method is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
    );
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("context", "join_left")
                .is("root", "first()")
                .is("after", "prefix")
                .is("table", "no rows"),
            "Polars' streaming engine unwraps a `None` where it merge-joins two tables of zero \
             rows on a key of integers that a method of `name` renames, as it does for `col` of \
             the same column, which its in-memory engine joins: Polars is meant to accept the \
             expression (a Polars bug candidate, #292)",
        )
        .saying("Polars panicked"),
    );
    known.push(
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("context", "group_key")
                .is("root", "ones(3)")
                .one_of(
                    "table",
                    ["three rows, a null among them", "every column all null"],
                ),
            "Polars' streaming engine unwraps a `None` where it lowers a group by whose key is a \
             count of one repeated value, as `repeat` is, which its in-memory engine groups and \
             the build of Polars main groups in the in-memory and the streaming engine: the count \
             is the rows of the table, so Polars is meant to accept the expression (a Polars bug \
             candidate, #292)",
        )
        .saying("Polars panicked"),
    );
    known.push(a_key_of_a_count_the_rows_decide(
        Pattern::new()
            .is("context", "group_key")
            .is("root", "ones(3)")
            .is("table", "no rows"),
    ));
    known.push(a_key_of_a_count_the_rows_decide(
        Pattern::new()
            .is("context", "group_key")
            .one_of("root", ["ones(2)", "zeros(2, String)"]),
    ));
    known
}

/// The lines of the grids of the items beside a function: `no_column` is the grid whose table has
/// zero columns.
fn known_beside(no_column: bool) -> Vec<Known<Kind>> {
    let mut known = known();
    if !no_column {
        known.push(several_columns(Pattern::new().is("root", "nth(0, 2)")));
        known.push(a_count_that_is_the_rows(
            Pattern::new().one_of("beside", ["ones", "zeros"]),
        ));
    }
    let pairs: &[(&str, &str)] = if no_column {
        &[
            ("row_index()", "an index"),
            ("ones(2)", "ones that are not the rows"),
        ]
    } else {
        &[
            ("first()", "a column"),
            ("first()", "the first column"),
            ("first()", "an index named c_Int64"),
            ("row_index()", "an index"),
            ("nth(1)", "the column k"),
            ("ones(2)", "ones that are not the rows"),
        ]
    };
    for (receiver, beside) in pairs.iter().copied() {
        known.push(
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().is("root", receiver).is("beside", beside),
                "the walk checks the names of the items of a select, and of the columns a step adds, only \
                 where a field of a struct writes one of them, so it allows two items that write one \
                 name, which Polars refuses (#161)",
            )
            .saying_one_of(&[
                "projections contained duplicate output name",
                "is duplicate",
            ]),
        );
    }
    known
}

fn known_pivot() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("after", ["nothing", "keep"]),
            "a `pivot` aggregate must be one value per group, which the walk holds by \
             `pivot-aggregate-gives-one-value`, where Polars gives a list of the values of a group: \
             stricter by design",
        )
        .saying("pivot-aggregate-gives-one-value"),
    );
    known
}

// ---------------------------------------------------------------------------
// the Known lines of the grids of the units and of the parameters of the steps

/// Whether the column is of another time unit, time zone, precision or scale than the example of
/// its class, which the walk gives after a method that keeps a dtype.
fn another_than_the_example(column: &Column) -> bool {
    column
        .class
        .is_none_or(|class| dageist_polars_fuzz::polars_example_dtype(class) != column.dtype)
}

/// The labels of the columns of one group that are of another time unit, time zone, precision or
/// scale than the example of their class: `kind` says which dtype the column holds at the top.
fn labels_of_columns_of_another_dtype(kind: fn(&DataType) -> bool) -> Vec<String> {
    World::get()
        .columns("column")
        .iter()
        .filter(|(_, column)| kind(&column.dtype) && another_than_the_example(column))
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// A column read by a function or by `col`, followed by a method that keeps its dtype, which the
/// walk gives as the example of the dtype's class.
fn the_dtype_of_a_dtype_group_after_a_call(
    columns: Vec<String>,
    what: &'static str,
    reason: &'static str,
) -> Known<Kind> {
    let _ = what;
    Known::new(
        Kind::DtypeDiffers,
        Pattern::new()
            .one_of("column", columns)
            .one_of("after", ["alias", "first"]),
        reason,
    )
    .saying("the walk gives")
}

fn known_units_after_a_call() -> Vec<Known<Kind>> {
    let mut known = known();
    let datetime = |dtype: &DataType| matches!(dtype, DataType::Datetime(..));
    let length = |dtype: &DataType| matches!(dtype, DataType::Duration(_));
    let decimal = |dtype: &DataType| matches!(dtype, DataType::Decimal(..));
    let list = |dtype: &DataType| matches!(dtype, DataType::List(_));
    let array = |dtype: &DataType| matches!(dtype, DataType::Array(..));
    known.push(the_dtype_of_a_dtype_group_after_a_call(
        labels_of_columns_of_another_dtype(datetime),
        "datetimes",
        "the walk gives a Datetime after `alias` or `first` as the example of the class, \
         `Datetime(us)` naive or time-zone-aware, where the column is of the time unit \
         milliseconds or nanoseconds, which Polars keeps (#425)",
    ));
    known.push(the_dtype_of_a_dtype_group_after_a_call(
        labels_of_columns_of_another_dtype(length),
        "durations",
        "the walk gives a Duration after `alias` or `first` as the example of the class, \
         `Duration(us)`, where the column is of the time unit milliseconds or nanoseconds, which \
         Polars keeps (#425)",
    ));
    known.push(the_dtype_of_a_dtype_group_after_a_call(
        labels_of_columns_of_another_dtype(decimal),
        "decimals",
        "the walk gives a decimal after `alias` or `first` as the example of the class, \
         `Decimal(10, 2)`, where the column is of another precision or scale, which Polars keeps (#425)",
    ));
    known.push(the_dtype_of_a_dtype_group_after_a_call(
        labels_of_columns_of_another_dtype(list),
        "lists",
        "the walk gives a list of a Datetime, a Duration or a decimal after `alias` or `first` as \
         the list of the example of the inner dtype's class, where the inner dtype is of another \
         time unit, time zone, precision or scale, which Polars keeps (#425)",
    ));
    known.push(the_dtype_of_a_dtype_group_after_a_call(
        labels_of_columns_of_another_dtype(array),
        "arrays",
        "the walk gives an array of a Datetime, a Duration or a decimal after `alias` or `first` \
         as the array of the example of the inner dtype's class, where the inner dtype is of \
         another time unit, time zone, precision or scale, which Polars keeps (#425)",
    ));
    known
}

/// The lines of the grid of the units with no method after the function: the control, `polars.col`,
/// whose dtype the walk gives as the example of the class, where the functions that select by index
/// give the column's own.
fn known_units() -> Vec<Known<Kind>> {
    let mut known = known();
    let units = labels_of_columns_of_another_dtype(holds_a_unit);
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("reading", "col(the column's name)")
                .one_of("column", units),
            "the dtype the walk gives for `polars.col` is the example of the class of the column, \
             which the verdict of `col` holds as the tables measured it, where the column is of \
             another time unit, time zone, precision or scale; `row_index`, `ones`, `zeros`, \
             `first`, `last` and `nth` give the dtype in full, their verdict being built from \
             `root_dtype`, in `expressions.rs` (#425)",
        )
        .saying("the walk gives"),
    );
    known
}

/// The functions, by their labels in the grid of the parameters of the steps, that select other
/// than one column of the table of five columns: none, or several, an index that `strict` set to
/// false leaves out among them, where the cell is not one that Polars refuses.
fn receivers_of_the_steps_that_pick_other_than_one() -> Vec<String> {
    let width = the_table().width();
    let mut labels = Vec::new();
    for (label, indices) in indices_given().iter() {
        for (strict_label, strict) in stricts().iter() {
            if columns_picked(indices, width, *strict).is_some_and(|picked| picked.len() != 1) {
                labels.push(format!("nth({label}), strict {strict_label}"));
            }
        }
    }
    labels
}

/// The functions that select the first column and no other, by their labels in the grid of the
/// parameters of the steps: `first()` and each index that counts the first column, where the
/// indices out of bounds are left out.
fn receivers_of_the_steps_that_pick_the_first_column() -> Vec<String> {
    let width = the_table().width();
    let mut labels = vec!["first()".to_owned()];
    for (label, indices) in indices_given().iter() {
        for (strict_label, strict) in stricts().iter() {
            if columns_picked(indices, width, *strict).is_some_and(|picked| picked == [0]) {
                labels.push(format!("nth({label}), strict {strict_label}"));
            }
        }
    }
    labels
}

fn known_step_parameters() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "parameter",
                [
                    "LazyFrame.filter(constraints)",
                    "LazyFrame.remove(constraints)",
                ],
            ),
            "the walk holds no named position for the value of a constraint of a step, so it \
             cannot tell an expression given there (#179)",
        )
        .saying("the context of the expression is not known"),
    );
    known.push(several_columns(
        Pattern::new().one_of("root", receivers_of_the_steps_that_pick_other_than_one()),
    ));
    known.push(a_count_that_is_the_rows(
        Pattern::new().is("root", "ones(len())"),
    ));
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "LazyFrame.join_asof(on)")
                .is("table", "three rows, a null among them"),
            "the column a function picks as the key holds a null between its values, which \
             `join_asof` does not take as sorted in ascending order with its nulls first: the data \
             decide it, so the walk allows the step",
        )
        .saying("is not sorted"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("parameter", "LazyFrame.remove(predicates)"),
            "the walk judges the predicates of `remove` as the predicates of `filter`, which must \
             be Boolean (the rule filter-predicate-is-boolean), as Python's documentation of \
             `remove` asks; Polars 2.2.0 builds `remove` as a filter that keeps the rows where \
             the predicate does not equal `true`, which is 1 for a numeric predicate and \"true\" \
             for a string one, and so accepts a predicate that is an integer, a float or a string \
             (#292)",
        )
        .saying("rule filter-predicate-is-boolean"),
    );
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "LazyFrame.gather(indices)")
                .one_of("root", receivers_of_the_steps_that_pick_the_first_column())
                .is("table", "three rows, a null among them"),
            "the first column holds an integer that is out of bounds of a table of three rows, \
             which Polars refuses as an index out of bounds and the walk cannot know, for the rows \
             decide what the indices are",
        )
        .saying("gather indices are out of bounds"),
    );
    // Python builds `fill_null` through `_height_preserving_select`, which resolves its value on
    // the table and a last column, `__POLARS_INTERNAL_HEIGHT_COLUMN`, so the indices it reads are
    // counted against a table one column wider than the one the walk holds.
    let by_the_hidden_column = [
        "last()",
        "nth(the last, from the end), strict false",
        "nth(the last, from the end), strict true",
        "nth(the last, from the end), strict unset, so true",
        "nth(out of bounds after the last, then the first index), strict false",
        "nth(the first index, then out of bounds after the last), strict false",
        "nth(the first index, then out of bounds before the first), strict false",
    ];
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("parameter", "LazyFrame.fill_null(value)")
                .one_of("root", by_the_hidden_column),
            "Python's hidden column of height makes the table Polars resolves `fill_null` on one \
             column wider, so `last()` and the last index read it, an index one after the last \
             reads it beside the first, and an index one before the first reads the first, where \
             the walk counts the columns the table holds and Polars is meant to count them too (a \
             Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "failed to determine supertype of bool and struct",
            "cannot combine selectors that produce a different number of columns",
            "duplicate column name",
        ]),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("parameter", "LazyFrame.fill_null(value)")
                .one_of(
                    "root",
                    [
                        "nth(out of bounds before the first), strict true",
                        "nth(out of bounds before the first), strict unset, so true",
                    ],
                ),
            "Python's hidden column of height makes the table Polars resolves `fill_null` on one \
             column wider, so the index one before the first reads the first column, which Polars \
             accepts, where the walk counts the columns the table holds and refuses it by the rule \
             column-place-is-in-the-table: Polars is meant to count them too (a Polars bug \
             candidate, #292)",
        )
        .saying("rule column-place-is-in-the-table"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("parameter", "LazyFrame.fill_null(value)")
                .is("root", "nth(out of bounds before the first), strict false"),
            "Python's hidden column of height makes the table Polars resolves `fill_null` on one \
             column wider, so the index one before the first reads the first column, which Polars \
             accepts, where the walk leaves the index out as the table lacks it and selects no \
             column: Polars is meant to count the columns the table holds (a Polars bug candidate, \
             #292)",
        )
        .saying_one_of(&NO_DTYPE),
    );
    known
}

/// The words the walk says where it cannot tell a method for a dtype or a name it does not give: a
/// function of several columns has no dtype, nor has a method given one, and a method that takes
/// its name from one has none.
const NO_DTYPE_OR_NAME: [&str; 4] = [
    "the dtype of an argument",
    "the dtype of the expression before",
    "the names the expression gives are not known",
    "whether the expression may end in its context is not known",
];

/// The holders Polars takes the columns of all the inputs of, as the inputs of one call: the
/// thirteen functions that flatten their inputs, the conditions and the filters that combine their
/// predicates, and `list.concat` as the receiver and as the argument.
const TAKES_ALL_COLUMNS: [&str; 19] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.min_horizontal",
    "polars.max_horizontal",
    "polars.sum_horizontal",
    "polars.mean_horizontal",
    "polars.coalesce",
    "polars.concat_str",
    "polars.concat_list",
    "polars.concat_arr",
    "polars.list",
    "polars.struct",
    "polars.cum_sum_horizontal",
    "polars.when",
    "Then.when",
    "Expr.filter",
    "LazyFrame.remove",
    "Expr.list.concat, the input its receiver",
    "Expr.list.concat, the input its argument",
];

/// The givens that leave a column the walk reads, beside what gives no expression.
const BESIDE_A_COLUMN: [&str; 5] = [
    "a column alone, the control",
    "none then a column",
    "a column then none",
    "a call given none, then a column",
    "an unnest of a struct of no field, then a column",
];

/// What the grid of what gives no expression leaves to `Known` lines: what cannot be built, what
/// the walk does not model, each with the issue that tracks it, what the rows decide, and what is
/// stricter or a limit by design. The cells where the walk gives an item no expression and Polars
/// resolves no column for it agree, and are no line's.
fn known_empty_selections() -> Vec<Known<Kind>> {
    let mut known = known();
    // The cells that cannot be built: the words are the leave-out of the axis.
    known.push(
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("holder", FLATTENING).one_of(
                "given",
                [
                    "one that picks none, nth()",
                    "one that picks none, nth(9, strict=False)",
                    "two that pick none",
                    "an unnest of a struct of no field",
                ],
            ),
            "Polars answers it function by function, with a literal for `all_horizontal` and \
             `any_horizontal` and with \"expected at least 1 input\" for the others, which the walk \
             does not model (#419)",
        )
        .saying("Polars answers it function by function"),
    );
    known.push(
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("given", "none beside a constraint"),
            "the holder takes no constraint",
        )
        .saying("takes no constraint"),
    );
    // The keys of a window's order.
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.over, the keys of its order")
                .one_of(
                    "given",
                    [
                        "none then a column",
                        "a column then none",
                        "none beside a function of several columns",
                    ],
                ),
            "Polars row-encodes the keys of a window's order where they are more than one, and \
             takes the columns of all the keys as the inputs of that, so a key that selects no \
             column is left out and the window stands; the walk gives no expression to a method \
             given what gives no expression (#419)",
        )
        .saying_one_of(&[
            "the names the expression gives are not known",
            "gives no expression",
        ]),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.over, the keys of its order")
                .one_of(
                    "given",
                    [
                        "a call given none, then a column",
                        "an unnest of a struct of no field, then a column",
                    ],
                ),
            "Polars row-encodes the keys of a window's order where they are more than one, and \
             takes the columns of all the keys as the inputs of that, so a key that gives no \
             expression is left out and the window stands; the walk gives no expression to a \
             method given what gives no expression (#419)",
        )
        .saying_one_of(&[
            "the names the expression gives are not known",
            "gives no expression",
        ]),
    );
    // The receiver of `list.concat`, and the arguments that give no expression.
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.list.concat, the input its receiver")
                .one_of(
                    "given",
                    [
                        "one that picks none, nth()",
                        "one that picks none, nth(9, strict=False)",
                        "none then a column",
                    ],
                ),
            "`list.concat` takes the columns of its receiver and of its arguments as its inputs, \
             so a receiver that selects no column is left out and the method is called on the \
             rest; the walk gives what follows a function that selects no column no expression \
             (#419)",
        )
        .saying_one_of(&[
            "the names the expression gives are not known",
            "gives no expression",
        ]),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.list.concat, the input its receiver")
                .one_of(
                    "given",
                    [
                        "a call given none, then a column",
                        "an unnest of a struct of no field",
                        "an unnest of a struct of no field, then a column",
                    ],
                ),
            "`list.concat` takes the columns of its receiver and of its arguments as its inputs, \
             so a receiver that gives no expression is left out and the method is called on the \
             rest; the walk gives no expression to a receiver that gives no expression (#419)",
        )
        .saying_one_of(&[
            "the names the expression gives are not known",
            "gives no expression",
        ]),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.list.concat, the input its argument")
                .one_of(
                    "given",
                    [
                        "one that picks none, nth()",
                        "one that picks none, nth(9, strict=False)",
                        "two that pick none",
                    ],
                ),
            "the walk leaves out the arguments of `list.concat` that select no column, and with no \
             argument left it has none to tell the dtype of the method from, where Polars resolves \
             the receiver as it is (#419)",
        )
        .saying("the dtype"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.list.concat, the input its receiver")
                .is("given", "a column then none"),
            "the walk leaves out the arguments of `list.concat` that select no column, and with no \
             argument left it has none to tell the dtype of the method from, where Polars resolves \
             the receiver as it is (#419)",
        )
        .saying("the dtype"),
    );
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.list.concat, the input its argument")
                .is("given", "an unnest of a struct of no field"),
            "the walk leaves out the arguments of `list.concat` that give no expression, and with \
             no argument left it has none to tell the dtype of the method from, where Polars \
             resolves the receiver as it is (#419)",
        )
        .saying("the dtype"),
    );
    // A function of several columns beside what selects no column.
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("holder", TAKES_ALL_COLUMNS)
                .is("given", "none beside a function of several columns"),
            "Polars takes the columns of all the inputs as the inputs of one call, so it leaves \
             out the input that selects no column and calls the function on the several columns; \
             the walk gives no dtype to a function that selects several columns nor to a method \
             given one, and no name to a method that takes its name from one, so it cannot tell it \
             (#419)",
        )
        .saying_one_of(&NO_DTYPE_OR_NAME),
    );
    // The keyword constraint of `Expr.filter`, whose value no context names.
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("holder", "Expr.filter")
                .is("given", "none beside a constraint"),
            "the walk takes no dtype of the integer literal as the value of a constraint of \
             `Expr.filter`, so it cannot tell the dtype of an argument given one, and the tables \
             hold no line for the value of a constraint, which they refuse by their structure \
             where it has an explicit dtype or is a column (#179)",
        )
        .saying("the dtype of an argument"),
    );
    // What the walk does not tell of what is made of fields, and of an array's width.
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("holder", ["polars.struct", "polars.cum_sum_horizontal"])
                .one_of("given", BESIDE_A_COLUMN)
                .is("nesting", "the operand of an operator"),
            "the walk does not tell arithmetic on a struct, which Polars does field by field: a limit the \
             walk has by design",
        )
        .saying("arithmetic on a `Struct`"),
    );
    known.push(
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("holder", "polars.concat_arr")
                .one_of("given", BESIDE_A_COLUMN)
                .is("nesting", "the operand of an operator"),
            "the dtype the walk gives after an operator is the example of the class the tables \
             measured, an array of width 2, where Polars resolves the array as wide as it is, \
             which here is 1 (#425)",
        )
        .saying("the walk gives Array"),
    );
    // A struct given a named input: the tables measure no such call.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "holder",
                [
                    "polars.struct, then named inputs",
                    "polars.struct, then named inputs, a field read",
                ],
            ),
            "the tables hold no line for `polars.struct` given a named input, so the walk refuses it by its \
             structure, where Polars allows it (#211)",
        )
        .saying("`polars.struct` is not supported"),
    );
    // `Expr.filter` beside the other values of its context.
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("holder", "Expr.filter")
                .one_of("given", BESIDE_A_COLUMN),
            "the walk does not know how many values `filter` keeps, which the rows decide, so it \
             refuses them beside the other values of the context by the rule values-meet-in-count; \
             on this table Polars accepts what the predicate keeps, which is a scalar, as many as \
             stand beside them, or none: none beside the one value of a group, and none as the \
             value of a condition that is null in every row, which the in-memory engine accepts: \
             decided by data",
        )
        .saying("rule values-meet-in-count"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("holder", "Expr.filter")
                .is("given", "two that pick none"),
            "each predicate of the `filter` selects no column, and `all_horizontal`, which Python \
             combines them with, is true of every row where it is given no column, so the filter \
             keeps every value; the walk does not know how many values a `filter` keeps and \
             refuses them beside the other values of the context by the rule values-meet-in-count \
             (#419)",
        )
        .saying("rule values-meet-in-count"),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("holder", "LazyGroupBy.having")
                .is("table", "no rows"),
            "a table of zero rows has no group for Polars to evaluate a having's predicate for, so \
             it accepts a Boolean column that it refuses on a table of rows, which the walk \
             refuses by the rule having-gives-one-value: stricter by design, where Polars skips a \
             part",
        )
        .saying("rule having-gives-one-value"),
    );
    known
}
