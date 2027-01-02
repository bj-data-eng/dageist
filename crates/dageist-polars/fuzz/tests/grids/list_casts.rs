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
//!
//! What the fourth grid crosses: a `Struct` value, whose class the walk knows or does not know,
//! that `cast`, `replace_strict` or `repeat` casts, and each dtype of [`INNER`] that has no parts.
//! Where the walk does not judge the cast, a run of the step does: the cell asks it.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_editor::document::Outcome as RunOutcome;
use dageist_engine_contract::{Inputs, RefusalSource, RunCause};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind as Cell, Outcome, Question, exact_end_dtype_difference, rows_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use dageist_polars_fuzz::{fixture_engine, panics, with_engine};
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
    judged_of(|| case(point), point.engine.expect("an engine"))
}

/// [`judged`], of the case that `case` builds, in `engine`.
fn judged_of(case: impl Fn() -> Result<Case, String>, engine: Engine) -> Judged<Outcome> {
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|words| words.contains("not known"))
        .on(engine);
    let judged = question.judge(case());
    let walk_refuses = matches!(judged.outcome(), Outcome::WalkRefusesOnly { .. });
    if !walk_refuses
        && !matches!(
            judged.outcome(),
            Outcome::BothAllow | Outcome::CannotTellPolarsAllows { .. }
        )
    {
        return judged;
    }
    let Ok(case) = case() else { return judged };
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
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("inner", "Null")
                .is("then", "the year of each element"),
            "a cast to a `List` of `Null` keeps the values, so the rule refuses it whatever follows; \
             Polars reads the year of the dates kept, and gives the dtype that it plans: stricter \
             by design",
        )
        .saying("cast-gives-the-named-dtype"),
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("inner", "Duration(ns)")
                .one_of("then", ["list.sum", "list.first, then sum"]),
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

/// The columns of the other classes that Polars casts to a `List` of some dtypes only, by the
/// words that refuse the others.
const CAST_TO_SOME_LISTS: [&str; 22] = [
    "Binary",
    "Boolean",
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Decimal(10, 2)",
    "Duration(us)",
    "Float16",
    "Float32",
    "Float64",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "Int128",
    "String",
    "Time",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "UInt128",
];

fn known_of_others() -> Vec<Known<Cell>> {
    let refused = "Polars casts a value of these classes to a `List` of some dtypes only, and the \
                   walk judges a cast only where the option table holds a line of its dtype (#456)";
    vec![
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of("column", ["Categorical", "Enum"]),
            refused,
        )
        .saying("cannot cast categorical types"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of("column", CAST_TO_SOME_LISTS),
            refused,
        )
        .saying("casting from"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new()
                .is("column", "Null")
                .one_of("inner", ["List(Enum)", "List(Int64)"]),
            "a cast to a `List` of a `List` has no class, and the option table holds no line of \
             it, so the walk does not tell what follows it; Polars gives nulls (#456)",
        ),
    ]
}

/// A `Struct` value and how it is cast.
#[derive(Debug, Clone, Copy)]
enum Struct {
    Column,
    Made,
    Sum,
    New,
    Default,
    Repeated,
    RepeatedSum,
}

const STRUCTS: [(&str, Struct); 7] = [
    ("cast of a column", Struct::Column),
    ("cast of polars.struct", Struct::Made),
    ("cast of a struct plus one", Struct::Sum),
    ("new of replace_strict", Struct::New),
    ("default of replace_strict", Struct::Default),
    ("value of repeat", Struct::Repeated),
    ("value of repeat, a struct plus one", Struct::RepeatedSum),
];

#[derive(Default)]
struct StructPoint {
    value: Option<Struct>,
    dtype: Option<&'static str>,
    engine: Option<Engine>,
}

fn struct_case(point: &StructPoint) -> Result<Case, String> {
    let dtype = || doc::dtype(point.dtype.expect("a dtype"));
    let column = |class: Representative| World::get().column(class.name()).name.clone();
    let (structs, integers) = (
        column(Representative::Struct),
        column(Representative::Int64),
    );
    let cast = || doc::call("Expr.cast", json!({ "dtype": dtype() }));
    let made = || {
        doc::call(
            "polars.struct",
            json!({ "exprs": doc::many(vec![doc::column(&integers)]) }),
        )
    };
    let one = || doc::call("Expr.add", json!({ "other": doc::integer_literal(1) }));
    let first = || doc::call("Expr.first", json!({}));
    let replaced = |new: Value, default: Value| {
        doc::column_then(
            &integers,
            vec![doc::call(
                "Expr.replace_strict",
                json!({
                    "old": doc::integer_literal(1),
                    "new": new,
                    "default": default,
                    "return_dtype": dtype(),
                }),
            )],
        )
    };
    let repeated = |value: Value| {
        doc::expression_from(
            doc::call(
                "polars.repeat",
                json!({ "value": value, "n": doc::integer_literal(2), "dtype": dtype() }),
            ),
            Vec::new(),
        )
    };
    let expression = match point.value.ok_or("no value")? {
        Struct::Column => doc::column_then(&structs, vec![cast()]),
        Struct::Made => doc::expression_from(made(), vec![cast()]),
        Struct::Sum => doc::expression_from(made(), vec![one(), cast()]),
        Struct::New => replaced(
            doc::expression_from(made(), vec![first()]),
            doc::column(&integers),
        ),
        Struct::Default => replaced(
            doc::integer_literal(2),
            doc::expression_from(made(), vec![first()]),
        ),
        Struct::Repeated => repeated(doc::expression_from(made(), vec![first()])),
        Struct::RepeatedSum => repeated(doc::expression_from(made(), vec![one(), first()])),
    };
    contexts::at(
        Context::step(Outer::Select),
        expression,
        World::get().of(&[Representative::Struct.name(), Representative::Int64.name()]),
    )
}

/// Whether a run of the step of `case` on its rows refuses it by the rule of a cast.
fn the_run_refuses(case: &Case) -> bool {
    // The case connects no input.
    let inputs = Inputs::new();
    let report = panics::watch(|| {
        with_engine(|context| {
            case.document.run_on(
                &inputs,
                &fixture_engine().working_rows_from_native(case.working.clone()),
                context,
            )
        })
    });
    let Ok(Ok(report)) = report else { return false };
    matches!(
        report.steps()[0].outcome(),
        RunOutcome::Refused(refused) if matches!(
            refused.cause(),
            RunCause::NotAllowed(said)
                if matches!(
                    said.source(),
                    RefusalSource::Rule(rule) if rule.name() == "cast-gives-the-named-dtype"
                )
        )
    )
}

/// [`judged_of`] a `Struct` cast. The walk does not say the dtype of arithmetic on a `Struct`, and
/// does not judge `new` and `default` of two classes. Where the rows of such a step differ from
/// its schema and a run refuses the cast, both refuse the cell.
fn judged_struct(point: &StructPoint) -> Judged<Outcome> {
    let engine = point.engine.expect("an engine");
    let judged = judged_of(|| struct_case(point), engine);
    if !matches!(judged.outcome(), Outcome::DtypeDiffers(_)) {
        return judged;
    }
    match struct_case(point) {
        Ok(case) if the_run_refuses(&case) => {
            Judged::new(Outcome::BothRefuse).decided_by("the run")
        }
        _ => judged,
    }
}

#[test]
fn a_cast_of_a_struct_to_a_dtype_with_no_parts_is_what_polars_says() {
    let dtypes = Choices::of(
        "dtype",
        INNER
            .into_iter()
            .filter(|(_, word)| !word.starts_with("List(")),
    )
    .leave_out(
        "a `List`",
        "the other grids cross the casts to a `List`, of a `Struct` column too",
    );
    Grid::<StructPoint>::new("casts-of-a-struct")
        .axis(Choices::of("value", STRUCTS), |point, value| {
            point.value = Some(*value);
        })
        .axis(dtypes, |point, dtype| {
            point.dtype = Some(*dtype);
        })
        .axis(Choices::of("engine", ENGINES), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(judged_struct)
        .assert_agree(&known_of_structs(), 1);
}

fn known_of_structs() -> Vec<Known<Cell>> {
    vec![Known::new(
        Cell::CannotTellPolarsAllows,
        Pattern::new().is("dtype", "String").one_of(
            "value",
            [
                "new of replace_strict",
                "default of replace_strict",
                "value of repeat, a struct plus one",
            ],
        ),
        "the walk does not judge `new` and `default` of two classes, and says no dtype of \
         arithmetic on a `Struct`; Polars gives strings, which the rule takes",
    )]
}
