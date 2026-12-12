//! `polars.row_index`, `ones`, `zeros`, `first`, `last` and `nth`, held to Polars over grids, both
//! ways, with the names and dtypes each plans.
//!
//! What Python does before it asks Polars, as `functions/lazy.py`, `functions/repeat.py` and
//! `selectors.py` of the release read:
//!
//! - `row_index(name)` is `int_range(len(), dtype=<the index dtype>)` under the name it is given,
//!   `index` unless told, so it is a `UInt32` and Polars refuses it, as it does any alias, in a join's
//!   key, and `name.keep` after it, for it reads no column;
//! - `ones(n, dtype)` and `zeros(n, dtype)` are `repeat` of the one or the zero `_one_or_zero_by_dtype`
//!   makes for the dtype, under the name `ones` or `zeros`: the number for a whole number, a float and
//!   a decimal, whether it is not nothing for `Boolean`, its digit for text, and a list of the value of
//!   the elements, as wide as the array is, for a list and an array, which is a null where the elements
//!   have no value of their own. Python refuses every other dtype with a `TypeError`. A decimal whose
//!   scale is its precision holds no one, which Polars refuses where it casts the number to it: a
//!   builder test of `dageist-polars` holds it, for no document writes the word of a decimal;
//! - `first()` and `last()` are the selectors of the first and the last column of the table, and given
//!   names they are `col(*names).first()` and `col(*names).last()`; `nth(*indices, strict)` is the
//!   selector of the columns at the places, in the order written, counted from the end where a place is
//!   below nothing, which Polars reads against the schema of the table the expression is planned on and
//!   refuses a place it does not hold where `strict` is set, and a place written twice as a duplicate.
//!
//! The grids are named `named-and-placed-` and what follows. What they cross, each on the tables of three rows with a null among them, of no rows and of
//! every column all null, and of no column where a cell can be built on it, and in each of Polars'
//! engines, where the grid says no other:
//!
//! - `row-index`: the index with each name it is given (none, the name of a column of the table, and each
//!   text of the edges of the texts a document writes, the empty one among them), and each call after it;
//! - `ones-and-zeros-dtypes`: each dtype a document writes a word for, and the lists of lists that nest,
//!   on the tables of rows and of none: a table of columns all null or of no column decides nothing the
//!   dtype does not;
//! - `ones-and-zeros-counts`: the count in every form, a whole number typed in with no dtype and with one,
//!   a null, a number with a fraction, a text, a flag, the count of the rows, the first row of a column and a
//!   column, each crossed with no dtype, a whole-number dtype and text; the grid `repeat-count` crosses a
//!   whole number typed in with no dtype, a sum of two and the first row of columns of whole numbers,
//!   floats and text with the places of the framework, for each entry the catalogue counts as a repeat;
//! - `ones-and-zeros-followed`: each call and name method after `ones` and `zeros`;
//! - `columns-of-every-class`: `first`, `last` and `nth` on a column of every class standing at each
//!   place of a table of five columns, read from the front and from the back, with a call and a name
//!   method after, on the tables of columns;
//! - `first-and-last-of-names`: `first` and `last` given one name, several, the name twice, a name no
//!   column has, and a pattern that picks the column, on the tables of columns;
//! - `units-and-zones` and `units-after-a-call`: the columns that hold a unit, a zone or a precision, each
//!   of its own, read by `first()`, `last()`, `nth(2)`, `nth(-3)` and by `polars.col` as a control, with
//!   no call after and with `alias` and `first` after, the dtype compared in full;
//! - `nth-places`: the places of `nth` counted from the width of the table (inside it, its two ends, past
//!   each end, written twice, none, in each order, mixed with places the table does not hold) and the
//!   whole numbers at the edges of the integers, with `strict` unset, true and false, on tables of five,
//!   two and one columns;
//! - `starts-on-every-table`: each start with each form of the parameters that decides what it gives, on
//!   every table, the table of no column included;
//! - `places` and `places-of-no-column`: each start in every place an expression stands, with nothing
//!   after, a call that keeps the dtype, one that folds to one value, a name method and `name.keep`, on the
//!   tables of columns, and for the places that read no column of the table, on the table of no column;
//! - `beside-other-items` and `beside-other-items-of-no-column`: each start beside other items of a select
//!   and of `with_columns`, on the tables of columns, and for the items that read no column, on the table
//!   of no column;
//! - `pivot-aggregate`: each start in a pivot's aggregate;
//! - `step-parameters`: each start (`first`, `last`, `nth` at each place of `nth-places` with `strict`
//!   unset, true and false, `row_index` and `ones(len())`) in each parameter of a step of the list that
//!   takes an expression, alone, in a list or in pairs under a name, a join's key and a sort's further
//!   keys among them, taken from the catalogue; the parameters a grid of the places builds are left out
//!   by name on the axis;
//! - `what-gives-none`: each call that joins its predicates and constraints but the `when` after a second
//!   `then`, each function that flattens its inputs, `list.concat`, the keys of a window, a having, and
//!   controls that do neither, given inputs that pick no column alone, beside a column, beside a constraint
//!   and beside a start of several columns, as an item, as an operand, as the value of a condition, as the
//!   value of a condition with `is_null` after the holder, the same in a condition with no `otherwise` that
//!   is the first value of a second condition, and with a call after; a function that flattens its inputs
//!   given only inputs that pick none is built in no cell, and a step or a having is asked once for every
//!   choice of where it stands; the inputs also hold a call given what picks none, beside a column, an
//!   unnest of a struct of no field, alone and before a column, and `polars.struct` is given a named input
//!   after them, alone and with a read of its field, beside `polars.arg_sort_by` among the controls;
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `eager` of `ones` and `zeros`, which the editor never offers: the test of the ranges of
//!   `tests/document/ranges.rs` holds that no function with a keyword-only `eager` offers it, and that
//!   `repeat`, `ones` and `zeros` refuse a step that sets it, with the builder's words; the text form
//!   reads and writes it;
//! - a struct, a decimal and an array are left out of the dtypes of `ones` and `zeros`, and so are the
//!   dtypes the tables have no class of: a document holds no word for the dtype, which the axis says as
//!   `DocumentDtype` does; the builder tests of `dageist-polars` hold the arms of a decimal and of an array;
//! - the names a pivot's aggregate gives are those of the columns the pivot makes, which no name of an
//!   expression decides, so the grid of the pivot compares no name, which its tally says;
//! - the table of columns all null is left out of the grids of the units, where the unit and the zone are
//!   the schema's, which the rows do not change;
//! - a cast to text after a start is crossed by the grids of the index and of `ones` and `zeros` only, a
//!   cast of a list, an array or a struct to text being what the grids of the casts hold; a call that
//!   tests for a null, a name method that changes the case and a window are crossed by the grids of the
//!   index, of `ones` and `zeros`, of the classes and of the starts, and the grids of the places, of the
//!   names and of the units keep the calls their axis names;
//! - a quick run keeps one column of each kind of class for the grids that cross the classes, and one of
//!   each sign and class of whole number for the far places of `nth`, which holds where the unit, zone,
//!   precision or width of a column, or the size of a whole number far past the table, changes nothing the
//!   starts do: they read the place and the dtype in full;
//! - the place `join_right` is left out of the grids of the places, where a join's left key stands on both
//!   sides: the right table of the case holds the same columns under other names, in the same order;
//! - the places `nth` is given as a list, `nth([2, 0])`, which Python flattens to the places a document
//!   writes one by one.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Scale, Verdicts};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::doc::{
    call, chain, column, column_call, columns, dtype, flag, integer, many, string, whole,
};
use dageist_polars_fuzz::judge::{Case, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::places;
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

/// The tables with a column to read: where a cell needs none to exist, the grid keeps the one with
/// none as a choice of its own.
fn tables_of_columns() -> Choices<Table> {
    tables().keep_unless(|_, table| {
        (*table == Table::NoColumns)
            .then(|| "a table of no column holds none to read by its place".to_owned())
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
// the starts

/// `polars.row_index`, named or not.
fn row_index(name: Option<&str>) -> Value {
    let arguments = match name {
        Some(name) => json!({ "name": string(name) }),
        None => json!({}),
    };
    call("polars.row_index", arguments)
}

/// `polars.ones` or `polars.zeros` of `count`, of the dtype `word` or of none.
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

/// `polars.nth` of the places, with `strict` as it is given.
fn nth(places: &[i64], strict: Option<bool>) -> Value {
    let mut arguments =
        json!({ "indices": many(places.iter().map(|place| integer(*place)).collect()) });
    if let Some(strict) = strict {
        arguments["strict"] = flag(strict);
    }
    call("polars.nth", arguments)
}

/// The number of columns of the table that the grids of the columns read: the held column and the four
/// helpers `k`, `n`, `m` and `f`.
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
    /// The place that counts the column from the front.
    const fn place_from_the_front(self) -> i64 {
        match self {
            Self::First => 0,
            Self::Middle => WIDTH / 2,
            Self::Last => WIDTH - 1,
        }
    }

    /// The place that counts the column from the end.
    const fn place_from_the_end(self) -> i64 {
        self.place_from_the_front() - WIDTH
    }

    /// The table of five columns that holds `held` at this place.
    fn table_of(self, held: &Column) -> DataFrame {
        let helpers = ["k", "n", "m", "f"];
        let mut names: Vec<String> = helpers.iter().map(|name| (*name).to_owned()).collect();
        names.insert(
            usize::try_from(self.place_from_the_front()).expect("a place"),
            held.name.clone(),
        );
        World::get()
            .frame()
            .select(names)
            .expect("the world holds every column it names")
    }
}

/// A start that reads the column of the cell at a place of the table of five columns.
#[derive(Clone)]
struct Reading {
    position: Position,
    /// The start; none where it is `polars.col` of the name of the column, as a control.
    start: Option<Value>,
}

fn readings() -> Choices<Reading> {
    let at = |position, start| Reading {
        position,
        start: Some(start),
    };
    let mut axis = Choices::new("reading");
    for (position, from_the_front, from_the_end) in [
        (Position::First, "first()", "nth(-5)"),
        (Position::Middle, "nth(2)", "nth(-3)"),
        (Position::Last, "last()", "nth(-1)"),
    ] {
        let front = match position {
            Position::First => of_the_table("polars.first", &[]),
            Position::Middle => nth(&[position.place_from_the_front()], None),
            Position::Last => of_the_table("polars.last", &[]),
        };
        axis = axis.with(from_the_front, at(position, front)).with(
            from_the_end,
            at(position, nth(&[position.place_from_the_end()], None)),
        );
        // The place by its number, from the front, where `first` or `last` is not the way.
        match position {
            Position::First => {
                axis = axis.with(
                    "nth(0)",
                    at(position, nth(&[position.place_from_the_front()], None)),
                );
            }
            Position::Last => {
                axis = axis.with(
                    "nth(4)",
                    at(position, nth(&[position.place_from_the_front()], None)),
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
                start: None,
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
    fn start(self, entry: &str, held: &Column) -> Value {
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
    /// Where the column of the cell stands in the table, and the start that reads that place.
    reading: Option<Reading>,
    /// A start the grid gives whole.
    start: Option<Value>,
    /// The places `nth` is given, counted from the width of the table, and whether it is strict.
    places: Option<Vec<At>>,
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
    /// What follows the start.
    after: Vec<Value>,
    /// The items that stand beside the start in a step that takes several, and the step.
    beside: Vec<Value>,
    step: Option<&'static str>,
    table: Option<Table>,
    engine: Option<Engine>,
    place: Option<Context>,
    /// A step that holds what gives none, where the holder is a step.
    whole_step: Option<StepOfNone>,
    /// What the grid of what gives no expression crosses.
    holds: Option<Holder>,
    given: Option<Given>,
    stands: Option<Stands>,
}

/// The table of three rows that most cells run on: the column of whole numbers and the helpers.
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

/// The start of the cell.
fn start_of(point: &Point) -> Result<Value, String> {
    if let Some(start) = &point.start {
        return Ok(start.clone());
    }
    if let Some(places) = &point.places {
        let width = working_of(point).width();
        let resolved: Vec<i64> = places.iter().map(|place| place.of(width)).collect();
        return Ok(nth(&resolved, point.strict.flatten()));
    }
    if let Some(reading) = &point.reading {
        return match (&reading.start, &point.held) {
            (Some(start), _) => Ok(start.clone()),
            (None, Some(held)) => Ok(column_call(&held.name)),
            (None, None) => Err("no column".to_owned()),
        };
    }
    if let (Some(entry), Some(names)) = (point.of, point.names) {
        let held = point.held.as_ref().ok_or("no column")?;
        return Ok(names.start(entry, held));
    }
    let entry = point.entry.ok_or("no start")?;
    Ok(made_of(
        entry,
        point.count.clone().unwrap_or_else(|| whole(2)),
        point.word.as_deref(),
    ))
}

fn expression_of(point: &Point) -> Result<Value, String> {
    Ok(chain(start_of(point)?, point.after.clone()))
}

fn case(point: &Point) -> Result<Case, String> {
    if let Some(step) = &point.whole_step {
        return match step {
            StepOfNone::Step(entry, arguments) => Case::of_step(
                entry,
                arguments.clone(),
                working_of(point),
                dageist_polars_fuzz::judge::Connections::new(),
            ),
            StepOfNone::Having(predicates) => Case::of_grouping(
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
    let place = point.place.unwrap_or_else(|| Context::step(Outer::Select));
    if point.step == Some("LazyFrame.pivot") {
        // The aggregate of a pivot, which starts from `element()` where a place reads the table.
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
            // A join's `on` is the key of both tables, which hold the same columns here: a join of tables of
            // other columns is left out, for the judge has one trace for the two sides the walk tells and
            // Polars' trace of `on` reads the left table alone, so the editor's test of the keys of a join
            // holds what a key gives on each of two tables that differ.
            ("LazyFrame.join", "on") => Case::of_step(
                "LazyFrame.join",
                json!({ "other": { "table": "other" }, "on": many(vec![expression]) }),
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
    places::at_with(place, expression, working, other)
}

/// The table a join takes, which holds the columns of `frame` in their order under the names that
/// [`places::on_the_other_table`] gives them: `r` and the name.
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
        .at(Depth::Rows)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
}

/// The question a cell asks: the names of what a pivot's aggregate gives are those of the columns the
/// pivot makes, which no name of an expression decides, so a pivot compares none.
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

/// Judges the cell, and holds the dtype in full that the walk gives to what Polars plans where the
/// expression stands in a select and both allow it.
fn judged(point: &Point) -> Judged<Outcome> {
    let built = case(point);
    let select = point.step.is_none()
        && point
            .place
            .is_none_or(|place| place == Context::step(Outer::Select));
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

/// The calls that go on from a start: one that reads the value, one that gives one value, a name
/// method, `alias`, `name.keep` and a window, and a cast to text where `with_a_cast` says: a cast of a
/// list, an array or a struct to text is what the walk and Polars part on, whatever starts the chain,
/// which the grids of the casts hold, so the starts of such a dtype are not followed by one.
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
            "a cast to text",
            vec![call("Expr.cast", json!({ "dtype": dtype("String") }))],
        );
    } else {
        axis = axis.leave_out(
            "a cast to text",
            "a cast of a list, an array or a struct to text is held by the grids of the casts, and what the walk and Polars part on there does not depend on the start",
        );
    }
    axis
}

fn engine_axis() -> Choices<Engine> {
    engines()
}

// ---------------------------------------------------------------------------
// row_index

/// The names `row_index` is given: none, so `index`, the name of a column of the table, and each text of
/// the edges of the texts a document writes, the empty text among them.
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
    for (label, written) in literals::edge_texts().iter() {
        if let Written::Text(text) = written {
            axis = axis.with(format!("the text {label}"), Some(text.clone()));
        }
    }
    axis
}

fn row_index_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-placed-row-index")
        .axis(index_names(), |point, name| {
            point.start = Some(row_index(name.as_deref()));
        })
        .axis(followers(true), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_index_of_the_rows_is_named_and_typed_as_polars_plans_it() {
    row_index_verdicts().assert_agree(&known(), 200);
}

// ---------------------------------------------------------------------------
// ones and zeros

/// The words of every dtype a document writes, and the lists of them that nest, after none.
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
    // reason a document gives, so the extras are the lists that nest and that hold a dtype Python has
    // no one for.
    let extras = [
        (
            "a list of lists of text",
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

/// The kind of dtype a quick run keeps one of: the kind of its class, as the run says it, a list or
/// an array by the kind of its elements, and each extra of its own.
fn kind_of_dtype(label: &str, _: &Option<String>) -> String {
    match Representative::from_name(label) {
        Some(Representative::List(inner)) => format!(
            "a list of {}",
            dageist_polars_fuzz::axes::kind_of_run(inner.class())
        ),
        Some(Representative::Array(inner)) => format!(
            "an array of {}",
            dageist_polars_fuzz::axes::kind_of_run(inner.class())
        ),
        Some(class) => dageist_polars_fuzz::axes::kind_of_run(class).to_owned(),
        None => label.to_owned(),
    }
}

fn made_dtypes_of_run() -> Choices<Option<String>> {
    made_dtypes().one_of_each(
        Scale::of_run(),
        "kind of class, each class of moment its own, of the elements of a list or an array, and each list of lists",
        kind_of_dtype,
    )
}

/// The entries that make a column of ones or zeros.
fn made_by() -> Choices<&'static str> {
    Choices::of(
        "start",
        [("ones", "polars.ones"), ("zeros", "polars.zeros")],
    )
}

fn ones_and_zeros_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-placed-ones-and-zeros-dtypes")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(made_dtypes_of_run(), |point, word| point.word = word.clone())
        .axis(
            tables().keep_unless(|_, table| {
                matches!(table, Table::AllNull | Table::NoColumns).then(|| {
                    "the dtype decides a call that reads no column: a table of rows and of none hold the choices"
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

/// The counts a column of ones or zeros is given: a whole number typed in with no dtype, one typed in
/// with a dtype, a null, a number with a fraction, a text, a flag, the count of the rows, the first row
/// of a column and a column. The grid `repeat-count` crosses a whole number typed in with no dtype,
/// the sum of two and the first row of a column of each dtype in every place, on no rows and on three,
/// with no dtype word; here each is crossed with the dtypes, the four tables and the engines.
fn counts() -> Choices<Value> {
    let typed = |number: i64, word: &str| {
        chain(
            call(
                "polars.lit",
                json!({ "value": { "integer": number }, "dtype": dtype(word) }),
            ),
            Vec::new(),
        )
    };
    let mut axis = Choices::new("count");
    for (label, number) in [
        ("typed 2", 2),
        ("typed 0", 0),
        ("typed 1", 1),
        ("typed 3", 3),
        ("typed -1", -1),
    ] {
        axis = axis.with(label, whole(number));
    }
    axis.with("typed 2 as an unsigned byte", typed(2, "UInt8"))
        .with("typed 2 as a float", typed(2, "Float64"))
        .with("typed -1 as a signed byte", typed(-1, "Int8"))
        .with(
            "a null of whole numbers",
            chain(
                call(
                    "polars.lit",
                    json!({ "value": { "flag": null }, "dtype": dtype("Int64") }),
                ),
                Vec::new(),
            ),
        )
        .with(
            "a null typed in",
            chain(
                call("polars.lit", json!({ "value": { "flag": null } })),
                Vec::new(),
            ),
        )
        .with(
            "a number with a fraction",
            dageist_polars_fuzz::doc::fraction(2.5),
        )
        .with("a text", dageist_polars_fuzz::doc::text("2"))
        .with(
            "a flag",
            chain(
                call("polars.lit", json!({ "value": { "flag": true } })),
                Vec::new(),
            ),
        )
        .with(
            "the count of the rows",
            chain(call("polars.len", json!({})), Vec::new()),
        )
        .with(
            "the first row of a column of whole numbers",
            chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.first", json!({}))],
            ),
        )
        .with("a column of whole numbers", column("n"))
        .with("a column of text", column("k"))
}

fn counts_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-placed-ones-and-zeros-counts")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(
            Choices::of(
                "dtype",
                [
                    ("none, so Float64", None),
                    ("whole numbers", Some("Int8".to_owned())),
                    ("text", Some("String".to_owned())),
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
    Grid::<Point>::new("named-and-placed-ones-and-zeros-followed")
        .axis(made_by(), |point, entry| point.entry = Some(entry))
        .axis(
            Choices::of(
                "dtype",
                [
                    ("none, so Float64", None),
                    ("whole numbers", Some("Int8".to_owned())),
                    ("text", Some("String".to_owned())),
                    ("a list of whole numbers", Some("List(Int64)".to_owned())),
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
    Grid::<Point>::new("named-and-placed-columns-of-every-class")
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
fn a_column_read_by_its_place_is_named_and_typed_as_polars_plans_it() {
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
    Grid::<Point>::new("named-and-placed-first-and-last-of-names")
        .axis(classes(), set_held)
        .axis(
            Choices::of(
                "start",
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

/// Whether the dtype of a column holds a unit, a zone, a width or a precision, which the dtype in
/// full holds and a class does not: a moment, a length of time, a decimal, and a list, an array or a
/// struct of one.
fn holds_a_unit(dtype: &DataType) -> bool {
    match dtype {
        DataType::Datetime(..) | DataType::Duration(_) | DataType::Decimal(..) => true,
        DataType::List(inner) | DataType::Array(inner, _) => holds_a_unit(inner),
        DataType::Struct(fields) => fields.iter().any(|field| holds_a_unit(field.dtype())),
        _ => false,
    }
}

/// The columns that hold a unit, a zone or a precision, each of its own, which the walk gives in full
/// where it gives a dtype: a quick run keeps one column of each kind of class, which holds no two
/// units, so this axis keeps them all.
fn columns_with_units() -> Choices<Column> {
    World::get().columns("column").keep_unless(|_, column| {
        (!holds_a_unit(&column.dtype)).then(|| {
            "a column with no unit, zone or precision is held by the grid of every class".to_owned()
        })
    })
}

/// The readings of the table that stand for the places: one at each position of the column.
fn readings_that_stand_for_the_places() -> Choices<Reading> {
    readings().keep_unless(|label, _| {
        (!matches!(label, "first()" | "nth(2)" | "last()" | "nth(-3)")).then(|| {
            "the place decides which column is read, and each position of the table has a reading that stands for the others"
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
            readings_that_stand_for_the_places().and(column_by_its_name()),
            |point, reading| {
                point.reading = Some(reading.clone());
            },
        )
        .axis(after, |point, after| point.after = after.clone())
        .axis(
            tables_of_columns().keep_unless(|_, table| {
                (*table == Table::AllNull).then(|| {
                    "the unit and the zone are the schema's, which the rows do not change"
                        .to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_column_with_a_unit_a_zone_or_a_precision_is_given_in_full_when_read_by_its_place() {
    let nothing = followers(false).keep_unless(|label, _| {
        (label != "nothing").then(|| {
            "what follows the start is held by the grid of every class, and by the grid of the units after a call"
                .to_owned()
        })
    });
    units_verdicts(
        "named-and-placed-units-and-zones",
        columns_with_units(),
        nothing,
    )
    .assert_agree(&known_units(), 200);
}

#[test]
fn a_column_with_a_unit_a_zone_or_a_precision_is_given_in_full_after_a_call() {
    // The calls that keep the dtype of the column and the one that gives one value of it: what the
    // walk gives after them is the dtype in full of the column, or an example of its class.
    let after = followers(false).keep_unless(|label, _| {
        (!matches!(label, "alias" | "first")).then(|| {
            "a call that keeps or gives one value of the column is crossed; what else follows is held by the grid of every class"
                .to_owned()
        })
    });
    units_verdicts(
        "named-and-placed-units-after-a-call",
        columns_with_units(),
        after,
    )
    .assert_agree(&known_units_after_a_call(), 1_000);
}

// ---------------------------------------------------------------------------
// the places of nth

/// A place of `nth`, as the table it is read against decides what it is: the table's width is not
/// written in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    /// The place `place` counted from the front.
    Front(i64),
    /// The last place of the table.
    Last,
    /// The place `place` counted from the end, `-1` the last.
    Back(i64),
    /// The first place of the table, counted from the end.
    FirstFromTheEnd,
    /// The place one past the last.
    PastTheEnd,
    /// The place one past the first, counted from the end.
    PastTheStart,
    /// A whole number the table's width does not decide, from the edges of the whole numbers.
    Far(i64),
}

impl At {
    fn of(self, width: usize) -> i64 {
        let width = i64::try_from(width).expect("a width");
        match self {
            Self::Front(place) | Self::Far(place) => place,
            Self::Last => width - 1,
            Self::Back(place) => -place,
            Self::FirstFromTheEnd => -width,
            Self::PastTheEnd => width,
            Self::PastTheStart => -width - 1,
        }
    }
}

/// The places `nth` is given: inside the table, at its two ends, past each end, written twice, none, in
/// another order, and mixed with a place the table lacks, each counted from the table's width, and the
/// whole numbers at the edges of the integers, which the width does not decide.
fn places_given() -> Choices<Vec<At>> {
    let relative = Choices::of(
        "places",
        [
            ("the first place", vec![At::Front(0)]),
            ("the second place", vec![At::Front(1)]),
            ("the third place", vec![At::Front(2)]),
            ("the last place", vec![At::Last]),
            ("the last, from the end", vec![At::Back(1)]),
            ("the first, from the end", vec![At::FirstFromTheEnd]),
            (
                "the third and the fourth place",
                vec![At::Front(2), At::Front(3)],
            ),
            ("the two ends", vec![At::Front(0), At::Back(1)]),
            ("one past the end", vec![At::PastTheEnd]),
            ("one past the start", vec![At::PastTheStart]),
            ("the second place twice", vec![At::Front(1), At::Front(1)]),
            (
                "the first place and the first from the end",
                vec![At::Front(0), At::FirstFromTheEnd],
            ),
            (
                "the last place and the last from the end",
                vec![At::Last, At::Back(1)],
            ),
            ("none", Vec::new()),
            (
                "the fourth, the second, the third place",
                vec![At::Front(3), At::Front(1), At::Front(2)],
            ),
            (
                "the last from the end, then the first place",
                vec![At::Back(1), At::Front(0)],
            ),
            (
                "the first place and one past the end",
                vec![At::Front(0), At::PastTheEnd],
            ),
            (
                "one past the end and the first place",
                vec![At::PastTheEnd, At::Front(0)],
            ),
            (
                "the first place and one past the start",
                vec![At::Front(0), At::PastTheStart],
            ),
        ],
    );
    let far = literals::edge_integers().map(|written| match written {
        Written::Integer(place) => vec![At::Far(place)],
        _ => Vec::new(),
    });
    relative.and(far).one_of_each(
        Scale::of_run(),
        "sign and smallest class of whole numbers for the far places, each place counted from the width of its own",
        |label, places| match places.as_slice() {
            [At::Far(place)] => format!("{:?}", literals::kind_of_whole_number(*place)),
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
    Grid::<Point>::new("named-and-placed-nth-places")
        .axis(places_given(), |point, places| {
            point.places = Some(places.clone());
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
                    "a table of no column is a width of its own, and the grid of the tables holds it"
                        .to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn the_places_of_nth_are_what_polars_says() {
    nth_verdicts().assert_agree(&known_nth(), 500);
}

// ---------------------------------------------------------------------------
// the starts alone, on every table

/// Every start, with each form of its parameters that decides what it gives.
fn starts() -> Choices<Value> {
    Choices::of(
        "start",
        [
            ("row_index()", row_index(None)),
            ("row_index('x')", row_index(Some("x"))),
            ("ones(2)", made_of("polars.ones", whole(2), None)),
            (
                "ones(len())",
                made_of(
                    "polars.ones",
                    chain(call("polars.len", json!({})), Vec::new()),
                    None,
                ),
            ),
            ("ones(3)", made_of("polars.ones", whole(3), None)),
            (
                "ones(3, UInt8)",
                made_of("polars.ones", whole(3), Some("UInt8")),
            ),
            ("zeros(2)", made_of("polars.zeros", whole(2), None)),
            (
                "zeros(2, String)",
                made_of("polars.zeros", whole(2), Some("String")),
            ),
            (
                "zeros(0, List(Int64))",
                made_of("polars.zeros", whole(0), Some("List(Int64)")),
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

fn start_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-placed-starts-on-every-table")
        .axis(starts(), |point, start| point.start = Some(start.clone()))
        .axis(followers(false), |point, after| point.after = after.clone())
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_start_is_what_polars_says_on_every_table() {
    start_verdicts().assert_agree(&known_starts(), 600);
}

// ---------------------------------------------------------------------------
// where an expression stands

/// The starts that stand at every place: one of each form that decides what is asked of the place.
fn starts_of_the_places() -> Choices<Value> {
    starts().keep_unless(|label, _| {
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
            "the place an expression stands in decides what is asked of it, not the form of a parameter, which the grid of the starts holds"
                .to_owned()
        })
    })
}

/// What follows the start where it stands at a place: nothing, a call that keeps the dtype, one that
/// folds to one value, a name method, and `name.keep`.
fn followers_at_a_place() -> Choices<Vec<Value>> {
    followers(false).keep_unless(|label, _| {
        (!matches!(label, "nothing" | "alias" | "first" | "prefix" | "keep")).then(|| {
            "what else follows a start is held by the grids of the starts and of the classes, and the place decides what a call that keeps, folds or names is asked"
                .to_owned()
        })
    })
}

/// The tables the starts stand on at a place that reads a column of the table: the grid of the places
/// that need none holds the table of no column.
fn place_verdicts(
    name: &'static str,
    places: Choices<Context>,
    tables: Choices<Table>,
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(starts_of_the_places(), |point, start| {
            point.start = Some(start.clone());
        })
        .axis(places, |point, place| point.place = Some(*place))
        .axis(followers_at_a_place(), |point, after| {
            point.after = after.clone();
        })
        .axis(tables, |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_start_in_every_place_an_expression_stands_is_what_polars_says() {
    place_verdicts(
        "named-and-placed-places",
        places::places("place"),
        tables_of_columns(),
    )
    .assert_agree(&known_places(false), 500);
}

/// The places that stand on a table of no column: an expression of a select, a filter, a sort, a join's
/// key and a group's key read no column of the table; the places that nest it in a column of the world,
/// and the aggregate and the having of a group by on a column `k`, need one.
fn places_of_no_column() -> Choices<Context> {
    places::places("place").keep_unless(|_, context| {
        (context.nested().is_some() || matches!(context.outer(), Outer::Aggregate | Outer::Having))
            .then(|| {
                "the place is built around a column of the world, which a table of no column lacks"
                    .to_owned()
            })
    })
}

#[test]
fn every_start_in_a_place_that_needs_no_column_is_what_polars_says_on_a_table_of_none() {
    place_verdicts(
        "named-and-placed-places-of-no-column",
        places_of_no_column(),
        Choices::of("table", [("no column", Table::NoColumns)]),
    )
    .assert_agree(&known_places(true), 200);
}

// ---------------------------------------------------------------------------
// beside other items

/// What stands beside the start in a step that takes several items.
fn beside() -> Choices<Vec<Value>> {
    Choices::of(
        "beside",
        [
            ("nothing", Vec::new()),
            ("a column", vec![column("c_Int64")]),
            ("the column k", vec![column("k")]),
            (
                "the same start named",
                vec![chain(row_index(Some("c_Int64")), Vec::new())],
            ),
            ("an index", vec![chain(row_index(None), Vec::new())]),
            (
                "ones that are not the rows",
                vec![chain(made_of("polars.ones", whole(2), None), Vec::new())],
            ),
            (
                "ones",
                vec![chain(made_of("polars.ones", whole(3), None), Vec::new())],
            ),
            (
                "zeros",
                vec![chain(made_of("polars.zeros", whole(3), None), Vec::new())],
            ),
            (
                "the first column",
                vec![chain(of_the_table("polars.first", &[]), Vec::new())],
            ),
        ],
    )
}

/// What stands beside the start where the table holds no column: what reads none.
fn beside_of_no_column() -> Choices<Vec<Value>> {
    beside().keep_unless(|label, _| {
        matches!(label, "a column" | "the column k").then(|| {
            "a column the table lacks is no cell on a table of no column: the walk looks up no name of a column, as the grid of the names says"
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
            starts().keep_unless(|label, _| {
                (!matches!(
                    label,
                    "row_index()" | "ones(2)" | "zeros(2, String)" | "first()" | "last()" | "nth(1)" | "nth(0, 2)"
                ))
                .then(|| "the step and what stands beside the start decide the names, not the form of a parameter".to_owned())
            }),
            |point, start| point.start = Some(start.clone()),
        )
        .axis(beside, |point, items| point.beside = items.clone())
        .axis(tables, |point, table| point.table = Some(*table))
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_start_beside_other_items_is_named_as_polars_names_it() {
    step_verdicts(
        "named-and-placed-beside-other-items",
        beside(),
        tables_of_columns(),
    )
    .assert_agree(&known_beside(false), 200);
}

#[test]
fn a_start_beside_items_that_read_no_column_is_named_as_polars_names_it_on_a_table_of_none() {
    step_verdicts(
        "named-and-placed-beside-other-items-of-no-column",
        beside_of_no_column(),
        Choices::of("table", [("no column", Table::NoColumns)]),
    )
    .assert_agree(&known_beside(true), 100);
}

// ---------------------------------------------------------------------------
// a pivot's aggregate

/// What follows a start in a pivot's aggregate: nothing, or the first value of what it gives, which
/// the pivot takes for each cell, and a name method after that.
fn pivot_followers() -> Choices<Vec<Value>> {
    let first = || call("Expr.first", json!({}));
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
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
    Grid::<Point>::new("named-and-placed-pivot-aggregate")
        .axis(starts(), |point, start| point.start = Some(start.clone()))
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
                    "a pivot takes its values from a column of the table, which a table of no column lacks".to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn every_start_in_a_pivots_aggregate_is_what_polars_says() {
    pivot_verdicts().assert_agree(&known_pivot(), 100);
}

// ---------------------------------------------------------------------------
// the parameters of the steps of the list that hold an expression

/// The parameters of the steps that the grids of the places, of the items beside one another and of
/// a pivot's aggregate build themselves: the place of a select, `with_columns`, a filter, a sort, a join's
/// two keys, a group's key and a pivot's aggregate.
const BUILT_ELSEWHERE: [(&str, &str); 8] = [
    ("LazyFrame.select", "exprs"),
    ("LazyFrame.with_columns", "exprs"),
    ("LazyFrame.filter", "predicates"),
    ("LazyFrame.sort", "by"),
    ("LazyFrame.join", "left_on"),
    ("LazyFrame.join", "right_on"),
    ("LazyFrame.group_by", "by"),
    ("LazyFrame.pivot", "aggregate_function"),
];

/// Whether the parameter holds expressions in pairs, each under a name that is made up: `named_exprs`
/// and `named_by`.
fn holds_pairs_of_expressions(parameter: &dageist_catalog::Parameter) -> bool {
    matches!(
        parameter.kind(),
        dageist_catalog::Kind::Pairs(
            dageist_catalog::Kind::Column,
            dageist_catalog::Kind::Expression(_)
        )
    )
}

/// Every parameter of a step of the list that takes an expression, alone or in pairs under a name, from
/// the catalogue, that no other grid builds.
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
                axis = axis.leave_out(
                    param.label(),
                    "the grids of the places, of the items beside one another or of a pivot's aggregate build this parameter",
                );
                continue;
            }
            // These are built by hand: a join's `on` keys both tables, which hold the same columns, and
            // `more_by` stands beside the `by` of a sort.
            if pairs
                || matches!(
                    (entry.id().as_str(), parameter.name()),
                    ("LazyFrame.join", "on") | ("LazyFrame.sort", "more_by")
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

/// The starts that read the table by place, and the others the six entries start from, as the
/// parameters of a step hold them: `first`, `last`, `nth` at each place of the places grid counted from
/// the table's width, with `strict` set or not, the index of the rows, and a count of ones that is the
/// rows.
fn starts_of_the_steps() -> Choices<Value> {
    let mut axis = Choices::new("start")
        .with("first()", of_the_table("polars.first", &[]))
        .with("last()", of_the_table("polars.last", &[]))
        .with("row_index()", row_index(None))
        .with(
            "ones(len())",
            made_of(
                "polars.ones",
                chain(call("polars.len", json!({})), Vec::new()),
                None,
            ),
        );
    let width = the_table().width();
    for (label, places) in places_given().iter() {
        let resolved: Vec<i64> = places.iter().map(|place| place.of(width)).collect();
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
    Grid::<Point>::new("named-and-placed-step-parameters")
        .axis(starts_of_the_steps(), |point, start| {
            point.start = Some(start.clone());
        })
        .axis(step_parameters(), |point, param| point.param = Some(*param))
        .axis(tables_of_columns(), |point, table| {
            point.table = Some(*table);
        })
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_start_in_a_parameter_of_a_step_of_the_list_is_what_polars_says() {
    let held: Vec<String> = step_parameters().labels().map(str::to_owned).collect();
    eprintln!(
        "the parameters of the steps the grid holds: {}",
        held.join(", ")
    );
    step_parameter_verdicts().assert_agree(&known_step_parameters(), 500);
}

// ---------------------------------------------------------------------------
// what gives no expression

/// A step that holds what gives none: a filter or a remove, which take predicates and constraints, and
/// a having, which takes predicates alone.
#[derive(Clone)]
enum StepOfNone {
    Step(&'static str, Value),
    Having(Value),
}

/// What an input of a column is: a number or a flag, which the call it is given to asks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    Number,
    Flag,
    List,
}

/// What holds the inputs, each from the catalogue.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// `polars.when`, whose predicates and constraints Python joins.
    Condition,
    /// The `when` after a `then`.
    ThenWhen,
    /// `Expr.filter`.
    ExprFilter,
    /// The steps that take predicates and constraints.
    StepFilter(&'static str),
    /// A call that takes predicates and no constraint.
    Having,
    /// A function that flattens its inputs, by its entry.
    Flattens(&'static str),
    /// `list.concat` with the input as its receiver, and as its argument.
    ListConcatReceiver,
    ListConcatArgument,
    /// `over` with the inputs as the keys of its order, and of its partition.
    OverOrder,
    OverPartition,
    /// Controls that flatten and join nothing.
    Operator,
    FillNull,
    SortBy,
    Format,
    ArgSortBy,
    /// `polars.struct` given the inputs, and then a named input, alone and with a field read of it.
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
            | Self::Flattens("polars.all_horizontal" | "polars.any_horizontal") => Of::Flag,
            Self::ListConcatReceiver | Self::ListConcatArgument => Of::List,
            _ => Of::Number,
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

/// The entries of the catalogue that flatten their inputs, which the catalogue does not say: the list
/// of the grids of `output_names.rs` and `horizontal.rs`, each looked up in the catalogue.
const FLATTENING: [&str; 12] = [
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
                "the `when` after a second `then` is the call of `Then.when`, which the cells of that holder hold",
            ),
            other => axis.leave_out(other, "no cell builds a call that takes predicates here"),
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
    // Polars panics where it builds `arg_sort_by` whose first key has no root column name for it to take
    // ("unable to find root column name for expr ...", a Polars bug candidate, #292): of the keys this grid
    // gives it, one that picks no column, one that picks several, and an unnest of a struct of no field.
    // Where the first key is a column and a later key picks no column, it gives no expression. The grid
    // meets the panic in process: the tally counts it as `Polars panicked` among the cells the walk
    // cannot tell and Polars refuses, which agree, so no `Known` line names it.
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
    NoneAlone,
    NoneStrictFalse,
    NoneThenColumn,
    ColumnThenNone,
    TwoNone,
    NoneBesideConstraint,
    NoneBesideSeveral,
    ColumnAlone,
    /// A call that keeps the dtype of its receiver, given what picks no column, then a column.
    CallGivenNoneThenColumn,
    /// An unnest of a struct of no field, alone and before a column.
    UnnestAlone,
    UnnestThenColumn,
}

impl Given {
    const ALL: [(&'static str, Self); 11] = [
        ("one that picks none, nth()", Self::NoneAlone),
        (
            "one that picks none, nth(9, strict=False)",
            Self::NoneStrictFalse,
        ),
        ("none then a column", Self::NoneThenColumn),
        ("a column then none", Self::ColumnThenNone),
        ("two that pick none", Self::TwoNone),
        ("none beside a constraint", Self::NoneBesideConstraint),
        (
            "none beside a start of several columns",
            Self::NoneBesideSeveral,
        ),
        ("a column alone, the control", Self::ColumnAlone),
        (
            "a call given none, then a column",
            Self::CallGivenNoneThenColumn,
        ),
        ("an unnest of a struct of no field", Self::UnnestAlone),
        (
            "an unnest of a struct of no field, then a column",
            Self::UnnestThenColumn,
        ),
    ];

    /// Whether every input gives no expression.
    fn only_none(self) -> bool {
        matches!(
            self,
            Self::NoneAlone
                | Self::NoneStrictFalse
                | Self::TwoNone
                | Self::NoneBesideConstraint
                | Self::UnnestAlone
        )
    }

    /// Whether the table the cell runs on holds the column of structs that the input reads.
    const fn reads_a_struct(self) -> bool {
        matches!(self, Self::UnnestAlone | Self::UnnestThenColumn)
    }

    fn inputs(self, of: Of) -> Vec<Value> {
        let column = || match of {
            Of::Number => column("n"),
            Of::Flag => column("f"),
            Of::List => chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.implode", json!({}))],
            ),
        };
        let none = || chain(nth(&[], None), Vec::new());
        // A column of another name than the one the holder reads, so that the name of what is left
        // tells which input it comes from.
        let other = || match of {
            Of::Number => dageist_polars_fuzz::doc::column("m"),
            Of::Flag => chain(
                dageist_polars_fuzz::doc::column_call("m"),
                vec![call("Expr.is_null", json!({}))],
            ),
            Of::List => chain(
                dageist_polars_fuzz::doc::column_call("m"),
                vec![call("Expr.implode", json!({}))],
            ),
        };
        // A struct with every field dropped and unnested, which expands to no expression.
        let unnest_of_none = || {
            chain(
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
            Self::NoneAlone | Self::NoneBesideConstraint => vec![none()],
            Self::NoneStrictFalse => vec![chain(nth(&[9], Some(false)), Vec::new())],
            Self::NoneThenColumn => vec![none(), column()],
            Self::ColumnThenNone => vec![column(), none()],
            Self::TwoNone => vec![none(), chain(nth(&[9], Some(false)), Vec::new())],
            Self::NoneBesideSeveral => vec![
                chain(
                    call("polars.col", json!({ "name": columns(&["n", "m"]) })),
                    Vec::new(),
                ),
                none(),
            ],
            Self::ColumnAlone => vec![column()],
            Self::CallGivenNoneThenColumn => {
                let mut receiver = column();
                receiver = with_link(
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
enum Stands {
    Itself,
    OperandOfAnOperator,
    ValueOfACondition,
    /// The value of a condition, with a call after the holder that keeps its name and gives a flag.
    ValueOfAConditionAfterACall,
    /// The same as the first value of a condition that is the first value of a condition, the inner one
    /// with no `otherwise`.
    ValueOfAConditionInASecond,
    WithACallAfter,
}

/// The chain `expression` with `link` after it.
fn with_link(expression: &Value, link: Value) -> Value {
    let mut links = expression["expression"]["then"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    links.push(link);
    chain(expression["expression"]["start"].clone(), links)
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

/// What holds the inputs, as an expression, or a step. A step and a having take no place and stand
/// nowhere, so the axes `stands` and `place` do not change their cells, and each is asked once for every
/// choice of them.
fn held(holder: Holder, given: Given) -> Result<(Option<Value>, Option<StepOfNone>), String> {
    let inputs = given.inputs(holder.of());
    let constraints = if given == Given::NoneBesideConstraint {
        if !holder.takes_constraints() {
            return Err("the holder takes no constraint".to_owned());
        }
        Some(dageist_polars_fuzz::doc::named(vec![("n", whole(1))]))
    } else {
        None
    };
    if holder.flattens() && given.only_none() {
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
            Some(chain(
                call("polars.when", joined(inputs)),
                vec![
                    call("When.then", json!({ "statement": number() })),
                    call("Then.otherwise", json!({ "statement": other() })),
                ],
            )),
            None,
        ),
        Holder::ThenWhen => (
            Some(chain(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": number() })),
                    call("Then.when", joined(inputs)),
                    call("ChainedWhen.then", json!({ "statement": other() })),
                    call("ChainedThen.otherwise", json!({ "statement": whole(1) })),
                ],
            )),
            None,
        ),
        Holder::ExprFilter => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.filter", joined(inputs))],
            )),
            None,
        ),
        Holder::StepFilter(entry) => (None, Some(StepOfNone::Step(entry, joined(inputs)))),
        Holder::Having => (None, Some(StepOfNone::Having(many(inputs)))),
        Holder::Flattens(entry) => (
            Some(chain(
                call(entry, flattened_arguments(entry, inputs)),
                Vec::new(),
            )),
            None,
        ),
        Holder::ListConcatReceiver => {
            let mut inputs = inputs;
            let receiver = inputs.remove(0);
            let other = if inputs.is_empty() {
                vec![chain(
                    dageist_polars_fuzz::doc::column_call("n"),
                    vec![call("Expr.implode", json!({}))],
                )]
            } else {
                inputs
            };
            (
                Some(with_link(
                    &receiver,
                    call("Expr.list.concat", json!({ "other": many(other) })),
                )),
                None,
            )
        }
        Holder::ListConcatArgument => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.implode", json!({})),
                    call("Expr.list.concat", json!({ "other": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::OverOrder => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.cum_sum", json!({})),
                    call("Expr.over", json!({ "order_by": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::OverPartition => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![
                    call("Expr.sum", json!({})),
                    call("Expr.over", json!({ "partition_by": many(inputs) })),
                ],
            )),
            None,
        ),
        Holder::Operator => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.add", json!({ "other": inputs[0].clone() }))],
            )),
            None,
        ),
        Holder::FillNull => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": inputs[0].clone() }),
                )],
            )),
            None,
        ),
        Holder::SortBy => (
            Some(chain(
                dageist_polars_fuzz::doc::column_call("n"),
                vec![call("Expr.sort_by", json!({ "by": many(inputs) }))],
            )),
            None,
        ),
        Holder::ArgSortBy => (
            Some(chain(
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
            let links = if holder == Holder::StructNamedField {
                vec![call(
                    "Expr.struct.field",
                    json!({ "name": { "field": "a" } }),
                )]
            } else {
                Vec::new()
            };
            (
                Some(chain(
                    call(
                        "polars.struct",
                        json!({ "exprs": many(inputs), "named_exprs": named }),
                    ),
                    links,
                )),
                None,
            )
        }
        Holder::Format => {
            let braces = vec!["{}"; inputs.len()].join(" ");
            (
                Some(chain(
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

/// The expression the cell holds, standing as `stands` says.
fn standing(expression: Value, stands: Stands) -> Value {
    match stands {
        Stands::Itself => expression,
        Stands::OperandOfAnOperator => chain(
            dageist_polars_fuzz::doc::column_call("m"),
            vec![call("Expr.add", json!({ "other": expression }))],
        ),
        Stands::ValueOfACondition => chain(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": expression })),
                call(
                    "Then.otherwise",
                    json!({ "statement": chain(
                        call("polars.lit", json!({ "value": { "flag": null } })),
                        Vec::new(),
                    ) }),
                ),
            ],
        ),
        Stands::ValueOfAConditionAfterACall => chain(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("f")]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": with_link(&expression, call("Expr.is_null", json!({}))) }),
                ),
                call(
                    "Then.otherwise",
                    json!({ "statement": chain(
                        call("polars.lit", json!({ "value": { "flag": null } })),
                        Vec::new(),
                    ) }),
                ),
            ],
        ),
        Stands::ValueOfAConditionInASecond => {
            // The inner condition has no `otherwise`: it is the value of the outer one as it is, which
            // the walk carries as a condition that is not finished.
            let inner = chain(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![call(
                    "When.then",
                    json!({ "statement": with_link(&expression, call("Expr.is_null", json!({}))) }),
                )],
            );
            chain(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("f")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": inner })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": chain(
                            call("polars.lit", json!({ "value": { "flag": null } })),
                            Vec::new(),
                        ) }),
                    ),
                ],
            )
        }
        Stands::WithACallAfter => with_link(
            &expression,
            call("Expr.alias", json!({ "name": string("z") })),
        ),
    }
}

/// Where the grid of what gives none stands its holder: a select, `with_columns` and an aggregate.
fn places_of_none() -> Choices<(&'static str, Context)> {
    Choices::of(
        "place",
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

fn what_gives_none_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("named-and-placed-what-gives-none")
        .axis(holders(), |point, holder| point.holds = Some(*holder))
        .axis(
            Choices::of("given", Given::ALL.map(|(label, given)| (label, given))),
            |point, given| point.given = Some(*given),
        )
        .axis(
            Choices::of(
                "stands",
                [
                    ("the item itself", Stands::Itself),
                    ("the operand of an operator", Stands::OperandOfAnOperator),
                    ("the value of a condition", Stands::ValueOfACondition),
                    (
                        "the value of a condition, a call after the holder",
                        Stands::ValueOfAConditionAfterACall,
                    ),
                    (
                        "the value of a condition with no otherwise inside a second condition, a call after the holder",
                        Stands::ValueOfAConditionInASecond,
                    ),
                    ("with a call after it", Stands::WithACallAfter),
                ],
            )
            .leave_out(
                "the value of a condition that has its otherwise inside a second condition, a call after the holder",
                "the walk reads a finished condition as it reads any other value that carries a name, which the \
                 value of a condition with a call after the holder holds, and the editor's tests of a \
                 condition's name hold it for a condition in a condition",
            ),
            |point, stands| point.stands = Some(*stands),
        )
        .axis(places_of_none(), |point, (step, place)| {
            if step.is_empty() {
                point.place = Some(*place);
            } else if *step == "LazyFrame.with_columns" {
                point.step = Some(step);
            } else {
                point.place = Some(*place);
            }
        })
        .axis(tables_of_columns(), |point, table| {
            point.table = Some(*table)
        })
        .axis(engine_axis(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut point = point.clone();
            let (Some(holder), Some(given), Some(stands)) =
                (point.holds, point.given, point.stands)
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
                    let expression = standing(expression, stands);
                    point.start = Some(expression["expression"]["start"].clone());
                    point.after = expression["expression"]["then"]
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
fn what_gives_no_expression_is_what_polars_gives_none_of() {
    what_gives_none_verdicts().assert_agree(&known_what_gives_none(), 500);
}

/// The cells no grid can build.
fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}

fn known_with_classes() -> Vec<Known<Kind>> {
    known()
}

fn known_counts() -> Vec<Known<Kind>> {
    known()
}

fn known_followed() -> Vec<Known<Kind>> {
    known()
}

fn known_names_given() -> Vec<Known<Kind>> {
    known()
}

fn known_nth() -> Vec<Known<Kind>> {
    known()
}

fn known_starts() -> Vec<Known<Kind>> {
    known()
}

fn known_places(_: bool) -> Vec<Known<Kind>> {
    known()
}

fn known_beside(_: bool) -> Vec<Known<Kind>> {
    known()
}

fn known_pivot() -> Vec<Known<Kind>> {
    known()
}

fn known_units_after_a_call() -> Vec<Known<Kind>> {
    known()
}

fn known_units() -> Vec<Known<Kind>> {
    known()
}

fn known_step_parameters() -> Vec<Known<Kind>> {
    known()
}

fn known_what_gives_none() -> Vec<Known<Kind>> {
    known()
}
