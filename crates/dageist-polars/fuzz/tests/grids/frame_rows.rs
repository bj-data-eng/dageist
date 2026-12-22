//! The grids of this file hold the frame steps `LazyFrame.remove`, `gather`, `select_seq` and
//! `with_columns_seq` to Polars. They check that the walk and Polars both allow or both refuse the
//! step of each cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads:
//!
//! - `remove` is `_filter` with `invert`: with no predicate and no constraint it is `clear()`;
//!   otherwise each constraint is `col(name).eq(value)`, and the predicates and constraints are one
//!   predicate (`all_horizontal` of several), which the native `remove` keeps the rows it is not
//!   true of by, so a row where it is null is kept. Python reads a predicate that is a bare `True`
//!   or `False` apart (it skips a `False`, clears the table for a `True`, and raises `TypeError`
//!   for a bare numeric value or a string that is no column), which a document does not write: its
//!   `True` is `polars.lit(True)`, an expression like any other (issue 408 tracks telling the two
//!   apart), so the several forms below hold the Booleans as expressions;
//! - `gather` makes a list of integers an `Int64` series and any other `indices` an expression (an
//!   integer written alone is `lit` of it), selects it from the table, and gives the native
//!   `gather` that table of indices, which Polars refuses unless it is one column of an integer
//!   dtype; `null_on_oob` makes an index out of bounds a null row, where it is refused otherwise;
//! - `select_seq` and `with_columns_seq` are `select` and `with_columns` of the same expressions,
//!   run one after another and not in parallel, and resolve to the same schema.
//!
//! What the grids cross:
//!
//! - `remove`'s one predicate for a column of every class, as a column, a scalar of it, its first
//!   row, a literal of its class, a null of its dtype and a numeric literal, on three tables (three
//!   rows with a null among them, no rows, every column all null) and in each of Polars' engines;
//!   one constraint, the column equal to each of those forms; the forms of several predicates and
//!   constraints that a document holds: none, a Boolean as `lit` of `True` or `False`, alone, among
//!   others and twice, a Boolean column, a constraint, and both; and a predicate of every class,
//!   those forms of it, before and after a Boolean column, which Polars combines with
//!   `all_horizontal`, casting;
//! - `gather`'s indices for a column of every class, as a column, a scalar of it, its first row, a
//!   literal of its class and a null of its dtype, with `null_on_oob` unset, true and false; every
//!   integer a document writes at its edges, and list literals of integers, at the indices that are
//!   in the rows, out of bounds, negative and no index; expressions of integers that differ in how
//!   many values they give, and in the columns they read;
//! - `select_seq` and `with_columns_seq` of one item, for a column of every class as each form of
//!   an expression, and of several items, named ones, items that make a name twice, items of a
//!   count of values and no item, each held to the step that is not sequential, over the same
//!   table;
//! - the rows `remove` and `gather` take from a table that holds a column of every class, held to
//!   the rows Polars' own method gives or to the indices told by hand: a Boolean column and a
//!   Boolean literal, and indices in the rows, out of bounds and negative, with `null_on_oob` set
//!   and not;
//! - the dtype each column is given and the rows each step gives, at schema resolution and in the
//!   result of its execution, held to what the native method gives or to what the indices select by
//!   hand;
//! - a select after each step, judged on the table the step gives, in each of Polars' engines.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - a Boolean, a numeric value or a string written alone as a predicate, as Python reads it: a
//!   document writes its values as `lit` of them (issue 408 tracks what a bare value is);
//! - a series or an array of Booleans as a mask, which a document holds none of;
//! - a `LazyFrame` of indices, since another table is another node, and a `Series` or an array of
//!   indices, which a document holds none of;
//! - a null among the literal indices: a document has no null of a list of integers;
//! - a key of a constraint that names no column, which Polars refuses whatever the rows.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{
    call, column, column_then, expression_from, integer, integer_literal, many, named,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    Column as FrameColumn, DataFrame, Engine, Expr, IdxCa, IdxSize, IntoLazy, NewChunkedArray,
    Series, all_horizontal, col, lit,
};
use serde_json::{Map, Value, json};

use super::rolling::{Form, NO_CLASS, given, known_unbuildable, select};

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

/// How a step is told to be given the indices or the predicate: the forms of an expression a column
/// stands as, and what Python reads apart where a value is written alone.
fn forms() -> Choices<Form> {
    value_forms().leave_out(WRITTEN_ALONE.0, WRITTEN_ALONE.1)
}

/// The forms of an expression a column stands as, with no leave-out: the forms of the value of a
/// constraint, which Python reads as `col(name).eq(value)` however it is written.
fn value_forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null of the dtype", Form::NullWithDtype),
            ("a numeric literal", Form::IntegerWithoutDtype),
        ],
    )
}

/// What a grid leaves out of the forms of a value: Python reads one written alone.
const WRITTEN_ALONE: (&str, &str) = (
    "a Boolean, a numeric value or a string written alone",
    "Python reads a value written alone apart from the expression `lit` of it (as a predicate a \
     Boolean clears the table or is skipped, and a string names a column), which a document does \
     not write: its values are `lit` of them, which the forms of the grid hold (#408)",
);

/// The forms of a predicate: those of an expression, and not the mask Python takes a series or an
/// array of Booleans to be.
fn predicate_forms() -> Choices<Form> {
    forms().leave_out(MASK.0, MASK.1)
}

/// What a grid of a predicate leaves out: Python reads a series or an array of Booleans as a mask.
const MASK: (&str, &str) = (
    "a series or an array of Booleans as a mask",
    "Python reads a series or an array of Booleans given as a predicate as a Boolean for each row \
     of the table, and a document holds none: it writes no series and no array, its predicates are \
     expressions, and several of them are the items of the parameter",
);

/// What a grid of gather's indices leaves out of them, which none of its forms is.
const LAZY_FRAME_OF_INDICES: (&str, &str) = (
    "a LazyFrame of indices",
    "Python takes the indices from another table where it is given a `LazyFrame`, and another \
     table is another node, which the step does not take as a parameter",
);

/// What a grid of gather's indices leaves out of them: Python takes a series or an array of them.
const SERIES_OF_INDICES: (&str, &str) = (
    "a Series or an array of indices",
    "Python makes a `Series` or an `ndarray` of integers the indices, as it makes a list of them \
     an `Int64` series, and a document holds no series and no array: its indices are a list \
     literal of integers or an expression",
);

/// The forms that cross a gather's indices: a numeric literal is crossed by its own grid, at the
/// edges of the integers.
fn index_forms() -> Choices<Form> {
    Choices::of(
        "form",
        [
            ("a column", Form::Column),
            ("a scalar", Form::Scalar),
            ("the first row", Form::FirstRow),
            ("a literal", Form::Literal),
            ("a null of the dtype", Form::NullWithDtype),
        ],
    )
    .leave_out(
        "a numeric literal",
        "the integers a document writes are crossed at their edges by the grid of the literal \
         indices, which also crosses lists of them",
    )
    .leave_out(LAZY_FRAME_OF_INDICES.0, LAZY_FRAME_OF_INDICES.1)
    .leave_out(SERIES_OF_INDICES.0, SERIES_OF_INDICES.1)
}

/// What a cell holds beside the arguments of the step to hold the dtypes and the rows to.
#[derive(Clone)]
enum Native {
    /// Polars' own `remove` of the expression.
    Remove(Expr),
    /// The rows Polars' own `gather` takes of the indices or of the table of an expression.
    Gather { by: By, null_on_oob: bool },
    /// The step that is not sequential, `select` or `with_columns`, given the same arguments.
    Sibling(&'static str),
    /// No row of the table, which a step that removes every row gives.
    Cleared,
}

#[derive(Clone)]
enum By {
    /// Integer literals, which Python makes an `Int64` series.
    Indices(Vec<Option<i64>>),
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
    /// Which of the helpers' three rows the step keeps, said by hand, held on the table of three
    /// rows.
    kept: Option<[bool; 3]>,
}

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
    let (root, methods) = given(column, form, select(), "as the expression")?;
    Ok(expression_from(root, methods))
}

fn native_expression_of(held: &Column, form: Form) -> Expr {
    let read = col(held.name.as_str());
    match form {
        Form::Scalar => read.first(),
        Form::FirstRow => read.head(Some(1)),
        _ => read,
    }
}

/// Polars' own expression of a form that reads the column and no literal, where there is one.
fn own_expression(held: &Column, form: Form) -> Option<Expr> {
    matches!(form, Form::Column | Form::Scalar | Form::FirstRow)
        .then(|| native_expression_of(held, form))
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
        .axis(predicate_forms(), |point, form| {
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
    remove_predicate_verdicts().assert_agree(&known_remove_predicate(), 1_000);
}

fn remove_constraint_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-constraint")
        .axis(
            classes().leave_out(
                "a key that names no column",
                "Polars refuses a constraint whose keyword names no column of the table as a column it \
                 cannot find, whatever the rows; the grid names each constraint by the column it \
                 compares",
            ),
            |point, held| {
                point.entry = Some(REMOVE);
                point.column = Some(held.clone());
                point.base = Some(with_helpers(held));
            },
        )
        .axis(value_forms(), |point, form| {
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
    remove_constraint_verdicts().assert_agree(&known_remove_constraint(), 1_000);
}

/// A way a remove is given its predicates and constraints that Python reads apart, over the
/// helpers: `f` of Booleans with a null, `n` of integers with a repeat and `m` of integers all
/// different. A Boolean a document writes is `polars.lit` of it, an expression, which Python
/// combines with the others by `all_horizontal`, and not the bare `True` or `False` it makes a
/// table of before it builds anything (issue 408 tracks what a bare value is).
struct Several {
    label: &'static str,
    predicates: Option<Vec<Value>>,
    constraints: Option<Vec<(&'static str, Value)>>,
    /// The expression Polars' own `remove` is given, built with Polars' own functions: `None`
    /// where the step is given no predicate or constraint, which Python clears the table of.
    own: Option<Expr>,
    /// Which of the helpers' three rows the step keeps, as it is said by hand from their values:
    /// `f` is true, false and null, `n` is 1, 1 and 2, and `m` is 3, 4 and 5; a row a
    /// condition is null of is kept.
    kept: [bool; 3],
}

fn boolean_literal(value: bool) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": value } })),
        Vec::new(),
    )
}

fn equals_one(name: &'static str, number: i64) -> (&'static str, Value) {
    (name, integer_literal(number))
}

fn all_of(parts: Vec<Expr>) -> Expr {
    all_horizontal(parts).expect("expressions that combine")
}

fn several_forms() -> Vec<Several> {
    let f = || column("f");
    vec![
        Several {
            label: "no predicate and no constraint",
            predicates: None,
            constraints: None,
            own: None,
            kept: [false; 3],
        },
        Several {
            label: "an empty list of predicates",
            predicates: Some(vec![]),
            constraints: None,
            own: None,
            kept: [false; 3],
        },
        Several {
            label: "a literal true alone",
            predicates: Some(vec![boolean_literal(true)]),
            constraints: None,
            own: Some(lit(true)),
            kept: [false; 3],
        },
        Several {
            label: "a literal false alone",
            predicates: Some(vec![boolean_literal(false)]),
            constraints: None,
            own: Some(lit(false)),
            kept: [true; 3],
        },
        Several {
            label: "a Boolean column",
            predicates: Some(vec![f()]),
            constraints: None,
            own: Some(col("f")),
            kept: [false, true, true],
        },
        Several {
            label: "a Boolean column and a literal true",
            predicates: Some(vec![f(), boolean_literal(true)]),
            constraints: None,
            own: Some(all_of(vec![col("f"), lit(true)])),
            kept: [false, true, true],
        },
        Several {
            label: "a literal true and a Boolean column",
            predicates: Some(vec![boolean_literal(true), f()]),
            constraints: None,
            own: Some(all_of(vec![lit(true), col("f")])),
            kept: [false, true, true],
        },
        Several {
            label: "a Boolean column and a literal false",
            predicates: Some(vec![f(), boolean_literal(false)]),
            constraints: None,
            own: Some(all_of(vec![col("f"), lit(false)])),
            kept: [true; 3],
        },
        Several {
            label: "a literal false and a Boolean column",
            predicates: Some(vec![boolean_literal(false), f()]),
            constraints: None,
            own: Some(all_of(vec![lit(false), col("f")])),
            kept: [true; 3],
        },
        Several {
            label: "a literal false twice",
            predicates: Some(vec![boolean_literal(false), boolean_literal(false)]),
            constraints: None,
            own: Some(all_of(vec![lit(false), lit(false)])),
            kept: [true; 3],
        },
        Several {
            label: "a Boolean column twice",
            predicates: Some(vec![f(), f()]),
            constraints: None,
            own: Some(all_of(vec![col("f"), col("f")])),
            kept: [false, true, true],
        },
        Several {
            label: "a constraint",
            predicates: None,
            constraints: Some(vec![equals_one("n", 1)]),
            own: Some(col("n").eq(lit(1))),
            kept: [false, false, true],
        },
        Several {
            label: "a Boolean column and a constraint",
            predicates: Some(vec![f()]),
            constraints: Some(vec![equals_one("n", 1)]),
            own: Some(all_of(vec![col("f"), col("n").eq(lit(1))])),
            kept: [false, true, true],
        },
        Several {
            label: "a literal false and a constraint",
            predicates: Some(vec![boolean_literal(false)]),
            constraints: Some(vec![equals_one("n", 1)]),
            own: Some(all_of(vec![lit(false), col("n").eq(lit(1))])),
            kept: [true; 3],
        },
        Several {
            label: "a literal true and a constraint",
            predicates: Some(vec![boolean_literal(true)]),
            constraints: Some(vec![equals_one("n", 1)]),
            own: Some(all_of(vec![lit(true), col("n").eq(lit(1))])),
            kept: [false, false, true],
        },
        Several {
            label: "two constraints",
            predicates: None,
            constraints: Some(vec![equals_one("n", 1), equals_one("m", 3)]),
            own: Some(all_of(vec![col("n").eq(lit(1)), col("m").eq(lit(3))])),
            kept: [false, true, true],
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
    .leave_out(WRITTEN_ALONE.0, WRITTEN_ALONE.1)
    .leave_out(MASK.0, MASK.1)
}

fn remove_several_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-several")
        .axis(
            Choices::of("column", [("the helpers f, n and m", ())]).leave_out(
                "a column of every class",
                "the grids of the predicate and of the constraint cross a column of every class: \
                 what Python reads apart here is how many and which kind of item, over the \
                 Booleans and the integers of the helpers",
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
            point.native = Some(match &written.own {
                Some(own) => Native::Remove(own.clone()),
                None => Native::Cleared,
            });
            point.kept = Some(written.kept);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn several_predicates_and_constraints_of_a_remove_are_what_polars_says() {
    remove_several_verdicts().assert_agree(&known_remove_constraint(), 40);
}

/// Where a predicate of a class stands beside the Boolean column `f`.
fn orders() -> Choices<bool> {
    Choices::of(
        "order",
        [
            ("before the Boolean column", true),
            ("after the Boolean column", false),
        ],
    )
}

fn remove_pair_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-remove-pair")
        .axis(classes(), |point, held| {
            point.entry = Some(REMOVE);
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(predicate_forms(), |point, form| {
            let held = point.column.clone().expect("a column");
            match expression_of(&held, *form) {
                Ok(expression) => point.set("predicates", many(vec![expression])),
                Err(reason) => point.unbuildable = Some(reason),
            }
            point.native = own_expression(&held, *form).map(Native::Remove);
        })
        .axis(orders(), |point, before| {
            // The Boolean column is the other predicate, before the one of the cell or after it.
            if let Some(items) = point
                .arguments
                .get_mut("predicates")
                .and_then(|predicates| predicates.get_mut("list"))
                .and_then(Value::as_array_mut)
            {
                if *before {
                    items.push(column("f"));
                } else {
                    items.insert(0, column("f"));
                }
            }
            if let Some(Native::Remove(own)) = point.native.take() {
                let boolean = col("f");
                point.native = Some(Native::Remove(all_of(if *before {
                    vec![own, boolean]
                } else {
                    vec![boolean, own]
                })));
            }
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn a_predicate_of_every_class_beside_a_boolean_column_is_what_polars_says() {
    remove_pair_verdicts().assert_agree(&known_remove_pair(), 1_000);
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

fn set_null_on_oob(point: &mut Point, boolean: Option<bool>) {
    if let Some(boolean) = boolean {
        point.set("null_on_oob", json!({ "boolean": boolean }));
    }
    if let Some(Native::Gather { null_on_oob, .. }) = &mut point.native {
        *null_on_oob = boolean.unwrap_or(false);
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
            point.native = own_expression(&held, *form).map(|own| Native::Gather {
                by: By::Expression(own),
                null_on_oob: false,
            });
        })
        .axis(null_on_oobs(), |point, boolean| {
            set_null_on_oob(point, *boolean);
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_indices_of_a_gather_of_every_class_are_what_polars_says() {
    gather_class_verdicts().assert_agree(&known_gather_class(), 5_000);
}

/// The indices a document writes: each integer at the edges, and lists of them.
#[derive(Debug, Clone)]
enum Indices {
    Integer(i64),
    List(Vec<i64>),
}

impl Indices {
    fn written(&self) -> Value {
        match self {
            Self::Integer(index) => expression_from(
                call("polars.lit", json!({ "value": { "integer": index } })),
                Vec::new(),
            ),
            Self::List(indices) => many(indices.iter().map(|index| integer(*index)).collect()),
        }
    }

    fn indices(&self) -> Vec<i64> {
        match self {
            Self::Integer(index) => vec![*index],
            Self::List(indices) => indices.clone(),
        }
    }
}

/// Every integer the framework's edges hold, written alone, and each of them as a list of one; then
/// the lists that tell apart what a list does: an empty list, indices in the rows, the same index
/// twice, negative indices, indices out of bounds, and an index in and one out.
fn indices() -> Choices<Indices> {
    let mut axis = Choices::new("indices");
    let mut every: Vec<i64> = Vec::new();
    for (_, written) in literals::edge_integers().iter() {
        if let Written::Integer(index) = written {
            every.push(*index);
            axis = axis.with(format!("{index}"), Indices::Integer(*index));
        }
    }
    for number in every {
        axis = axis.with(format!("[{number}]"), Indices::List(vec![number]));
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
        axis = axis.with(label, Indices::List(list));
    }
    axis.leave_out(
        "a list with a null",
        "a document holds no null among the integers of a list literal",
    )
    .leave_out(
        "a list of whole indices of another dtype than Int64",
        "Python makes every list an Int64 series, so no list has another dtype",
    )
    .leave_out(LAZY_FRAME_OF_INDICES.0, LAZY_FRAME_OF_INDICES.1)
    .leave_out(SERIES_OF_INDICES.0, SERIES_OF_INDICES.1)
}

fn gather_indices_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-gather-indices")
        .axis(
            Choices::of("column", [("the helpers and a string", ())]).leave_out(
                "a column of every class",
                "what the indices are read as does not depend on the class of a column the table \
                 holds: the grid of the rows of every class takes the rows at indices from a table \
                 that holds a column of each class, and the grid of every class crosses each class \
                 as the column the indices are",
            ),
            |point, ()| {
                point.entry = Some(GATHER);
                point.base = Some(World::get().of(&["String"]));
            },
        )
        .axis(indices(), |point, indices| {
            point.set("indices", indices.written());
            point.native = Some(Native::Gather {
                by: By::Indices(indices.indices().into_iter().map(Some).collect()),
                null_on_oob: false,
            });
        })
        .axis(null_on_oobs(), |point, boolean| {
            set_null_on_oob(point, *boolean)
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_literal_indices_of_a_gather_are_what_polars_says() {
    gather_indices_verdicts().assert_agree(&known_gather_indices(), 1_000);
}

/// An expression of integers that tells apart what the indices are made of: the columns of indices
/// in bounds and out of bounds, a scalar and the first rows of them, a sum, a column that is made,
/// and several columns.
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
                vec![call("Expr.head", json!({ "n": integer_literal(1) }))],
            ),
            Some(n().head(Some(1))),
        ),
        (
            "the first two rows of n",
            column_then(
                "n",
                vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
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
            expression_from(
                call("polars.col", json!({ "name": { "columns": ["n", "m"] } })),
                Vec::new(),
            ),
            None,
        ),
        ("a Boolean column", column("f"), Some(col("f"))),
        ("a string column", column("k"), Some(col("k"))),
    ]
}

fn gather_expression_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-gather-expression")
        .axis(
            Choices::of("column", [("the helpers", ())]).leave_out(
                "a column of every class",
                "the grid of every class crosses each class as the column the indices are; this \
                 grid crosses the shapes an expression of integers takes",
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
            )
            .leave_out(LAZY_FRAME_OF_INDICES.0, LAZY_FRAME_OF_INDICES.1)
            .leave_out(SERIES_OF_INDICES.0, SERIES_OF_INDICES.1),
            |point, at| {
                let (_, written, own) = &index_expressions()[*at];
                point.set("indices", written.clone());
                point.native = own.clone().map(|own| Native::Gather {
                    by: By::Expression(own),
                    null_on_oob: false,
                });
            },
        )
        .axis(null_on_oobs(), |point, boolean| {
            set_null_on_oob(point, *boolean)
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn an_expression_of_indices_is_what_polars_says() {
    gather_expression_verdicts().assert_agree(&known_gather_indices(), 200);
}

/// What a table that holds a column of a class is asked to give: the rows `remove` takes of it, or
/// the rows `gather` takes at indices.
struct Rows {
    label: &'static str,
    entry: &'static str,
    arguments: Vec<(&'static str, Value)>,
    native: Native,
}

fn gathered(label: &'static str, indices: &[i64], null_on_oob: Option<bool>) -> Rows {
    let mut arguments = vec![(
        "indices",
        many(indices.iter().map(|index| integer(*index)).collect()),
    )];
    if let Some(boolean) = null_on_oob {
        arguments.push(("null_on_oob", json!({ "boolean": boolean })));
    }
    Rows {
        label,
        entry: GATHER,
        arguments,
        native: Native::Gather {
            by: By::Indices(indices.iter().copied().map(Some).collect()),
            null_on_oob: null_on_oob.unwrap_or(false),
        },
    }
}

fn rows_taken() -> Vec<Rows> {
    vec![
        gathered("indices in the rows", &[0, 2], None),
        gathered(
            "indices in the rows, null_on_oob true",
            &[2, 0, 0],
            Some(true),
        ),
        gathered("a negative index", &[-1, 1], None),
        gathered(
            "a negative index past the rows, null_on_oob true",
            &[-4, 0],
            Some(true),
        ),
        gathered(
            "an index past the rows, null_on_oob true",
            &[0, 3],
            Some(true),
        ),
        gathered(
            "an index past the rows, null_on_oob false",
            &[0, 3],
            Some(false),
        ),
        gathered("no index", &[], None),
        Rows {
            label: "a Boolean column removed by",
            entry: REMOVE,
            arguments: vec![("predicates", many(vec![column("f")]))],
            native: Native::Remove(col("f")),
        },
        Rows {
            label: "a literal true removed by",
            entry: REMOVE,
            arguments: vec![("predicates", many(vec![boolean_literal(true)]))],
            native: Native::Remove(lit(true)),
        },
    ]
}

fn rows_axis() -> Choices<usize> {
    Choices::of(
        "rows",
        rows_taken()
            .iter()
            .enumerate()
            .map(|(at, rows)| (rows.label, at)),
    )
}

fn rows_of_every_class_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("frame-rows-every-class")
        .axis(classes(), |point, held| {
            point.column = Some(held.clone());
            point.base = Some(with_helpers(held));
        })
        .axis(rows_axis(), |point, at| {
            let rows = &rows_taken()[*at];
            point.entry = Some(rows.entry);
            for (parameter, value) in &rows.arguments {
                point.set(parameter, value.clone());
            }
            point.native = Some(rows.native.clone());
        })
        .axis(tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged_with_dtypes(point, &question_of(point)))
}

#[test]
fn the_rows_taken_of_a_column_of_every_class_are_what_polars_says() {
    rows_of_every_class_verdicts().assert_agree(&known_rows_taken(), 1_000);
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
    seq_item_verdicts().assert_agree(&known_seq_item(), 1_000);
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
        vec![call("Expr.head", json!({ "n": integer_literal(count) }))],
    )
}

fn sum_of(name: &str) -> Value {
    column_then(name, vec![call("Expr.sum", json!({}))])
}

fn added(name: &str) -> Value {
    column_then(
        name,
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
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
            label: "a scalar beside a column",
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
    seq_several_verdicts().assert_agree(&known_seq_several(), 300);
}

// ---------------------------------------------------------------------------
// The dtype each column is given, and the rows

/// What Polars' own method gives of the step of the cell: its table, or `None` where it refuses.
fn native(point: &Point, frame: &DataFrame) -> Result<Option<DataFrame>, String> {
    let Some(native) = &point.native else {
        return Ok(None);
    };
    let lazy = frame.clone().lazy();
    let made = match native {
        Native::Remove(predicate) => lazy.remove(predicate.clone()),
        Native::Cleared => return Ok(Some(frame.clear())),
        Native::Gather { by, null_on_oob } => match by {
            By::Expression(expression) => lazy
                .clone()
                .gather(lazy.select([expression.clone()]), *null_on_oob),
            By::Indices(indices) => {
                return by_hand(frame, indices, *null_on_oob).map(Some);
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

/// The rows at the indices, as they are said by hand and not by a method of Polars: a negative
/// index counts from the end, a null index and one out of bounds, where `null_on_oob` says so, are
/// a row of nulls, and one out of bounds is otherwise refused.
fn by_hand(
    frame: &DataFrame,
    indices: &[Option<i64>],
    null_on_oob: bool,
) -> Result<DataFrame, String> {
    let height = i64::try_from(frame.height()).map_err(|error| error.to_string())?;
    let mut taken: Vec<Option<IdxSize>> = Vec::with_capacity(indices.len());
    for index in indices {
        taken.push(match index {
            None => None,
            Some(index) => {
                let at = if *index < 0 {
                    index.saturating_add(height)
                } else {
                    *index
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
    if let (Some(kept), Some(Table::Rows)) = (point.kept, point.table) {
        let wanted: Vec<i64> = kept
            .iter()
            .zip(3_i64..)
            .filter(|(kept, _)| **kept)
            .map(|(_, number)| number)
            .collect();
        let got: Vec<Option<i64>> = ran
            .column("m")
            .map_err(|error| error.to_string())?
            .i64()
            .map_err(|error| error.to_string())?
            .iter()
            .collect();
        if got
            != wanted
                .iter()
                .map(|number| Some(*number))
                .collect::<Vec<_>>()
        {
            return Err(format!(
                "the step keeps the rows numbered {got:?} by m, where the values of f, n and m \
                 say {wanted:?}"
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
///
/// Where the walk cannot tell the step and Polars allows it, it is held to them as well, so that
/// what a step gives is checked where the walk reads none of its arguments. Where Polars refuses an
/// index as out of bounds, the indices are told by hand to be.
fn judged_with_dtypes(point: &Point, question: &Question) -> Judged<Outcome> {
    let judged = question.with_dtypes().judge(case(point));
    let held_to_polars = match judged.outcome() {
        Outcome::BothAllow | Outcome::CannotTellPolarsAllows { .. } => same_dtypes(point),
        Outcome::PolarsRefusesOnly { polars } if polars.contains("out of bounds") => {
            match case(point).and_then(|case| native(point, &case.working)) {
                Err(words) if words.contains("out of bounds") => Ok(()),
                Err(words) => Err(format!(
                    "Polars says an index is out of bounds, where its own method says {words}"
                )),
                // No method of Polars' own is asked of a form that is a literal, whose index the
                // grid of the literal indices tells by hand.
                Ok(None) => Ok(()),
                Ok(Some(_)) => Err(
                    "Polars says an index is out of bounds, where its own method gives the rows"
                        .to_owned(),
                ),
            }
        }
        _ => return judged,
    };
    match held_to_polars {
        Ok(()) => judged,
        Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
    }
}

// ---------------------------------------------------------------------------
// A select after each step, on the table the step gives

/// The calls a select after a step makes of a column: no call, one that every dtype takes, one that
/// reads the value, and one that only indices take.
fn selects() -> Choices<Option<&'static str>> {
    let mut axis = Choices::new("select").with("the column alone", None);
    for entry in ["Expr.is_null", "Expr.first", "Expr.max", "Expr.abs"] {
        axis = axis.with(entry, Some(entry));
    }
    axis.leave_out(
        "every other call",
        "the grids of the calls hold each on a column of every dtype; a select after a step reads \
         the dtype the step gives, which these four calls tell apart: one every dtype takes, one \
         that reads a value, one that reads the order of the values and one that only indices take",
    )
}

/// What a step is given of the column of a cell, to keep the table it has: its arguments.
fn keeping(entry: &'static str, held: &Column) -> Value {
    match entry {
        REMOVE => json!({ "predicates": many(vec![column("f")]) }),
        GATHER => json!({
            "indices": many(vec![integer(0), integer(2)]),
            "null_on_oob": { "boolean": true },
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
    then_verdicts().assert_agree(&known_then(), 1_000);
}

// ---------------------------------------------------------------------------
// What the walk and Polars say apart

/// The dtypes the tables have no class of, which the walk cannot class (issue 237), where a call
/// follows a column of one: the words of the calls the walk cannot tell the dtype before.
fn no_class_cannot_tell(calls: &'static [&'static str]) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        Pattern::new().one_of("column", NO_CLASS),
        "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell what a \
         call on one of them gives, where Polars allows the calls it can make of them (#237)",
    )
    .saying_one_of(calls)
}

/// The first row of a column, beside a predicate or in a condition: a count the data decide.
fn first_row_of_a_predicate() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().is("form", "the first row"),
        "the first row is one row on every table that has one, which Polars takes as the scalar \
         it is where it is a predicate, and the walk reads it as a count the data decide, which is \
         neither a scalar nor the table's rows, and refuses it as it does a filter's: stricter by \
         design (#232)",
    )
    .saying_one_of(&["rule values-meet-in-count", "cannot end in `filter"])
}

/// What Polars' `remove` and the walk say apart in a predicate.
fn known_remove_predicate() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new(),
            "Polars' `remove` is the filter turned over, `predicate.neq_missing(lit(true))`, which \
             compares a predicate of another dtype with a Boolean and takes it, where its \
             documentation gives a predicate that evaluates to a Boolean and a filter refuses any \
             other: the walk judges the predicate as a filter's, as its documentation reads: \
             stricter by design (a Polars bug candidate, #292), whatever the column, the form and \
             the engine of the cell are",
        )
        .saying("rule filter-predicate-is-boolean"),
        first_row_of_a_predicate(),
        no_class_cannot_tell(&[
            "the dtype of the expression before `Expr.first` is not known",
            "the dtype of the expression before `Expr.head` is not known",
        ]),
    ]);
    known
}

/// The classes `all_horizontal` casts to a Boolean when it combines the predicates of a remove, and
/// that are not a Boolean: the indices and the dtype Null, which Polars 2.2.0 casts on every table.
const CASTS_TO_BOOLEAN: [&str; 5] = ["Int8", "UInt8", "Float16", "Decimal(10, 2)", "Null"];

/// The forms of a predicate other than a numeric literal, which is of no class of a column.
const ALL_BUT_A_LITERAL_WITHOUT_DTYPE: [&str; 5] = [
    "a column",
    "a scalar",
    "the first row",
    "a literal",
    "a null of the dtype",
];

/// The forms of a predicate that read the column of the cell, a value of which reaches the cast.
const FORMS_THAT_READ_THE_COLUMN: [&str; 3] = ["a column", "a scalar", "the first row"];

/// The tables on which no value reaches the cast that `all_horizontal` makes.
const NO_VALUE_REACHES_THE_CAST: [&str; 2] = ["no rows", "every column all null"];

/// The classes of the grid that are no Boolean and that `all_horizontal` cannot cast to one.
fn uncastable_classes() -> Vec<String> {
    classes()
        .iter()
        .map(|(label, _)| label.to_string())
        .filter(|label| label != "Boolean" && !CASTS_TO_BOOLEAN.contains(&label.as_str()))
        .collect()
}

/// What Polars' `remove` and the walk say apart in a predicate of any class beside a Boolean
/// column.
fn known_remove_pair() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", CASTS_TO_BOOLEAN)
                .one_of("form", ALL_BUT_A_LITERAL_WITHOUT_DTYPE),
            "Polars combines several predicates of a remove with `all_horizontal`, which casts a \
             predicate of an integer, a float, a decimal or the dtype Null to a Boolean, where a \
             filter refuses any that is not a Boolean: the walk judges each predicate as a \
             filter's, as the documentation of `remove` reads: stricter by design (a Polars bug \
             candidate, #292)",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("form", "a numeric literal"),
            "Polars combines several predicates of a remove with `all_horizontal`, which casts a \
             numeric literal to a Boolean, whatever the class of the column of the cell, where a \
             filter refuses any predicate that is not a Boolean: the walk judges each predicate as \
             a filter's, as the documentation of `remove` reads: stricter by design (a Polars bug \
             candidate, #292)",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "column",
                    uncastable_classes()
                        .into_iter()
                        .filter(|label| label != "String"),
                )
                .is("form", "a null of the dtype"),
            "Polars combines several predicates of a remove with `all_horizontal`, whose cast of a \
             null of a class it cannot cast, such as a date, a binary or a list, holds no value to \
             refuse, so it runs the step on every table, where a filter refuses any predicate that \
             is not a Boolean: the walk judges each predicate as a filter's, as the documentation \
             of `remove` reads: stricter by design (a Polars bug candidate, #292)",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .is("form", "a null of the dtype")
                .one_of("table", NO_VALUE_REACHES_THE_CAST),
            "Polars combines several predicates of a remove with `all_horizontal`, which refuses a \
             null of the dtype of a string at the cast on a table of three rows, as it does a \
             string, and skips the cast where no value reaches it, as in a table of no rows and in \
             one of nulls, where it runs the step; a filter refuses any predicate that is not a \
             Boolean: the walk judges each predicate as a filter's, as the documentation of \
             `remove` reads: stricter by design (a Polars bug candidate, #292)",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", uncastable_classes())
                .one_of("form", FORMS_THAT_READ_THE_COLUMN)
                .one_of("table", NO_VALUE_REACHES_THE_CAST),
            "Polars combines several predicates of a remove with `all_horizontal`, which refuses a \
             predicate of another class, such as a string, a date or a list, at the cast where a \
             value reaches it and skips the cast where no value does, as in a table of no rows and \
             in one of nulls, where it runs the step; a filter refuses any predicate that is not a \
             Boolean: the walk judges each predicate as a filter's, as the documentation of \
             `remove` reads: stricter by design (a Polars bug candidate, #292)",
        )
        .saying("rule filter-predicate-is-boolean"),
        first_row_of_a_predicate(),
        no_class_cannot_tell(&[
            "the dtype of the expression before `Expr.first` is not known",
            "the dtype of the expression before `Expr.head` is not known",
        ]),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("column", NO_CLASS)
                .one_of("table", NO_VALUE_REACHES_THE_CAST),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
             whether a predicate that is a column of one of them is a Boolean, where Polars casts \
             it to one on a table of no rows and on one of nulls (#237)",
        )
        .saying("the dtype of the root of the expression is not known"),
    ]);
    known
}

/// What the walk leaves of the value of a keyword constraint.
fn known_remove_constraint() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk judges the value of a keyword constraint in no context, as it does a \
             filter's, though in its plan Polars makes it the other side of an equality with the \
             column (#179), whatever the column, the form and the engine of the cell are",
        )
        .saying("the context of the expression is not known"),
    );
    known
}

/// An index out of bounds of the table, which the data decide.
fn out_of_bounds() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().one_of("null_on_oob", ["unset", "false"]),
        "an index out of bounds of the table is refused where `null_on_oob` is not true, which the \
         data decide: where the grid gives the indices, it tells by hand that they are out of \
         bounds of the table it runs on, which has three rows or no rows, and where it gives a \
         column Polars' own method of the same indices says so",
    )
    .saying("gather indices are out of bounds")
}

/// What Polars' `gather` and the walk say apart in the rows taken of a column of every class: an
/// index out of bounds, which the data decide.
fn known_rows_taken() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "rows",
                [
                    "indices in the rows",
                    "a negative index",
                    "an index past the rows, null_on_oob false",
                ],
            ),
            "an index out of bounds of the table is refused where `null_on_oob` is not true, which \
             the data decide: the indices are in the rows of a table of three rows and out of \
             bounds of one of no rows, and the grid tells by hand that they are out of bounds of \
             the table it runs on",
        )
        .saying("gather indices are out of bounds"),
    );
    known
}

/// What Polars' `gather` and the walk say apart in the indices of every class.
fn known_gather_class() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        out_of_bounds(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("column", NO_CLASS),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
             that indices of one of them are no integer, which Polars refuses (#237)",
        )
        .saying("`gather` indices must have integer dtype"),
    ]);
    known
}

/// What Polars' `gather` and the walk say apart in the literal indices and in an expression of
/// them.
fn known_gather_indices() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(out_of_bounds());
    known
}

/// What the sequential steps and the walk say apart in one item.
fn known_seq_item() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        no_class_cannot_tell(&[
            "the dtype of the expression before `Expr.first` is not known",
            "the dtype of the expression before `Expr.head` is not known",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("step", "with_columns_seq")
                .is("form", "the first row"),
            "the first row is one row on every table that has one, which Polars broadcasts to the \
             rows of the table as it does a scalar, and the walk reads it as a count the data \
             decide, which is neither a scalar nor the table's rows, and refuses it as a column \
             `with_columns` adds, which has as many values as the table has rows: stricter by \
             design (#232)",
        )
        .saying("rule values-meet-in-count"),
    ]);
    known
}

/// What the sequential steps and the walk say apart in several items.
fn known_seq_several() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("items", "a scalar beside a column"),
            "the first row is one row on every table that has one, which Polars broadcasts as the \
             scalar it is, and the walk reads it as a count the data decide, which is neither a \
             scalar nor the table's rows, and refuses it beside a column: stricter by design (#232)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("table", "no rows").one_of(
                "items",
                [
                    "two values beside a column",
                    "two values beside a sum",
                    "two values of a column",
                    "two values of two columns",
                ],
            ),
            "the first two values of a column are as many as the rows of a table of no rows, which \
             is zero, so Polars combines them with the rows there, and the walk reads two values as a \
             count the data decide, which is neither a scalar nor the table's rows: the sample's \
             rows by chance (#232)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "items",
                [
                    "a column twice",
                    "a named item and the column it is named as",
                    "two named items of one name",
                ],
            ),
            "the walk does not refuse two outputs of one name in a step, as it does not in the step \
             that is not sequential (#161)",
        )
        .saying_one_of(&["duplicate output name", "is duplicate"]),
    ]);
    known
}

/// What a select after a step and the walk say apart.
fn known_then() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.push(no_class_cannot_tell(&[
        "the dtype of the expression before `Expr.first` is not known",
        "the dtype of the expression before `Expr.is_null` is not known",
        "the dtype of the expression before `Expr.max` is not known",
    ]));
    known
}
