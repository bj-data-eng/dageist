//! The grids of this file hold `LazyFrame.select` on an empty table to Polars: the table of no
//! column and no row that `pl.LazyFrame()` gives, which a query that starts empty runs on. They
//! check that the walk and Polars both allow or both refuse the step of each cell, run its rows,
//! and compare the name and the dtype of each expression.
//!
//! The grids are named `empty-table-` and what follows. What they cross, each in the in-memory
//! and the streaming engine and in the one Polars picks:
//!
//! - `roots`: every function of the catalogue that makes an expression, and `pl.when`, with its
//!   needed arguments alone and with every expression parameter given, alone, beside a range of two
//!   values, with and without dtypes in its bounds, as the input of a window and as the key of one,
//!   and windowed over `len()` beside the range, where the count that the window gives shows;
//! - `aggregations`: the same roots before every method that aggregates;
//! - `following-steps`: each step of a table that takes no other table, on each table that Polars'
//!   own select gives from the empty table: one of three rows, one of scalars, one of no row and
//!   one of no column.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `polars.col`, which reads a column by its name;
//! - a step that takes another table, which the grids of its family cross on tables of every shape;
//! - the step that groups, which the grids of the calls on a group by cross;
//! - a quick run keeps one aggregation of each behaviour the tables measure.
//!
//! The literals given to a root are integers and dates, and the Boolean predicate of `pl.when`,
//! which has no dtype. The empty table changes no dtype, so the grids of each function cross its
//! dtypes on tables of columns. A bound or a count is crossed with and without an explicit dtype,
//! because the walk counts the values of an integer range or repeat only where the literals that
//! decide the count have none. Every other integer and each date has an explicit dtype: a date is
//! written with its dtype, and the grids of each function cross its literals without one. The
//! integers and the dates are at most 3, so that no range or repeat of a cell makes more than a
//! few values.

use dageist_catalog::{Applies, Entry, EntryKind, Kind as ParameterKind, Parameter};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{
    call, choice, column, columns, dtype, expression_from, many, string, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::Written;
use polars::prelude::{DataFrame, DataType, Engine, IntoLazy, int_range, len, lit};
use serde_json::{Map, Value, json};

/// The question of every grid of this file: every refusal answers, each cell runs its rows, and
/// the dtypes and names of the expressions are held.
fn question(engine: Engine) -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
        .holding_none()
        .on(engine)
}

/// What is given to the expression parameters of a root: to the needed ones alone or to all of
/// them, integers or dates, and each bound and count with an explicit dtype or without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    Needed,
    NeededWithoutDtype,
    Integers,
    IntegersWithoutDtype,
    Dates,
}

impl Given {
    /// The literal of the dtype: the first of two, or with `end` the second, which is larger, so
    /// that a range between the two has values.
    fn literal(self, end: bool) -> Value {
        use dageist_catalog::allowed::Representative as R;
        let class = match self {
            Self::Dates => R::Date,
            Self::Needed
            | Self::NeededWithoutDtype
            | Self::Integers
            | Self::IntegersWithoutDtype => R::Int64,
        };
        let word = DocumentDtype::new(class.example_dtype(), dageist_polars_fuzz::asked_policy())
            .expect("a document writes the dtype")
            .to_string();
        Written::Integer(if end { 3 } else { 1 }).expression(Some(&word))
    }

    /// The literal of a bound of a range, as [`literal`](Self::literal) gives it, or the same
    /// integer without a dtype.
    fn bound(self, end: bool) -> Value {
        match self {
            Self::NeededWithoutDtype | Self::IntegersWithoutDtype => {
                Written::Integer(if end { 3 } else { 1 }).expression(None)
            }
            Self::Needed | Self::Integers | Self::Dates => self.literal(end),
        }
    }

    /// The literal of a count, which is an integer where the other literals are dates.
    fn count(self, end: bool) -> Value {
        match self {
            Self::Dates => Self::Integers.literal(end),
            Self::Needed
            | Self::NeededWithoutDtype
            | Self::Integers
            | Self::IntegersWithoutDtype => self.bound(end),
        }
    }

    /// Whether only the parameters that a call needs are given.
    fn needed_alone(self) -> bool {
        matches!(self, Self::Needed | Self::NeededWithoutDtype)
    }
}

/// Whether the expression of `parameter` is a count of values.
fn is_a_count(parameter: &Parameter) -> bool {
    parameter.role().is_a_count() || matches!(parameter.name(), "n" | "num_samples")
}

fn givens() -> Choices<Given> {
    Choices::of(
        "arguments",
        [
            ("the needed ones, integers", Given::Needed),
            (
                "the needed ones, bounds and counts without a dtype",
                Given::NeededWithoutDtype,
            ),
            ("integers", Given::Integers),
            (
                "integers, bounds and counts without a dtype",
                Given::IntegersWithoutDtype,
            ),
            ("dates", Given::Dates),
        ],
    )
}

/// Every function that makes an expression and reads no column by its name, and `pl.when`.
fn roots() -> Choices<&'static Entry> {
    let when = dageist_catalog::entry("polars.when").expect("an entry");
    axes::entries("root", Applies::Function)
        .and(Choices::of("root", [("polars.when", when)]))
        .keep_unless(|_, entry| {
            (entry.id().as_str() == "polars.col").then(|| {
                "it reads a column by its name, and the empty table has no column".to_owned()
            })
        })
}

/// The expression whose root is `entry`, given `given`.
fn root(entry: &'static Entry, given: Given) -> Result<Value, String> {
    let id = entry.id().as_str();
    // `lit` is the literal itself, and `when` needs the `then` that follows it.
    if id == "polars.lit" {
        return Ok(given.literal(false));
    }
    if id == "polars.when" {
        let predicate = Written::Boolean(true).expression(None);
        return Ok(expression_from(
            call(id, json!({ "predicates": many(vec![predicate]) })),
            vec![
                call("When.then", json!({ "statement": given.literal(false) })),
                call(
                    "Then.otherwise",
                    json!({ "statement": given.literal(true) }),
                ),
            ],
        ));
    }
    let mut arguments = Map::new();
    for parameter in entry.parameters().iter().filter(|held| held.offered()) {
        let is_a_bound = matches!(parameter.name(), "start" | "end");
        let value = match parameter.kind() {
            ParameterKind::Expression(_) if !given.needed_alone() => {
                let one = if is_a_count(parameter) {
                    given.count(true)
                } else if is_a_bound {
                    given.bound(parameter.name() == "end")
                } else {
                    given.literal(false)
                };
                match parameter.shape() {
                    dageist_catalog::Shape::Many => many(vec![one]),
                    _ => one,
                }
            }
            // `format` takes as many arguments as its string has placeholders.
            _ if parameter.name() == "f_string" => string("{}"),
            // A needed expression is given an integer, with a dtype or, where it is a bound or a
            // count, without one.
            ParameterKind::Expression(_) if parameter.is_needed() => {
                let one = if is_a_count(parameter) || is_a_bound {
                    given.bound(false)
                } else {
                    given.literal(false)
                };
                match parameter.shape() {
                    dageist_catalog::Shape::Many => many(vec![one]),
                    _ => one,
                }
            }
            _ if parameter.is_needed() => axes::filler(entry, parameter, None)?,
            _ => continue,
        };
        arguments.insert(parameter.name().to_owned(), value);
    }
    Ok(expression_from(
        call(id, Value::Object(arguments)),
        Vec::new(),
    ))
}

/// Where the root stands in the items of the select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    Alone,
    BesideARange,
    BesideARangeWithoutDtypes,
    Over(Key),
    OverLenBesideARange,
    OrderedBy,
    Exploded,
    Joined,
    SummedOver,
    KeyOfALiteral,
    OrderOfALiteral,
    KeyOfALen,
}

/// The key of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Literal,
    Len,
    Range,
}

fn stands() -> Choices<Stands> {
    Choices::of(
        "stands",
        [
            ("alone", Stands::Alone),
            ("beside a range", Stands::BesideARange),
            (
                "beside a range without dtypes",
                Stands::BesideARangeWithoutDtypes,
            ),
            ("over lit", Stands::Over(Key::Literal)),
            ("over len", Stands::Over(Key::Len)),
            ("over len, beside a range", Stands::OverLenBesideARange),
            ("over a range", Stands::Over(Key::Range)),
            ("over order_by lit", Stands::OrderedBy),
            ("over lit, explode", Stands::Exploded),
            ("over lit, join", Stands::Joined),
            ("sum over lit", Stands::SummedOver),
            ("the key of lit", Stands::KeyOfALiteral),
            ("the order of lit", Stands::OrderOfALiteral),
            ("the key of len", Stands::KeyOfALen),
        ],
    )
}

/// The integers 1 and 2, the bounds given as `bounds` writes them.
fn range_of_two(bounds: Given) -> Value {
    expression_from(
        call(
            "polars.int_range",
            json!({ "start": bounds.bound(false), "end": bounds.bound(true) }),
        ),
        Vec::new(),
    )
}

fn len_expression() -> Value {
    expression_from(call("polars.len", json!({})), Vec::new())
}

fn over(arguments: Value) -> Value {
    call("Expr.over", arguments)
}

/// The items of the select that holds `root` where `stands` says.
fn items(root: Value, stands: Stands) -> Vec<Value> {
    let one = || Given::Integers.literal(false);
    let by_one = || json!({ "partition_by": many(vec![one()]) });
    let mapped = |word: &str| {
        over(json!({ "partition_by": many(vec![one()]), "mapping_strategy": choice(word) }))
    };
    let beside = |held: Value, bounds: Given| {
        let range = then(
            range_of_two(bounds),
            [call("Expr.alias", json!({ "name": string("r") }))],
        );
        vec![held, range]
    };
    match stands {
        Stands::Alone => vec![root],
        Stands::BesideARange => beside(root, Given::Integers),
        Stands::BesideARangeWithoutDtypes => beside(root, Given::IntegersWithoutDtype),
        Stands::OverLenBesideARange => beside(
            then(
                root,
                [over(
                    json!({ "partition_by": many(vec![len_expression()]) }),
                )],
            ),
            Given::Integers,
        ),
        Stands::Over(key) => {
            let key = match key {
                Key::Literal => one(),
                Key::Len => len_expression(),
                Key::Range => range_of_two(Given::Integers),
            };
            vec![then(
                root,
                [over(json!({ "partition_by": many(vec![key]) }))],
            )]
        }
        Stands::OrderedBy => vec![then(root, [over(json!({ "order_by": many(vec![one()]) }))])],
        Stands::Exploded => vec![then(root, [mapped("explode")])],
        Stands::Joined => vec![then(root, [mapped("join")])],
        Stands::SummedOver => vec![then(root, [call("Expr.sum", json!({})), over(by_one())])],
        Stands::KeyOfALiteral => vec![then(
            one(),
            [over(json!({ "partition_by": many(vec![root]) }))],
        )],
        Stands::OrderOfALiteral => {
            vec![then(one(), [over(json!({ "order_by": many(vec![root]) }))])]
        }
        Stands::KeyOfALen => vec![then(
            len_expression(),
            [over(json!({ "partition_by": many(vec![root]) }))],
        )],
    }
}

fn empty_table() -> DataFrame {
    DataFrame::new(0, Vec::new()).expect("a table of no column and no row")
}

fn select_case(items: Vec<Value>) -> Result<Case, String> {
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
        empty_table(),
        Connections::new(),
    )
}

#[derive(Default)]
struct RootPoint {
    root: Option<&'static Entry>,
    given: Option<Given>,
    stands: Option<Stands>,
    engine: Option<Engine>,
}

fn roots_verdicts() -> Verdicts<Outcome> {
    Grid::<RootPoint>::new("empty-table-roots")
        .axis(roots(), |point, root| point.root = Some(*root))
        .axis(givens(), |point, given| point.given = Some(*given))
        .axis(stands(), |point, stands| point.stands = Some(*stands))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| -> Judged<Outcome> {
            let case = root(point.root.expect("a root"), point.given.expect("arguments"))
                .and_then(|root| select_case(items(root, point.stands.expect("a place"))));
            question(point.engine.expect("an engine")).judge(case)
        })
}

#[derive(Default)]
struct AggregationPoint {
    root: Option<&'static Entry>,
    given: Option<Given>,
    aggregation: Option<&'static Entry>,
    engine: Option<Engine>,
}

fn aggregations() -> Choices<&'static Entry> {
    let callable =
        axes::aggregates("aggregation").keep_unless(|_, entry| axes::call_of(entry, None).err());
    axes::calls_of_run(callable, |entry| Some(((), *entry)))
}

fn aggregations_verdicts() -> Verdicts<Outcome> {
    Grid::<AggregationPoint>::new("empty-table-aggregations")
        .axis(roots(), |point, root| point.root = Some(*root))
        .axis(givens(), |point, given| point.given = Some(*given))
        .axis(aggregations(), |point, aggregation| {
            point.aggregation = Some(*aggregation);
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            let aggregation = point.aggregation.expect("an aggregation");
            let case = root(point.root.expect("a root"), point.given.expect("arguments")).and_then(
                |root| {
                    let method = axes::call_of(aggregation, None)?;
                    select_case(vec![then(root, [method])])
                },
            );
            question(point.engine.expect("an engine")).judge(case)
        })
}

/// The tables that Polars' own select gives from the empty table, with the columns `n`, `m` and
/// `f` where they have columns.
fn selected_tables() -> Choices<DataFrame> {
    let select = |exprs: Vec<polars::prelude::Expr>| {
        DataFrame::empty()
            .lazy()
            .select(exprs)
            .collect()
            .expect("a select on the empty table")
    };
    let range = |from: i64, to: i64| int_range(lit(from), lit(to), 1, DataType::Int64);
    Choices::of(
        "table",
        [
            (
                "three rows",
                select(vec![
                    range(0, 3).alias("n"),
                    range(3, 6).alias("m"),
                    lit(true).alias("f"),
                ]),
            ),
            (
                "scalars",
                select(vec![
                    len().alias("n"),
                    lit(1_i64).alias("m"),
                    lit(true).alias("f"),
                ]),
            ),
            (
                "no row",
                select(vec![
                    range(0, 0).alias("n"),
                    range(0, 0).alias("m"),
                    range(0, 0).eq(lit(0)).alias("f"),
                ]),
            ),
            ("no column", select(Vec::new())),
        ],
    )
}

/// Each step of a table that takes no other table and does not group.
fn following_steps() -> Choices<&'static Entry> {
    axes::entries("step", Applies::Frame)
        .keep_unless(|_, entry| {
            (entry.kind() == EntryKind::Grouping)
                .then(|| "the grids of the calls on a group by cross a step that groups".to_owned())
        })
        .keep_unless(|_, entry| {
            entry
                .parameters()
                .iter()
                .any(|parameter| parameter.kind() == ParameterKind::Table)
                .then(|| "the grids of its family cross the tables it takes".to_owned())
        })
        .keep_unless(|_, entry| step_arguments(entry, &DataFrame::empty()).err())
}

/// The dtype `dtype` as a document writes it.
fn word_of(dtype: &DataType) -> Result<String, String> {
    DocumentDtype::new(
        from_polars_dtype(dtype),
        dageist_polars_fuzz::asked_policy(),
    )
    .map(|word| word.to_string())
    .map_err(|error| error.to_string())
}

/// The arguments of the step `entry` on `table`. A step that takes a dict is given one by name: a
/// cast of `n`, a rename of `n`, and the schema of the table. Every other step is given a column
/// for each expression parameter, the Boolean one where it takes a predicate, and what the
/// framework fills each other needed parameter with.
fn step_arguments(entry: &'static Entry, table: &DataFrame) -> Result<Value, String> {
    let n = || columns(&["n"]);
    match entry.id().as_str() {
        "LazyFrame.cast" => {
            return Ok(json!({ "dtypes": { "pairs": [[n(), dtype("Float64")]] } }));
        }
        "LazyFrame.rename" => {
            return Ok(json!({ "mapping": { "pairs": [[n(), string("renamed")]] } }));
        }
        "LazyFrame.match_to_schema" => {
            let pairs = table
                .columns()
                .iter()
                .map(|held| {
                    let word = word_of(held.dtype())?;
                    Ok(json!([columns(&[held.name().as_str()]), dtype(&word)]))
                })
                .collect::<Result<Vec<_>, String>>()?;
            return Ok(json!({ "schema": { "pairs": pairs } }));
        }
        _ => {}
    }
    let mut arguments = Map::new();
    for parameter in entry.parameters().iter().filter(|held| held.offered()) {
        let value = match parameter.kind() {
            ParameterKind::Expression(_) => {
                let name = if matches!(parameter.name(), "predicate" | "predicates") {
                    "f"
                } else {
                    "n"
                };
                match parameter.shape() {
                    dageist_catalog::Shape::Many => many(vec![column(name)]),
                    _ => column(name),
                }
            }
            _ if parameter.is_needed() => axes::filler(entry, parameter, None)?,
            _ => continue,
        };
        arguments.insert(parameter.name().to_owned(), value);
    }
    Ok(Value::Object(arguments))
}

#[derive(Default)]
struct StepPoint {
    step: Option<&'static Entry>,
    table: Option<DataFrame>,
    engine: Option<Engine>,
}

fn following_verdicts() -> Verdicts<Outcome> {
    Grid::<StepPoint>::new("empty-table-following-steps")
        .axis(following_steps(), |point, step| point.step = Some(*step))
        .axis(selected_tables(), |point, table| {
            point.table = Some(table.clone());
        })
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            let step = point.step.expect("a step");
            let table = point.table.clone().expect("a table");
            let case = step_arguments(step, &table).and_then(|arguments| {
                Case::of_step(step.id().as_str(), arguments, table, Connections::new())
            });
            question(point.engine.expect("an engine")).judge(case)
        })
}

// ---------------------------------------------------------------------------
// What the grids know of where the walk and Polars part

/// The ranges and the repeats, whose number of values the arguments decide.
const COUNTED: [&str; 8] = [
    "polars.date_range",
    "polars.datetime_range",
    "polars.int_range",
    "polars.linear_space",
    "polars.ones",
    "polars.repeat",
    "polars.time_range",
    "polars.zeros",
];

/// Where the root stands in a window or in a key of one.
const IN_A_WINDOW: [&str; 10] = [
    "over a range",
    "over len",
    "over lit",
    "over lit, explode",
    "over lit, join",
    "over order_by lit",
    "sum over lit",
    "the key of len",
    "the key of lit",
    "the order of lit",
];

/// The lines of both grids of the roots.
fn known_of_every_root() -> [Known<Kind>; 3] {
    [
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("root", ["polars.datetime", "polars.duration"]),
            "the walk does not work out the name of a datetime or a duration whose parts are \
             numeric literals, which Polars may fold into one literal under that name",
        )
        .saying("the names the expression gives are not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("root", ["polars.corr", "polars.cov"])
                .is("arguments", "dates"),
            "the tables measured corr and cov on Date columns, which Polars' streaming engine \
             refuses; of two Date literals of one value each Polars gives NaN for corr and a \
             null for cov without reading their dtype",
        )
        .saying_one_of(&[
            "`corr` operation not supported",
            "`cov` operation not supported",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("root", "polars.duration")
                .is("arguments", "dates"),
            "the tables measured duration on Date columns, which Polars refuses; of a Date \
             literal Polars makes a Duration of its day number",
        )
        .saying("expected integer or float dtype, (got date)"),
    ]
}

/// A panic of Polars' streaming engine where it lowers a window on a table of no column.
const PANIC: &str = "lower_group_by.rs:1244";

fn known_of_roots() -> Vec<Known<Kind>> {
    let streaming = ["streaming", "the one Polars picks"];
    let mut known =
        vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("root", COUNTED)
                .one_of("stands", ["over len", "over lit", "over order_by lit"]),
            "the walk refuses a range or a repeat as the input of a window that gives each row of \
             a group a value; a table of no row has no group, so Polars evaluates no window and \
             checks no length there",
        )
        .saying("rule window-input-is-not-counted"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("stands", ["over a range", "the key of len", "the key of lit"]),
            "the walk refuses a key of a window whose number of values the arguments decide; a \
             table of no row has no group, so Polars checks no length of the key there, and on a \
             table with rows it refuses a partition key whose length is neither 1 nor the table's",
        )
        .saying("cannot end in `select > over.partition_by`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("root", COUNTED)
                .is("stands", "the order of lit"),
            "the walk refuses an order of a window whose number of values the arguments decide; \
             a table of no row has no group, so Polars checks no length of the order there, and \
             on a table with rows it refuses the order where its length differs from the table's",
        )
        .saying("cannot end in `select > over.order_by`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "root",
                    [
                        "polars.arg_where",
                        "polars.business_day_count",
                        "polars.date_diff",
                        "polars.mean_horizontal",
                        "polars.time_range",
                        "polars.time_ranges",
                    ],
                )
                .one_of("stands", IN_A_WINDOW),
            "a window on a table of no row has no group, and Polars evaluates neither its input \
             nor its keys, so it refuses no dtype there; on a table with rows it refuses the call",
        )
        .saying_one_of(&[
            "`date_diff` expects",
            "casting from Date to Time",
            "filter predicate must be of type",
            "invalid series dtype",
            "'horizontal_mean' expects numeric",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("root", COUNTED)
                .is("stands", "beside a range"),
            "the walk does not work out the number of values of the int_range beside the root, \
             whose bounds have an explicit dtype, so it cannot tell that the two items differ in \
             length, which Polars refuses",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "root",
                    [
                        "polars.linear_space",
                        "polars.ones",
                        "polars.repeat",
                        "polars.zeros",
                    ],
                )
                .one_of("arguments", ["the needed ones, integers", "integers", "dates"])
                .is("stands", "beside a range without dtypes"),
            "the walk does not work out the number of values of the root, whose count has an \
             explicit dtype, so it cannot tell that the root and the range beside it differ in \
             length, which Polars refuses",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "root",
                    [
                        "polars.linear_space",
                        "polars.ones",
                        "polars.repeat",
                        "polars.time_range",
                        "polars.zeros",
                    ],
                )
                .is("stands", "beside a range without dtypes")
                .one_of("engine", streaming),
            "the walk counts one value of the root and two of the range beside it, and refuses \
             the two lengths; Polars' streaming engine broadcasts the one value to the length of \
             the range, where its in-memory engine refuses the two lengths (#430)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("stands", "over len, beside a range")
                .one_of("engine", streaming),
            "Polars' streaming engine gives a window over len() one row, which it broadcasts to \
             the range beside it, where the in-memory engine gives it the rows of the table and \
             refuses the two lengths, as the walk does; the engines give these counts on a table \
             with columns too (a Polars bug candidate, #292)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("stands", "the key of len")
                .one_of("engine", streaming),
            "Polars' streaming engine panics on a window of len() on a table of no column with \
             some keys, such as a literal or a range, where the in-memory engine answers; it \
             answers with a key such as len() or row_index() (a Polars bug candidate, #292)",
        )
        .saying(PANIC),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("root", "polars.len")
                .one_of("stands", ["over lit", "over order_by lit", "sum over lit"])
                .one_of("engine", streaming),
            "Polars' streaming engine panics on a window of len() on a table of no column whose \
             key or order is a literal, where the in-memory engine answers (a Polars bug \
             candidate, #292)",
        )
        .saying(PANIC),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("root", ["polars.arg_sort_by", "polars.row_index"])
                .is("stands", "sum over lit")
                .one_of("engine", streaming),
            "Polars' streaming engine panics on a sum of row_index() or of arg_sort_by() in a \
             window over a literal on a table of no column, where the in-memory engine answers \
             (a Polars bug candidate, #292)",
        )
        .saying(PANIC),
    ];
    known.extend(known_of_every_root());
    known
}

fn known_of_aggregations() -> Vec<Known<Kind>> {
    let bounds = ["Expr.lower_bound", "Expr.upper_bound"];
    let reason = "lower_bound and upper_bound give a bound of the dtype without evaluating the \
                  expression before them, so Polars refuses none of its arguments, and the walk \
                  holds them to their dtypes";
    let mut known = vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of("aggregation", bounds).one_of(
                "root",
                [
                    "polars.arg_where",
                    "polars.business_day_count",
                    "polars.date_diff",
                    "polars.date_range",
                    "polars.datetime_range",
                    "polars.duration",
                    "polars.int_range",
                    "polars.mean_horizontal",
                    "polars.time_range",
                ],
            ),
            reason,
        )
        .saying("tables of Polars"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("aggregation", bounds)
                .is("root", "polars.business_day_count"),
            reason,
        )
        .saying("rule holidays-are-a-list-of-dates"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("aggregation", "Expr.approx_quantile")
                .is("root", "polars.time_ranges"),
            "the walk refuses a list of an inner dtype that the tables do not measure, such as \
             Time, and Polars takes it",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("aggregation", "Expr.kurtosis")
                .one_of("root", ["polars.concat_str", "polars.format"]),
            "the tables measured kurtosis of strings that no cast takes; Polars casts the strings \
             to Float64, and the digits that these roots make cast",
        )
        .saying("conversion from `str`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("aggregation", "Expr.dot")
                .one_of("root", ["polars.all_horizontal", "polars.any_horizontal"]),
            "the walk does not tell the dtype of the literal without an explicit dtype that \
             `dot` is given beside a Boolean",
        )
        .saying("the dtype of an argument of `Expr.dot` is not known"),
    ];
    known.extend(known_of_every_root());
    known
}

fn known_of_following_steps() -> [Known<Kind>; 2] {
    [
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("step", "LazyFrame.explode")
                .is("table", "no row"),
            "the walk refuses explode of a column that is no list on every table, and Polars \
             answers on a table of no row without reading the dtype",
        )
        .saying("rule explode-takes-lists-and-arrays"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("table", "no column"),
            "the walk looks up no name of a column, so it does not refuse a column that the table \
             lacks, which Polars refuses at schema resolution",
        )
        .saying("not found"),
    ]
}

/// Asserts that `verdicts` hold no cell that Polars refuses and the walk cannot tell. Such a cell
/// is an agreement to the judge, so `assert_agree` alone does not show that the walk lost its
/// refusal of an index out of the empty table.
fn assert_told_where_polars_refuses(verdicts: &Verdicts<Outcome>) {
    assert_eq!(
        verdicts.count(Kind::CannotTellPolarsRefuses),
        0,
        "cells that Polars refuses and the walk cannot tell"
    );
}

#[test]
fn every_root_selected_from_an_empty_table_is_what_polars_says() {
    let verdicts = roots_verdicts();
    verdicts.assert_agree(&known_of_roots(), 1_000);
    assert_told_where_polars_refuses(&verdicts);
}

#[test]
fn every_aggregation_of_a_root_on_an_empty_table_is_what_polars_says() {
    let verdicts = aggregations_verdicts();
    verdicts.assert_agree(&known_of_aggregations(), 1_000);
    assert_told_where_polars_refuses(&verdicts);
}

#[test]
fn every_step_after_a_select_on_an_empty_table_is_what_polars_says() {
    following_verdicts().assert_agree(&known_of_following_steps(), 100);
}
