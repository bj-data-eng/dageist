//! The grids of this file hold to Polars what the walk says a cast to a `List` gives, and of the
//! calls that follow it, and what the walk and a run do with a cast of a `Struct`. A call after a
//! cast is judged of the dtype that the walk says, so Polars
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
//! Where the walk does not say the dtype of arithmetic on a `Struct`, a run of the step judges the
//! cast: the cell asks it.
//!
//! What the fifth grid crosses: the places where a cast of arithmetic on a `Struct` stands, in
//! which a run looks up the dtype of the value cast, and a few dtypes. Each cell holds what a run
//! of the step does to the rows that Polars gives: a step whose rows hold another dtype than
//! Polars plans is refused, and a step whose rows hold the planned dtype runs.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_editor::document::Outcome as RunOutcome;
use dageist_engine_contract::{Inputs, RefusalSource, RunCause, StepRows};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind as Cell, Outcome, Question, exact_end_dtype_difference,
    rows_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use dageist_polars_fuzz::{fixture_engine, panics, with_engine};
use polars::prelude::{
    Column as PolarsColumn, DataFrame, Engine, IntoLazy, IntoSeries, ListChunked, NamedFrom,
    Series, StructChunked,
};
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

/// What a run of the step of a case on its rows does.
enum Ran {
    /// The run refuses the step, by the rule that `rule` names, or with an error of Polars.
    Refused {
        rule: Option<&'static str>,
        words: String,
    },
    Takes,
    Panics(String),
}

fn ran(case: &Case) -> Ran {
    // The one input that a case connects is the table of the columns of a pivot.
    let mut inputs = Inputs::new();
    let connected = fixture_engine().frame_from_lazy(on_d().lazy());
    if let Err(error) = inputs.add_frame("on_d", "Values of d", &connected) {
        return Ran::Panics(error.to_string());
    }
    let report = panics::watch(|| {
        with_engine(|context| {
            case.document.run_on(
                &inputs,
                &fixture_engine().working_rows_from_native(case.working.clone()),
                context,
            )
        })
    });
    let report = match report {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => {
            return Ran::Refused {
                rule: None,
                words: error.to_string(),
            };
        }
        Err(panic) => return Ran::Panics(panic.to_string()),
    };
    let step = &report.steps()[0];
    if let RunOutcome::Refused(refused) = step.outcome() {
        let rule = match refused.cause() {
            RunCause::NotAllowed(said) => match said.source() {
                RefusalSource::Rule(rule) => Some(rule.name()),
                _ => None,
            },
            _ => None,
        };
        return Ran::Refused {
            rule,
            words: refused.to_string(),
        };
    }
    match step.rows() {
        StepRows::Failed(error) => Ran::Refused {
            rule: None,
            words: error.to_string(),
        },
        _ => Ran::Takes,
    }
}

/// [`judged_of`] a `Struct` cast. The walk does not say the dtype of arithmetic on a `Struct`:
/// where the rows of such a value cast differ from its schema and a run refuses the cast by the
/// rule, both refuse the cell. The walk judges every other value.
fn judged_struct(point: &StructPoint) -> Judged<Outcome> {
    let engine = point.engine.expect("an engine");
    let judged = judged_of(|| struct_case(point), engine);
    if !matches!(point.value, Some(Struct::Sum | Struct::RepeatedSum))
        || !matches!(judged.outcome(), Outcome::DtypeDiffers(_))
    {
        return judged;
    }
    match struct_case(point).as_ref().map(ran) {
        Ok(Ran::Refused {
            rule: Some("cast-gives-the-named-dtype"),
            ..
        }) => Judged::new(Outcome::BothRefuse).decided_by("the run"),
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

/// A place where a cast of a `Struct` stands.
#[derive(Debug, Clone, Copy)]
enum Place {
    All,
    Pattern,
    Named,
    Dynamic,
    Rolling,
    Having,
    StructKey,
    KeyOfAnotherName,
    Keep,
    Coalesce,
    SumHorizontal,
    ConcatList,
    Repeat,
    ListBody,
    ListBodyOfTwo,
    StructBody,
    StructBodyOfTwo,
    Pivot,
    PivotKeep,
    PivotByName,
    NamedKey,
}

/// The two places of a key that `all` does not take hold no cell of another dtype: they are the
/// correct side.
const PLACES: [(&str, Place); 21] = [
    ("agg of all", Place::All),
    ("agg of a pattern", Place::Pattern),
    ("agg of a named column", Place::Named),
    ("group_by_dynamic, agg of all", Place::Dynamic),
    ("rolling, agg of all", Place::Rolling),
    ("having of all", Place::Having),
    (
        "agg of all beside a Struct key, no arithmetic",
        Place::StructKey,
    ),
    (
        "agg of all after a key named as the Struct",
        Place::KeyOfAnotherName,
    ),
    ("two columns of one name, name.keep", Place::Keep),
    ("two columns of one name in coalesce", Place::Coalesce),
    (
        "two columns of one name in sum_horizontal",
        Place::SumHorizontal,
    ),
    ("two columns of one name in concat_list", Place::ConcatList),
    ("two columns of one name in repeat", Place::Repeat),
    ("a list body that reads the Struct", Place::ListBody),
    (
        "a list body of two columns of one name",
        Place::ListBodyOfTwo,
    ),
    ("a struct body that reads two columns", Place::StructBody),
    (
        "a struct body of two columns of one name",
        Place::StructBodyOfTwo,
    ),
    ("a pivot aggregate", Place::Pivot),
    ("a pivot aggregate after name.keep", Place::PivotKeep),
    (
        "a pivot aggregate that reads a field by the name of the values",
        Place::PivotByName,
    ),
    ("agg of the Struct key by its name", Place::NamedKey),
];

/// The dtypes of the casts that the places are crossed with.
const PLACED: [(&str, &str); 3] = [
    ("Int64", "Int64"),
    ("Float64", "Float64"),
    ("String", "String"),
];

#[derive(Default, Clone, Copy)]
struct PlacePoint {
    place: Option<Place>,
    dtype: Option<&'static str>,
    engine: Option<Engine>,
}

/// The columns `names` of the table of the places: a group key, integers, two `Struct` columns of
/// one integer field and a list of integers.
fn placed_columns(names: &[&str]) -> DataFrame {
    let structs = |name: &str, values: [i64; 3]| -> PolarsColumn {
        StructChunked::from_series(name.into(), 3, [Series::new("a".into(), values)].iter())
            .expect("a struct of one field")
            .into_series()
            .into()
    };
    let column = |name: &str| -> PolarsColumn {
        match name {
            "d" => Series::new("d".into(), ["x", "x", "y"]).into(),
            "i" | "t" => Series::new(name.into(), [1_i64, 2, 3]).into(),
            "s" => structs("s", [1, 2, 3]),
            "r" => structs("r", [4, 5, 6]),
            _ => ListChunked::from_iter(
                [1_i64, 2, 3].map(|value| Some(Series::new("".into(), [value]))),
            )
            .into_series()
            .with_name(name.into())
            .into(),
        }
    };
    DataFrame::new(3, names.iter().map(|name| column(name)).collect())
        .expect("columns of three rows")
}

/// The values of the group key that a pivot takes as its columns, connected as `on_d`.
fn on_d() -> DataFrame {
    DataFrame::new(2, vec![Series::new("d".into(), ["x", "y"]).into()]).expect("a column")
}

fn place_case(point: &PlacePoint) -> Result<Case, String> {
    let word = point.dtype.ok_or("no dtype")?;
    let cast = || doc::call("Expr.cast", json!({ "dtype": doc::dtype(word) }));
    let one = || doc::call("Expr.add", json!({ "other": doc::integer_literal(1) }));
    let added = |root: Value| doc::expression_from(root, vec![one(), cast()]);
    let all = || doc::call("polars.all", json!({}));
    let named = |names: &[&str]| doc::call("polars.col", json!({ "name": { "columns": names } }));
    // Two columns under one name, which a later call or a call that takes them names or joins.
    let two = |calls: Vec<Value>| {
        let mut methods = vec![doc::call(
            "Expr.alias",
            json!({ "name": { "string": "x" } }),
        )];
        methods.extend(calls);
        doc::expression_from(named(&["s", "r"]), methods)
    };
    let cast_two = || two(vec![one(), cast()]);
    let function = |entry: &str, arguments: Value| {
        doc::expression_from(doc::call(entry, arguments), Vec::new())
    };
    let coalesced = || function("polars.coalesce", json!({ "exprs": cast_two() }));
    let agg = |expression: Value| {
        doc::call(
            "LazyGroupBy.agg",
            json!({ "aggs": doc::many(vec![expression]) }),
        )
    };
    let grouped = |key: Value, then: Vec<Value>, columns: &[&str]| {
        Case::of_grouping(
            json!({ "by": doc::many(vec![key]) }),
            then,
            placed_columns(columns),
            Connections::new(),
        )
    };
    let windows = |entry: &str, mut arguments: Value, length: &str| {
        arguments["index_column"] = json!({ "columns": ["t"] });
        arguments[length] = json!({ "duration": "2i" });
        Case::of_windows(
            entry,
            arguments,
            vec![agg(added(all()))],
            placed_columns(&["t", "s"]),
            Connections::new(),
        )
    };
    let select = |expression: Value| {
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": doc::many(vec![expression]) }),
            placed_columns(&["s", "r", "l"]),
            Connections::new(),
        )
    };
    let in_the_list = |expression: Value| {
        doc::column_then(
            "l",
            vec![doc::call("Expr.list.eval", json!({ "expr": expression }))],
        )
    };
    let in_the_struct = |expression: Value| {
        doc::column_then(
            "s",
            vec![doc::call(
                "Expr.struct.with_fields",
                json!({ "exprs": doc::many(vec![expression]) }),
            )],
        )
    };
    let pivoted = |aggregate: Value| {
        Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["d"] },
                "on_columns": { "table": "on_d" },
                "index": { "columns": ["i"] },
                "values": { "columns": ["s"] },
                "aggregate_function": aggregate,
            }),
            placed_columns(&["d", "i", "s"]),
            Connections::new().table("on_d", on_d()),
        )
    };
    let pivot = |mut methods: Vec<Value>| {
        methods.extend([one(), cast(), doc::call("Expr.first", json!({}))]);
        pivoted(doc::expression_from(
            doc::call("polars.element", json!({})),
            methods,
        ))
    };
    match point.place.ok_or("no place")? {
        Place::All => grouped(doc::column("d"), vec![agg(added(all()))], &["d", "s", "i"]),
        Place::Pattern => grouped(
            doc::column("d"),
            vec![agg(added(named(&["^s$"])))],
            &["d", "s", "i"],
        ),
        Place::Named => grouped(
            doc::column("d"),
            vec![agg(added(named(&["s"])))],
            &["d", "s"],
        ),
        Place::Dynamic => windows("LazyFrame.group_by_dynamic", json!({}), "every"),
        Place::Rolling => windows("LazyFrame.rolling", json!({}), "period"),
        Place::Having => {
            let predicate = doc::expression_from(
                all(),
                vec![
                    one(),
                    cast(),
                    doc::call("Expr.is_not_null", json!({})),
                    doc::call("Expr.all", json!({})),
                ],
            );
            grouped(
                doc::column("d"),
                vec![
                    doc::call(
                        "LazyGroupBy.having",
                        json!({ "predicates": doc::many(vec![predicate]) }),
                    ),
                    doc::call("LazyGroupBy.len", json!({})),
                ],
                &["d", "s"],
            )
        }
        Place::StructKey => grouped(
            doc::column("s"),
            vec![agg(doc::expression_from(all(), vec![cast()]))],
            &["s", "i"],
        ),
        Place::KeyOfAnotherName => grouped(
            doc::column_then(
                "i",
                vec![doc::call(
                    "Expr.alias",
                    json!({ "name": { "string": "s" } }),
                )],
            ),
            vec![agg(added(all()))],
            &["i", "s"],
        ),
        Place::Keep => select(two(vec![
            one(),
            cast(),
            doc::call("Expr.name.keep", json!({})),
        ])),
        Place::Coalesce => select(coalesced()),
        Place::SumHorizontal => select(function(
            "polars.sum_horizontal",
            json!({ "exprs": doc::many(vec![cast_two()]) }),
        )),
        Place::ConcatList => select(function(
            "polars.concat_list",
            json!({ "exprs": cast_two() }),
        )),
        // `repeat` of two columns gives two of one name, which `coalesce` takes.
        Place::Repeat => select(function(
            "polars.coalesce",
            json!({ "exprs": function(
                "polars.repeat",
                json!({
                    "value": two(vec![one(), doc::call("Expr.first", json!({}))]),
                    "n": doc::integer_literal(2),
                    "dtype": doc::dtype(word),
                }),
            ) }),
        )),
        Place::ListBody => select(in_the_list(added(named(&["s"])))),
        Place::ListBodyOfTwo => select(in_the_list(coalesced())),
        Place::StructBody => select(in_the_struct(added(named(&["s", "r"])))),
        Place::StructBodyOfTwo => select(in_the_struct(coalesced())),
        Place::Pivot => pivot(Vec::new()),
        Place::PivotKeep => pivot(vec![doc::call("Expr.name.keep", json!({}))]),
        // `struct` names its field as the values are named, which `field` reads.
        Place::PivotByName => {
            let element = doc::expression_from(doc::call("polars.element", json!({})), Vec::new());
            let of_the_values = doc::expression_from(
                doc::call(
                    "polars.struct",
                    json!({ "exprs": doc::many(vec![element]) }),
                ),
                vec![
                    doc::call("Expr.struct.field", json!({ "name": { "field": "s" } })),
                    one(),
                    cast(),
                    doc::call("Expr.first", json!({})),
                ],
            );
            pivoted(of_the_values)
        }
        Place::NamedKey => grouped(
            doc::column("s"),
            vec![agg(doc::expression_from(
                doc::column_call("s"),
                vec![
                    one(),
                    cast(),
                    doc::call("Expr.alias", json!({ "name": { "string": "x" } })),
                ],
            ))],
            &["s", "i"],
        ),
    }
}

/// The outcome of a place: what a run of the step does, against the rows that Polars gives of it.
/// The two agree where the run refuses a step that Polars refuses or whose rows hold another
/// dtype than it plans, and takes a step whose rows hold the planned dtype.
fn judged_place(point: &PlacePoint) -> Judged<Outcome> {
    let engine = point.engine.expect("an engine");
    let question = Question::any_refusal().at(Depth::Execution).on(engine);
    let judged = question.judge(place_case(point));
    let (accepts, panicked) = match judged.outcome() {
        Outcome::BothAllow
        | Outcome::CannotTellPolarsAllows { .. }
        | Outcome::WalkRefusesOnly { .. }
        | Outcome::DtypeDiffers(_) => (true, None),
        Outcome::BothRefuse
        | Outcome::CannotTellPolarsRefuses
        | Outcome::PolarsRefusesOnly { .. } => (false, None),
        Outcome::PolarsPanicked(words) => (false, Some(words.clone())),
        _ => return judged,
    };
    let Ok(case) = place_case(point) else {
        return judged;
    };
    // The rows of a step that ends a `having` hold no value of its predicate. Polars casts there
    // as in an aggregate, so the rows of the aggregate say what dtype the predicate holds.
    let shown = match point.place {
        Some(Place::Having) => place_case(&PlacePoint {
            place: Some(Place::All),
            ..*point
        })
        .ok(),
        _ => None,
    };
    let difference = rows_dtype_difference(shown.as_ref().unwrap_or(&case), engine);
    let outcome = match ran(&case) {
        Ran::Refused { .. } if !accepts || difference.is_some() => Outcome::BothRefuse,
        Ran::Refused { words, .. } => Outcome::WalkRefusesOnly { walk: words },
        Ran::Panics(words) => Outcome::PolarsPanicked(words),
        Ran::Takes => match (accepts, panicked, difference) {
            (true, _, Some(difference)) => Outcome::DtypeDiffers(difference),
            (true, _, None) => Outcome::BothAllow,
            (false, Some(words), _) => Outcome::PolarsPanicked(words),
            (false, None, _) => Outcome::PolarsRefusesOnly {
                polars: "Polars refuses the step that the run takes".to_owned(),
            },
        },
    };
    Judged::new(outcome).decided_by("the run")
}

#[test]
fn a_cast_of_a_struct_is_judged_where_it_stands() {
    let dtypes = Choices::of("dtype", PLACED).leave_out(
        "every other dtype",
        "`casts-of-a-struct` crosses each dtype with no parts, and the other grids each `List`: a \
         place changes what a run looks up, and not what the rule says of a dtype",
    );
    Grid::<PlacePoint>::new("casts-of-a-struct-where-it-stands")
        .axis(
            Choices::of("place", PLACES).leave_out(
                "`Struct` columns of other fields",
                "the columns of the places hold one integer field, which arithmetic takes",
            ),
            |point, place| {
                point.place = Some(*place);
            },
        )
        .axis(dtypes, |point, dtype| {
            point.dtype = Some(*dtype);
        })
        .axis(Choices::of("engine", ENGINES), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(judged_place)
        .assert_agree(&known_of_places(), 1);
}

fn known_of_places() -> Vec<Known<Cell>> {
    Vec::new()
}
