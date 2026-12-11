//! The frame steps `LazyFrame.remove`, `gather`, `select_seq` and `with_columns_seq`, held to Polars
//! over grids, both ways.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads:
//!
//! - `remove` is `_filter` with `invert`: with no constraint, none or the one predicate `True` is
//!   `clear()` and the one `False` is the table as it is; otherwise each predicate that is a bare
//!   `False` is skipped, a bare `True` is `clear()`, a bare number or a text that is no column is a
//!   `TypeError`, and nothing left to remove by is a `TypeError`; what is left, with each constraint as
//!   `col(name).eq(value)`, is one predicate (`all_horizontal` of several), which the native `remove`
//!   keeps the rows it is not true of by, so a row where it is null is kept;
//! - `gather` makes a list of whole numbers an `Int64` series and any other `indices` an expression
//!   (a whole number written alone is `lit` of it), selects it from the table, and gives the native
//!   `gather` that table of indices, which Polars refuses unless it is one column of a whole-number
//!   dtype; `null_on_oob` makes an index past the rows a null row, where it is refused otherwise;
//! - `select_seq` and `with_columns_seq` are `select` and `with_columns` of the same expressions, run
//!   one after another and not in parallel, and plan the same table.
//!
//! What the grids cross:
//!
//! - `remove`'s one predicate for a column of every class, as a column, one value of it, its first
//!   row, a literal of its class, a null of its dtype and a number typed in, on three tables (three
//!   rows with a null among them, no rows, every column all null) and in each of Polars' engines;
//!   one constraint, the column equal to each of those forms; and the forms of several predicates and
//!   constraints that Python reads apart: none, a flag written alone as `True` or `False`, alone, among
//!   others and twice, a flag column, a constraint, and both;
//! - `gather`'s indices for a column of every class, as a column, one value of it, its first row, a
//!   literal of its class and a null of its dtype, with `null_on_oob` unset, true and false; every
//!   whole number a document writes at its edges, and lists of whole numbers typed in, at the
//!   places that are in the rows, past them, negative and none; expressions of whole numbers that
//!   differ in how many values they give, and in the columns they read;
//! - `select_seq` and `with_columns_seq` of one item, for a column of every class as each form of an
//!   expression, and of several items, named ones, items that make a name twice, items of a count
//!   of values and none, each held to the step that is not sequential, over the same table;
//! - the dtype each column is given and the rows each step gives, in the schema the step plans and the
//!   rows it runs, held to what the native method gives or to what the places select by hand;
//! - a select after each step, judged on the table the step gives, in each of Polars' engines.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - a `True` or a `False` that is a column or a mask: Python reads a list of flags, a series and an
//!   array as a mask, which a document holds no value of;
//! - a text written alone as a predicate, which Python reads as the name of a column and a document
//!   writes as the text it is (issue 408 tracks what a bare value is);
//! - a `LazyFrame` of indices, which waits on a node of its own;
//! - a null among the places typed in: a document has no null of a list of whole numbers.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{call, chain, column, column_then, integer, many, named};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    Column as FrameColumn, DataFrame, Engine, Expr, IdxCa, IdxSize, IntoLazy, NewChunkedArray,
    Series, col, lit,
};
use serde_json::{Map, Value, json};

use super::rolling::{Form, given, known_unbuildable, select};

const REMOVE: &str = "LazyFrame.remove";
const GATHER: &str = "LazyFrame.gather";
const SELECT_SEQ: &str = "LazyFrame.select_seq";
const WITH_COLUMNS_SEQ: &str = "LazyFrame.with_columns_seq";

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

/// How a step is told to be given the places or the predicate: the forms of an expression a column
/// stands as.
fn forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("one value", Form::OneValue),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null of the dtype", Form::TypedNull),
            ("a number typed in", Form::OpenNumber),
        ],
    )
}

/// The forms that cross a gather's indices: a number typed in is crossed by its own grid, at the
/// edges of the whole numbers.
fn index_forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("one value", Form::OneValue),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null of the dtype", Form::TypedNull),
        ],
    )
    .leave_out(
        "a number typed in",
        "the whole numbers a document writes are crossed at their edges by the grid of the places \
         typed in, which also crosses lists of them",
    )
}

/// What a cell holds beside the arguments of the step to hold the dtypes and the rows to.
#[derive(Clone)]
enum Native {
    /// Polars' own `remove` of the expression.
    Remove(Expr),
    /// The rows Polars' own `gather` takes of the places or of the table of an expression.
    Gather { by: By, null_on_oob: bool },
    /// The step that is not sequential, `select` or `with_columns`, given the same arguments.
    Sibling(&'static str),
    /// The table as it is, which a step that removes none of its rows gives.
    Same,
    /// No row of the table, which a step that removes every row gives.
    Cleared,
}

#[derive(Clone)]
enum By {
    /// Whole numbers typed in, which Python makes an `Int64` series.
    Places(Vec<Option<i64>>),
    /// An expression selected from the table.
    Expression(Expr),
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
    /// Why the cell cannot be made, where an axis could not build its part.
    unbuildable: Option<String>,
}

impl Point {
    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Rows)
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
    if let Some(reason) = &point.unbuildable {
        return Err(reason.clone());
    }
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

fn classes() -> Choices<Column> {
    World::get().columns_of_run("column")
}

fn every_column() -> Choices<Column> {
    World::get().columns("column")
}

/// The column of the cell, beside the world's helpers `k`, `n`, `m` and `f`.
fn with_helpers(column: &Column) -> DataFrame {
    World::get().of(&[column.label.as_str()])
}

/// The helpers alone: the table the grids of several items run on.
fn helpers() -> DataFrame {
    World::get().of(&[])
}

/// The expression a column is given as, as the document writes it.
fn expression_of(column: &Column, form: Form) -> Result<Value, String> {
    let (start, links) = given(column, form, select(), "as the expression")?;
    Ok(chain(start, links))
}

fn at_the_start(held: &Column, form: Form) -> Expr {
    let read = col(held.name.as_str());
    match form {
        Form::OneValue => read.first(),
        Form::FirstRow => read.head(Some(1)),
        _ => read,
    }
}

/// Polars' own expression of a form that reads the column and nothing typed in, where there is one.
fn own_expression(held: &Column, form: Form) -> Option<Expr> {
    matches!(form, Form::Column | Form::OneValue | Form::FirstRow).then(|| at_the_start(held, form))
}

// ---------------------------------------------------------------------------
// remove

fn remove_predicate_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-predicate")
        .axis(classes(), |point, held| {
            point.entry = Some(REMOVE);
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(forms(), |point, form| {
            let held = point.column.clone().expect("a column");
            match expression_of(&held, *form) {
                Ok(expression) => point.set("predicates", many(vec![expression])),
                Err(reason) => point.unbuildable = Some(reason),
            }
            point.native = match (held.label.as_str(), own_expression(&held, *form)) {
                ("Boolean", Some(own)) => Some(Native::Remove(own)),
                _ => None,
            };
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_predicate_of_a_remove_is_what_polars_says() {
    remove_predicate_verdicts().assert_agree(&known(), 1_000);
}

fn remove_constraint_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-constraint")
        .axis(classes(), |point, held| {
            point.entry = Some(REMOVE);
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(forms(), |point, form| {
            let held = point.column.clone().expect("a column");
            match expression_of(&held, *form) {
                Ok(expression) => {
                    point.set("constraints", named(vec![(held.name.as_str(), expression)]))
                }
                Err(reason) => point.unbuildable = Some(reason),
            }
            point.native = own_expression(&held, *form)
                .map(|own| Native::Remove(col(held.name.as_str()).eq(own)));
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_constraint_of_a_remove_is_what_polars_says() {
    remove_constraint_verdicts().assert_agree(&known(), 1_000);
}

/// A way a remove is given its predicates and constraints that Python reads apart, over the helpers:
/// `f` of flags with a null, `n` of whole numbers with a repeat and `m` of whole numbers all
/// different.
struct Several {
    label: &'static str,
    predicates: Option<Vec<Value>>,
    constraints: Option<Vec<(&'static str, Value)>>,
    /// What the step gives of the helpers' three rows: the rows it keeps, or none where Python
    /// refuses it.
    kept: Option<[bool; 3]>,
}

fn flag_written(value: bool) -> Value {
    chain(
        call("polars.lit", json!({ "value": { "flag": value } })),
        Vec::new(),
    )
}

fn several_forms() -> Vec<Several> {
    let f = || column("f");
    let n_is_one = || {
        (
            "n",
            chain(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                Vec::new(),
            ),
        )
    };
    vec![
        // `f` is true, false and null, so the rows it keeps are those it is not true of.
        Several {
            label: "no predicate and no constraint",
            predicates: None,
            constraints: None,
            kept: Some([false; 3]),
        },
        Several {
            label: "an empty list of predicates",
            predicates: Some(vec![]),
            constraints: None,
            kept: Some([false; 3]),
        },
        Several {
            label: "True alone",
            predicates: Some(vec![flag_written(true)]),
            constraints: None,
            kept: Some([false; 3]),
        },
        Several {
            label: "False alone",
            predicates: Some(vec![flag_written(false)]),
            constraints: None,
            kept: Some([true; 3]),
        },
        Several {
            label: "a flag column",
            predicates: Some(vec![f()]),
            constraints: None,
            kept: Some([false, true, true]),
        },
        Several {
            label: "a flag column and True",
            predicates: Some(vec![f(), flag_written(true)]),
            constraints: None,
            kept: Some([false; 3]),
        },
        Several {
            label: "True and a flag column",
            predicates: Some(vec![flag_written(true), f()]),
            constraints: None,
            kept: Some([false; 3]),
        },
        Several {
            label: "a flag column and False",
            predicates: Some(vec![f(), flag_written(false)]),
            constraints: None,
            kept: Some([false, true, true]),
        },
        Several {
            label: "False and a flag column",
            predicates: Some(vec![flag_written(false), f()]),
            constraints: None,
            kept: Some([false, true, true]),
        },
        Several {
            label: "False twice",
            predicates: Some(vec![flag_written(false), flag_written(false)]),
            constraints: None,
            kept: None,
        },
        Several {
            label: "a flag column twice",
            predicates: Some(vec![f(), f()]),
            constraints: None,
            kept: Some([false, true, true]),
        },
        Several {
            label: "a constraint",
            predicates: None,
            constraints: Some(vec![n_is_one()]),
            kept: Some([false, false, true]),
        },
        Several {
            label: "a flag column and a constraint",
            predicates: Some(vec![f()]),
            constraints: Some(vec![n_is_one()]),
            kept: Some([false, true, true]),
        },
        Several {
            label: "False and a constraint",
            predicates: Some(vec![flag_written(false)]),
            constraints: Some(vec![n_is_one()]),
            kept: Some([false, false, true]),
        },
        Several {
            label: "True and a constraint",
            predicates: Some(vec![flag_written(true)]),
            constraints: Some(vec![n_is_one()]),
            kept: Some([false; 3]),
        },
        Several {
            label: "two constraints",
            predicates: None,
            constraints: Some(vec![
                n_is_one(),
                (
                    "m",
                    chain(
                        call("polars.lit", json!({ "value": { "integer": 3 } })),
                        Vec::new(),
                    ),
                ),
            ]),
            kept: Some([false, true, true]),
        },
    ]
}

fn several_axis() -> Choices<usize> {
    Choices::of(
        "written",
        several_forms()
            .iter()
            .enumerate()
            .map(|(at, written)| (written.label, at)),
    )
}

fn remove_several_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-several")
        .axis(
            Choices::of("column", [("the helpers f, n and m", ())]).leave_out(
                "a column of every class",
                "the grids of the predicate and of the constraint cross a column of every class: \
                 what Python reads apart here is how many and which kind of item, over the flags \
                 and the whole numbers of the helpers",
            ),
            |point, ()| {
                point.entry = Some(REMOVE);
                point.base = Some(helpers());
            },
        )
        .axis(several_axis(), |point, at| {
            let written = &several_forms()[*at];
            if let Some(predicates) = &written.predicates {
                point.set("predicates", many(predicates.clone()));
            }
            if let Some(constraints) = &written.constraints {
                point.set("constraints", named(constraints.clone()));
            }
            point.native = Some(match written.kept {
                Some([false, false, false]) | None => Native::Cleared,
                Some([true, true, true]) => Native::Same,
                Some(kept) => Native::Remove(kept_by(kept)),
            });
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

/// An expression that is true of the rows a step does not keep, which Polars' own `remove` then
/// removes, as it does of the helpers' three rows.
fn kept_by(kept: [bool; 3]) -> Expr {
    // The rows are numbered by `m`, which is 3, 4 and 5.
    let gone: Vec<Expr> = kept
        .iter()
        .zip(3_i64..)
        .filter(|(kept, _)| !**kept)
        .map(|(_, number)| col("m").eq(lit(number)))
        .collect();
    gone.into_iter()
        .reduce(|first, second| first.or(second))
        .unwrap_or_else(|| lit(false))
}

#[test]
fn several_predicates_and_constraints_of_a_remove_are_what_polars_says() {
    remove_several_verdicts().assert_agree(&known(), 40);
}

// ---------------------------------------------------------------------------
// gather

fn null_on_oobs() -> Choices<Option<bool>> {
    Choices::of(
        "null_on_oob",
        [
            ("unset", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn set_null_on_oob(point: &mut Point, flag: Option<bool>) {
    if let Some(flag) = flag {
        point.set("null_on_oob", json!({ "flag": flag }));
    }
    if let Some(Native::Gather { null_on_oob, .. }) = &mut point.native {
        *null_on_oob = flag.unwrap_or(false);
    }
}

fn gather_class_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-gather-class")
        .axis(every_column(), |point, held| {
            point.entry = Some(GATHER);
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(index_forms(), |point, form| {
            let held = point.column.clone().expect("a column");
            match expression_of(&held, *form) {
                Ok(expression) => point.set("indices", expression),
                Err(reason) => point.unbuildable = Some(reason),
            }
            point.native = Some(match own_expression(&held, *form) {
                Some(own) => Native::Gather {
                    by: By::Expression(own),
                    null_on_oob: false,
                },
                None => Native::Same,
            });
        })
        .axis(null_on_oobs(), |point, flag| {
            set_null_on_oob(point, *flag);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_indices_of_a_gather_of_every_class_are_what_polars_says() {
    gather_class_verdicts().assert_agree(&known(), 5_000);
}

/// The places a document writes: each whole number at the edges, and lists of them.
#[derive(Debug, Clone)]
enum Places {
    Number(i64),
    List(Vec<i64>),
}

impl Places {
    fn written(&self) -> Value {
        match self {
            Self::Number(number) => chain(
                call("polars.lit", json!({ "value": { "integer": number } })),
                Vec::new(),
            ),
            Self::List(numbers) => many(numbers.iter().map(|number| integer(*number)).collect()),
        }
    }

    fn numbers(&self) -> Vec<i64> {
        match self {
            Self::Number(number) => vec![*number],
            Self::List(numbers) => numbers.clone(),
        }
    }
}

/// Every whole number the framework's edges hold, written alone, and each of them as a list of one;
/// then the lists that tell apart what a list does: none, places in the rows, the same place twice,
/// negative places, places past the rows, and an index in and one out.
fn places() -> Choices<Places> {
    let mut axis = Choices::new("places");
    let mut every: Vec<i64> = Vec::new();
    for (_, written) in literals::edge_integers().iter() {
        if let Written::Integer(number) = written {
            every.push(*number);
            axis = axis.with(format!("{number}"), Places::Number(*number));
        }
    }
    for number in every {
        axis = axis.with(format!("[{number}]"), Places::List(vec![number]));
    }
    for (label, list) in [
        ("[]", vec![]),
        ("[0, 1, 2]", vec![0, 1, 2]),
        ("[2, 0, 0]", vec![2, 0, 0]),
        ("[1, 1, 1, 1, 1, 1]", vec![1, 1, 1, 1, 1, 1]),
        ("[-1, -3]", vec![-1, -3]),
        ("[-1, -4]", vec![-1, -4]),
        ("[0, 3]", vec![0, 3]),
        ("[3, 0]", vec![3, 0]),
        ("[2, 9]", vec![2, 9]),
    ] {
        axis = axis.with(label, Places::List(list));
    }
    axis.leave_out(
        "a list with a null",
        "a document holds no null among the whole numbers of a list typed in",
    )
    .leave_out(
        "a list of whole numbers of another dtype than Int64",
        "Python makes every list an Int64 series, so no list has another dtype",
    )
}

fn gather_places_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-gather-places")
        .axis(
            Choices::of("column", [("the helpers and a text", ())]).leave_out(
                "a column of every class",
                "what the places are read as does not depend on the class of a column the table \
                 holds: the grid of every class crosses each class as the column the indices are",
            ),
            |point, ()| {
                point.entry = Some(GATHER);
                point.base = Some(World::get().of(&["String"]));
            },
        )
        .axis(places(), |point, places| {
            point.set("indices", places.written());
            point.native = Some(Native::Gather {
                by: By::Places(places.numbers().into_iter().map(Some).collect()),
                null_on_oob: false,
            });
        })
        .axis(null_on_oobs(), |point, flag| set_null_on_oob(point, *flag))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_places_of_a_gather_typed_in_are_what_polars_says() {
    gather_places_verdicts().assert_agree(&known(), 1_000);
}

/// An expression of whole numbers that tells apart what the places are made of: the columns that
/// are in the rows and past them, one value and the first rows of them, a sum, a column that is
/// made, and several columns.
fn index_expressions() -> Vec<(&'static str, Value, Option<Expr>)> {
    let n = || col("n");
    let m = || col("m");
    vec![
        ("n, in the rows", column("n"), Some(n())),
        ("m, past the rows", column("m"), Some(m())),
        (
            "the first of n",
            column_then("n", vec![call("Expr.first", json!({}))]),
            Some(n().first()),
        ),
        (
            "the first of m",
            column_then("m", vec![call("Expr.first", json!({}))]),
            Some(m().first()),
        ),
        (
            "the first row of n",
            column_then(
                "n",
                vec![call(
                    "Expr.head",
                    json!({ "n": dageist_polars_fuzz::doc::whole(1) }),
                )],
            ),
            Some(n().head(Some(1))),
        ),
        (
            "the first two rows of n",
            column_then(
                "n",
                vec![call(
                    "Expr.head",
                    json!({ "n": dageist_polars_fuzz::doc::whole(2) }),
                )],
            ),
            Some(n().head(Some(2))),
        ),
        (
            "the sum of n",
            column_then("n", vec![call("Expr.sum", json!({}))]),
            Some(n().sum()),
        ),
        (
            "n reversed",
            column_then("n", vec![call("Expr.reverse", json!({}))]),
            Some(n().reverse()),
        ),
        (
            "n and m, two columns",
            chain(
                call("polars.col", json!({ "name": { "columns": ["n", "m"] } })),
                Vec::new(),
            ),
            None,
        ),
        ("a flag column", column("f"), Some(col("f"))),
        ("a text column", column("k"), Some(col("k"))),
    ]
}

fn gather_expression_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-gather-expression")
        .axis(
            Choices::of("column", [("the helpers", ())]).leave_out(
                "a column of every class",
                "the grid of every class crosses each class as the column the indices are; this \
                 grid crosses the shapes an expression of whole numbers takes",
            ),
            |point, ()| {
                point.entry = Some(GATHER);
                point.base = Some(helpers());
            },
        )
        .axis(
            Choices::of(
                "indices",
                index_expressions()
                    .iter()
                    .enumerate()
                    .map(|(at, (label, _, _))| (*label, at)),
            ),
            |point, at| {
                let (_, written, own) = &index_expressions()[*at];
                point.set("indices", written.clone());
                point.native = own.clone().map(|own| Native::Gather {
                    by: By::Expression(own),
                    null_on_oob: false,
                });
            },
        )
        .axis(null_on_oobs(), |point, flag| set_null_on_oob(point, *flag))
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn an_expression_of_indices_is_what_polars_says() {
    gather_expression_verdicts().assert_agree(&known(), 200);
}

// ---------------------------------------------------------------------------
// select_seq and with_columns_seq

fn sequential(entry: &'static str) -> (&'static str, &'static str) {
    match entry {
        SELECT_SEQ => (SELECT_SEQ, "LazyFrame.select"),
        _ => (WITH_COLUMNS_SEQ, "LazyFrame.with_columns"),
    }
}

fn steps() -> Choices<(&'static str, &'static str)> {
    Choices::of(
        "step",
        [
            ("select_seq", sequential(SELECT_SEQ)),
            ("with_columns_seq", sequential(WITH_COLUMNS_SEQ)),
        ],
    )
}

fn seq_item_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-seq-item")
        .axis(steps(), |point, (entry, sibling)| {
            point.entry = Some(entry);
            point.native = Some(Native::Sibling(sibling));
        })
        .axis(classes(), |point, held| {
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(forms(), |point, form| {
            let held = point.column.clone().expect("a column");
            match expression_of(&held, *form) {
                Ok(expression) => point.set("exprs", many(vec![expression])),
                Err(reason) => point.unbuildable = Some(reason),
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn an_item_of_a_sequential_step_is_what_polars_says() {
    seq_item_verdicts().assert_agree(&known(), 1_000);
}

/// How the items of a sequential step are written, over the helpers `k`, `n`, `m` and `f`.
struct Items {
    label: &'static str,
    exprs: Vec<Value>,
    named: Vec<(&'static str, Value)>,
}

fn head_of(name: &str, count: i64) -> Value {
    column_then(
        name,
        vec![call(
            "Expr.head",
            json!({ "n": dageist_polars_fuzz::doc::whole(count) }),
        )],
    )
}

fn sum_of(name: &str) -> Value {
    column_then(name, vec![call("Expr.sum", json!({}))])
}

fn added(name: &str) -> Value {
    column_then(
        name,
        vec![call(
            "Expr.add",
            json!({ "other": dageist_polars_fuzz::doc::whole(1) }),
        )],
    )
}

fn several_items() -> Vec<Items> {
    vec![
        Items {
            label: "none",
            exprs: vec![],
            named: vec![],
        },
        Items {
            label: "one column",
            exprs: vec![column("k")],
            named: vec![],
        },
        Items {
            label: "two columns",
            exprs: vec![column("k"), column("n")],
            named: vec![],
        },
        Items {
            label: "a column twice",
            exprs: vec![column("n"), column("n")],
            named: vec![],
        },
        Items {
            label: "a named item",
            exprs: vec![],
            named: vec![("x", added("n"))],
        },
        Items {
            label: "a column and a named item",
            exprs: vec![column("k")],
            named: vec![("x", added("n"))],
        },
        Items {
            label: "a named item that is a column of the table",
            exprs: vec![],
            named: vec![("n", column("m"))],
        },
        Items {
            label: "a named item and the column it is named as",
            exprs: vec![column("n")],
            named: vec![("n", column("m"))],
        },
        Items {
            label: "two named items of one name",
            exprs: vec![],
            named: vec![("x", column("n")), ("x", column("m"))],
        },
        Items {
            label: "a sum beside a column",
            exprs: vec![sum_of("n"), column("m")],
            named: vec![],
        },
        Items {
            label: "a sum alone",
            exprs: vec![sum_of("n")],
            named: vec![],
        },
        Items {
            label: "two sums",
            exprs: vec![sum_of("n"), sum_of("m")],
            named: vec![],
        },
        Items {
            label: "two values of a column",
            exprs: vec![head_of("n", 2)],
            named: vec![],
        },
        Items {
            label: "two values of two columns",
            exprs: vec![head_of("n", 2), head_of("m", 2)],
            named: vec![],
        },
        Items {
            label: "two values beside a column",
            exprs: vec![head_of("n", 2), column("m")],
            named: vec![],
        },
        Items {
            label: "two values beside a sum",
            exprs: vec![head_of("n", 2), sum_of("m")],
            named: vec![],
        },
        Items {
            label: "one value beside a column",
            exprs: vec![head_of("n", 1), column("m")],
            named: vec![],
        },
    ]
}

fn items_axis() -> Choices<usize> {
    Choices::of(
        "items",
        several_items()
            .iter()
            .enumerate()
            .map(|(at, items)| (items.label, at)),
    )
}

fn seq_several_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-seq-several")
        .axis(steps(), |point, (entry, sibling)| {
            point.entry = Some(entry);
            point.native = Some(Native::Sibling(sibling));
        })
        .axis(
            Choices::of("column", [("the helpers k, n, m and f", ())]).leave_out(
                "a column of every class",
                "the grid of one item crosses a column of every class; what is crossed here is \
                 how many items a step is given and how they are named, which the class of a \
                 column does not change",
            ),
            |point, ()| point.base = Some(helpers()),
        )
        .axis(items_axis(), |point, at| {
            let items = &several_items()[*at];
            if !items.exprs.is_empty() {
                point.set("exprs", many(items.exprs.clone()));
            }
            if !items.named.is_empty() {
                point.set("named_exprs", named(items.named.clone()));
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn several_items_of_a_sequential_step_are_what_polars_says() {
    seq_several_verdicts().assert_agree(&known(), 400);
}

// ---------------------------------------------------------------------------
// The dtype each column is given, and the rows

/// What Polars' own method gives of the step of the cell: its table, or none where it refuses.
fn native(point: &Point, frame: &DataFrame) -> Result<Option<DataFrame>, String> {
    let Some(native) = &point.native else {
        return Ok(None);
    };
    let lazy = frame.clone().lazy();
    let made = match native {
        Native::Remove(predicate) => lazy.remove(predicate.clone()),
        Native::Same => return Ok(Some(frame.clone())),
        Native::Cleared => return Ok(Some(frame.clear())),
        Native::Gather { by, null_on_oob } => match by {
            By::Expression(expression) => lazy
                .clone()
                .gather(lazy.select([expression.clone()]), *null_on_oob),
            By::Places(places) => {
                return by_hand(frame, places, *null_on_oob).map(Some);
            }
        },
        Native::Sibling(sibling) => {
            let one = Case::of_step(
                sibling,
                Value::Object(point.arguments.clone()),
                frame.clone(),
                Connections::new(),
            )?;
            let tables = |_: &str| None;
            let literals = |_: &str| None;
            let connected = Connected::new(&tables, &literals);
            return panics::watch(|| {
                ask::collect(&one.document.steps()[0], 0, frame, connected, 100)
            })
            .map_err(|panic| format!("Polars panicked in the step beside it: {panic}"))?
            .map(Some)
            .map_err(|error| format!("the step beside it refuses: {error}"));
        }
    };
    let collected = panics::watch(|| made.clone().collect())
        .map_err(|panic| format!("Polars panicked in its own method: {panic}"))?;
    collected
        .map(Some)
        .map_err(|error| format!("Polars' own method refuses: {error}"))
}

/// The rows at the places, as they are said by hand and not by a method of Polars: a negative place
/// counts from the end, a null place and one past the rows, where `null_on_oob` says so, are a row of
/// nulls, and one past the rows is otherwise refused.
fn by_hand(
    frame: &DataFrame,
    places: &[Option<i64>],
    null_on_oob: bool,
) -> Result<DataFrame, String> {
    let height = i64::try_from(frame.height()).map_err(|error| error.to_string())?;
    let mut taken: Vec<Option<IdxSize>> = Vec::with_capacity(places.len());
    for place in places {
        taken.push(match place {
            None => None,
            Some(place) => {
                let at = if *place < 0 {
                    place.saturating_add(height)
                } else {
                    *place
                };
                if (0..height).contains(&at) {
                    Some(IdxSize::try_from(at).map_err(|error| error.to_string())?)
                } else if null_on_oob {
                    None
                } else {
                    return Err("an index is out of bounds, which Polars refuses".to_owned());
                }
            }
        });
    }
    let indices = IdxCa::from_iter_options("".into(), taken.into_iter());
    let columns: Vec<FrameColumn> = frame
        .columns()
        .iter()
        .map(|held| held.take(&indices))
        .collect::<Result<_, _>>()
        .map_err(|error| error.to_string())?;
    DataFrame::new(indices.len(), columns).map_err(|error| error.to_string())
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
        .map_err(|panic| format!("Polars panicked planning the step: {panic}"))?
        .ok_or("the step cannot be asked")?
        .map_err(|refused| format!("Polars refused the plan: {}", refused.reason))?;
    let ran = panics::watch(|| ask::collect(one, 0, &case.working, connected, 100))
        .map_err(|panic| format!("Polars panicked running the step: {panic}"))??;
    let expected_schema = expected.schema();
    if planned.len() != expected_schema.len() || ran.width() != expected.width() {
        return Err(format!(
            "the step gives {} columns planned and {} run, where Polars' own method gives {}",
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
                "the step plans {planned_here:?} as the column {index}, where Polars' own method \
                 gives {name}: {dtype}"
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

/// A cell the walk and Polars both allow is held to the dtypes and the rows Polars' own method gives.
fn judged_with_dtypes(point: &Point, question: &Question) -> Judged<Outcome> {
    let judged = question.with_dtypes().judge(case(point));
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

/// The calls a select after a step makes of a column: none, one that every dtype takes, one that
/// reads the value, and one that only numbers take.
fn selects() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("select").with("the column alone", None);
    for entry in ["Expr.is_null", "Expr.first", "Expr.max", "Expr.abs"] {
        axis = axis.with(entry, Some(entry));
    }
    axis.leave_out(
        "every other call",
        "the grids of the calls hold each on a column of every dtype; a select after a step reads \
         the dtype the step gives, which these four calls tell apart: one every dtype takes, one \
         that reads a value, one that reads the order of the values and one that only numbers take",
    )
}

/// What a step is given of the column of a cell, to keep the table it has: its arguments.
fn keeping(entry: &'static str, held: &Column) -> Value {
    match entry {
        REMOVE => json!({ "predicates": many(vec![column("f")]) }),
        GATHER => json!({
            "indices": many(vec![integer(0), integer(2)]),
            "null_on_oob": { "flag": true },
        }),
        SELECT_SEQ | WITH_COLUMNS_SEQ => json!({ "exprs": many(vec![column(&held.name)]) }),
        _ => json!({}),
    }
}

fn after_steps() -> Choices<&'static str> {
    Choices::of(
        "step",
        [
            ("remove", REMOVE),
            ("gather", GATHER),
            ("select_seq", SELECT_SEQ),
            ("with_columns_seq", WITH_COLUMNS_SEQ),
        ],
    )
    .leave_out(
        "every form of each step's parameters",
        "the grids of each step cross its forms: a select after a step reads the dtypes the step \
         gives, which each step keeps from the table it is given, so the step is the one that \
         keeps the table the column is in",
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
    let held = point.column.clone().ok_or("no column")?;
    let table = table_of_step(point)?;
    let expression = match then {
        None => column(&held.name),
        Some(entry) => column_then(&held.name, vec![call(entry, json!({}))]),
    };
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
        table,
        Connections::new(),
    )
}

fn then_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-rows-then")
        .axis(after_steps(), |point, entry| point.entry = Some(entry))
        .axis(classes(), |point, held| {
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(selects(), |point, then| point.then = Some(*then))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let mut point = point.clone();
            let held = point.column.clone().expect("a column");
            let entry = point.entry.expect("a step");
            if let Value::Object(map) = keeping(entry, &held) {
                point.arguments = map;
            }
            question_of(&point)
                .with_dtypes()
                .cannot_tell(|_| true)
                .judge(case(&point))
        })
}

#[test]
fn a_select_after_each_step_is_judged_on_the_dtypes_polars_gives() {
    then_verdicts().assert_agree(&known(), 1_000);
}

// ---------------------------------------------------------------------------
// What the walk and Polars say apart

fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}
