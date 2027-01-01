//! The grids of this file hold to Polars what the walk says a cast of a `List` or an `Array` to a
//! `List` gives, and of the calls that follow it. A cast gives the dtype that it names, whatever it
//! follows, so a call that follows one is judged of the inner dtype named. Polars executes each
//! step, on rows, through the panic guard, so that a panic is the outcome of its cell.
//!
//! What the first grid crosses: a `List` and an `Array` column of each inner class of the world; a
//! cast to a `List` of each inner dtype that a document can name; and a call after it that tells
//! the inner classes apart, or none.
//!
//! What the second grid crosses: the same columns and casts, and two such casts of the column
//! beside each other, by each call that puts two values in one dtype or adds them.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind as Cell, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use serde_json::{Value, json};

/// The inner dtypes that a document can name, each by its word.
const INNER: [(&str, &str); 25] = [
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
];

/// The `List` and `Array` columns of the world, one of each class.
fn columns() -> Choices<Column> {
    World::get()
        .classes("column")
        .keep_unless(|_, column| match column.class {
            Some(Representative::List(_) | Representative::Array(_)) => None,
            _ => Some("no `List` and no `Array`".to_owned()),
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
}

const ONE: [(&str, Then); 6] = [
    ("no call", Then::Nothing),
    ("add a null", Then::AddNull),
    ("list.sum", Then::Sum),
    ("list.join", Then::Join),
    ("the year of each element", Then::Year),
    ("not of each element", Then::Not),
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

/// The outcome of the cell: that of the step on the rows, and that the dtype differs where the walk
/// says of the expression another dtype in full than Polars resolves.
fn judged(point: &Point) -> Judged<Outcome> {
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|words| words.contains("not known"));
    let judged = question.judge(case(point));
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match case(point)
        .ok()
        .and_then(|case| exact_end_dtype_difference(&case))
    {
        Some(difference) => Judged::new(Outcome::DtypeDiffers(difference)),
        None => judged,
    }
}

fn grid(name: &'static str, calls: &[(&'static str, Then)]) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(Choices::of("inner", INNER), |point, inner| {
            point.inner = Some(*inner);
        })
        .axis(Choices::of("then", calls.iter().copied()), |point, then| {
            point.then = Some(*then);
        })
        .judge(judged)
}

#[test]
fn a_cast_to_a_list_and_the_call_after_it_are_what_polars_says() {
    grid("list-casts", &ONE).assert_agree(&known_of_one(), 1);
}

#[test]
fn two_casts_to_a_list_beside_each_other_are_what_polars_says() {
    grid("list-casts-beside", &TWO).assert_agree(&known_of_two(), 1);
}

/// The columns of categories.
const CATEGORIES: [&str; 4] = [
    "List(Categorical)",
    "List(Enum)",
    "Array(Categorical, 2)",
    "Array(Enum, 2)",
];

/// The columns whose inner dtype the tables do not measure a cast of.
const UNMEASURED_COLUMNS: [&str; 32] = [
    "List(Datetime(us, UTC))",
    "List(Decimal(10, 2))",
    "List(Duration(us))",
    "List(Float16)",
    "List(Float32)",
    "List(Int128)",
    "List(Int16)",
    "List(Int32)",
    "List(Int8)",
    "List(Null)",
    "List(Time)",
    "List(UInt128)",
    "List(UInt16)",
    "List(UInt32)",
    "List(UInt64)",
    "List(UInt8)",
    "Array(Datetime(us, UTC), 2)",
    "Array(Decimal(10, 2), 2)",
    "Array(Duration(us), 2)",
    "Array(Float16, 2)",
    "Array(Float32, 2)",
    "Array(Int128, 2)",
    "Array(Int16, 2)",
    "Array(Int32, 2)",
    "Array(Int8, 2)",
    "Array(Null, 2)",
    "Array(Time, 2)",
    "Array(UInt128, 2)",
    "Array(UInt16, 2)",
    "Array(UInt32, 2)",
    "Array(UInt64, 2)",
    "Array(UInt8, 2)",
];

/// The inner dtypes that the tables do not measure a method of a `List` on.
const UNMEASURED_INNERS: [&str; 15] = [
    "Int8",
    "Int16",
    "Int32",
    "Int128",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "UInt128",
    "Float16",
    "Float32",
    "Null",
    "Datetime(us, UTC)",
    "Time",
    "Duration(ns)",
];

/// The lines of the casts that Polars refuses and the walk takes, and of what the walk refuses of a
/// cast by design or by the values of the table: those that both grids share.
fn known_of_both() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of("column", CATEGORIES),
            "Polars casts no categories to a number, a temporal dtype, a Boolean or Binary, and \
             the walk judges a cast only where the option table holds a line of its dtype (#456)",
        )
        .saying("cannot cast categorical types"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of(
                "column",
                [
                    "List(String)",
                    "List(Binary)",
                    "List(Date)",
                    "List(Datetime(us))",
                    "Array(String, 2)",
                    "Array(Binary, 2)",
                    "Array(Date, 2)",
                    "Array(Datetime(us), 2)",
                ],
            ),
            "Polars casts no `String`, `Binary`, `Date` or `Datetime` to some dtypes, which the \
             walk judges only where the option table holds a line of the dtype (#456)",
        )
        .saying("casting from"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().is("inner", "Enum"),
            "a value that is no category of the `Enum` cast to, which Polars refuses at the rows: \
             decided by the data",
        )
        .saying("conversion from"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().one_of("column", UNMEASURED_COLUMNS),
            "the tables measure a method of a `List` or an `Array` on some inner dtypes, and the \
             rule refuses the cast on any other, as every method after a column of such a list: \
             stricter by design",
        )
        .saying("element-dtype-is-measured"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().one_of("inner", UNMEASURED_INNERS),
            "a cast gives the inner dtype that it names, and the rule refuses a method of a `List` \
             of a dtype that the tables do not measure it on, as after a column of such a list: \
             stricter by design",
        )
        .saying("element-dtype-is-measured"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "column",
                    [
                        "List(Struct(x: Int64, y: String))",
                        "Array(Struct(x: Int64, y: String), 2)",
                    ],
                )
                .is("inner", "Null"),
            "the rule takes a cast of a `List` or an `Array` of `Struct` to a `List` of `String` \
             only, where Polars casts each field; Polars takes this one: stricter by design",
        )
        .saying("nested-struct-casts-to-strings"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .one_of("column", ["List(String)", "Array(String, 2)"])
                .is("inner", "Int64"),
            "the tables measured the cast of a `String` to `Int64` on values that hold no integer, \
             and these hold integers only: decided by the data",
        )
        .saying("conversion from `str`"),
    ]
}

fn known_of_one() -> Vec<Known<Cell>> {
    let mut known = known_of_both();
    known.extend([
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().is("inner", "Null").is("then", "list.sum"),
            "Polars plans `List(Null)` for a cast to it and keeps the values, so that it refuses at \
             the rows what the walk judges of `Null` values (#456)",
        )
        .saying("`sum` operation not supported"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("inner", "Null")
                .is("then", "the year of each element"),
            "Polars plans `List(Null)` for a cast to it and keeps the values, so that it reads the \
             year of dates, which the tables refuse of `Null` values (#456)",
        )
        .saying("`year` operation not supported"),
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("inner", "Duration(ns)")
                .is("then", "list.sum"),
            "the walk follows no time unit of the elements of a `List`, and says the unit that the \
             tables measured for the sum of them (#425)",
        ),
    ]);
    known
}

fn known_of_two() -> Vec<Known<Cell>> {
    let mut known = known_of_both();
    known.push(Known::new(
        Cell::DtypeDiffers,
        Pattern::new()
            .one_of("inner", ["Datetime(ms)", "Duration(ns)"])
            .one_of("then", ["fill_null", "when and otherwise"]),
        "the walk follows no time unit of the elements of a `List`, and says the unit that the \
         tables measured for the supertype of two of them (#425)",
    ));
    known
}
