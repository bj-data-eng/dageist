//! The grids of this file hold to Polars what the walk says a cast to a `List` gives, and of the
//! calls that follow it. A call after a cast is judged of the dtype that the walk says, so Polars
//! must plan that dtype and give rows of it: each cell compares both, in Polars' in-memory and
//! streaming engines. Polars executes each step, on rows, through the panic guard, so that a panic
//! is the outcome of its cell.
//!
//! What the first grid crosses: a `List` and an `Array` column of each inner class of the world; a
//! cast to a `List` of the inner dtypes of [`INNER`]; and a call after it that tells the inner
//! classes apart, or none.
//!
//! What the second grid crosses: the same columns and casts, and two such casts of the column
//! beside each other, by each call that puts two values in one dtype or adds them.
//!
//! What the third grid crosses: a column of each other class of the world, and the same casts,
//! with no call after them.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind as Cell, Outcome, Question, exact_end_dtype_difference, rows_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::Engine;
use serde_json::{Value, json};

/// Inner dtypes that a document can name, each by its word: each dtype with no parameter, and
/// one or two of each with parameters, of the many that their time units, time zones, categories
/// and inner dtypes make.
const INNER: [(&str, &str); 26] = [
    ("Int8", "Int8"),
    ("Int16", "Int16"),
    ("Int32", "Int32"),
    ("Int64", "Int64"),
    ("Int128", "Int128"),
    ("UInt8", "UInt8"),
    ("UInt16", "UInt16"),
    ("UInt32", "UInt32"),
    ("UInt64", "UInt64"),
    ("UInt128", "UInt128"),
    ("Float16", "Float16"),
    ("Float32", "Float32"),
    ("Float64", "Float64"),
    ("String", "String"),
    ("Binary", "Binary"),
    ("Boolean", "Boolean"),
    ("Date", "Date"),
    ("Time", "Time"),
    ("Datetime(ms)", "Datetime(time_unit='ms', time_zone=None)"),
    (
        "Datetime(us, UTC)",
        "Datetime(time_unit='us', time_zone='UTC')",
    ),
    ("Duration(ns)", "Duration(time_unit='ns')"),
    ("Null", "Null"),
    ("Categorical", "Categorical"),
    ("Enum", "Enum(categories=['a', 'b'])"),
    ("List(Int64)", "List(Int64)"),
    ("List(Enum)", "List(Enum(categories=['a', 'b']))"),
];

/// The axis of [`INNER`].
fn inner_dtypes() -> Choices<&'static str> {
    Choices::of("inner", INNER).leave_out(
        "List(Null)",
        "a cast to a `List` of `List(Null)` takes a list of lists, and no column of the world is \
         one: `document::lists` holds it",
    )
}

/// Polars' engines, each of which every cell asks.
const ENGINES: [(&str, Engine); 2] = [
    ("in memory", Engine::InMemory),
    ("streaming", Engine::Streaming),
];

/// The `List` and `Array` columns of the world, one of each class, or the columns of the other
/// classes.
fn columns(nested: bool) -> Choices<Column> {
    World::get().classes("column").keep_unless(|_, column| {
        let is_a_list = matches!(
            column.class,
            Some(Representative::List(_) | Representative::Array(_))
        );
        (is_a_list != nested).then(|| {
            if nested {
                "no `List` and no `Array`, which the third grid crosses".to_owned()
            } else {
                "a `List` or an `Array`, which the other grids cross".to_owned()
            }
        })
    })
}

/// A call that follows a cast, or is given two.
#[derive(Debug, Clone, Copy)]
enum Then {
    Nothing,
    AddNull,
    Sum,
    Join,
    Year,
    Not,
    Add,
    FillNull,
    When,
    Concat,
    FirstSum,
}

const ONE: [(&str, Then); 7] = [
    ("no call", Then::Nothing),
    ("add a null", Then::AddNull),
    ("list.sum", Then::Sum),
    ("list.join", Then::Join),
    ("the year of each element", Then::Year),
    ("not of each element", Then::Not),
    ("list.first, then sum", Then::FirstSum),
];

const TWO: [(&str, Then); 4] = [
    ("add", Then::Add),
    ("fill_null", Then::FillNull),
    ("when and otherwise", Then::When),
    ("list.concat", Then::Concat),
];

#[derive(Default)]
struct Point {
    column: Option<Column>,
    inner: Option<&'static str>,
    then: Option<Then>,
    engine: Option<Engine>,
}

fn case(point: &Point) -> Result<Case, String> {
    let column = point.column.as_ref().ok_or("no column")?;
    let word = format!("List({})", point.inner.ok_or("no inner dtype")?);
    let cast = || doc::call("Expr.cast", json!({ "dtype": doc::dtype(&word) }));
    let held = || doc::column_then(&column.name, vec![cast()]);
    let body = |inner: Value| {
        doc::call(
            "Expr.list.eval",
            json!({ "expr": doc::then(doc::element(), [inner]) }),
        )
    };
    let after = |calls: Vec<Value>| doc::then(held(), calls);
    let expression = match point.then.ok_or("no call")? {
        Then::Nothing => held(),
        Then::AddNull => after(vec![doc::call(
            "Expr.add",
            json!({ "other": doc::expression_from(
                doc::call("polars.lit", json!({ "value": { "boolean": null } })),
                Vec::new(),
            ) }),
        )]),
        Then::Sum => after(vec![doc::call("Expr.list.sum", json!({}))]),
        Then::Join => after(vec![doc::call(
            "Expr.list.join",
            json!({ "separator": doc::string_literal(",") }),
        )]),
        Then::FirstSum => after(vec![
            doc::call("Expr.list.first", json!({})),
            doc::call("Expr.sum", json!({})),
        ]),
        Then::Year => after(vec![body(doc::call("Expr.dt.year", json!({})))]),
        Then::Not => after(vec![body(doc::call("Expr.not_", json!({})))]),
        Then::Add => after(vec![doc::call("Expr.add", json!({ "other": held() }))]),
        Then::FillNull => after(vec![doc::call(
            "Expr.fill_null",
            json!({ "value": held() }),
        )]),
        Then::When => doc::expression_from(
            doc::call(
                "polars.when",
                json!({ "predicates": doc::many(vec![doc::column("f")]) }),
            ),
            vec![
                doc::call("When.then", json!({ "statement": held() })),
                doc::call("Then.otherwise", json!({ "statement": held() })),
            ],
        ),
        Then::Concat => after(vec![doc::call(
            "Expr.list.concat",
            json!({ "other": doc::many(vec![held()]) }),
        )]),
    };
    contexts::at(
        Context::step(Outer::Select),
        expression,
        World::get().of(&[&column.label]),
    )
}

/// The outcome of the cell: that of the step on the rows; that the dtype differs where the rows
/// of the step hold another dtype than it plans, which is both refusing where the walk refuses the
/// step; and that the dtype differs where the walk says of the expression another dtype in full
/// than Polars resolves.
fn judged(point: &Point) -> Judged<Outcome> {
    let engine = point.engine.expect("an engine");
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|words| words.contains("not known"))
        .on(engine);
    let judged = question.judge(case(point));
    let walk_refuses = matches!(judged.outcome(), Outcome::WalkRefusesOnly { .. });
    if !walk_refuses
        && !matches!(
            judged.outcome(),
            Outcome::BothAllow | Outcome::CannotTellPolarsAllows { .. }
        )
    {
        return judged;
    }
    let Ok(case) = case(point) else { return judged };
    if let Some(words) = rows_dtype_difference(&case, engine) {
        let outcome = if walk_refuses {
            Outcome::BothRefuse
        } else {
            Outcome::DtypeDiffers(words)
        };
        return Judged::new(outcome).decided_by("the dtypes");
    }
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match exact_end_dtype_difference(&case) {
        Some(difference) => Judged::new(Outcome::DtypeDiffers(difference)),
        None => judged,
    }
}

fn grid(
    name: &'static str,
    columns: Choices<Column>,
    calls: &[(&'static str, Then)],
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(columns, |point, column| {
            point.column = Some(column.clone());
        })
        .axis(inner_dtypes(), |point, inner| {
            point.inner = Some(*inner);
        })
        .axis(Choices::of("then", calls.iter().copied()), |point, then| {
            point.then = Some(*then);
        })
        .axis(Choices::of("engine", ENGINES), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(judged)
}

#[test]
fn a_cast_to_a_list_and_the_call_after_it_are_what_polars_says() {
    grid("list-casts", columns(true), &ONE).assert_agree(&known_of_one(), 1);
}

#[test]
fn two_casts_to_a_list_beside_each_other_are_what_polars_says() {
    grid("list-casts-beside", columns(true), &TWO).assert_agree(&known_of_two(), 1);
}

#[test]
fn a_cast_of_a_value_of_another_class_to_a_list_is_what_polars_says() {
    let none = [("no call", Then::Nothing)];
    grid("casts-of-other-classes-to-a-list", columns(false), &none)
        .assert_agree(&known_of_others(), 1);
}

fn known_of_one() -> Vec<Known<Cell>> {
    Vec::new()
}

fn known_of_two() -> Vec<Known<Cell>> {
    Vec::new()
}

fn known_of_others() -> Vec<Known<Cell>> {
    Vec::new()
}
